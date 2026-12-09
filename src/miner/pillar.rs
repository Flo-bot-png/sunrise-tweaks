//! Pillar Farmer: baut die Obsidian-Säulen im End ab, eine nach der anderen.
//!
//! - **Hinauf:** er gräbt sich unten in die Säule und steigt in einem geschlossenen Schacht nach
//!   oben (Block über dem Kopf abbauen, springen, Obsidian unter sich setzen): kein Enderman sieht
//!   ihn, und er kann nicht herunterfallen.
//! - **Hinunter:** oben baut er Schicht für Schicht alles ab, was zur Säule gehört, und steht dabei
//!   immer auf der vollen Schicht darunter. Dann baut er den Block unter sich ab und fällt einen
//!   Block tiefer. Drops sammelt er auf der Schicht ein.
//! - **Unten:** er hört auf Höhe des Bodens auf (die Säule steckt bis tief in den Boden, dort würde
//!   er sich eingraben) und steigt aus der flachen Grube.
//! - **Endermen:** er schaut nie einen an (Ziele, bei denen er das müsste, wartet er ab, und beim
//!   Laufen senkt er den Blick). Greift ihn doch einer an, schlägt er zurück.
//! - Ist das Inventar voll, räumt er Obsidian in Shulker-Kisten aus dem Inventar.

use std::collections::HashMap;

use super::kit::{self, Hold};
use super::*;

pub const PILLAR_STORE: &str = "pillar.store";

const OBSIDIAN: &str = "minecraft:obsidian";
/// So lange darf ein Block dauern, dann wird er erst einmal ausgelassen.
const TARGET_TIMEOUT: u32 = 500;
/// So lange wartet er höchstens am Stück, bis Endermen aus dem Blick sind (30 s).
const GAZE_WAIT_MAX: u32 = 600;
/// So lange sammelt er nach einer Schicht Drops ein.
const COLLECT_TICKS: u32 = 160;

fn is_obsidian(id: &str) -> bool {
    id == OBSIDIAN
}

/// Die Mitten der zehn Säulen (wie das Spiel sie setzt: Radius 42 um 0, 0).
pub fn centers() -> Vec<[i32; 2]> {
    (0..10)
        .map(|i| {
            let a = 2.0 * (-std::f64::consts::PI + std::f64::consts::PI / 10.0 * f64::from(i));
            [(42.0 * a.cos()).floor() as i32, (42.0 * a.sin()).floor() as i32]
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct Spike {
    c: [i32; 2],
    r: i32,
    /// Die Höhe des Endsteins rundherum (sein oberster Block).
    ground: i32,
    /// Der oberste Obsidian-Block.
    top: i32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Choose,
    Walk,
    Enter,
    Climb,
    Layer,
    Drop,
    Leave,
}

pub struct PillarJob {
    pub mined: u32,
    start_count: u32,
    stored: u32,
    spike: Option<Spike>,
    phase: Phase,
    done: Vec<[i32; 2]>,
    path: Vec<[i32; 3]>,
    target: Option<[i32; 3]>,
    target_ticks: u32,
    /// Ausgelassene Blöcke und bis wann.
    skip: HashMap<[i32; 3], u32>,
    pub stash: Option<kit::Stash>,
    store_retry: u32,
    ticks: u32,
    phase_ticks: u32,
    fails: u32,
    last_health: f32,
    hurt_at: u32,
    since_hit: u32,
    collect: u32,
    shaft: [i32; 3],
    /// Im Sprung beim Hochbauen: hierhin (bis der Block unter ihm sitzt).
    climb_to: Option<[i32; 3]>,
    /// So lange wartet er schon, weil jeder Block nur mit Blick auf einen Enderman zu treffen wäre.
    gaze_wait: u32,
    /// Die Fußhöhe, auf der der aktuelle Fall (Phase `Drop`) begann.
    drop_from: Option<i32>,
}

pub fn active(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Pillar)
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State) {
    if active(state) {
        stop(host, state, "Pillar Farmer stopped");
        state.miner.guard = false;
    } else {
        start(host, state);
    }
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    if crate::miner::too_hurt_to_start(host, state, "Pillar Farmer") {
        return;
    }
    let dim = crate::miner::clear::current_dim(&*host).unwrap_or_default();
    if !dim.contains("the_end") {
        say(host, "Pillar Farmer: go to the End first (it mines the obsidian pillars there)".to_owned());
        return;
    }
    if !kit::slots(&*host).iter().any(|s| s.slot <= 35 && s.id.ends_with("_pickaxe") && (s.id.contains("diamond") || s.id.contains("netherite"))) {
        say(host, "Pillar Farmer: you need a diamond or netherite pickaxe for obsidian".to_owned());
        return;
    }
    if state.miner.active {
        stop(host, state, "Legit Mine stopped");
    }
    state.miner = Miner { active: true, jitter_seed: state.miner.jitter_seed, mode: Mode::Pillar, ..Miner::default() };
    let start_count = kit::count(&*host, &is_obsidian);
    state.miner.pillar = Some(PillarJob {
        mined: 0,
        start_count,
        stored: 0,
        spike: None,
        phase: Phase::Choose,
        done: Vec::new(),
        path: Vec::new(),
        target: None,
        target_ticks: 0,
        skip: HashMap::new(),
        stash: None,
        store_retry: 0,
        ticks: 0,
        phase_ticks: 0,
        fails: 0,
        last_health: 20.0,
        hurt_at: 0,
        since_hit: 100,
        collect: 0,
        shaft: [0; 3],
        climb_to: None,
        gaze_wait: 0,
        drop_from: None,
    });
    let on = turn_on_farm_helpers(&*host, state, false);
    let mut line = "Pillar Farmer started".to_owned();
    if !on.is_empty() {
        line.push_str(&format!(" ({} turned on)", on.join(" and ")));
    }
    say(host, line);
}

/// Höhe des Endsteins an einer Stelle (oberster Block), oder None, wenn nicht geladen / kein Boden.
fn ground_at(h: &dyn Host, level: LevelRef, x: i32, z: i32) -> Option<i32> {
    level.block_state(h, [x, 64, z])?;
    (0..=120).rev().find(|y| block_id(h, level, [x, *y, z]).as_ref() == "minecraft:end_stone")
}

/// Misst eine Säule aus: Boden, Radius, oberster Block. None: nicht geladen oder schon abgebaut.
fn measure(h: &dyn Host, level: LevelRef, c: [i32; 2]) -> Option<Spike> {
    let grounds: Vec<i32> = [[9, 0], [-9, 0], [0, 9], [0, -9]].iter().filter_map(|d| ground_at(h, level, c[0] + d[0], c[1] + d[1])).collect();
    let ground = *grounds.iter().min()?;
    let mut r = -1;
    let mut cols: Vec<[i32; 2]> = Vec::new();
    for y in ground + 1..=ground + 3 {
        for dx in -6..=6 {
            for dz in -6..=6 {
                if dx * dx + dz * dz <= 36 && is_obsidian(&block_id(h, level, [c[0] + dx, y, c[1] + dz])) {
                    r = r.max(((f64::from(dx * dx + dz * dz)).sqrt()).round() as i32);
                    if !cols.contains(&[dx, dz]) {
                        cols.push([dx, dz]);
                    }
                }
            }
        }
    }
    if r < 0 {
        return None;
    }
    // Der oberste Block: der höchste Obsidian in den Säulen-Spalten. (Vorher: von unten, so weit
    // Obsidian ohne Lücke reicht. War der Sockel angegraben, galt eine hohe Säule als flach.)
    let mut top = ground + 1;
    for [dx, dz] in cols.iter().take(12) {
        if let Some(y) = (ground + 1..ground + 80).rev().find(|y| is_obsidian(&block_id(h, level, [c[0] + dx, *y, c[1] + dz]))) {
            top = top.max(y);
        }
    }
    Some(Spike { c, r: r.clamp(1, 6), ground, top })
}

fn in_spike(s: &Spike, p: [i32; 3]) -> bool {
    let (dx, dz) = (p[0] - s.c[0], p[2] - s.c[1]);
    dx.abs() <= s.r + 1 && dz.abs() <= s.r + 1
}

pub fn work(host: &mut dyn ClientHost, state: &mut State, v: &View) {
    let Some(mut job) = state.miner.pillar.take() else {
        stop(host, state, "Pillar Farmer stopped");
        return;
    };
    state.miner.farm_note = Some(format!("{} obsidian", job.mined));
    pillar_tick(host, state, v, &mut job);
    // Endermen: nie anstarren (auch nicht beim Laufen oder im Schacht).
    let men = kit::endermen(&*host, v, state.miner.ticks);
    kit::look_away(host, v.eye, &men);
    if state.miner.active && state.miner.pillar.is_none() {
        state.miner.pillar = Some(job);
    }
}

/// Die Kiste ist offen: dort weiterklicken.
pub fn menu(host: &mut dyn ClientHost, state: &mut State) -> bool {
    let Some(stash) = state.miner.pillar.as_mut().and_then(|j| j.stash.as_mut()).filter(|s| s.in_menu()) else {
        return false;
    };
    stash.menu(host);
    true
}

fn set_phase(job: &mut PillarJob, p: Phase) {
    job.climb_to = None;
    job.drop_from = None;
    job.phase = p;
    job.phase_ticks = 0;
    job.path.clear();
    job.target = None;
    job.fails = 0;
}

/// Einem Weg folgen. `None`: noch unterwegs; `Some(true)`: angekommen; `Some(false)`: geht nicht.
fn follow(host: &mut dyn ClientHost, state: &mut State, v: &View, path: &mut Vec<[i32; 3]>) -> Option<bool> {
    let Some(&next) = path.first() else {
        return Some(true);
    };
    let after = path.get(1).copied();
    match step_then(host, state, v, next, after) {
        Step::Arrived => {
            path.remove(0);
            path.is_empty().then_some(true)
        }
        Step::Blocked(_) => {
            path.clear();
            Some(false)
        }
        Step::Working => None,
    }
}

/// Auf der Säule laufen: nur Schritte auf gleicher Höhe, unter denen die Säule liegt, und dabei
/// schleichen (so fällt er nie über den Rand, auch nicht mit Schwung).
fn top_follow(host: &mut dyn ClientHost, state: &mut State, v: &View, path: &mut Vec<[i32; 3]>, s: &Spike) -> Option<bool> {
    let safe = {
        let h: &dyn Host = &*host;
        path.iter().all(|c| c[1] == v.feet[1] && in_spike(s, *c) && cell(h, v.level, add(*c, [0, -1, 0])) == Cell::Solid)
    };
    if !safe {
        path.clear();
        keys(host, &mut state.miner, false, false, false);
        return Some(false);
    }
    let r = follow(host, state, v, path);
    let _ = host.set_mapping_down("key.sneak", true);
    r
}

fn pillar_tick(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    job.ticks = job.ticks.wrapping_add(1);
    job.phase_ticks += 1;
    job.since_hit = job.since_hit.saturating_add(1);
    job.mined = (kit::count(&*host, &is_obsidian) + job.stored).saturating_sub(job.start_count);
    job.skip.retain(|_, until| *until > job.ticks);
    // Schleichen nur beim Laufen auf der Säule (top_follow schaltet es wieder ein).
    let _ = host.set_mapping_down("key.sneak", false);

    // Getroffen (von einem Enderman): zurückschlagen.
    let health = {
        let client: &dyn ClientHost = &*host;
        client.local_player().and_then(|p| LivingRef::new(p.entity()).health(client)).unwrap_or(20.0)
    };
    if health + 0.5 < job.last_health {
        job.hurt_at = job.ticks;
    }
    job.last_health = health;
    if job.ticks.wrapping_sub(job.hurt_at) < 100 && fight_enderman(host, state, v, job) {
        return;
    }

    // Kiste in Arbeit.
    if let Some(mut stash) = job.stash.take() {
        match stash.tick(host, state, v) {
            kit::Flow::Busy => job.stash = Some(stash),
            kit::Flow::Done(n) => {
                job.stored += n;
                say(host, format!("Pillar Farmer: stored {n} obsidian in a shulker box"));
            }
            kit::Flow::Fail(why) => {
                job.store_retry = job.ticks.wrapping_add(2400);
                say(host, format!("Pillar Farmer: {why}"));
            }
        }
        return;
    }

    match job.phase {
        Phase::Choose => choose(host, state, v, job),
        Phase::Walk => walk(host, state, v, job),
        Phase::Enter => enter(host, state, v, job),
        Phase::Climb => climb(host, state, v, job),
        Phase::Layer => layer(host, state, v, job),
        Phase::Drop => drop_down(host, state, v, job),
        Phase::Leave => leave(host, state, v, job),
    }
}

fn fight_enderman(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) -> bool {
    let h: &dyn Host = &*host;
    let r = 4.0;
    let found = v
        .level
        .entities_in(h, [v.pos[0] - r, v.pos[1] - 2.0, v.pos[2] - r], [v.pos[0] + r, v.pos[1] + 4.0, v.pos[2] + r])
        .unwrap_or_default()
        .into_iter()
        .filter(|e| crate::compat::entity_id(h, *e).as_deref() == Some("minecraft:enderman"))
        .filter_map(|e| e.position(h).map(|p| (e, [p[0], p[1] + 1.4, p[2]])))
        .min_by(|a, b| dist(a.1, v.eye).total_cmp(&dist(b.1, v.eye)));
    let Some((e, body)) = found.filter(|f| dist(f.1, v.eye) <= 3.2) else {
        return false;
    };
    if let Some(slot) = weapon_slot(&*host) {
        let _ = host.select_hotbar_slot(slot);
    }
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, body), 35.0);
    keys(host, &mut state.miner, false, false, false);
    let on_it = matches!(host.crosshair_target(), Some(CrosshairTarget::Entity { entity, .. }) if entity == e);
    if aimed && on_it && job.since_hit >= 13 {
        let _ = host.click_mapping("key.attack");
        job.since_hit = 0;
    }
    true
}

fn choose(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    keys(host, &mut state.miner, false, false, false);
    let h: &dyn Host = &*host;
    let mut best: Option<(Spike, f64)> = None;
    let mut unknown: Option<([i32; 2], f64)> = None;
    for c in centers() {
        if job.done.contains(&c) {
            continue;
        }
        let d = ((f64::from(c[0]) - v.pos[0]).powi(2) + (f64::from(c[1]) - v.pos[2]).powi(2)).sqrt();
        match measure(h, v.level, c) {
            Some(s) if s.top > s.ground + 1 => {
                if best.as_ref().is_none_or(|b| d < b.1) {
                    best = Some((s, d));
                }
            }
            Some(_) => job.done.push(c),
            None => {
                // Nicht geladen (zu weit weg): später, wenn er näher ist.
                if v.level.block_state(h, [c[0], 64, c[1]]).is_none() {
                    if unknown.as_ref().is_none_or(|u| d < u.1) {
                        unknown = Some((c, d));
                    }
                } else {
                    job.done.push(c);
                }
            }
        }
    }
    if let Some((s, _)) = best {
        say(host, format!("Pillar Farmer: next pillar at {} {} (radius {}, {} blocks tall)", s.c[0], s.c[1], s.r, s.top - s.ground));
        job.spike = Some(s);
        job.shaft = [0; 3];
        set_phase(job, Phase::Walk);
    } else if let Some((c, _)) = unknown {
        // Näher heran, bis die Säule geladen ist.
        job.spike = Some(Spike { c, r: 3, ground: v.feet[1] - 1, top: v.feet[1] + 60 });
        set_phase(job, Phase::Walk);
    } else {
        stop(host, state, "Pillar Farmer: all pillars here are mined");
    }
}

/// Steht er auf festem Boden (nicht im Sprung oder Fall)? Nur dann zählt eine Wegsuche.
fn standing(h: &dyn Host, v: &View) -> bool {
    v.pos[1] - f64::from(v.feet[1]) < 0.05 && cell(h, v.level, add(v.feet, [0, -1, 0])) == Cell::Solid
}

fn walk(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    let Some(s) = job.spike else {
        set_phase(job, Phase::Choose);
        return;
    };
    if job.path.is_empty() && !standing(&*host, v) {
        // Noch in der Luft (z. B. gerade teleportiert): erst landen.
        keys(host, &mut state.miner, false, false, false);
        return;
    }
    let to_c = [f64::from(s.c[0]) + 0.5 - v.pos[0], f64::from(s.c[1]) + 0.5 - v.pos[2]];
    let d = (to_c[0] * to_c[0] + to_c[1] * to_c[1]).sqrt().max(0.01);
    // Nahe genug: den Rest (bis zum Eingang) läuft Enter.
    if d <= f64::from(s.r) + 8.0 {
        // Angekommen: richtig ausmessen (jetzt ist sie geladen), dann hinein.
        let h: &dyn Host = &*host;
        match measure(h, v.level, s.c) {
            Some(m) if m.top > m.ground + 1 => {
                job.spike = Some(m);
                if in_spike(&m, v.feet) && v.feet[1] + 1 < m.top && v.feet[1] > m.ground + 2 {
                    // Mitten in der Säule, im Schacht (dort angehalten und neu gestartet): weiter
                    // hochsteigen. Vorher baute er von hier unten Schicht für Schicht ab, und alles
                    // darüber blieb in der Luft stehen.
                    say(host, format!("Pillar Farmer: inside the pillar at Y {}, climbing on", v.feet[1]));
                    job.shaft = v.feet;
                    set_phase(job, Phase::Climb);
                } else if in_spike(&m, v.feet) && v.feet[1] > m.ground + 2 {
                    // Schon oben auf der Säule (z. B. neu gestartet): gleich von hier abbauen.
                    say(host, format!("Pillar Farmer: already on the pillar at Y {}, mining it down", v.feet[1]));
                    set_phase(job, Phase::Layer);
                } else {
                    set_phase(job, Phase::Enter);
                }
            }
            _ => {
                job.done.push(s.c);
                set_phase(job, Phase::Choose);
            }
        }
        return;
    }
    if job.path.is_empty() {
        let h: &dyn Host = &*host;
        // Weite Strecken in Stücken von 16 Blöcken; zuletzt an den Rand der Säule. Die Höhe des
        // Ziels folgt dem Gelände (Want::Near erlaubt nur eine Stufe Unterschied).
        let leg = (d - f64::from(s.r) - 4.0).clamp(1.0, 16.0);
        let (x, z) = ((v.pos[0] + to_c[0] / d * leg).floor() as i32, (v.pos[2] + to_c[1] / d * leg).floor() as i32);
        let p = [x, stand_y(h, v.level, x, z, v.feet[1]).unwrap_or(v.feet[1]), z];
        job.path = find_path(h, v.level, v.feet, v.feet, 24, Want::Near { p, r: 2 }, false)
            .or_else(|| find_path(h, v.level, v.feet, v.feet, 24, Want::Near { p, r: 2 }, true))
            .unwrap_or_default();
        if job.path.is_empty() {
            job.fails += 1;
            if job.fails > 8 {
                say(host, format!("Pillar Farmer: can't find a way to the pillar at {} {}, skipping it", s.c[0], s.c[1]));
                job.done.push(s.c);
                set_phase(job, Phase::Choose);
            }
            keys(host, &mut state.miner, false, false, false);
            return;
        }
    }
    state.miner.travel = true;
    if follow(host, state, v, &mut job.path) == Some(false) {
        job.fails += 1;
    }
    state.miner.travel = false;
}

/// Die Fußhöhe, auf der man in dieser Spalte stehen kann (nahe `near`): frei, Kopf frei, fester Boden.
fn stand_y(h: &dyn Host, level: LevelRef, x: i32, z: i32, near: i32) -> Option<i32> {
    let ok = |y: i32| {
        cell(h, level, [x, y, z]) == Cell::Open && cell(h, level, [x, y + 1, z]) == Cell::Open && cell(h, level, [x, y - 1, z]) == Cell::Solid
    };
    (0..=12).flat_map(|k| [near + k, near - k]).find(|y| ok(*y))
}

/// Hinein: zum Eingang an der nächsten Seite der Säule laufen, dann geradeaus bis neben die
/// Mitte tunneln (dort ist der Schacht; über der Mitte liegt oben der Bedrock). Die Wegsuche gräbt
/// sich nicht durch Obsidian (zu teuer für ihre Grenze), darum der Tunnel von Hand.
fn enter(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    let Some(s) = job.spike else {
        set_phase(job, Phase::Choose);
        return;
    };
    if job.phase_ticks > 20 * 60 * 4 {
        say(host, "Pillar Farmer: can't dig into this pillar, skipping it".to_owned());
        job.done.push(s.c);
        set_phase(job, Phase::Choose);
        return;
    }
    if job.shaft != [0; 3] && v.feet == job.shaft {
        set_phase(job, Phase::Climb);
        return;
    }
    if job.path.is_empty() && !standing(&*host, v) {
        keys(host, &mut state.miner, false, false, false);
        return;
    }
    if job.path.is_empty() {
        let h: &dyn Host = &*host;
        // Die Seiten, nächste zuerst (die schon fehlgeschlagenen zuletzt).
        let mut sides: Vec<([i32; 3], [i32; 3])> = FLAT
            .iter()
            .filter_map(|d| {
                let (x, z) = (s.c[0] + d[0] * (s.r + 1), s.c[1] + d[2] * (s.r + 1));
                let y = stand_y(h, v.level, x, z, s.ground + 1)?;
                Some(([x, y, z], *d))
            })
            .collect();
        sides.sort_by_key(|(e, _)| (e[0] - v.feet[0]).abs() + (e[2] - v.feet[2]).abs());
        let n = sides.len().max(1);
        sides.rotate_left((job.fails as usize / 2) % n);
        let Some(&(entry, d)) = sides.first() else {
            job.fails += 1;
            return;
        };
        let inward = [-d[0], 0, -d[2]];
        let shaft = add([s.c[0], entry[1], s.c[1]], d);
        job.shaft = shaft;
        if [v.feet[0], v.feet[2]] == [entry[0], entry[2]] || in_spike(&s, v.feet) && (v.feet[1] - entry[1]).abs() <= 1 && on_line(v.feet, entry, inward) {
            // Am Eingang (oder schon im Tunnel): geradeaus hinein.
            let mut at = v.feet;
            at[1] = entry[1];
            while at != shaft && job.path.len() < 8 {
                at = add(at, inward);
                job.path.push(at);
            }
        } else {
            job.path = find_path(h, v.level, v.feet, entry, 16, Want::Home(entry), false)
                .or_else(|| find_path(h, v.level, v.feet, entry, 16, Want::Home(entry), true))
                .unwrap_or_default();
            if job.path.is_empty() {
                job.fails += 1;
                keys(host, &mut state.miner, false, false, false);
                return;
            }
        }
    }
    // Im Tunnel: Obsidian mit der Spitzhacke.
    if job.path.first().is_some_and(|p| in_spike(&s, *p)) {
        let _ = kit::hold(host, &|id| id.ends_with("_pickaxe"));
    }
    if follow(host, state, v, &mut job.path) == Some(false) {
        job.fails += 1;
    }
}

/// Liegt `p` auf der Geraden vom Eingang `entry` in Richtung `dir`?
fn on_line(p: [i32; 3], entry: [i32; 3], dir: [i32; 3]) -> bool {
    if dir[0] != 0 {
        p[2] == entry[2] && (p[0] - entry[0]) * dir[0] >= 0
    } else {
        p[0] == entry[0] && (p[2] - entry[2]) * dir[2] >= 0
    }
}

fn climb(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    let Some(s) = job.spike else {
        set_phase(job, Phase::Choose);
        return;
    };
    // Mitten im Hochbauen: erst fertig springen und setzen (im Sprung zeigen die Füße schon ein
    // Feld höher, das ist noch nicht „oben“).
    if let Some(t) = job.climb_to {
        let h: &dyn Host = &*host;
        let placed = cell(h, v.level, add(t, [0, -1, 0])) == Cell::Solid;
        if placed && standing(h, v) {
            job.climb_to = None;
        } else if !placed && standing(h, v) && v.feet[1] < t[1] && job.phase_ticks % 40 == 39 {
            // Gelandet, ohne zu setzen: neu ansetzen.
            job.climb_to = None;
        } else {
            match kit::hold(host, &is_obsidian) {
                Hold::Held => {
                    kit::tower(host, state, v, t);
                }
                Hold::Wait => keys(host, &mut state.miner, false, false, false),
                Hold::Missing => stop(host, state, "Pillar Farmer stopped: no obsidian to climb with"),
            }
            return;
        }
    }
    if !standing(&*host, v) {
        keys(host, &mut state.miner, false, false, false);
        return;
    }
    let f = v.feet[1];
    if [v.feet[0], v.feet[2]] != [job.shaft[0], job.shaft[2]] {
        // Aus dem Schacht gerutscht: neu hinein.
        set_phase(job, Phase::Enter);
        return;
    }
    // Der Kopf steckt in der obersten Schicht: oben.
    if f + 1 >= s.top {
        say(host, format!("Pillar Farmer: on top at Y {}, mining it down", f + 1));
        set_phase(job, Phase::Layer);
        return;
    }
    if job.phase_ticks > 20 * 60 * 6 {
        stop(host, state, "Pillar Farmer stopped: stuck climbing");
        return;
    }
    let above = add(v.feet, [0, 2, 0]);
    let h: &dyn Host = &*host;
    if cell(h, v.level, above) == Cell::Solid {
        if state_at(h, v.level, above).is_some_and(|st| hardness(h, st) < 0.0) {
            // Bedrock über dem Kopf: hier ist oben.
            set_phase(job, Phase::Layer);
            return;
        }
        let _ = kit::hold(host, &|id| id.ends_with("_pickaxe"));
        kit::mine(host, state, v, above);
        return;
    }
    match kit::hold(host, &is_obsidian) {
        Hold::Held => {
            let t = add(v.feet, [0, 1, 0]);
            job.climb_to = Some(t);
            kit::tower(host, state, v, t);
        }
        Hold::Wait => keys(host, &mut state.miner, false, false, false),
        Hold::Missing => stop(host, state, "Pillar Farmer stopped: no obsidian to climb with"),
    }
}

/// Ein Block der aktuellen Schicht (Füße und Kopf), der noch zur Säule gehört.
fn layer_blocks(h: &dyn Host, v: &View, s: &Spike, l: i32) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    for y in [l, l + 1] {
        for dx in -(s.r + 1)..=(s.r + 1) {
            for dz in -(s.r + 1)..=(s.r + 1) {
                let p = [s.c[0] + dx, y, s.c[1] + dz];
                if is_obsidian(&block_id(h, v.level, p)) {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn layer(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    let Some(s) = job.spike else {
        set_phase(job, Phase::Choose);
        return;
    };
    let l = v.feet[1];
    // Ziel in Arbeit.
    if let Some(t) = job.target {
        job.target_ticks += 1;
        let h: &dyn Host = &*host;
        if cell(h, v.level, t) != Cell::Solid {
            // Abgebaut: gleich loslassen (sonst trifft der nächste Schlag, was dahinter liegt).
            job.target = None;
            keys(host, &mut state.miner, false, false, false);
        } else if job.target_ticks > TARGET_TIMEOUT || dist(center(t), v.eye) > 5.0 {
            job.skip.insert(t, job.ticks.wrapping_add(600));
            job.target = None;
            keys(host, &mut state.miner, false, false, false);
        } else {
            let _ = kit::hold(host, &|id| id.ends_with("_pickaxe"));
            if !kit::mine(host, state, v, t) {
                job.skip.insert(t, job.ticks.wrapping_add(200));
                job.target = None;
            }
            return;
        }
    }
    let men = kit::endermen(&*host, v, state.miner.ticks);
    let blocks = {
        let h: &dyn Host = &*host;
        layer_blocks(h, v, &s, l)
    };
    let todo: Vec<[i32; 3]> = blocks.into_iter().filter(|p| !job.skip.contains_key(p)).collect();
    // Das nächste Ziel, das er von hier trifft, ohne dabei einen Enderman anzusehen.
    let mut gaze_blocked = false;
    let mut reachable: Vec<([i32; 3], f64)> = todo
        .iter()
        .filter_map(|p| {
            let point = visible_point(&*host, v, *p)?;
            let d = dist(point, v.eye).max(0.01);
            let dir = [(point[0] - v.eye[0]) / d, (point[1] - v.eye[1]) / d, (point[2] - v.eye[2]) / d];
            if kit::stares(v.eye, dir, &men) {
                gaze_blocked = true;
                return None;
            }
            Some((*p, d))
        })
        .collect();
    reachable.sort_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((t, _)) = reachable.first() {
        job.target = Some(*t);
        job.target_ticks = 0;
        job.gaze_wait = 0;
        job.path.clear();
        return;
    }
    // Zu sehen wäre etwas, aber nur mit Blick auf einen Enderman: warten (Blick nach unten), bis
    // sie weiterziehen, statt die Blöcke auszulassen. Sonst gälte die Schicht bald als fertig und
    // er grübe sich in einem Schacht nach unten (im Test passiert). Höchstens 30 s am Stück.
    if gaze_blocked && job.gaze_wait < GAZE_WAIT_MAX {
        if job.gaze_wait == 0 {
            say(host, "Pillar Farmer: endermen in the way, waiting for them to move".to_owned());
        }
        job.gaze_wait += 1;
        keys(host, &mut state.miner, false, false, false);
        kit::look_away(host, v.eye, &men);
        return;
    }
    if !todo.is_empty() {
        // Etwas steht noch, aber nicht in Reichweite: auf der Schicht darunter hinlaufen.
        if job.path.is_empty() {
            let h: &dyn Host = &*host;
            let near = *todo.iter().min_by_key(|p| (p[0] - v.feet[0]).abs() + (p[2] - v.feet[2]).abs()).unwrap_or(&todo[0]);
            job.path = find_path(h, v.level, v.feet, v.feet, 10, Want::Side(near), false).unwrap_or_default();
            let flat = job.path.iter().all(|c| c[1] == v.feet[1] && in_spike(&s, *c) && cell(h, v.level, add(*c, [0, -1, 0])) == Cell::Solid);
            if job.path.is_empty() || !flat {
                job.path.clear();
                job.skip.insert(near, job.ticks.wrapping_add(1200));
                return;
            }
        }
        if top_follow(host, state, v, &mut job.path, &s) == Some(false) {
            job.path.clear();
        }
        return;
    }
    // Schicht fertig: Drops einsammeln, dann einlagern, dann eine Schicht tiefer.
    if job.collect < COLLECT_TICKS {
        job.collect += 1;
        if collect_drops(host, state, v, job, &s) {
            return;
        }
        job.collect = COLLECT_TICKS;
    }
    if maybe_store(host, state, v, job) {
        return;
    }
    if !state.miner.active {
        return;
    }
    job.collect = 0;
    set_phase(job, Phase::Drop);
}

/// Drops auf der Schicht: zum nächsten hinlaufen. `false`: keine (mehr).
fn collect_drops(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob, s: &Spike) -> bool {
    let h: &dyn Host = &*host;
    let r = f64::from(s.r) + 2.0;
    let (cx, cz) = (f64::from(s.c[0]) + 0.5, f64::from(s.c[1]) + 0.5);
    let items: Vec<[f64; 3]> = v
        .level
        .entities_in(h, [cx - r, v.pos[1] - 1.5, cz - r], [cx + r, v.pos[1] + 2.0, cz + r])
        .unwrap_or_default()
        .into_iter()
        .filter(|e| crate::compat::entity_id(h, *e).as_deref() == Some("minecraft:item"))
        .filter_map(|e| e.position(h))
        .filter(|p| dist(*p, v.pos) > 1.2)
        .collect();
    let Some(near) = items.iter().min_by(|a, b| dist(**a, v.pos).total_cmp(&dist(**b, v.pos))) else {
        return false;
    };
    let cell_of = [near[0].floor() as i32, v.feet[1], near[2].floor() as i32];
    if !in_spike(s, cell_of) {
        return false;
    }
    if job.path.is_empty() {
        job.path = find_path(h, v.level, v.feet, v.feet, 8, Want::Near { p: cell_of, r: 0 }, false).unwrap_or_default();
        if job.path.is_empty() {
            return false;
        }
    }
    if top_follow(host, state, v, &mut job.path, s) == Some(false) {
        return false;
    }
    true
}

/// Inventar fast voll: Obsidian in eine Shulker-Kiste. `true`: beschäftigt (oder angehalten).
fn maybe_store(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) -> bool {
    let free = kit::free(&*host);
    if free > 1 {
        return false;
    }
    let store = state.cfg.get_bool(PILLAR_STORE, true);
    let goal = kit::Goal::Deposit(is_obsidian);
    if store && job.ticks >= job.store_retry {
        let h: &dyn Host = &*host;
        let s = job.spike;
        let spot = kit::box_spot(h, v, &|c| s.is_some_and(|s| c[1] - 1 < s.ground));
        if let (Some(slot), Some(spot)) = (kit::pick_box(&*host, goal), spot) {
            job.stash = Some(kit::Stash::new(goal, slot, spot));
            return true;
        }
    }
    if free == 0 {
        stop(host, state, "Pillar Farmer stopped: inventory full (no shulker box with room)");
        return true;
    }
    false
}

fn drop_down(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    let Some(s) = job.spike else {
        set_phase(job, Phase::Choose);
        return;
    };
    let l = v.feet[1];
    // Wo der Fall begann: einen Block tiefer ist er fertig. (Vorher stand hier `v.feet[1] < l`
    // mit `l = v.feet[1]`, also nie wahr: fiel er gleich im selben Tick, sah er schon den
    // nächsten Obsidian unter sich und grub als Schacht immer weiter nach unten.)
    let from = *job.drop_from.get_or_insert(l);
    if l - 1 < s.ground || job.phase_ticks > 1200 {
        set_phase(job, Phase::Leave);
        return;
    }
    let under = add(v.feet, [0, -1, 0]);
    let h: &dyn Host = &*host;
    let safe = |c: [i32; 3]| {
        is_obsidian(&block_id(h, v.level, add(c, [0, -1, 0]))) && cell(h, v.level, add(c, [0, -2, 0])) == Cell::Solid && in_spike(&s, c)
    };
    if l < from || cell(h, v.level, under) != Cell::Solid {
        // Schon gefallen.
        keys(host, &mut state.miner, false, false, false);
        set_phase(job, Phase::Layer);
        return;
    }
    if !safe(v.feet) {
        // Nicht über der Säule (oder darunter ist Luft): zu einem Feld, wo es sicher ist.
        if job.path.is_empty() {
            let goal = (-(s.r)..=s.r)
                .flat_map(|dx| (-(s.r)..=s.r).map(move |dz| [s.c[0] + dx, l, s.c[1] + dz]))
                .filter(|c| safe(*c) && cell(h, v.level, *c) == Cell::Open && cell(h, v.level, add(*c, [0, 1, 0])) == Cell::Open)
                .min_by_key(|c| (c[0] - v.feet[0]).abs() + (c[2] - v.feet[2]).abs());
            let Some(goal) = goal else {
                set_phase(job, Phase::Leave);
                return;
            };
            job.path = find_path(h, v.level, v.feet, v.feet, 10, Want::Home(goal), false).unwrap_or_default();
            if job.path.is_empty() {
                set_phase(job, Phase::Leave);
                return;
            }
        }
        if top_follow(host, state, v, &mut job.path, &s) == Some(false) {
            set_phase(job, Phase::Leave);
        }
        return;
    }
    let _ = kit::hold(host, &|id| id.ends_with("_pickaxe"));
    if !kit::mine(host, state, v, under) {
        set_phase(job, Phase::Leave);
    }
}

fn leave(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PillarJob) {
    let Some(s) = job.spike else {
        set_phase(job, Phase::Choose);
        return;
    };
    let outside = |c: [i32; 3]| (c[0] - s.c[0]).abs() > s.r + 1 || (c[2] - s.c[1]).abs() > s.r + 1;
    let done = |host: &mut dyn ClientHost, job: &mut PillarJob| {
        say(host, format!("Pillar Farmer: pillar at {} {} done ({} obsidian so far)", s.c[0], s.c[1], job.mined));
        job.done.push(s.c);
        job.spike = None;
        set_phase(job, Phase::Choose);
    };
    if outside(v.feet) {
        done(host, job);
        return;
    }
    if job.path.is_empty() {
        let h: &dyn Host = &*host;
        let (x, z) = (s.c[0] + s.r + 3, s.c[1]);
        let p = [x, stand_y(h, v.level, x, z, s.ground + 1).unwrap_or(s.ground + 1), z];
        match find_path(h, v.level, v.feet, v.feet, 14, Want::Near { p, r: 2 }, true) {
            // Schon beim Ausgang (die Suche gibt dann einen leeren Weg): fertig. Vorher galt das als
            // „kein Weg“, und er hielt neben der Säule mit „can't get out of the pit“ an.
            Some(path) if path.is_empty() => {
                done(host, job);
                return;
            }
            Some(path) => job.path = path,
            None => {
                job.fails += 1;
                if job.fails > 6 {
                    stop(host, state, "Pillar Farmer stopped: can't get out of the pit, take over");
                }
                return;
            }
        }
    }
    if follow(host, state, v, &mut job.path) == Some(false) {
        job.fails += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ten_pillars_sit_on_a_ring_of_radius_42() {
        let c = centers();
        assert_eq!(c.len(), 10);
        assert_eq!(c[0], [42, 0]);
        for p in c {
            let r = (f64::from(p[0] * p[0] + p[1] * p[1])).sqrt();
            assert!((40.0..=43.0).contains(&r), "{p:?}");
        }
    }
}
