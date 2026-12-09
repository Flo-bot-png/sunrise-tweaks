//! Elytra Swap: Brustpanzer und Elytra tauschen, und ohne Umweg losgleiten.
//!
//! - **Taste:** tauscht sofort (Elytra an, wenn ein Brustpanzer an ist, sonst umgekehrt).
//! - **Modul an:** in der Luft zweimal schnell die Leertaste (springen und gleich noch einmal)
//!   oder einmal, wenn man schon fällt (mindestens `FALL_BLOCKS` unter dem höchsten Punkt seit dem
//!   Abheben): man ist sofort in Flughaltung und kann gleich mit Raketen beschleunigen. Trägt man
//!   einen Brustpanzer, kommt die Elytra im selben Tick an (alle Klicks auf einmal). Nach der
//!   Landung kommt der beste Brustpanzer wieder an (Option). (Früher kam beim Doppeltipp erst die
//!   Elytra und eine halbe Sekunde später das Öffnen – zu spät, der Sprung war dann meist vorbei.)
//!
//! Die Drücke kommen aus `key_mapping_pre`: auch zwei schnelle Drücke zwischen zwei Ticks zählen,
//! und eine gehaltene Taste (Tastenwiederholung) ist kein neuer Druck. Das Gleiten startet in
//! `player_tick_pre` mit `start_local_player_gliding`: das Spiel schickt dann dasselbe
//! `START_FALL_FLYING` wie beim normalen Öffnen, und der Server prüft es wie immer (Elytra an, in
//! der Luft). Getauscht wird über das Inventar-Menü (wie Klicks im Inventar), nur ohne offenes Menü.

use mod_api::*;
#[allow(unused_imports)]
use crate::compat::{InputCompat, InventoryCompat};

use crate::State;
use crate::miner::kit;

pub const ELYTRA_ON: &str = "elytra_swap.enabled";
pub const ELYTRA_BACK: &str = "elytra_swap.back";

const ELYTRA: &str = "minecraft:elytra";
/// Der Brustplatz im Inventar-Menü.
const CHEST_MENU: usize = 6;
/// Der Brustplatz im Inventar.
const CHEST_SLOT: u32 = 38;
/// So lange am Boden, bevor der Brustpanzer wieder angeht.
const LANDED_TICKS: u32 = 10;
/// Doppeltipp: zweiter Druck auf die Leertaste höchstens so viele Ticks nach dem ersten (wie das
/// Spiel beim Kreativflug).
const DOUBLE_TAP: u64 = 7;
/// Ab so vielen Blöcken unter dem höchsten Punkt seit dem Abheben gilt man als fallend: dann
/// reicht ein Druck. (Ein normaler Sprung fällt höchstens 1,25 Blöcke.)
const FALL_BLOCKS: f64 = 2.0;
/// So viele Ticks gilt ein Doppeltipp noch, wenn man beim zweiten Druck noch am Boden steht
/// (beide Drücke zwischen zwei Ticks: der Sprung kommt erst in diesem Tick).
const WANT_TICKS: u32 = 3;
/// So viele Ticks versucht `player_tick_pre` loszugleiten.
const GLIDE_TICKS: u32 = 4;

#[derive(Default)]
pub struct Swap {
    /// Noch auszuführende Klicks (einer alle zwei Ticks; für die Taste und nach der Landung).
    clicks: Vec<MenuClick>,
    wait: u32,
    landed: u32,
    /// Ticks dieses Moduls (Zeitstempel für die Drücke).
    ticks: u64,
    /// Leertaste gerade gehalten (aus den Tastenereignissen), und wann der erste Druck eines
    /// möglichen Doppeltipps war.
    held: bool,
    first_press: Option<u64>,
    /// Seit dem letzten Tick: ein neuer Druck, und war einer davon der zweite eines Doppeltipps?
    pressed: bool,
    double: bool,
    /// Höchster Punkt seit dem Abheben (für „fällt schon“).
    peak: Option<f64>,
    /// Losgleiten gewünscht: noch so viele Ticks darauf warten, dass man in der Luft ist.
    want: u32,
    /// `player_tick_pre` soll losgleiten: noch so viele Ticks.
    glide: u32,
    /// Die Taste wurde gedrückt.
    pub request: bool,
}

/// Ein neuer Druck der Leertaste zur Zeit `now` (Ticks): `true`, wenn er der zweite höchstens
/// `DOUBLE_TAP` Ticks nach dem ersten ist. Danach zählt alles von vorn (ein dritter Druck ist
/// kein zweiter Doppeltipp).
fn second_press(now: u64, first: &mut Option<u64>) -> bool {
    match first.take() {
        Some(t) if now.saturating_sub(t) <= DOUBLE_TAP => true,
        _ => {
            *first = Some(now);
            false
        }
    }
}

/// Fällt man schon: abwärts und mindestens `FALL_BLOCKS` unter dem höchsten Punkt seit dem Abheben?
fn falling(peak: Option<f64>, y: f64, vy: f64) -> bool {
    vy < 0.0 && peak.is_some_and(|p| p - y >= FALL_BLOCKS)
}

/// Wie gut ein Brustpanzer ist (höher = besser).
fn chest_rank(id: &str) -> u32 {
    ["leather", "golden", "chainmail", "copper", "iron", "diamond", "netherite"]
        .iter()
        .position(|m| id == format!("minecraft:{m}_chestplate"))
        .map_or(0, |i| i as u32 + 1)
}

/// Der beste passende Inventarplatz: Elytra (`elytra = true`) oder Brustpanzer.
fn best(client: &dyn ClientHost, elytra: bool) -> Option<u32> {
    let h: &dyn Host = client;
    kit::slots(client)
        .into_iter()
        .filter(|s| s.slot <= 35)
        .filter(|s| if elytra { s.id == ELYTRA } else { chest_rank(&s.id) > 0 })
        .filter(|s| h.max_damage(s.stack.item()).is_none_or(|max| max.saturating_sub(s.stack.damage()) > 1))
        .max_by_key(|s| {
            let left = h.max_damage(s.stack.item()).map_or(0, |max| max.saturating_sub(s.stack.damage()));
            (chest_rank(&s.id), left)
        })
        .map(|s| s.slot)
}

/// Die Klicks, die den Inventarplatz `from` mit dem Brustplatz tauschen.
pub fn swap_clicks(from: u32) -> Vec<MenuClick> {
    if from <= 8 {
        vec![MenuClick::Swap { slot: CHEST_MENU, with: SwapWith::Hotbar(from as u8) }]
    } else {
        let s = from as usize;
        vec![
            MenuClick::Pickup { slot: Some(s), button: MouseButton::Left },
            MenuClick::Pickup { slot: Some(CHEST_MENU), button: MouseButton::Left },
            MenuClick::Pickup { slot: Some(s), button: MouseButton::Left },
        ]
    }
}

fn wearing(client: &dyn ClientHost) -> String {
    kit::slots(client).into_iter().find(|s| s.slot == CHEST_SLOT).map(|s| s.id).unwrap_or_default()
}

/// Elytra (`true`) oder Brustpanzer anlegen, Klick für Klick; `false`, wenn es keins gibt.
fn put_on(client: &dyn ClientHost, swap: &mut Swap, elytra: bool) -> bool {
    match best(client, elytra) {
        Some(from) => {
            swap.clicks = swap_clicks(from);
            true
        }
        None => false,
    }
}

/// Die Elytra sofort anlegen: alle Klicks in diesem Tick. `false`, wenn es keine gibt oder ein
/// Klick nicht ging.
fn put_on_now(host: &mut dyn ClientHost) -> bool {
    let Some(from) = best(&*host, true) else {
        return false;
    };
    swap_clicks(from).into_iter().all(|c| kit::inv_click(host, c))
}

/// Was der eigene Spieler gerade tut.
struct Air {
    ground: bool,
    gliding: bool,
    /// Kreativ/Zuschauer: dort schaltet der Doppeltipp das Fliegen um.
    may_fly: bool,
    /// Im Wasser, auf einer Leiter oder in einem Fahrzeug: dort gleitet man nicht.
    stuck: bool,
    y: f64,
    vy: f64,
}

fn air(client: &dyn ClientHost) -> Option<Air> {
    let h: &dyn Host = client;
    let p = client.local_player()?;
    let e = p.entity();
    let l = LivingRef::new(e);
    Some(Air {
        ground: e.on_ground(h).unwrap_or(true),
        gliding: l.is_gliding(h).unwrap_or(false),
        may_fly: p.may_fly(h).unwrap_or(false),
        stuck: e.is_in_water(h).unwrap_or(false)
            || e.is_passenger(h).unwrap_or(false)
            || l.is_climbing(h).unwrap_or(false),
        y: e.position(h)?[1],
        vy: e.delta_movement(h).map_or(0.0, |v| v[1]),
    })
}

/// Ein Tastenereignis, bevor das Spiel es sieht: neue Drücke der Leertaste merken.
pub fn key(state: &mut State, mapping: &str, pressed: bool) {
    if mapping != "key.jump" {
        return;
    }
    let sw = &mut state.elytra;
    if !pressed {
        sw.held = false;
        return;
    }
    // Wiederholung einer gehaltenen Taste: kein neuer Druck.
    if std::mem::replace(&mut sw.held, true) {
        return;
    }
    sw.pressed = true;
    if second_press(sw.ticks, &mut sw.first_press) {
        sw.double = true;
    }
}

pub fn tick(host: &mut dyn ClientHost, state: &mut State) {
    let sw = &mut state.elytra;
    sw.ticks += 1;
    if sw.wait > 0 {
        sw.wait -= 1;
    }
    // Die Drücke seit dem letzten Tick (nur einmal verwenden). Ein verpasstes Loslassen (etwa in
    // einem Menü) holt die echte Taste nach.
    let pressed = std::mem::take(&mut sw.pressed);
    let double = std::mem::take(&mut sw.double);
    if host.mapping_physical_down("key.jump") != Ok(Some(true)) {
        state.elytra.held = false;
    }
    if !host.playing() || host.mod_screen().is_some() {
        state.elytra.want = 0;
        state.elytra.glide = 0;
        return;
    }
    // Klicks in Arbeit (Taste, Landung).
    let sw = &mut state.elytra;
    if !sw.clicks.is_empty() {
        if sw.wait == 0 {
            let c = sw.clicks.remove(0);
            kit::inv_click(host, c);
            sw.wait = 2;
        }
        return;
    }
    let Some(air) = air(&*host) else {
        return;
    };
    let has_elytra = wearing(&*host) == ELYTRA;

    // Taste: sofort tauschen.
    if std::mem::take(&mut state.elytra.request) {
        let ok = put_on(&*host, &mut state.elytra, !has_elytra);
        let line = match (ok, has_elytra) {
            (true, false) => "Elytra on",
            (true, true) => "Chestplate on",
            (false, false) => "No elytra in the inventory",
            (false, true) => "No chestplate in the inventory",
        };
        let _ = host.chat_line(Text::literal(line));
        return;
    }
    // Aus, ein Bot läuft, Auto Mend tauscht gerade im Inventar, oder Freecam (dort hebt die
    // Leertaste die Kamera): nichts von selbst. Die Taste geht weiter.
    if !state.cfg.get_bool(ELYTRA_ON, false) || state.miner.active || state.mend.busy() || crate::freecam::active(state) {
        state.elytra.want = 0;
        state.elytra.glide = 0;
        return;
    }
    let sw = &mut state.elytra;
    sw.landed = if air.ground { sw.landed + 1 } else { 0 };
    sw.peak = if air.ground || air.gliding || air.stuck {
        None
    } else {
        Some(sw.peak.map_or(air.y, |p| p.max(air.y)))
    };
    if double || pressed && falling(sw.peak, air.y, air.vy) {
        sw.want = WANT_TICKS;
    }
    // Doppeltipp oder ein Druck beim Fallen: gleich gleiten. (Nicht im Kreativmodus, im Wasser,
    // auf Leitern, im Fahrzeug.) Die Elytra kommt jetzt an, losgeglitten wird gleich in
    // `player_tick_pre` dieses Ticks.
    if sw.want > 0 {
        sw.want -= 1;
        if !air.ground && !air.gliding && !air.may_fly && !air.stuck {
            sw.want = 0;
            if has_elytra || put_on_now(host) {
                state.elytra.glide = GLIDE_TICKS;
            }
            return;
        }
    }
    if has_elytra && state.elytra.landed == LANDED_TICKS && state.cfg.get_bool(ELYTRA_BACK, true) {
        put_on(&*host, &mut state.elytra, false);
    }
}

/// Vor dem Tick des eigenen Spielers: losgleiten, wenn `tick` es eben verlangt hat und es geht
/// (Elytra an, in der Luft, noch nicht im Gleitflug).
pub fn player_tick_pre(host: &mut dyn ClientHost, player: PlayerRef, state: &mut State) {
    if state.elytra.glide == 0 {
        return;
    }
    let ready = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        let Some(me) = client.local_player() else {
            return;
        };
        if me.entity().id() != player.entity().id() {
            return;
        }
        let e = me.entity();
        if LivingRef::new(e).is_gliding(h).unwrap_or(false) {
            state.elytra.glide = 0;
            return;
        }
        !e.on_ground(h).unwrap_or(true) && wearing(client) == ELYTRA
    };
    state.elytra.glide -= 1;
    if ready && host.start_local_player_gliding() {
        state.elytra.glide = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_press_needs_two_quick_presses() {
        // Zwei Drücke 4 Ticks auseinander: der zweite zählt.
        let mut first = None;
        assert!(!second_press(10, &mut first));
        assert!(second_press(14, &mut first));
        // Zu langsam (9 Ticks): nichts; der spätere Druck beginnt einen neuen Versuch.
        assert!(!second_press(30, &mut first));
        assert!(!second_press(39, &mut first));
        assert!(second_press(41, &mut first));
        // Zwei Drücke zwischen denselben zwei Ticks zählen auch.
        let mut first = None;
        assert!(!second_press(5, &mut first));
        assert!(second_press(5, &mut first));
        // Drei schnelle Drücke: nur ein Doppeltipp.
        let mut first = None;
        assert!(!second_press(1, &mut first));
        assert!(second_press(3, &mut first));
        assert!(!second_press(5, &mut first));
    }

    #[test]
    fn a_normal_jump_is_not_falling_a_real_fall_is() {
        // Sprung auf flachem Boden: höchstens 1,25 unter dem Gipfel.
        assert!(!falling(Some(65.25), 64.0, -0.4));
        // Drei Blöcke gefallen, abwärts.
        assert!(falling(Some(70.0), 67.0, -0.6));
        // Noch im Steigen: nie.
        assert!(!falling(Some(70.0), 67.0, 0.2));
        // Am Boden (kein Gipfel): nie.
        assert!(!falling(None, 60.0, -1.0));
    }

    #[test]
    fn netherite_beats_diamond_beats_leather() {
        assert!(chest_rank("minecraft:netherite_chestplate") > chest_rank("minecraft:diamond_chestplate"));
        assert!(chest_rank("minecraft:diamond_chestplate") > chest_rank("minecraft:leather_chestplate"));
        assert_eq!(chest_rank("minecraft:elytra"), 0);
    }

    #[test]
    fn hotbar_swaps_in_one_click_inventory_in_three() {
        assert_eq!(swap_clicks(3).len(), 1);
        assert_eq!(swap_clicks(20).len(), 3);
        assert_eq!(swap_clicks(20)[1], MenuClick::Pickup { slot: Some(CHEST_MENU), button: MouseButton::Left });
    }
}
