//! Fast Use: solange die rechte Maustaste gehalten wird, benutzt die Hand ihr Item schneller als
//! alle 4 Ticks (Erfahrungsfläschchen werfen, Blöcke setzen, auf Wunsch auch Schneebälle, Eier,
//! Raketen ...). Nur die Wartezeit des Spiels selbst (`rightClickDelay`) wird kürzer: jede
//! Benutzung geht als ganz normales Paket an den Server. Abklingzeiten von Items (Enderperle,
//! Chorusfrucht) bleiben; Essen, Bogen und Schild ändern sich nicht.

use mod_api::*;
#[allow(unused_imports)]
use crate::compat::InputCompat;

use crate::State;

pub const FASTUSE_ON: &str = "fastuse.enabled";
/// Tempo aus dem Menü: 0 = jeden Tick (20 pro Sekunde), 1 = alle 2 Ticks, 2 = alle 3 Ticks.
pub const FASTUSE_SPEED: &str = "fastuse.speed";
pub const FASTUSE_XP: &str = "fastuse.xp";
pub const FASTUSE_BLOCKS: &str = "fastuse.blocks";
pub const FASTUSE_OTHER: &str = "fastuse.other";
pub const KEY_FASTUSE: &str = "toggle_fast_use";

const BOTTLE: &str = "minecraft:experience_bottle";
/// So lange wartet das Spiel selbst (`startUseItem` setzt 4).
const VANILLA: u32 = 4;

/// Was in der Hand ist, für die Auswahl im Menü.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Xp,
    Block,
    Other,
}

/// Jeden Tick, bevor das Spiel tickt: hält der Spieler die rechte Maustaste mit einem gewählten
/// Item in der Hand, wird die Wartezeit bis zur nächsten Benutzung kürzer.
pub fn tick(host: &mut dyn ClientHost, state: &State) {
    if !state.cfg.get_bool(FASTUSE_ON, false) || !host.playing() || state.miner.active || state.mend.busy() {
        return;
    }
    // Nur die echte Maustaste des Spielers: Bots drücken in ihrem eigenen Takt.
    if host.mapping_physical_down("key.use") != Ok(Some(true)) {
        return;
    }
    if !in_hand(&*host).is_some_and(|kind| wanted(state, kind)) {
        return;
    }
    let every = every(state.cfg.get_usize(FASTUSE_SPEED, 0));
    if let Some(delay) = host.right_click_delay().and_then(|d| shorter(d, every)) {
        let _ = host.set_right_click_delay(delay);
    }
}

/// Was die rechte Maustaste benutzt: die Haupthand, oder die Zweithand, wenn die Haupthand leer ist.
fn in_hand(host: &dyn ClientHost) -> Option<Kind> {
    let h: &dyn Host = host;
    let selected = crate::miner::kit::selected(host).map(u32::from)?;
    let slots = crate::miner::kit::slots(host);
    let hand = slots.iter().find(|s| s.slot == selected).or_else(|| slots.iter().find(|s| s.slot == 40))?;
    Some(if hand.id == BOTTLE {
        Kind::Xp
    } else if h.item_block(hand.stack.item()).is_some() {
        Kind::Block
    } else {
        Kind::Other
    })
}

fn wanted(state: &State, kind: Kind) -> bool {
    match kind {
        Kind::Xp => state.cfg.get_bool(FASTUSE_XP, true),
        Kind::Block => state.cfg.get_bool(FASTUSE_BLOCKS, true),
        Kind::Other => state.cfg.get_bool(FASTUSE_OTHER, false),
    }
}

/// Ticks von einer Benutzung zur nächsten bei gehaltener Taste (Menü-Auswahl 0, 1, 2).
fn every(speed: usize) -> u32 {
    speed.min(2) as u32 + 1
}

/// Die neue Wartezeit, wenn die jetzige länger ist als gewollt. Gleich danach zählt das Spiel
/// eins herunter und benutzt bei 0 wieder: so kommt die nächste Benutzung `every` Ticks nach der
/// letzten (bei 1 also jeden Tick).
fn shorter(delay: u32, every: u32) -> Option<u32> {
    (every < VANILLA && delay > every).then_some(every)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Das Spiel nachgespielt: zuerst die Mod (vor dem Tick), dann zählt das Spiel herunter und
    /// benutzt bei 0, solange die Taste gehalten wird; jede Benutzung setzt wieder 4.
    fn uses(every: u32, ticks: u32) -> Vec<u32> {
        // Gerade benutzt: der Klick beim Drücken.
        let mut delay = VANILLA;
        let mut out = vec![];
        for t in 1..=ticks {
            if let Some(d) = shorter(delay, every) {
                delay = d;
            }
            delay = delay.saturating_sub(1);
            if delay == 0 {
                out.push(t);
                delay = VANILLA;
            }
        }
        out
    }

    #[test]
    fn held_use_repeats_at_the_chosen_speed() {
        assert_eq!(uses(1, 5), [1, 2, 3, 4, 5]);
        assert_eq!(uses(2, 6), [2, 4, 6]);
        assert_eq!(uses(3, 9), [3, 6, 9]);
        // Wie ohne Mod: alle 4 Ticks.
        assert_eq!(uses(VANILLA, 8), [4, 8]);
    }

    #[test]
    fn speed_choice_maps_to_ticks() {
        assert_eq!(every(0), 1);
        assert_eq!(every(1), 2);
        assert_eq!(every(2), 3);
        assert_eq!(every(7), 3);
    }
}
