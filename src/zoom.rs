//! Zoom: solange die Taste gehalten wird, wird das Sichtfeld kleiner (wie ein Fernrohr). Mausrad
//! beim Zoomen: näher oder weiter, statt den Hotbar-Platz zu wechseln. Die Maus dreht beim Zoomen
//! im selben Verhältnis langsamer, damit man ruhig zielen kann. Nur das Bild ändert sich: der
//! Server merkt nichts.

use mod_api::*;
#[allow(unused_imports)]
use crate::compat::InputCompat;

use crate::State;

pub const ZOOM_FACTOR: &str = "zoom.factor";
pub const ZOOM_SMOOTH: &str = "zoom.smooth";
pub const ZOOM_CINEMATIC: &str = "zoom.cinematic";
pub const KEY_ZOOM: &str = "zoom";

/// Grenzen für den Zoom (auch mit dem Mausrad).
const MIN: f64 = 1.5;
const MAX: f64 = 50.0;
/// Ein Mausrad-Schritt zoomt so viel näher oder weiter.
const WHEEL_STEP: f64 = 1.25;

#[derive(Default)]
pub struct Zoom {
    /// Gezeigter Zoom (1 = aus) im letzten und in diesem Tick; dazwischen wird geglättet.
    shown: [f64; 2],
    /// Zoom dieses Drucks nach dem Mausrad; beim nächsten Druck wieder der eingestellte Wert.
    wheel: Option<f64>,
    /// Taste gerade gehalten?
    held: bool,
}

/// Jeden Tick: Taste gehalten? Den gezeigten Zoom zum Ziel bewegen. Ein An/Aus gibt es nicht: die
/// Taste zoomt, solange sie gehalten wird, und danach ist der Zoom wieder aus.
pub fn tick(host: &dyn ClientHost, state: &mut State) {
    let held = host.playing() && host.is_down(crate::MOD_ID, KEY_ZOOM);
    let factor = state.cfg.get_f64(ZOOM_FACTOR, 4.0).clamp(MIN, MAX);
    let smooth = state.cfg.get_bool(ZOOM_SMOOTH, true);
    let z = &mut state.zoom;
    if !held {
        z.wheel = None;
    }
    z.held = held;
    let target = if held { z.wheel.unwrap_or(factor) } else { 1.0 };
    let now = z.shown[1].max(1.0);
    z.shown = [now, if smooth { step(now, target) } else { target }];
}

/// Ein Tick weicher Zoom: in Faktoren gerechnet die Hälfte des Wegs, zuletzt genau aufs Ziel.
fn step(now: f64, target: f64) -> f64 {
    let ratio = target / now;
    if ratio.ln().abs() < 0.02 { target } else { now * ratio.sqrt() }
}

/// Der Zoom in diesem Bild (zwischen den Ticks geglättet); 1 = kein Zoom.
fn current(state: &State, partial: f32) -> f64 {
    let [a, b] = state.zoom.shown;
    a.max(1.0) + (b.max(1.0) - a.max(1.0)) * f64::from(partial.clamp(0.0, 1.0))
}

/// Das Sichtfeld mit Zoom (Grad), `None` ohne Zoom.
pub fn fov(state: &State, partial: f32, degrees: f32) -> Option<f32> {
    let z = current(state, partial);
    (z > 1.001).then(|| (f64::from(degrees) / z).clamp(1.0, 179.0) as f32)
}

/// Mausempfindlichkeit beim Zoomen, `None` ohne Zoom. Vanilla dreht um (s·0,6 + 0,2)³·8 je
/// Mausschritt; mit s' = ((s·0,6 + 0,2) / ∛z − 0,2) / 0,6 ist es genau 1/z davon. Dazu, ob die
/// weiche Kamera (wie F8) an sein soll.
pub fn sensitivity(state: &State, s: f64) -> Option<(f64, bool)> {
    let z = state.zoom.shown[1];
    if z <= 1.001 {
        return None;
    }
    let k = (s * 0.6 + 0.2) / z.cbrt();
    Some(((k - 0.2) / 0.6, state.cfg.get_bool(ZOOM_CINEMATIC, false)))
}

/// Mausrad beim Zoomen: hoch = näher, runter = weiter. `true`, wenn das Rad damit verbraucht ist.
pub fn wheel(state: &mut State, scroll: f64) -> bool {
    if !state.zoom.held || scroll == 0.0 {
        return false;
    }
    let factor = state.cfg.get_f64(ZOOM_FACTOR, 4.0).clamp(MIN, MAX);
    let z = state.zoom.wheel.unwrap_or(factor);
    state.zoom.wheel = Some((z * WHEEL_STEP.powf(scroll.signum())).clamp(MIN, MAX));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_zoom_reaches_the_target_in_a_few_ticks() {
        let mut z = 1.0;
        let mut ticks = 0;
        while z != 4.0 {
            z = step(z, 4.0);
            ticks += 1;
            assert!(ticks < 10, "zoom never arrived: {z}");
        }
        assert!(ticks >= 2, "zoom should not jump in one tick");
        // Und zurück auf 1 (aus).
        let mut ticks = 0;
        while z != 1.0 {
            z = step(z, 1.0);
            ticks += 1;
            assert!(ticks < 10);
        }
    }

    #[test]
    fn zoomed_mouse_turns_by_one_over_zoom() {
        let turn = |s: f64| (s * 0.6 + 0.2).powi(3) * 8.0;
        let mut state = State::default();
        state.zoom.shown = [4.0, 4.0];
        let s = 0.5;
        let (zoomed, _) = sensitivity(&state, s).unwrap();
        assert!((turn(zoomed) - turn(s) / 4.0).abs() < 1e-9);
        state.zoom.shown = [1.0, 1.0];
        assert!(sensitivity(&state, s).is_none());
    }
}
