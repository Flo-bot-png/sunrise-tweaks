//! Auto Mend: repariert Werkzeuge und Rüstung mit Mending über Erfahrungsfläschchen.
//!
//! Mending gibt die Erfahrung einer Kugel an ein zufälliges beschädigtes Mending-Teil, das
//! getragen wird (Rüstung, Haupt- oder Zweithand). Getragene Rüstung wird also einfach mit
//! repariert; Werkzeuge kommen nacheinander in die Zweithand, die Flaschen in die Haupthand,
//! dann wirft er sie vor die eigenen Füße. Danach räumt er alles genau so zurück.

use mod_api::*;
#[allow(unused_imports)]
use crate::compat::{InputCompat, InventoryCompat, LevelCompat};

use crate::State;

pub const MEND_ON: &str = "automend.enabled";
/// Ab so viel Prozent Rest-Haltbarkeit (oder weniger) wird repariert.
pub const MEND_AT: &str = "automend.at";

const BOTTLE: &str = "minecraft:experience_bottle";
const MENDING: &str = "minecraft:mending";
/// Ticks zwischen zwei Würfen (eine Flasche bringt 3–11 Erfahrung = 6–22 Haltbarkeit).
const THROW_TICKS: u32 = 4;
/// Nach dem letzten Wurf so lange auf die Kugeln warten.
const SETTLE_TICKS: u32 = 40;
/// So lange ohne Fortschritt: dieses Teil aufgeben.
const STALL_TICKS: u32 = 160;
/// Nach einem Treffer so lange nicht anfangen.
const CALM_TICKS: u32 = 200;
/// Ticks Pause nach jedem Klick im Inventar (der Server soll mitkommen).
const CLICK_WAIT: u32 = 4;
/// Nach einem Lauf ohne jeden Fortschritt so lange nicht neu anfangen.
const RETRY_TICKS: u32 = 2400;

#[derive(Default)]
pub struct Mend {
    job: Option<Job>,
    /// Sofort reparieren (`.mend` oder Path Maker, dessen Schaufel am Limit ist).
    pub request: bool,
    ticks: u32,
    last_health: f32,
    calm: u32,
    retry_at: u32,
    said_no_bottles: bool,
}

impl Mend {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

struct Job {
    prev_slot: Option<u8>,
    /// Die Flaschen aus dem Inventar in die Hotbar getauscht (Tausch = eigene Umkehrung).
    bottle_swap: Option<MenuClick>,
    /// Das Teil, das gerade in der Zweithand liegt (Tausch zum Zurücklegen).
    target_swap: Option<MenuClick>,
    /// Teile, die er aufgegeben hat (Inventarplatz vor dem Tausch).
    skipped: Vec<u32>,
    phase: Phase,
    wait: u32,
    /// Fehlende Haltbarkeit beim letzten Fortschritt, Ticks seitdem.
    best: u32,
    stall: u32,
    start_missing: u32,
    start_bottles: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Bottles,
    Target,
    Throw,
    Settle(u32),
    Restore,
}

/// Ein beschädigtes Mending-Teil: Inventarplatz (0–8 Hotbar, 9–35, 36–39 Rüstung, 40 Zweithand),
/// fehlende Haltbarkeit, Rest in Prozent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Worn {
    slot: u32,
    missing: u32,
    percent: u32,
}

fn has_mending(host: &dyn Host, stack: &ItemStack) -> bool {
    crate::component(host, stack, "minecraft:enchantments").is_some_and(|t| tag_has_key(&t, MENDING))
}

/// Irgendwo im Tag ein Schlüssel `key` (die Form der Verzauberungen hat sich öfter geändert).
fn tag_has_key(tag: &Tag, key: &str) -> bool {
    match tag {
        Tag::Compound(c) => c.iter().any(|(k, v)| k.to_string_lossy() == key || tag_has_key(v, key)),
        Tag::List(items) => items.iter().any(|v| tag_has_key(v, key)),
        Tag::String(s) => s.to_string_lossy() == key,
        _ => false,
    }
}

fn slots(client: &dyn ClientHost) -> Vec<(u32, ItemStack)> {
    let h: &dyn Host = client;
    client.local_player().and_then(|p| p.inventory_slots(h)).unwrap_or_default()
}

/// Alle beschädigten Mending-Teile.
fn damaged(client: &dyn ClientHost) -> Vec<Worn> {
    let h: &dyn Host = client;
    slots(client)
        .iter()
        .filter(|(s, _)| *s <= 40)
        .filter_map(|(slot, stack)| {
            let max = h.max_damage(stack.item())?;
            let missing = stack.damage().min(max);
            if missing == 0 || max == 0 || !has_mending(h, stack) {
                return None;
            }
            Some(Worn { slot: *slot, missing, percent: (max - missing) * 100 / max })
        })
        .collect()
}

fn bottles(client: &dyn ClientHost) -> (u32, Option<u32>) {
    let h: &dyn Host = client;
    let mut count = 0;
    let mut hot = None;
    let mut any = None;
    for (slot, stack) in slots(client) {
        if slot > 35 || stack.item().id(h).unwrap_or("") != BOTTLE {
            continue;
        }
        count += stack.count();
        if slot <= 8 {
            hot.get_or_insert(slot);
        }
        any.get_or_insert(slot);
    }
    (count, hot.or(any))
}

/// Inventarplatz → Platz im Inventar-Menü (Hotbar 36–44, Rüstung 5–8, Zweithand 45).
fn menu_slot(slot: u32) -> usize {
    (match slot {
        0..=8 => 36 + slot,
        36..=39 => 44 - slot,
        40 => 45,
        s => s,
    }) as usize
}

/// Getragen und damit ohnehin repariert: Rüstung und die Zweithand.
fn equipped(slot: u32) -> bool {
    (36..=40).contains(&slot)
}

fn total(list: &[Worn]) -> u32 {
    list.iter().map(|w| w.missing).sum()
}

fn say(host: &mut dyn ClientHost, line: impl Into<String>) {
    let _ = host.chat_line(Text::literal(line.into()));
}

/// Kann Auto Mend eine Path-Maker-Schaufel retten (an, Flaschen da, Schaufel mit Mending)?
pub fn can_mend_shovel(client: &dyn ClientHost, state: &State) -> bool {
    let h: &dyn Host = client;
    state.cfg.get_bool(MEND_ON, true)
        && state.mend.ticks >= state.mend.retry_at
        && bottles(client).0 > 0
        && damaged(client).iter().any(|w| {
            slots(client).iter().any(|(s, st)| *s == w.slot && st.item().id(h).unwrap_or("").ends_with("_shovel"))
        })
}

pub fn chat(host: &mut dyn ClientHost, state: &mut State, text: &str) -> bool {
    if text != ".mend" {
        return false;
    }
    let (count, _) = bottles(&*host);
    let list = damaged(&*host);
    if count == 0 {
        say(host, "Auto Mend: no bottles o' enchanting in the inventory");
    } else if list.is_empty() {
        say(host, "Auto Mend: nothing with Mending is damaged");
    } else {
        state.mend.request = true;
        state.mend.retry_at = 0;
        say(host, format!("Auto Mend: mending {} item(s), {} bottles", list.len(), count));
    }
    true
}

pub fn tick(host: &mut dyn ClientHost, state: &mut State) {
    let m = &mut state.mend;
    m.ticks = m.ticks.wrapping_add(1);
    let health = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        client.local_player().and_then(|p| LivingRef::new(p.entity()).health(h))
    };
    let Some(health) = health else {
        state.mend.job = None;
        return;
    };
    let hurt = health + 0.5 < m.last_health;
    m.last_health = health;
    m.calm = if hurt { 0 } else { m.calm.saturating_add(1) };

    let on = state.cfg.get_bool(MEND_ON, true);
    // Menü offen oder gerade am Essen: warten.
    if !host.playing() || host.mod_screen().is_some() || state.eating.is_some() {
        return;
    }
    if state.mend.job.is_none() {
        if !on {
            state.mend.request = false;
            return;
        }
        let at = state.cfg.get_f64(MEND_AT, 30.0).clamp(1.0, 99.0) as u32;
        let m = &mut state.mend;
        if m.calm < CALM_TICKS || m.ticks < m.retry_at || host.local_item_use().is_some() {
            return;
        }
        // Im Elytra-Flug blieben die Kugeln zurück; hältst du selbst Angriff oder Benutzen
        // (abbauen, bauen), nähme er dir die Hand weg: dann warten.
        let gliding = {
            let client: &dyn ClientHost = &*host;
            let h: &dyn Host = client;
            client.local_player().is_some_and(|p| LivingRef::new(p.entity()).is_gliding(h).unwrap_or(false))
        };
        let you_busy = ["key.attack", "key.use"].iter().any(|k| host.mapping_physical_down(k) == Ok(Some(true)));
        if gliding || you_busy {
            return;
        }
        let list = damaged(&*host);
        let wanted = std::mem::take(&mut m.request) || list.iter().any(|w| w.percent <= at);
        if !wanted || list.is_empty() {
            return;
        }
        let (count, _) = bottles(&*host);
        if count == 0 {
            if !m.said_no_bottles {
                m.said_no_bottles = true;
                say(host, "Auto Mend: Mending gear is low but there are no bottles o' enchanting");
            }
            return;
        }
        m.said_no_bottles = false;
        let prev_slot = host.local_player().and_then(|p| p.selected_slot(&*host)).and_then(|s| u8::try_from(s).ok());
        let missing = total(&list);
        say(host, format!("Auto Mend: repairing {} item(s) with bottles o' enchanting", list.len()));
        state.mend.job = Some(Job {
            prev_slot,
            bottle_swap: None,
            target_swap: None,
            skipped: Vec::new(),
            phase: Phase::Bottles,
            wait: 0,
            best: missing,
            stall: 0,
            start_missing: missing,
            start_bottles: count,
        });
    }
    let Some(mut job) = state.mend.job.take() else {
        return;
    };
    // Getroffen: sofort aufräumen (der Kampf geht vor).
    if hurt && job.phase != Phase::Restore {
        job.phase = Phase::Restore;
        job.wait = 0;
    }
    let done = step(host, &mut job);
    if done {
        finish(host, state, &job);
    } else {
        state.mend.job = Some(job);
    }
}

fn click(host: &mut dyn ClientHost, c: &MenuClick) -> bool {
    let menu = host.local_player().and_then(|p| p.container_menu(&*host));
    menu.is_some_and(|menu| menu.click(host, std::slice::from_ref(c)))
}

/// Ein Schritt; true, wenn fertig aufgeräumt.
fn step(host: &mut dyn ClientHost, job: &mut Job) -> bool {
    if job.wait > 0 {
        job.wait -= 1;
        return false;
    }
    let _ = host.set_mapping_down("key.use", false);
    match job.phase {
        Phase::Bottles => {
            let (count, at) = bottles(&*host);
            let Some(at) = at.filter(|_| count > 0) else {
                job.phase = Phase::Restore;
                return false;
            };
            let hot = if at <= 8 {
                at as u8
            } else {
                // In einen freien Hotbar-Platz tauschen, sonst den letzten.
                let used: Vec<u32> = slots(&*host).iter().map(|(s, _)| *s).filter(|s| *s <= 8).collect();
                let free = (0..9u8).find(|s| !used.contains(&u32::from(*s))).unwrap_or(8);
                let swap = MenuClick::Swap { slot: menu_slot(at), with: SwapWith::Hotbar(free) };
                if click(host, &swap) {
                    job.bottle_swap = Some(swap);
                }
                job.wait = CLICK_WAIT;
                free
            };
            let _ = host.select_hotbar_slot(hot);
            job.phase = Phase::Target;
            false
        }
        Phase::Target => {
            // Das am meisten beschädigte Werkzeug (nicht getragen) in die Zweithand.
            let list = damaged(&*host);
            let next = list
                .iter()
                .filter(|w| !equipped(w.slot) && !job.skipped.contains(&w.slot))
                .max_by_key(|w| w.missing);
            if let Some(w) = next {
                let swap = MenuClick::Swap { slot: menu_slot(w.slot), with: SwapWith::Offhand };
                if click(host, &swap) {
                    job.target_swap = Some(swap);
                }
                job.skipped.push(w.slot);
                job.wait = CLICK_WAIT;
            }
            // Flaschen wieder in die Hand (der Tausch kann den Slot geleert haben).
            if let Some((_, Some(at))) = Some(bottles(&*host)).filter(|(_, at)| at.is_some_and(|a| a <= 8)) {
                let _ = host.select_hotbar_slot(at as u8);
            }
            job.best = total(&list);
            job.stall = 0;
            job.phase = Phase::Throw;
            false
        }
        Phase::Throw => {
            let list = damaged(&*host);
            let worn: Vec<Worn> = list.iter().copied().filter(|w| equipped(w.slot)).collect();
            let missing = total(&worn);
            if missing < job.best {
                job.best = missing;
                job.stall = 0;
            } else {
                job.stall += 1;
            }
            let offhand_done = !worn.iter().any(|w| w.slot == 40);
            let more_tools = list.iter().any(|w| !equipped(w.slot) && !job.skipped.contains(&w.slot));
            let (count, _) = bottles(&*host);
            let holding = crate::held_stack(&*host).is_some_and(|s| s.item().id(&*host).unwrap_or("") == BOTTLE);
            if count == 0 || !holding {
                job.phase = Phase::Settle(SETTLE_TICKS);
                return false;
            }
            if (offhand_done || job.stall > STALL_TICKS) && job.target_swap.is_some() && more_tools {
                // Nächstes Werkzeug: dieses zurücklegen.
                if let Some(swap) = job.target_swap.take() {
                    click(host, &swap);
                }
                job.wait = CLICK_WAIT;
                job.phase = Phase::Target;
                return false;
            }
            if worn.is_empty() && !more_tools || job.stall > STALL_TICKS {
                job.phase = Phase::Settle(SETTLE_TICKS);
                return false;
            }
            // Nach unten schauen, dann werfen.
            let rot = host.local_player().and_then(|p| p.entity().rotation(&*host));
            let Some([yaw, pitch]) = rot else {
                return false;
            };
            if pitch < 80.0 {
                let p = (pitch + crate::miner::turn_step(88.0 - pitch, true, 20.0)).min(90.0);
                let _ = host.set_local_rotation(yaw, p);
                return false;
            }
            let _ = host.click_mapping("key.use");
            job.wait = THROW_TICKS - 1;
            false
        }
        Phase::Settle(left) => {
            job.phase = if left == 0 { Phase::Restore } else { Phase::Settle(left - 1) };
            false
        }
        Phase::Restore => {
            if let Some(swap) = job.target_swap.take() {
                click(host, &swap);
                job.wait = CLICK_WAIT;
                return false;
            }
            if let Some(swap) = job.bottle_swap.take() {
                click(host, &swap);
                job.wait = CLICK_WAIT;
                return false;
            }
            if let Some(slot) = job.prev_slot {
                let _ = host.select_hotbar_slot(slot);
            }
            true
        }
    }
}

fn finish(host: &mut dyn ClientHost, state: &mut State, job: &Job) {
    let left = total(&damaged(&*host));
    let used = job.start_bottles.saturating_sub(bottles(&*host).0);
    let fixed = job.start_missing.saturating_sub(left);
    if fixed == 0 {
        state.mend.retry_at = state.mend.ticks.wrapping_add(RETRY_TICKS);
    }
    let mut line = format!("Auto Mend: repaired {fixed} durability with {used} bottles");
    if left > 0 {
        line.push_str(&format!(" ({left} still missing)"));
    }
    say(host, line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_slots_match_the_inventory_menu() {
        assert_eq!(menu_slot(0), 36);
        assert_eq!(menu_slot(8), 44);
        assert_eq!(menu_slot(20), 20);
        assert_eq!(menu_slot(39), 5); // Kopf
        assert_eq!(menu_slot(36), 8); // Füße
        assert_eq!(menu_slot(40), 45);
    }

    #[test]
    fn mending_is_found_in_old_and_new_enchantment_shapes() {
        let mut levels = Compound::new();
        levels.insert("minecraft:mending".into(), Tag::Int(1));
        let flat = Tag::Compound(levels.clone());
        let mut outer = Compound::new();
        outer.insert("levels".into(), Tag::Compound(levels));
        assert!(tag_has_key(&flat, MENDING));
        assert!(tag_has_key(&Tag::Compound(outer), MENDING));
        let mut other = Compound::new();
        other.insert("minecraft:unbreaking".into(), Tag::Int(3));
        assert!(!tag_has_key(&Tag::Compound(other), MENDING));
    }
}
