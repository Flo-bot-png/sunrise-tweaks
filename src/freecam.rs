//! Freecam: die Kamera löst sich vom Spieler und fliegt frei (WASD, Leertaste hoch, Shift runter,
//! Sprinttaste doppelt so schnell). Der Spieler bleibt stehen und schaut weiter dorthin, wohin er
//! vorher geschaut hat: der Server sieht einen Spieler, der stillsteht. Man sieht sich selbst von
//! außen (Ansicht „dritte Person“ ohne Abstand). Aus mit derselben Taste oder im Menü, beim Tod,
//! beim Verlassen der Welt und wenn ein Bot startet. Klicks gehen weiter vom Spieler aus, nicht
//! von der Kamera.
//!
//! Die Bewegungstasten erreichen den Spieler nicht: `tick` läuft vor den Eingaben des Ticks und
//! lässt sie jedes Mal los. (In `key_mapping_pre` verwerfen ginge nicht: ein verworfener Druck
//! fehlt auch in `mapping_physical_down`, und die Kamera stünde still.) Die Kamera liest die echten
//! Tasten. Die Maus dreht wie bei Free Look den Spieler, und jeder Tick legt das auf die Kamera um.

use mod_api::*;
#[allow(unused_imports)]
use crate::compat::InputCompat;

use crate::State;

pub const FREECAM_SPEED: &str = "freecam.speed";
pub const KEY_FREECAM: &str = "toggle_freecam";

/// Die Bewegungstasten: in Freecam steuern sie die Kamera, nicht den Spieler.
const MOVE_KEYS: [&str; 7] = ["key.forward", "key.back", "key.left", "key.right", "key.jump", "key.sneak", "key.sprint"];

pub struct Cam {
    /// Kameraposition im letzten und in diesem Tick (dazwischen wird geglättet).
    pos: [[f64; 3]; 2],
    /// Wohin die Kamera schaut, und wohin der Spieler schaut (bleibt fest).
    camera: [f32; 2],
    player: [f32; 2],
    /// Die Ansicht vorher (F5), um sie danach wiederherzustellen.
    previous_view: CameraType,
}

#[derive(Default)]
pub struct Freecam {
    cam: Option<Cam>,
    /// Im Menü an- oder ausgeschaltet: im nächsten Tick.
    pub request: bool,
}

pub fn active(state: &State) -> bool {
    state.freecam.cam.is_some()
}

fn rotation(client: &dyn ClientHost) -> Option<[f32; 2]> {
    let h: &dyn Host = client;
    client.local_player().and_then(|p| p.entity().rotation(h))
}

fn alive(client: &dyn ClientHost) -> bool {
    let h: &dyn Host = client;
    client
        .local_player()
        .is_some_and(|p| !LivingRef::new(p.entity()).health(h).is_some_and(|hp| hp <= 0.0))
}

/// Jeden Tick: an/aus, Maus auf die Kamera, Kamera mit den Bewegungstasten fliegen.
pub fn tick(host: &mut dyn ClientHost, state: &mut State) {
    let mut toggle = std::mem::take(&mut state.freecam.request);
    while host.consume_click(crate::MOD_ID, KEY_FREECAM) {
        toggle = !toggle;
    }
    if !active(state) {
        if toggle {
            start(host, state);
        }
        return;
    }
    if toggle || !alive(&*host) || state.miner.active {
        stop(host, state);
        return;
    }
    let speed = state.cfg.get_f64(FREECAM_SPEED, 1.0).clamp(0.1, 5.0);
    let playing = host.playing() && host.mod_screen().is_none();
    let key = |k: &str| playing && host.mapping_physical_down(k) == Ok(Some(true));
    let (f, b, l, r) = (key("key.forward"), key("key.back"), key("key.left"), key("key.right"));
    let (up, down, fast) = (key("key.jump"), key("key.sneak"), key("key.sprint"));
    let live = rotation(&*host);
    let Some(cam) = state.freecam.cam.as_mut() else {
        return;
    };
    // Was die Maus den Spieler gedreht hat, dreht die Kamera; der Spieler schaut wie vorher.
    if let Some(rot) = live {
        cam.camera[0] += rot[0] - cam.player[0];
        cam.camera[1] = (cam.camera[1] + rot[1] - cam.player[1]).clamp(-90.0, 90.0);
    }
    let step = fly_step(cam.camera[0], [f, b, l, r, up, down], if fast { speed * 2.0 } else { speed });
    let p = cam.pos[1];
    cam.pos = [p, [p[0] + step[0], p[1] + step[1], p[2] + step[2]]];
    let [yaw, pitch] = cam.player;
    let _ = host.set_local_rotation(yaw, pitch);
    // Die Bewegungstasten loslassen, bevor der Spieler sie in diesem Tick liest.
    for k in MOVE_KEYS {
        let _ = host.set_mapping_down(k, false);
    }
}

/// Ein Tick Kameraflug: vorwärts/rückwärts/seitwärts waagerecht nach der Blickrichtung `yaw`,
/// Leertaste/Shift senkrecht, `speed` Blöcke je Tick. Tasten: vor, zurück, links, rechts, hoch,
/// runter.
fn fly_step(yaw: f32, keys: [bool; 6], speed: f64) -> [f64; 3] {
    let axis = |plus: bool, minus: bool| f64::from(i8::from(plus) - i8::from(minus));
    let [f, b, l, r, up, down] = keys;
    let (along, side, vertical) = (axis(f, b), axis(r, l), axis(up, down));
    let yaw = f64::from(yaw).to_radians();
    // Blick (Yaw 0 = Süden/+Z) und rechte Hand.
    let forward = [-yaw.sin(), yaw.cos()];
    let right = [-yaw.cos(), -yaw.sin()];
    let mut h = [forward[0] * along + right[0] * side, forward[1] * along + right[1] * side];
    let len = (h[0] * h[0] + h[1] * h[1]).sqrt();
    if len > 1.0 {
        h = [h[0] / len, h[1] / len];
    }
    [h[0] * speed, vertical * speed, h[1] * speed]
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    if state.miner.active {
        let _ = host.chat_line(Text::literal("Freecam: not while a bot is running"));
        return;
    }
    let (Some(rot), Some(eye)) = (rotation(&*host), crate::client_eye(&*host)) else {
        return;
    };
    // Free Look zuerst beenden: sie würde sonst später ihre Ansicht zurückstellen.
    if let Some(look) = state.freelook.take() {
        let [yaw, pitch] = look.player;
        let _ = host.set_local_rotation(yaw, pitch);
        if let Some(view) = look.previous_view {
            host.set_camera_type(view);
        }
        state.freelook_toggled = false;
    }
    let previous_view = host.camera_type();
    host.set_camera_type(CameraType::ThirdPersonBack);
    state.freecam.cam = Some(Cam { pos: [eye, eye], camera: rot, player: rot, previous_view });
    for k in MOVE_KEYS {
        let _ = host.set_mapping_down(k, false);
    }
    let _ = host.chat_line(Text::literal("Freecam on"));
}

fn stop(host: &mut dyn ClientHost, state: &mut State) {
    let Some(cam) = state.freecam.cam.take() else {
        return;
    };
    let [yaw, pitch] = cam.player;
    let _ = host.set_local_rotation(yaw, pitch);
    host.set_camera_type(cam.previous_view);
    // Die echten Tasten gehören wieder dem Spieler (wer W hält, läuft gleich los).
    let playing = host.playing() && host.mod_screen().is_none();
    for k in MOVE_KEYS {
        let down = playing && host.mapping_physical_down(k) == Ok(Some(true));
        let _ = host.set_mapping_down(k, down);
    }
    let _ = host.chat_line(Text::literal("Freecam off"));
}

/// Kamerawinkel in diesem Bild (die Maus seit dem letzten Tick kommt dazu), `None` ohne Freecam.
pub fn angles(host: &dyn ClientHost, state: &State) -> Option<[f32; 2]> {
    let cam = state.freecam.cam.as_ref()?;
    let live = rotation(host).unwrap_or(cam.player);
    let yaw = cam.camera[0] + (live[0] - cam.player[0]);
    let pitch = (cam.camera[1] + (live[1] - cam.player[1])).clamp(-90.0, 90.0);
    Some([yaw, pitch])
}

/// Kameraposition in diesem Bild (zwischen den Ticks geglättet), `None` ohne Freecam.
pub fn position(state: &State, partial: f32) -> Option<[f64; 3]> {
    let cam = state.freecam.cam.as_ref()?;
    let t = f64::from(partial.clamp(0.0, 1.0));
    let [a, b] = cam.pos;
    Some([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn camera_flies_the_way_it_looks() {
        let (t, n) = (true, false);
        // Blick nach Süden (+Z): W fliegt nach +Z, D (rechts) nach Westen (-X).
        assert!(close(fly_step(0.0, [t, n, n, n, n, n], 1.0), [0.0, 0.0, 1.0]));
        assert!(close(fly_step(0.0, [n, n, n, t, n, n], 1.0), [-1.0, 0.0, 0.0]));
        // Blick nach Westen (Yaw 90): W fliegt nach -X.
        assert!(close(fly_step(90.0, [t, n, n, n, n, n], 0.5), [-0.5, 0.0, 0.0]));
        // Leertaste hoch, Shift runter, beides zusammen nichts.
        assert!(close(fly_step(0.0, [n, n, n, n, t, n], 2.0), [0.0, 2.0, 0.0]));
        assert!(close(fly_step(0.0, [n, n, n, n, t, t], 2.0), [0.0, 0.0, 0.0]));
        // Schräg (W + D) ist nicht schneller als geradeaus.
        let d = fly_step(30.0, [t, n, n, t, n, n], 1.0);
        assert!(((d[0] * d[0] + d[2] * d[2]).sqrt() - 1.0).abs() < 1e-9);
    }
}
