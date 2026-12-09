//! Raid Farmer: steht an einer Stelle einer Raid-Farm und schlägt die Räuber, die in Reichweite
//! herunterfallen. Läuft kein Überfall und hat man kein Omen, trinkt er eine unheilvolle Flasche
//! (Ominous Bottle), damit gleich der nächste kommt.
//!
//! Er bewegt sich nicht vom Fleck (wird er weggeschoben, geht er zurück) und schlägt nur, wenn das
//! Fadenkreuz auf einem Räuber liegt und der Angriff wieder voll ist, wie ein Spieler.

use super::kit::{self, Hold};
use super::*;

pub const RAID_REACH: &str = "raid.reach";
pub const RAID_DRINK: &str = "raid.drink";
pub const RAID_ALL: &str = "raid.all_hostile";

/// Die Räuber eines Überfalls.
const RAIDERS: [&str; 7] = [
    "minecraft:pillager",
    "minecraft:vindicator",
    "minecraft:evoker",
    "minecraft:ravager",
    "minecraft:witch",
    "minecraft:illusioner",
    "minecraft:vex",
];
const BOTTLE: &str = "minecraft:ominous_bottle";
/// So lange ohne Räuber in Sicht, bevor er die nächste Flasche trinkt.
const QUIET_TICKS: u32 = 200;
/// Mindestens so lange zwischen zwei Flaschen.
const DRINK_GAP: u32 = 600;
/// Ein Trinkversuch dauert höchstens so lange (Trinken braucht 32 Ticks).
const DRINK_TICKS: u32 = 70;
/// So lange gezielt, ohne dass das Fadenkreuz auf einen Räuber kommt (etwas ist im Weg), dann ...
const STUCK_TICKS: u32 = 60;
/// ... so lange einen anderen nehmen.
const SKIP_TICKS: u32 = 100;

pub struct RaidJob {
    pub kills: u32,
    spot: [i32; 3],
    look: [f32; 2],
    ticks: u32,
    last_raider: u32,
    last_drink: u32,
    drinking: Option<(u32, Option<u8>)>,
    pub drinks: u32,
    no_bottle_said: bool,
    /// Zuletzt geschlagen: das Wesen und wann (wird es danach nicht mehr gefunden, zählt es als erledigt).
    hit: Option<(EntityRef, u32)>,
    since_hit: u32,
    /// Das Ziel gerade und wie lange schon gezielt, ohne dass ein Räuber im Fadenkreuz war.
    aim_at: Option<EntityRef>,
    aim_ticks: u32,
    /// Gerade nicht zu treffen: bis zu diesem Tick auslassen.
    skip: Vec<(EntityRef, u32)>,
}

pub fn active(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Raid)
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State) {
    if active(state) {
        stop(host, state, "Raid Farmer stopped");
        state.miner.guard = false;
    } else {
        start(host, state);
    }
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    if crate::miner::too_hurt_to_start(host, state, "Raid Farmer") {
        return;
    }
    let client: &dyn ClientHost = &*host;
    let h: &dyn Host = client;
    let Some(player) = client.local_player() else {
        return;
    };
    let (Some(rot), Some(feet)) = (player.entity().rotation(h), player.entity().block_position(h)) else {
        return;
    };
    if state.miner.active {
        stop(host, state, "Legit Mine stopped");
    }
    state.miner = Miner { active: true, jitter_seed: state.miner.jitter_seed, mode: Mode::Raid, ..Miner::default() };
    state.miner.raid = Some(RaidJob {
        kills: 0,
        spot: feet,
        look: rot,
        ticks: 0,
        last_raider: 0,
        last_drink: 0,
        drinking: None,
        drinks: 0,
        no_bottle_said: false,
        hit: None,
        since_hit: 100,
        aim_at: None,
        aim_ticks: 0,
        skip: Vec::new(),
    });
    let on = turn_on_farm_helpers(&*host, state, false);
    let bottles = kit::count(&*host, &|id| id == BOTTLE);
    let mut line = format!("Raid Farmer started at {} {} {} ({bottles} ominous bottles)", feet[0], feet[1], feet[2]);
    if !on.is_empty() {
        line.push_str(&format!(", {} turned on", on.join(" and ")));
    }
    say(host, line);
}

/// Läuft gerade ein Überfall? (Die Bossleiste „Überfall“ des Servers.)
pub fn raid_running(client: &dyn ClientHost) -> bool {
    let Ok(Some(bars)) = client.client_session().client_boss_bars() else {
        return false;
    };
    bars.iter().any(|b| {
        let mut keys = Vec::new();
        text_keys(&b.name, &mut keys);
        keys.iter().any(|k| k.starts_with("event.minecraft.raid") && !k.contains("victory") && !k.contains("defeat"))
    })
}

fn text_keys(t: &Text, out: &mut Vec<String>) {
    if let mod_api::text::TextContent::Translatable { key, arguments, .. } = &t.content {
        out.push(key.clone());
        arguments.iter().for_each(|a| text_keys(a, out));
    }
    t.children.iter().for_each(|c| text_keys(c, out));
}

fn has_effect(client: &dyn ClientHost, id: &str) -> bool {
    let h: &dyn Host = client;
    let (Some(player), Some(key)) = (client.local_player(), h.effect_key(id)) else {
        return false;
    };
    LivingRef::new(player.entity()).effect(h, key).is_some()
}

/// Der nächste Punkt der Hitbox zu den Augen (leicht hinein, damit der Strahl sie sicher trifft).
fn aim_point(eye: [f64; 3], bb: [[f64; 3]; 2]) -> [f64; 3] {
    let mut p = [0.0; 3];
    for i in 0..3 {
        let (lo, hi) = (bb[0][i], bb[1][i]);
        let inset = ((hi - lo) * 0.25).min(0.3);
        p[i] = eye[i].clamp(lo + inset, hi - inset);
    }
    p
}

/// Ein lebender Räuber (mit „alle Monster“ auch jedes andere Monster)?
fn is_target(h: &dyn Host, e: EntityRef, all: bool) -> bool {
    let Some(id) = crate::compat::entity_id(h, e) else {
        return false;
    };
    // Der Client kennt das Leben fremder Wesen oft nicht: unbekannt zählt als lebendig.
    (RAIDERS.contains(&id.as_str()) || all && HOSTILE.contains(&id.as_str()))
        && !LivingRef::new(e).health(h).is_some_and(|hp| hp <= 0.0)
}

/// Der nächste Räuber in Reichweite, den man sieht: das Wesen und der Punkt zum Zielen. Wesen in
/// `skip` (bis zu ihrem Tick) bleiben aus.
fn target(h: &dyn Host, v: &View, reach: f64, all: bool, skip: &[(EntityRef, u32)]) -> Option<(EntityRef, [f64; 3], f64)> {
    let r = reach + 3.0;
    let min = [v.eye[0] - r, v.eye[1] - r, v.eye[2] - r];
    let max = [v.eye[0] + r, v.eye[1] + r, v.eye[2] + r];
    let mut best: Option<(EntityRef, [f64; 3], f64)> = None;
    for e in v.level.entities_in(h, min, max)? {
        if !is_target(h, e, all) || skip.iter().any(|(s, _)| *s == e) {
            continue;
        }
        // Die Hitbox (fehlt sie, eine aus Position und Größe des Wesens).
        let Some(bb) = e.bounding_box(h).or_else(|| {
            let p = e.position(h)?;
            let [w, ht] = e.dimensions(h).unwrap_or([0.6, 1.95]);
            Some([[p[0] - w as f64 / 2.0, p[1], p[2] - w as f64 / 2.0], [p[0] + w as f64 / 2.0, p[1] + ht as f64, p[2] + w as f64 / 2.0]])
        }) else {
            continue;
        };
        // Erst der nächste Punkt der Hitbox, sonst weiter oben oder die Mitte (z. B. über Gras hinweg).
        let near = aim_point(v.eye, bb);
        let top = [near[0], bb[1][1] - 0.08, near[2]];
        let mid = [(bb[0][0] + bb[1][0]) / 2.0, (bb[0][1] + bb[1][1]) / 2.0, (bb[0][2] + bb[1][2]) / 2.0];
        let Some((p, d)) = [near, top, mid]
            .into_iter()
            .map(|p| (p, dist(p, v.eye)))
            .find(|(p, d)| *d <= reach && hit_sight(h, v.level, v.eye, *p))
        else {
            continue;
        };
        if best.as_ref().is_none_or(|b| d < b.2) {
            best = Some((e, p, d));
        }
    }
    best
}

/// Blöcke, durch die ein Schlag geht. Alles andere fängt das Fadenkreuz ab, auch Gras, Blumen
/// oder Fackeln, die für das Laufen als frei gelten.
const SEE_THROUGH: [&str; 8] = [
    "minecraft:air",
    "minecraft:cave_air",
    "minecraft:void_air",
    "minecraft:water",
    "minecraft:lava",
    "minecraft:bubble_column",
    "minecraft:light",
    "minecraft:structure_void",
];

/// Was ein Block einem Schlag in den Weg stellt.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    /// Nichts (Luft, Wasser, Lava …).
    Free,
    /// Ein Block ohne Kollision (Knopf, Gras, Fackel …): fängt das Fadenkreuz nur zwischen diesen
    /// Höhen im Feld.
    Band(f64, f64),
    /// Ein Block mit Kollision: hält nur dort auf, wo seine echte Form ist (Stufe, Treppe,
    /// Falltür …). Eine untere Stufe lässt den Strahl über sich hinweg.
    Shape,
}

/// Wo ein Block ohne Kollision das Fadenkreuz fängt (Höhen im Feld): Knöpfe und flache Dinge nur
/// in ihrer dünnen Schicht, Gras, Blumen, Fackeln und Ähnliches im unteren Teil.
fn open_band(state: &str) -> (f64, f64) {
    let (id, props) = state.split_once('[').map_or((state, ""), |(i, p)| (i, p.trim_end_matches(']')));
    let prop = |k: &str| props.split(',').find_map(|p| p.split_once('=').filter(|(n, _)| *n == k).map(|(_, v)| v));
    if id.ends_with("_button") {
        return match prop("face") {
            Some("floor") => (0.0, 0.125),
            Some("ceiling") => (0.875, 1.0),
            _ => (0.375, 0.625),
        };
    }
    if id == "minecraft:snow" {
        return (0.0, crate::snow_layers_height(state).max(0.125));
    }
    if id.ends_with("_pressure_plate")
        || id.ends_with("rail")
        || ["minecraft:redstone_wire", "minecraft:tripwire", "minecraft:lily_pad"].contains(&id)
    {
        return (0.0, 0.125);
    }
    (0.0, 0.85)
}

/// Trifft ein Schlag von `eye` den Punkt `p`? Läuft den Strahl in kleinen Schritten ab; `seen`
/// sagt, was im Feld liegt, `collides`, ob ein Punkt in der Form eines Blocks mit Kollision liegt.
fn sight_through(seen: &dyn Fn([i32; 3]) -> Seen, collides: &dyn Fn([f64; 3]) -> bool, eye: [f64; 3], p: [f64; 3]) -> bool {
    let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    // Fein genug für Knöpfe, Teppiche und Stufen.
    let steps = (len / 0.05).ceil().max(1.0) as i32;
    let mut last: Option<([i32; 3], Seen)> = None;
    for i in 1..steps {
        let t = f64::from(i) / f64::from(steps);
        let q = [eye[0] + d[0] * t, eye[1] + d[1] * t, eye[2] + d[2] * t];
        let c = [q[0].floor() as i32, q[1].floor() as i32, q[2].floor() as i32];
        let s = match last {
            Some((lc, s)) if lc == c => s,
            _ => {
                let s = seen(c);
                last = Some((c, s));
                s
            }
        };
        let f = q[1] - f64::from(c[1]);
        let blocked = match s {
            Seen::Free => false,
            Seen::Band(lo, hi) => f >= lo && f <= hi,
            Seen::Shape => collides(q),
        };
        if blocked {
            return false;
        }
    }
    true
}

/// Trifft ein Schlag von `eye` den Punkt `p`? Fragt das Spiel mit demselben Strahl wie das
/// Fadenkreuz (Umrissformen der Blöcke, Flüssigkeiten zählen nicht): über eine untere Stufe oder
/// einen Bodenknopf hinweg geht er, durch Gras nicht. Kann das Spiel nicht antworten, schätzt
/// `shape_sight` es aus den Blockformen.
fn hit_sight(h: &dyn Host, level: LevelRef, eye: [f64; 3], p: [f64; 3]) -> bool {
    match level.clip(h, eye, p, ClipBlock::Outline, ClipFluid::None, CollisionContext::Empty) {
        Ok(ClipOutcome::Miss) => true,
        Ok(ClipOutcome::Hit(hit)) => hit.miss,
        Ok(_) => false,
        Err(_) => shape_sight(h, level, eye, p),
    }
}

/// Wie `hit_sight`, geschätzt: Blöcke mit Kollision halten den Schlag nur mit ihrer echten Form
/// auf, Gras, Blumen, Fackeln und Ähnliches im unteren Teil ihres Felds, ein Bodenknopf nur ganz
/// unten.
fn shape_sight(h: &dyn Host, level: LevelRef, eye: [f64; 3], p: [f64; 3]) -> bool {
    let seen = |c: [i32; 3]| {
        if SEE_THROUGH.contains(&block_id(h, level, c).as_ref()) {
            return Seen::Free;
        }
        if cell(h, level, c) != Cell::Open {
            return Seen::Shape;
        }
        let state = state_at(h, level, c).and_then(|s| h.block_state_string(s)).unwrap_or_default();
        let (lo, hi) = open_band(&state);
        Seen::Band(lo, hi)
    };
    // Ein winziger Kasten um den Punkt: liegt er in einer Blockform? (Unbekannt zählt als ja.)
    let collides = |q: [f64; 3]| {
        const E: f64 = 0.01;
        level.has_collisions(h, [q[0] - E, q[1] - E, q[2] - E, q[0] + E, q[1] + E, q[2] + E]) != Some(false)
    };
    sight_through(&seen, &collides, eye, p)
}

/// Ticks bis der Angriff wieder voll ist: Schwert 0,625 s, Axt 1 s, sonst 0,25 s.
fn cooldown(client: &dyn ClientHost) -> u32 {
    let id = crate::held_stack(client).map(|s| s.item().id(client).unwrap_or("").to_owned()).unwrap_or_default();
    if id.ends_with("_sword") {
        13
    } else if id.ends_with("_axe") {
        21
    } else {
        6
    }
}

pub fn work(host: &mut dyn ClientHost, state: &mut State, v: &View) {
    let Some(mut job) = state.miner.raid.take() else {
        stop(host, state, "Raid Farmer stopped");
        return;
    };
    state.miner.farm_note = Some(format!("{} raiders killed, {} bottles drunk", job.kills, job.drinks));
    raid_tick(host, state, v, &mut job);
    if state.miner.active && state.miner.raid.is_none() {
        state.miner.raid = Some(job);
    }
}

fn raid_tick(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut RaidJob) {
    job.ticks = job.ticks.wrapping_add(1);
    job.since_hit = job.since_hit.saturating_add(1);
    let reach = state.cfg.get_f64(RAID_REACH, 3.0).clamp(1.5, 4.5);
    let all = state.cfg.get_bool(RAID_ALL, false);

    // Beim Trinken: Rechtsklick halten, bis das Omen da ist (oder es nicht klappt).
    if let Some((since, prev)) = job.drinking {
        let done = has_effect(&*host, "minecraft:bad_omen") || has_effect(&*host, "minecraft:raid_omen");
        let left = job.ticks.wrapping_sub(since) > DRINK_TICKS;
        keys(host, &mut state.miner, false, false, false);
        if done || left || raid_running(&*host) {
            let _ = host.set_mapping_down("key.use", false);
            if let Some(slot) = prev {
                let _ = host.select_hotbar_slot(slot);
            }
            job.drinking = None;
            job.last_drink = job.ticks;
            if done {
                job.drinks += 1;
                let left = kit::count(&*host, &|id| id == BOTTLE);
                say(host, format!("Raid Farmer: drank an ominous bottle ({left} left)"));
            }
        } else {
            let holding = crate::held_stack(&*host).is_some_and(|s| s.item().id(&*host).unwrap_or("") == BOTTLE);
            let _ = host.set_mapping_down("key.use", holding);
        }
        return;
    }

    // Zuletzt geschlagenes Wesen weg oder tot: zählt.
    if let Some((e, at)) = job.hit {
        let h: &dyn Host = &*host;
        let dead = LivingRef::new(e).health(h).is_some_and(|hp| hp <= 0.0) || e.position(h).is_none();
        if dead {
            job.kills += 1;
            job.hit = None;
        } else if job.ticks.wrapping_sub(at) > 200 {
            job.hit = None;
        }
    }

    // Weggeschoben (Ravager, Wasser …): zurück an die Stelle, ohne den Kopf zu drehen.
    let off = [f64::from(job.spot[0]) + 0.5 - v.pos[0], f64::from(job.spot[2]) + 0.5 - v.pos[2]];
    let away = off[0].abs().max(off[1].abs());
    if away > 8.0 {
        stop(host, state, "Raid Farmer stopped: pushed too far from the spot");
        return;
    }
    let walk = if away > 0.35 { walk_keys(v.rot[0], off) } else { [false; 4] };

    let now = job.ticks;
    job.skip.retain(|(_, until)| *until > now);
    let found = {
        let h: &dyn Host = &*host;
        target(h, v, reach, all, &job.skip)
    };
    if let Some((e, point, _)) = found {
        job.last_raider = job.ticks;
        if job.aim_at != Some(e) {
            job.aim_at = Some(e);
            job.aim_ticks = 0;
        }
        if let Some(slot) = weapon_slot(&*host)
            && kit::selected(&*host) != Some(slot)
        {
            let _ = host.select_hotbar_slot(slot);
        }
        let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 35.0);
        move_keys(host, &mut state.miner, false, walk, false);
        // Schlagen, sobald irgendein Räuber im Fadenkreuz ist: in einer engen Kammer stehen sie
        // aufeinander, und das Fadenkreuz trifft oft einen anderen als den gezielten.
        let under = match host.crosshair_target() {
            Some(CrosshairTarget::Entity { entity, .. }) if is_target(&*host, entity, all) => Some(entity),
            _ => None,
        };
        if let Some(hit) = under {
            job.aim_ticks = 0;
            if job.since_hit >= cooldown(&*host) {
                let _ = host.click_mapping("key.attack");
                job.since_hit = 0;
                job.hit = Some((hit, job.ticks));
            }
        } else if aimed {
            // Gezielt, aber kein Räuber im Fadenkreuz (etwas ist im Weg): nach einer Weile einen
            // anderen nehmen, statt ewig weiterzuzielen.
            job.aim_ticks += 1;
            if job.aim_ticks > STUCK_TICKS {
                job.aim_ticks = 0;
                job.skip.push((e, job.ticks.saturating_add(SKIP_TICKS)));
            }
        }
        return;
    }
    job.aim_at = None;
    job.aim_ticks = 0;
    // Räuber noch in der Nähe (außer Reichweite): warten, nicht trinken.
    move_keys(host, &mut state.miner, false, walk, false);
    let quiet = job.ticks.wrapping_sub(job.last_raider) > QUIET_TICKS;
    // Ruhig: langsam wieder in die Startrichtung schauen.
    if quiet {
        look_at_speed(host, state, v.rot, job.look, 6.0);
    }
    let want_drink = state.cfg.get_bool(RAID_DRINK, true)
        && quiet
        && job.ticks.wrapping_sub(job.last_drink) > DRINK_GAP
        && !raid_running(&*host)
        && !has_effect(&*host, "minecraft:bad_omen")
        && !has_effect(&*host, "minecraft:raid_omen");
    if !want_drink {
        return;
    }
    let prev = kit::selected(&*host);
    match kit::hold(host, &|id| id == BOTTLE) {
        Hold::Missing => {
            if !job.no_bottle_said {
                job.no_bottle_said = true;
                say(host, "Raid Farmer: no ominous bottles left, only killing now".to_owned());
            }
            job.last_drink = job.ticks;
        }
        Hold::Wait => {}
        Hold::Held => {
            job.no_bottle_said = false;
            job.drinking = Some((job.ticks, prev.filter(|p| Some(*p) != kit::selected(&*host)).or(weapon_slot(&*host))));
            let _ = host.set_mapping_down("key.use", true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashMap;

    /// Eine kleine Welt für `sight_through`: Blöcke ohne Kollision als Höhenband, Blöcke mit
    /// Kollision als Kästen (in Bruchteilen des Felds).
    struct World {
        bands: HashMap<[i32; 3], (f64, f64)>,
        shapes: HashMap<[i32; 3], Vec<[[f64; 3]; 2]>>,
    }

    impl World {
        fn new() -> Self {
            World { bands: HashMap::new(), shapes: HashMap::new() }
        }
        fn full(&mut self, c: [i32; 3]) {
            self.shapes.insert(c, vec![[[0.0; 3], [1.0; 3]]]);
        }
        fn sees(&self, eye: [f64; 3], p: [f64; 3]) -> bool {
            let seen = |c: [i32; 3]| match (self.bands.get(&c), self.shapes.contains_key(&c)) {
                (Some(&(lo, hi)), _) => Seen::Band(lo, hi),
                (None, true) => Seen::Shape,
                _ => Seen::Free,
            };
            let collides = |q: [f64; 3]| {
                let c = [q[0].floor() as i32, q[1].floor() as i32, q[2].floor() as i32];
                let l = [q[0] - f64::from(c[0]), q[1] - f64::from(c[1]), q[2] - f64::from(c[2])];
                self.shapes.get(&c).is_some_and(|bs| bs.iter().any(|b| (0..3).all(|i| l[i] >= b[0][i] && l[i] <= b[1][i])))
            };
            sight_through(&seen, &collides, eye, p)
        }
    }

    #[test]
    fn open_band_follows_the_thin_part() {
        assert_eq!(open_band("minecraft:stone_button[face=floor,facing=north,powered=false]"), (0.0, 0.125));
        assert_eq!(open_band("minecraft:oak_button[face=ceiling,facing=east,powered=false]"), (0.875, 1.0));
        assert_eq!(open_band("minecraft:oak_button[face=wall,facing=east,powered=false]"), (0.375, 0.625));
        assert_eq!(open_band("minecraft:stone_pressure_plate[powered=false]"), (0.0, 0.125));
        assert_eq!(open_band("minecraft:rail[shape=north_south,waterlogged=false]"), (0.0, 0.125));
        assert_eq!(open_band("minecraft:snow[layers=1]"), (0.0, 0.125));
        assert_eq!(open_band("minecraft:short_grass"), (0.0, 0.85));
        assert_eq!(open_band("minecraft:torch"), (0.0, 0.85));
    }

    /// Die Kammer des Nutzers (Raid-Farm, 8. Dez.), vom Feld der Füße aus: man schaut durch einen
    /// 1,5 Blöcke hohen Spalt (unten ein Bodenknopf, oben eine obere Stufe) auf die Räuber, die
    /// in einem 1×1-Schacht auf einer unteren Stufe stehen. Vorher galt jeder dieser Blöcke als
    /// ganze Wand, und der Bot fand nie einen Räuber.
    #[test]
    fn sees_the_raiders_in_the_kill_chamber() {
        let mut w = World::new();
        w.bands.insert([0, 0, 0], (0.0, 0.125)); // Bodenknopf unter den Füßen
        w.bands.insert([1, 1, 0], (0.0, 0.125)); // Bodenknopf im Spalt
        w.full([1, 0, 0]); // Fass
        w.full([2, 0, 0]); // Trichter
        w.shapes.insert([2, 1, 0], vec![[[0.0; 3], [1.0, 0.5, 1.0]]]); // untere Stufe im Schacht
        w.shapes.insert([1, 2, 0], vec![[[0.0, 0.5, 0.0], [1.0; 3]]]); // obere Stufe über dem Spalt
        for c in [[0, 2, 0], [-1, 2, 0], [3, 1, 0], [3, 2, 0], [3, 3, 0], [3, 4, 0], [1, 3, 0], [1, 4, 0]] {
            w.full(c);
        }
        for x in -1..=2 {
            w.full([x, 1, -1]);
            w.full([x, 1, 1]);
        }
        for y in 2..=4 {
            w.full([2, y, -1]);
            w.full([2, y, 1]);
        }
        let eye = [0.7, 1.62, 0.47];
        // Ein Räuber auf der Stufe: Füße bei 1,5, 0,6 breit, 1,95 hoch.
        let bb = [[2.0, 1.5, 0.0], [2.6, 3.45, 0.6]];
        let near = aim_point(eye, bb);
        assert!(w.sees(eye, near), "über Knopf und Stufe hinweg zu treffen: {near:?}");
        // Hinter der Eisenwand nicht.
        assert!(!w.sees(eye, [3.5, 1.8, 0.45]));
        // Durch die obere Stufe nicht (oben auf den Kopf zielen geht dort nicht).
        assert!(!w.sees(eye, [2.15, 3.37, 0.45]));
    }

    /// Wie im Test der Nacht: Gras vor dem Räuber fängt einen tiefen Schlag, darüber hinweg geht es.
    #[test]
    fn grass_still_catches_a_low_hit() {
        let mut w = World::new();
        w.bands.insert([1, 0, 0], (0.0, 0.85));
        let eye = [0.5, 1.62, 0.5];
        assert!(!w.sees(eye, [2.15, 0.4, 0.5]));
        assert!(w.sees(eye, [2.15, 1.87, 0.5]));
    }

    #[test]
    fn aim_point_stays_inside_the_hitbox() {
        let bb = [[0.0, 64.0, 0.0], [0.6, 65.95, 0.6]];
        let p = aim_point([3.0, 65.62, 0.3], bb);
        assert!(p[0] < 0.6 && p[0] > 0.3);
        assert!((p[1] - 65.62).abs() < 1e-9);
        assert!((p[2] - 0.3).abs() < 1e-9);
    }
}
