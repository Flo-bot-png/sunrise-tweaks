//! Tree Farm: fällt Bäume der gewählten Arten im Umkreis um den Startpunkt, pflanzt nach und
//! sammelt die Drops ein. Findet er keinen gewachsenen Baum, wartet er (und sammelt Setzlinge auf),
//! bis wieder einer steht: so läuft er ohne Aufsicht weiter.
//!
//! - **Dünne Stämme (1x1):** die zwei untersten Stammblöcke abbauen und in den Stamm treten. Ist der
//!   Baum höher als die Reichweite, steigt er im Stamm hoch (Block über dem Kopf abbauen, springen,
//!   einen Stamm aus dem Inventar unter sich setzen). Oben baut er ab, was er vom Baum erreicht (auch
//!   Äste, Laub davor schlägt er weg), dann geht es Block für Block hinunter (den Block unter sich
//!   abbauen, eine Stufe fallen): die gesetzten Stämme kommen dabei wieder ins Inventar.
//! - **Dicke Stämme (2x2: Riesenfichte, Tropenbaum, Schwarz- und Blasseiche):** er gräbt eine
//!   Wendeltreppe durch die vier Stammsäulen nach oben (jede Stufe eine Säule weiter und einen Block
//!   höher), baut oben ab, was er erreicht, und läuft die Treppe wieder hinunter. Dabei baut er die
//!   Stufen über sich ab, ganz unten den Rest. (Fallen statt Laufen kostete je vier Blöcke Fall ein
//!   halbes Herz.)
//! - **Danach:** Setzlinge der Art pflanzen (vier bei 2x2), Drops einsammeln, nächster Baum.
//! - **Nur gewachsene Bäume:** oben am Stamm muss natürliches Laub sein (`persistent=false`; bei
//!   Riesenpilzen Warzenblöcke). Blockhütten und andere Holzbauten im Umkreis bleiben stehen.
//! - Volles Inventar: Stämme in Shulker-Kisten aus dem Inventar (wie Pillar Farmer), sonst hört er auf.
//! - Mangroven (Wurzeln) und die dicken 3x3-Pilzstämme lässt er stehen.

use std::collections::{HashMap, HashSet};

use super::kit::{self, Hold};
use super::*;

pub const TREES_RADIUS: &str = "trees.radius";
pub const TREES_REPLANT: &str = "trees.replant";
pub const TREES_STORE: &str = "trees.store";

/// Eine Baumart: Einstellung (an/aus), Stamm, Setzling, Nether (Nyzel statt Erde), wächst nur aus
/// vier Setzlingen.
pub struct Kind {
    pub key: &'static str,
    log: &'static str,
    sapling: &'static str,
    nether: bool,
    only_big: bool,
}

pub const KINDS: [Kind; 10] = [
    Kind { key: "trees.oak", log: "minecraft:oak_log", sapling: "minecraft:oak_sapling", nether: false, only_big: false },
    Kind { key: "trees.spruce", log: "minecraft:spruce_log", sapling: "minecraft:spruce_sapling", nether: false, only_big: false },
    Kind { key: "trees.birch", log: "minecraft:birch_log", sapling: "minecraft:birch_sapling", nether: false, only_big: false },
    Kind { key: "trees.jungle", log: "minecraft:jungle_log", sapling: "minecraft:jungle_sapling", nether: false, only_big: false },
    Kind { key: "trees.acacia", log: "minecraft:acacia_log", sapling: "minecraft:acacia_sapling", nether: false, only_big: false },
    Kind { key: "trees.dark_oak", log: "minecraft:dark_oak_log", sapling: "minecraft:dark_oak_sapling", nether: false, only_big: true },
    Kind { key: "trees.cherry", log: "minecraft:cherry_log", sapling: "minecraft:cherry_sapling", nether: false, only_big: false },
    Kind { key: "trees.pale_oak", log: "minecraft:pale_oak_log", sapling: "minecraft:pale_oak_sapling", nether: false, only_big: true },
    Kind { key: "trees.crimson", log: "minecraft:crimson_stem", sapling: "minecraft:crimson_fungus", nether: true, only_big: false },
    Kind { key: "trees.warped", log: "minecraft:warped_stem", sapling: "minecraft:warped_fungus", nether: true, only_big: false },
];

/// So lange darf ein Block dauern, dann wird er erst einmal ausgelassen.
const TARGET_TIMEOUT: u32 = 400;
/// So weit (Auge bis Trefferpunkt) baut er ab.
const REACH: f64 = 4.4;
/// Er steigt, bis der oberste Stammblock höchstens so weit über den Füßen liegt.
const CLIMB_STOP: i32 = 4;
/// So lange sammelt er nach einem Baum Drops ein.
const COLLECT_TICKS: u32 = 200;
/// Ohne Bäume: so oft neu suchen (10 s).
const IDLE_SCAN: u32 = 200;
/// So weit seitlich der Stammsäulen zählen Äste noch zum Baum.
const BRANCH_REACH: i32 = 8;
/// So hoch sucht er Stämme über dem Stammfuß.
const MAX_HEIGHT: i32 = 64;
/// Einen Baum, an den er nicht kommt, lässt er so lange aus (5 min).
const PASS_TICKS: u32 = 6000;

fn kind_of(id: &str) -> Option<usize> {
    KINDS.iter().position(|k| k.log == id)
}

fn kind_name(k: usize) -> String {
    KINDS[k].key.trim_start_matches("trees.").replace('_', " ")
}

/// Irgendein Stamm (zum Hochbauen und zum Einlagern).
fn is_any_log(id: &str) -> bool {
    id.ends_with("_log") || id.ends_with("_stem") || id.ends_with("_wood") || id.ends_with("_hyphae")
}

/// Boden, auf dem ein Setzling (Pilz) dieser Art steht.
fn soil(id: &str, nether: bool) -> bool {
    let n = id.strip_prefix("minecraft:").unwrap_or(id);
    if nether {
        matches!(n, "crimson_nylium" | "warped_nylium")
    } else {
        matches!(
            n,
            "dirt" | "grass_block" | "podzol" | "coarse_dirt" | "rooted_dirt" | "mycelium" | "moss_block" | "pale_moss_block" | "mud"
                | "muddy_mangrove_roots" | "farmland"
        )
    }
}

/// Laub (und was bei Riesenpilzen dazugehört): darf weg, wenn es den Blick auf einen Stamm verdeckt.
fn is_leaves(id: &str) -> bool {
    id.ends_with("_leaves") || id.ends_with("wart_block") || id.ends_with(":shroomlight") || id.ends_with(":vine")
}

#[derive(Clone, Debug, PartialEq)]
struct Tree {
    kind: usize,
    /// Die Stammsäulen (x, z): eine, oder vier im Kreis (jede neben der vorigen).
    cols: Vec<[i32; 2]>,
    /// Der unterste Stammblock (dort stehen die Füße im Stamm).
    y0: i32,
    /// Der oberste Stammblock der Säulen.
    top: i32,
    /// Alle Stammblöcke des Baums, gemessen, solange er noch ganz war (Kirschbäume teilen sich
    /// über dem Stamm: ist der Stamm unten weg, hängen die Äste nicht mehr an ihm). Abgebaut wird,
    /// was davon noch steht.
    logs: Vec<[i32; 3]>,
}

impl Tree {
    fn big(&self) -> bool {
        self.cols.len() == 4
    }
    fn base(&self) -> [i32; 3] {
        [self.cols[0][0], self.y0, self.cols[0][1]]
    }
    fn in_trunk(&self, c: [i32; 3]) -> bool {
        self.cols.iter().any(|k| k[0] == c[0] && k[1] == c[2])
    }
}

/// Stammfüße zu Bäumen: vier Füße gleicher Art in einem 2x2-Quadrat sind ein dicker Baum, die
/// übrigen dünne. `top` misst die Höhe einer Säule.
fn group(bases: &HashMap<[i32; 3], usize>, top: impl Fn([i32; 3], usize) -> i32) -> Vec<Tree> {
    let mut keys: Vec<[i32; 3]> = bases.keys().copied().collect();
    keys.sort();
    let mut used: HashSet<[i32; 3]> = HashSet::new();
    let mut out = Vec::new();
    for b in keys {
        if used.contains(&b) {
            continue;
        }
        let k = bases[&b];
        // Im Kreis: A, B (x+1), C (x+1, z+1), D (z+1) – jede Säule neben der vorigen.
        let quad = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|d| [b[0] + d[0], b[1], b[2] + d[1]]);
        if quad.iter().all(|c| bases.get(c) == Some(&k) && !used.contains(c)) {
            used.extend(quad);
            let t = quad.iter().map(|c| top(*c, k)).max().unwrap_or(b[1]);
            out.push(Tree { kind: k, cols: quad.iter().map(|c| [c[0], c[2]]).collect(), y0: b[1], top: t, logs: Vec::new() });
        } else {
            used.insert(b);
            out.push(Tree { kind: k, cols: vec![[b[0], b[2]]], y0: b[1], top: top(b, k), logs: Vec::new() });
        }
    }
    out
}

/// Die Wendeltreppe durch einen dicken Stamm: Feld 0 ist unten in der ersten Säule, jedes weitere
/// eine Säule weiter (im Kreis) und einen Block höher, bis der oberste Stammblock höchstens
/// `CLIMB_STOP` über den Füßen liegt.
fn stair_cells(cols: &[[i32; 2]], y0: i32, top: i32) -> Vec<[i32; 3]> {
    let k_max = (top - CLIMB_STOP - y0).max(0);
    (0..=k_max)
        .map(|k| {
            let c = cols[k as usize % cols.len()];
            [c[0], y0 + k, c[1]]
        })
        .collect()
}

/// Bäume der gewählten Arten im Umkreis `r` um `center` (Stammfüße auf Erde oder Nyzel).
fn scan(h: &dyn Host, level: LevelRef, center: [i32; 3], r: i32, on: &[bool]) -> Vec<Tree> {
    let mut bases: HashMap<[i32; 3], usize> = HashMap::new();
    for x in center[0] - r..=center[0] + r {
        for z in center[2] - r..=center[2] + r {
            for y in center[1] - 8..=center[1] + 8 {
                let Some(k) = kind_of(&block_id(h, level, [x, y, z])) else {
                    continue;
                };
                if on[k] && soil(&block_id(h, level, [x, y - 1, z]), KINDS[k].nether) {
                    bases.insert([x, y, z], k);
                }
            }
        }
    }
    group(&bases, |c, k| {
        let mut y = c[1];
        while y < c[1] + MAX_HEIGHT && block_id(h, level, [c[0], y + 1, c[2]]).as_ref() == KINDS[k].log {
            y += 1;
        }
        y
    })
}

/// Ein gewachsener Baum (kein gebautes Holz): um das obere Stammende natürliches Laub
/// (`persistent=false`), bei Riesenpilzen Warzenblöcke.
fn natural(h: &dyn Host, level: LevelRef, t: &Tree) -> bool {
    let nether = KINDS[t.kind].nether;
    for c in &t.cols {
        for y in t.top - 2..=t.top + 2 {
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let p = [c[0] + dx, y, c[1] + dz];
                    let id = block_id(h, level, p);
                    if nether {
                        if id.ends_with("wart_block") {
                            return true;
                        }
                    } else if id.ends_with("_leaves")
                        && state_at(h, level, p).and_then(|s| h.block_state_string(s)).is_some_and(|s| s.contains("persistent=false"))
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Der höchste Stammblock des Baums, der noch steht.
fn highest_left(h: &dyn Host, level: LevelRef, t: &Tree) -> Option<i32> {
    let log = KINDS[t.kind].log;
    t.logs.iter().filter(|p| block_id(h, level, **p).as_ref() == log).map(|p| p[1]).max()
}

/// Ein Weg zu einem Platz neben dem Stamm, auf dem nur Laub im Weg ist (Fichten haben Laub bis
/// knapp über dem Boden): gerade Felder (erst x, dann z, oder umgekehrt) auf Höhe der Füße, mit
/// festem Boden, in denen höchstens Laub steht. `step_then` schlägt das Laub beim Gehen weg.
fn leafy_way(h: &dyn Host, level: LevelRef, t: &Tree, from: [i32; 3]) -> Option<Vec<[i32; 3]>> {
    if from[1] != t.y0 {
        return None;
    }
    let free = |p: [i32; 3]| {
        let ok = |q: [i32; 3]| cell(h, level, q) == Cell::Open || is_leaves(&block_id(h, level, q));
        !t.in_trunk(p) && cell(h, level, add(p, [0, -1, 0])) == Cell::Solid && ok(p) && ok(add(p, [0, 1, 0]))
    };
    let mut spots: Vec<[i32; 3]> = t
        .cols
        .iter()
        .flat_map(|c| FLAT.iter().map(move |d| [c[0] + d[0], t.y0, c[1] + d[2]]))
        .filter(|s| free(*s))
        .collect();
    spots.sort_by_key(|s| (s[0] - from[0]).abs() + (s[2] - from[2]).abs());
    for s in spots {
        for x_first in [true, false] {
            let mut at = from;
            let mut path = Vec::new();
            let mut ok = true;
            while at != s {
                let dx = (s[0] - at[0]).signum();
                let dz = (s[2] - at[2]).signum();
                at = if x_first && dx != 0 || dz == 0 { [at[0] + dx, at[1], at[2]] } else { [at[0], at[1], at[2] + dz] };
                if !free(at) {
                    ok = false;
                    break;
                }
                path.push(at);
            }
            if ok && !path.is_empty() {
                return Some(path);
            }
        }
    }
    None
}

/// Alle Stammblöcke des Baums: von den Säulen aus über verbundene Stämme derselben Art (auch
/// schräg, für Akazien- und Kirschäste), höchstens `BRANCH_REACH` Felder seitlich der Säulen.
fn tree_logs(h: &dyn Host, level: LevelRef, t: &Tree) -> Vec<[i32; 3]> {
    let log = KINDS[t.kind].log;
    let near = |p: [i32; 3]| {
        p[1] >= t.y0
            && p[1] <= t.y0 + MAX_HEIGHT
            && t.cols.iter().any(|c| (p[0] - c[0]).abs() <= BRANCH_REACH && (p[2] - c[1]).abs() <= BRANCH_REACH)
    };
    let mut seen: HashSet<[i32; 3]> = HashSet::new();
    let mut todo: Vec<[i32; 3]> = Vec::new();
    for c in &t.cols {
        for y in t.y0..=t.y0 + MAX_HEIGHT {
            let p = [c[0], y, c[1]];
            if block_id(h, level, p).as_ref() == log && seen.insert(p) {
                todo.push(p);
            }
        }
    }
    while let Some(p) = todo.pop() {
        if seen.len() > 800 {
            break;
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                    if !seen.contains(&q) && near(q) && block_id(h, level, q).as_ref() == log {
                        seen.insert(q);
                        todo.push(q);
                    }
                }
            }
        }
    }
    seen.into_iter().collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Choose,
    Walk,
    Enter,
    Climb,
    Top,
    Down,
    Exit,
    Plant,
    Collect,
    Idle,
}

pub struct TreeJob {
    pub felled: u32,
    stored: u32,
    /// Mitte des Umkreises (wo er gestartet wurde).
    center: [i32; 3],
    tree: Option<Tree>,
    phase: Phase,
    path: Vec<[i32; 3]>,
    /// Die Wendeltreppe (2x2) und die Stufe, auf der er steht (0 = unten im Stamm).
    stairs: Vec<[i32; 3]>,
    step: usize,
    /// Wo er vor dem Stamm stand: dorthin zurück, und von dort wird gepflanzt.
    outside: [i32; 3],
    target: Option<[i32; 3]>,
    target_ticks: u32,
    /// Ausgelassene Blöcke und bis wann.
    skip: HashMap<[i32; 3], u32>,
    /// Ausgelassene Bäume (Stammfuß) und bis wann.
    passed: HashMap<[i32; 3], u32>,
    pub stash: Option<kit::Stash>,
    store_retry: u32,
    ticks: u32,
    phase_ticks: u32,
    fails: u32,
    collect: u32,
    wait: u32,
    /// Im Sprung beim Hochbauen (1x1): hierhin, bis der Block unter ihm sitzt.
    climb_to: Option<[i32; 3]>,
    /// Die Fußhöhe, auf der der aktuelle Fall (1x1, Phase `Down`) begann.
    drop_from: Option<i32>,
    /// Wo er zuletzt fertig abgebaut hat (2x2: jede Stufe hinunter einmal).
    top_done: Option<[i32; 3]>,
    said_no_sapling: bool,
    said_idle: bool,
}

pub fn active(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Trees)
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State) {
    if active(state) {
        stop(host, state, "Tree Farm stopped");
        state.miner.guard = false;
    } else {
        start(host, state);
    }
}

fn kinds_on(state: &State) -> Vec<bool> {
    KINDS.iter().map(|k| state.cfg.get_bool(k.key, true)).collect()
}

fn radius(state: &State) -> i32 {
    state.cfg.get_f64(TREES_RADIUS, 16.0).clamp(4.0, 48.0) as i32
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    if crate::miner::too_hurt_to_start(host, state, "Tree Farm") {
        return;
    }
    if !kinds_on(state).iter().any(|on| *on) {
        say(host, "Tree Farm: choose at least one kind of tree first (menu)".to_owned());
        return;
    }
    let feet = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        client.local_player().and_then(|p| p.entity().block_position(h))
    };
    let Some(center) = feet else {
        return;
    };
    if state.miner.active {
        stop(host, state, "Legit Mine stopped");
    }
    state.miner = Miner { active: true, jitter_seed: state.miner.jitter_seed, mode: Mode::Trees, ..Miner::default() };
    state.miner.trees = Some(TreeJob {
        felled: 0,
        stored: 0,
        center,
        tree: None,
        phase: Phase::Choose,
        path: Vec::new(),
        stairs: Vec::new(),
        step: 0,
        outside: center,
        target: None,
        target_ticks: 0,
        skip: HashMap::new(),
        passed: HashMap::new(),
        stash: None,
        store_retry: 0,
        ticks: 0,
        phase_ticks: 0,
        fails: 0,
        collect: 0,
        wait: 0,
        climb_to: None,
        drop_from: None,
        top_done: None,
        said_no_sapling: false,
        said_idle: false,
    });
    let on = turn_on_farm_helpers(&*host, state, false);
    let mut line = format!("Tree Farm started at {} {} {} (radius {})", center[0], center[1], center[2], radius(state));
    if !on.is_empty() {
        line.push_str(&format!(", {} turned on", on.join(" and ")));
    }
    say(host, line);
}

pub fn work(host: &mut dyn ClientHost, state: &mut State, v: &View) {
    let Some(mut job) = state.miner.trees.take() else {
        stop(host, state, "Tree Farm stopped");
        return;
    };
    state.miner.farm_note = Some(format!("{} trees", job.felled));
    tree_tick(host, state, v, &mut job);
    if state.miner.active && state.miner.trees.is_none() {
        state.miner.trees = Some(job);
    }
}

/// Die Shulker-Kiste ist offen: dort weiterklicken.
pub fn menu(host: &mut dyn ClientHost, state: &mut State) -> bool {
    let Some(stash) = state.miner.trees.as_mut().and_then(|j| j.stash.as_mut()).filter(|s| s.in_menu()) else {
        return false;
    };
    stash.menu(host);
    true
}

fn set_phase(job: &mut TreeJob, p: Phase) {
    job.climb_to = None;
    job.drop_from = None;
    job.phase = p;
    job.phase_ticks = 0;
    job.path.clear();
    job.target = None;
    job.fails = 0;
}

/// Diesen Baum eine Weile auslassen und den nächsten suchen.
fn pass(host: &mut dyn ClientHost, job: &mut TreeJob, why: &str) {
    if let Some(t) = job.tree.take() {
        let b = t.base();
        say(host, format!("Tree Farm: skipping the {} tree at {} {} {} ({why})", kind_name(t.kind), b[0], b[1], b[2]));
        job.passed.insert(b, job.ticks.wrapping_add(PASS_TICKS));
    }
    set_phase(job, Phase::Choose);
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

fn standing(h: &dyn Host, v: &View) -> bool {
    v.pos[1] - f64::from(v.feet[1]) < 0.05 && cell(h, v.level, add(v.feet, [0, -1, 0])) == Cell::Solid
}

/// Die Fußhöhe, auf der man in dieser Spalte stehen kann (nahe `near`): frei, Kopf frei, fester Boden.
fn stand_y(h: &dyn Host, level: LevelRef, x: i32, z: i32, near: i32) -> Option<i32> {
    let ok = |y: i32| {
        cell(h, level, [x, y, z]) == Cell::Open && cell(h, level, [x, y + 1, z]) == Cell::Open && cell(h, level, [x, y - 1, z]) == Cell::Solid
    };
    (0..=12).flat_map(|k| [near + k, near - k]).find(|y| ok(*y))
}

/// Die Axt in die Hand (ohne Axt: mit dem, was da ist).
fn hold_axe(host: &mut dyn ClientHost) {
    let _ = kit::hold(host, &|id| id.ends_with("_axe"));
}

fn tree_tick(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    job.ticks = job.ticks.wrapping_add(1);
    job.phase_ticks += 1;
    job.skip.retain(|_, until| *until > job.ticks);
    job.passed.retain(|_, until| *until > job.ticks);
    let _ = host.set_mapping_down("key.sneak", false);

    // Kiste in Arbeit.
    if let Some(mut stash) = job.stash.take() {
        match stash.tick(host, state, v) {
            kit::Flow::Busy => job.stash = Some(stash),
            kit::Flow::Done(n) => {
                job.stored += n;
                say(host, format!("Tree Farm: stored {n} logs in a shulker box"));
            }
            kit::Flow::Fail(why) => {
                job.store_retry = job.ticks.wrapping_add(2400);
                say(host, format!("Tree Farm: {why}"));
            }
        }
        return;
    }

    match job.phase {
        Phase::Choose => choose(host, state, v, job),
        Phase::Walk => walk(host, state, v, job),
        Phase::Enter => enter(host, state, v, job),
        Phase::Climb => climb(host, state, v, job),
        Phase::Top => top(host, state, v, job),
        Phase::Down => down(host, state, v, job),
        Phase::Exit => exit(host, state, v, job),
        Phase::Plant => plant(host, state, v, job),
        Phase::Collect => collect(host, state, v, job),
        Phase::Idle => idle(host, state, v, job),
    }
}

fn choose(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    if maybe_store(host, state, v, job) || !state.miner.active {
        return;
    }
    let on = kinds_on(state);
    let r = radius(state);
    let pick = {
        let h: &dyn Host = &*host;
        let mut trees: Vec<Tree> = scan(h, v.level, job.center, r, &on).into_iter().filter(|t| !job.passed.contains_key(&t.base())).collect();
        trees.sort_by_key(|t| {
            let b = t.base();
            (b[0] - v.feet[0]).pow(2) + (b[2] - v.feet[2]).pow(2) + 4 * (b[1] - v.feet[1]).pow(2)
        });
        trees.into_iter().find(|t| natural(h, v.level, t)).map(|mut t| {
            t.logs = tree_logs(h, v.level, &t);
            t
        })
    };
    match pick {
        Some(t) => {
            job.said_idle = false;
            job.top_done = None;
            job.tree = Some(t);
            set_phase(job, Phase::Walk);
        }
        None => set_phase(job, Phase::Idle),
    }
}

fn walk(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let Some(t) = job.tree.clone() else {
        set_phase(job, Phase::Choose);
        return;
    };
    if job.path.is_empty() && !standing(&*host, v) {
        keys(host, &mut state.miner, false, false, false);
        return;
    }
    // Angekommen: eine Stammsäule liegt direkt neben Füßen oder Kopf.
    if !t.in_trunk(v.feet) && t.cols.iter().any(|c| Want::Side([c[0], t.y0, c[1]]).reached(v.feet)) {
        keys(host, &mut state.miner, false, false, false);
        job.outside = v.feet;
        set_phase(job, Phase::Enter);
        return;
    }
    if job.phase_ticks > 20 * 90 || job.fails > 6 {
        pass(host, job, "no way there");
        return;
    }
    if job.path.is_empty() {
        let h: &dyn Host = &*host;
        let b = t.base();
        let off = [f64::from(b[0]) + 0.5 - v.pos[0], f64::from(b[2]) + 0.5 - v.pos[2]];
        let d = (off[0] * off[0] + off[1] * off[1]).sqrt().max(0.01);
        job.path = if d > 14.0 {
            // Weit weg: in Stücken von höchstens 16 Blöcken hin.
            let leg = (d - 4.0).clamp(1.0, 16.0);
            let (x, z) = ((v.pos[0] + off[0] / d * leg).floor() as i32, (v.pos[2] + off[1] / d * leg).floor() as i32);
            let p = [x, stand_y(h, v.level, x, z, v.feet[1]).unwrap_or(v.feet[1]), z];
            find_path(h, v.level, v.feet, v.feet, 24, Want::Near { p, r: 2 }, false)
        } else {
            // Ein freier Weg neben den Stamm; sonst einer, auf dem nur Laub steht (wird
            // weggeschlagen); sonst erst einmal in die Nähe.
            t.cols
                .iter()
                .find_map(|c| find_path(h, v.level, v.feet, v.feet, 20, Want::Side([c[0], t.y0, c[1]]), false))
                .or_else(|| leafy_way(h, v.level, &t, v.feet))
                .or_else(|| find_path(h, v.level, v.feet, v.feet, 20, Want::Near { p: b, r: 3 }, false).filter(|p| p.last() != Some(&v.feet)))
        }
        .unwrap_or_default();
        if job.path.is_empty() {
            job.fails += 1;
            keys(host, &mut state.miner, false, false, false);
            return;
        }
    }
    // Auf dem Weg durchs Laub: mit der Axt (die Hand ist langsam).
    hold_axe(host);
    state.miner.travel = true;
    if follow(host, state, v, &mut job.path) == Some(false) {
        job.fails += 1;
    }
    state.miner.travel = false;
}

/// Hinein: die Säule neben ihm (bei 2x2 beginnt dort die Treppe) unten freischlagen und hineintreten.
fn enter(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let Some(mut t) = job.tree.clone() else {
        set_phase(job, Phase::Choose);
        return;
    };
    if job.phase_ticks > 20 * 60 || job.fails > 5 {
        pass(host, job, "can't get into the trunk");
        return;
    }
    if job.path.is_empty() {
        if t.big()
            && let Some(i) = t.cols.iter().position(|c| (c[0] - v.feet[0]).abs() + (c[1] - v.feet[2]).abs() == 1)
        {
            t.cols.rotate_left(i);
            job.tree = Some(t.clone());
        }
        job.path = vec![t.base()];
    }
    if v.feet == t.base() && standing(&*host, v) {
        keys(host, &mut state.miner, false, false, false);
        if t.big() {
            // Nur so hoch, wie der Stamm ohne Lücke steht (`t.top`): Riesen-Tropenbäume haben
            // weiter oben in den Säulen noch Stämme der Krone, über Lücken hinweg. Dorthin gäbe es
            // keine Stufen (im Test stand er dort oben fest).
            job.stairs = stair_cells(&t.cols, t.y0, t.top);
            job.step = 0;
        }
        set_phase(job, Phase::Climb);
        return;
    }
    hold_axe(host);
    if follow(host, state, v, &mut job.path) == Some(false) {
        job.fails += 1;
    }
}

fn climb(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let Some(t) = job.tree.clone() else {
        set_phase(job, Phase::Choose);
        return;
    };
    if job.phase_ticks > 20 * 60 * 5 {
        // Hängt fest: von hier aus abbauen, was geht, und hinunter.
        set_phase(job, Phase::Top);
        return;
    }
    if t.big() {
        climb_stairs(host, state, v, job);
    } else {
        climb_column(host, state, v, job, &t);
    }
}

/// 2x2: die Treppe hinauf. `step_then` gräbt Fuß- und Kopffeld der nächsten Stufe (und das Feld
/// über dem eigenen Kopf) frei und springt hinauf.
fn climb_stairs(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    if job.step + 1 >= job.stairs.len() {
        set_phase(job, Phase::Top);
        return;
    }
    let next = job.stairs[job.step + 1];
    // Die nächste Stufe braucht einen Stamm unter sich; fehlt er, ist hier oben.
    let support = {
        let h: &dyn Host = &*host;
        cell(h, v.level, add(next, [0, -1, 0])) == Cell::Solid
    };
    if !support {
        keys(host, &mut state.miner, false, false, false);
        set_phase(job, Phase::Top);
        return;
    }
    if job.path.is_empty() {
        job.path = vec![next];
    }
    hold_axe(host);
    match follow(host, state, v, &mut job.path) {
        Some(true) => {
            job.step += 1;
            job.fails = 0;
        }
        Some(false) => {
            job.fails += 1;
            if job.fails > 6 {
                set_phase(job, Phase::Top);
            }
        }
        None => {}
    }
}

/// 1x1: im Stamm hoch, wie Pillar Farmer im Schacht: Block über dem Kopf abbauen, springen, einen
/// Stamm unter sich setzen.
fn climb_column(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob, t: &Tree) {
    if let Some(to) = job.climb_to {
        let h: &dyn Host = &*host;
        let placed = cell(h, v.level, add(to, [0, -1, 0])) == Cell::Solid;
        if placed && standing(h, v) {
            job.climb_to = None;
        } else if !placed && standing(h, v) && v.feet[1] < to[1] && job.phase_ticks % 40 == 39 {
            // Gelandet, ohne zu setzen: neu ansetzen.
            job.climb_to = None;
        } else {
            match kit::hold(host, &is_any_log) {
                Hold::Held => {
                    kit::tower(host, state, v, to);
                }
                Hold::Wait => keys(host, &mut state.miner, false, false, false),
                Hold::Missing => set_phase(job, Phase::Top),
            }
            return;
        }
    }
    if !standing(&*host, v) {
        keys(host, &mut state.miner, false, false, false);
        return;
    }
    // Hoch, solange vom Baum noch etwas höher liegt (auch Äste neben dem Stamm, Kirschbaum).
    let top = {
        let h: &dyn Host = &*host;
        highest_left(h, v.level, t)
    };
    if [v.feet[0], v.feet[2]] != t.cols[0] || top.is_none_or(|top| top <= v.feet[1] + CLIMB_STOP) {
        set_phase(job, Phase::Top);
        return;
    }
    let above = add(v.feet, [0, 2, 0]);
    let solid = {
        let h: &dyn Host = &*host;
        cell(h, v.level, above) == Cell::Solid
    };
    if solid {
        hold_axe(host);
        kit::mine(host, state, v, above);
        return;
    }
    match kit::hold(host, &is_any_log) {
        Hold::Held => {
            let to = add(v.feet, [0, 1, 0]);
            job.climb_to = Some(to);
            kit::tower(host, state, v, to);
        }
        Hold::Wait => keys(host, &mut state.miner, false, false, false),
        // Nichts zum Hochbauen: abbauen, was er von hier erreicht.
        Hold::Missing => set_phase(job, Phase::Top),
    }
}

/// Der nächste Block, den er von hier abbaut: ein Stammblock des Baums auf Fußhöhe oder höher (der
/// Block unter ihm und die Stufen weiter unten bleiben), den er sieht und erreicht. Sieht er einen
/// erreichbaren Stamm nur durch Laub, ist zuerst das Laub dran.
fn next_target(host: &dyn ClientHost, v: &View, t: &Tree, job: &TreeJob) -> Option<[i32; 3]> {
    let h: &dyn Host = host;
    let mut best: Option<([i32; 3], f64)> = None;
    let mut leaf: Option<([i32; 3], f64)> = None;
    let log = KINDS[t.kind].log;
    for &p in &t.logs {
        if p[1] < v.feet[1] || job.skip.contains_key(&p) || block_id(h, v.level, p).as_ref() != log {
            continue;
        }
        let c = center(p);
        if dist(c, v.eye) > REACH + 0.9 {
            continue;
        }
        match visible_point(host, v, p) {
            Some(point) => {
                let d = dist(point, v.eye);
                if d <= REACH && best.is_none_or(|b| d < b.1) {
                    best = Some((p, d));
                }
            }
            None => {
                if let Some(hit) = v.level.clip_old(h, v.eye, c, ClipBlock::Outline, ClipFluid::None)
                    && !hit.miss
                {
                    let d = dist(hit.location, v.eye);
                    let id = block_id(h, v.level, hit.block);
                    if is_leaves(&id) && d <= REACH && !job.skip.contains_key(&hit.block) && leaf.is_none_or(|l| d < l.1) {
                        leaf = Some((hit.block, d));
                    }
                }
            }
        }
    }
    best.or(leaf).map(|b| b.0)
}

/// Von hier aus abbauen, was er vom Baum erreicht; dann eine Stufe tiefer (Phase `Down`).
fn top(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let Some(t) = job.tree.clone() else {
        set_phase(job, Phase::Choose);
        return;
    };
    if let Some(target) = job.target {
        job.target_ticks += 1;
        let gone = {
            let h: &dyn Host = &*host;
            cell(h, v.level, target) != Cell::Solid
        };
        if gone {
            // Abgebaut: gleich loslassen (sonst trifft der nächste Schlag, was dahinter liegt).
            job.target = None;
            keys(host, &mut state.miner, false, false, false);
        } else if job.target_ticks > TARGET_TIMEOUT || dist(center(target), v.eye) > REACH + 1.0 {
            job.skip.insert(target, job.ticks.wrapping_add(1200));
            job.target = None;
            keys(host, &mut state.miner, false, false, false);
        } else {
            hold_axe(host);
            if !kit::mine(host, state, v, target) {
                job.skip.insert(target, job.ticks.wrapping_add(200));
                job.target = None;
            }
            return;
        }
    }
    if let Some(p) = next_target(&*host, v, &t, job) {
        job.target = Some(p);
        job.target_ticks = 0;
        return;
    }
    keys(host, &mut state.miner, false, false, false);
    job.top_done = Some(v.feet);
    set_phase(job, Phase::Down);
}

fn down(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let Some(t) = job.tree.clone() else {
        set_phase(job, Phase::Choose);
        return;
    };
    if t.big() {
        down_stairs(host, state, v, job);
    } else {
        down_column(host, state, v, job, &t);
    }
}

/// 1x1: den Block unter sich abbauen (nur Stamm, nie den Boden) und eine Stufe fallen.
fn down_column(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob, t: &Tree) {
    if v.feet[1] <= t.y0 || [v.feet[0], v.feet[2]] != t.cols[0] || job.phase_ticks > 1200 {
        set_phase(job, Phase::Exit);
        return;
    }
    let from = *job.drop_from.get_or_insert(v.feet[1]);
    let under = add(v.feet, [0, -1, 0]);
    let (open, log) = {
        let h: &dyn Host = &*host;
        (cell(h, v.level, under) != Cell::Solid, is_any_log(&block_id(h, v.level, under)))
    };
    if v.feet[1] < from || open {
        // Gefallen: auf der neuen Höhe erst abbauen, was er erreicht.
        keys(host, &mut state.miner, false, false, false);
        set_phase(job, Phase::Top);
        return;
    }
    if !log {
        set_phase(job, Phase::Exit);
        return;
    }
    hold_axe(host);
    if !kit::mine(host, state, v, under) {
        set_phase(job, Phase::Exit);
    }
}

/// 2x2: eine Stufe die Treppe hinunter (die Felder sind schon frei), dann dort abbauen (`Top`).
fn down_stairs(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    // Auf welcher Stufe er steht: erst dort abbauen, dann eine tiefer. (Vorher übernahm er die
    // Stufe schon, sobald die Füße im unteren Feld waren, und ging unten gleich hinaus, ohne dort
    // abzubauen: die drei untersten Stämme der anderen Säulen blieben stehen.)
    let standing_now = standing(&*host, v);
    if let Some(i) = job.stairs.iter().position(|c| *c == v.feet).filter(|_| standing_now) {
        job.step = i;
        if job.top_done != Some(v.feet) {
            set_phase(job, Phase::Top);
            return;
        }
    }
    if job.step == 0 || job.stairs.is_empty() {
        set_phase(job, Phase::Exit);
        return;
    }
    let next = job.stairs[job.step - 1];
    if job.path.is_empty() {
        job.path = vec![next];
    }
    match follow(host, state, v, &mut job.path) {
        // Angekommen: beim nächsten Aufruf erkennt er die Stufe und baut dort ab.
        Some(true) => {}
        Some(false) => {
            job.fails += 1;
            if job.fails > 6 {
                set_phase(job, Phase::Exit);
            }
        }
        None => {}
    }
}

/// Aus dem Stamm zurück auf den Platz von vorher.
fn exit(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let Some(t) = job.tree.clone() else {
        set_phase(job, Phase::Choose);
        return;
    };
    if !t.in_trunk(v.feet) && standing(&*host, v) && v.feet[1] <= t.y0 + 1 {
        job.felled += 1;
        say(host, format!("Tree Farm: {} tree done ({} so far)", kind_name(t.kind), job.felled));
        let next = if state.cfg.get_bool(TREES_REPLANT, true) { Phase::Plant } else { Phase::Collect };
        set_phase(job, next);
        return;
    }
    if job.fails > 6 || job.phase_ticks > 20 * 60 {
        stop(host, state, "Tree Farm stopped: can't get out of the trunk");
        return;
    }
    if job.path.is_empty() {
        let h: &dyn Host = &*host;
        let out = job.outside;
        job.path = find_path(h, v.level, v.feet, v.feet, 12, Want::Home(out), false)
            .or_else(|| find_path(h, v.level, v.feet, v.feet, 12, Want::Near { p: out, r: 1 }, false))
            .unwrap_or_default();
        if job.path.is_empty() {
            job.fails += 1;
            keys(host, &mut state.miner, false, false, false);
            return;
        }
    }
    if follow(host, state, v, &mut job.path) == Some(false) {
        job.fails += 1;
    }
}

/// Setzlinge der Art auf die Stammplätze (bei 2x2 vier). Schwarz- und Blasseiche wachsen nur aus
/// vier: dann alle vier oder keinen.
fn plant(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let Some(t) = job.tree.clone() else {
        set_phase(job, Phase::Choose);
        return;
    };
    let k = &KINDS[t.kind];
    // Der fernste Platz zuerst: ein schon gesetzter Setzling davor fängt sonst das Fadenkreuz ab.
    let mut spots: Vec<[i32; 3]> = {
        let h: &dyn Host = &*host;
        t.cols
            .iter()
            .map(|c| [c[0], t.y0, c[1]])
            .filter(|p| block_id(h, v.level, *p).as_ref() == "minecraft:air" && soil(&block_id(h, v.level, add(*p, [0, -1, 0])), k.nether))
            .collect()
    };
    spots.sort_by(|a, b| dist(center(*b), v.eye).total_cmp(&dist(center(*a), v.eye)));
    if spots.is_empty() || job.phase_ticks > 400 {
        set_phase(job, Phase::Collect);
        return;
    }
    let have = kit::count(&*host, &|id| id == k.sapling);
    if have == 0 || k.only_big && (t.cols.len() < 4 || have < spots.len() as u32) {
        if !job.said_no_sapling {
            let need = if k.only_big { "4 " } else { "" };
            say(host, format!("Tree Farm: no {need}{} saplings to replant", kind_name(t.kind)));
            job.said_no_sapling = true;
        }
        set_phase(job, Phase::Collect);
        return;
    }
    job.said_no_sapling = false;
    match kit::hold(host, &|id| id == k.sapling) {
        Hold::Held => {}
        Hold::Wait => {
            keys(host, &mut state.miner, false, false, false);
            return;
        }
        Hold::Missing => {
            set_phase(job, Phase::Collect);
            return;
        }
    }
    if kit::place_on_floor(host, state, v, spots[0], &mut job.wait) == kit::Place::Unreachable {
        set_phase(job, Phase::Collect);
    }
}

/// Nach dem Baum eine Weile Drops um den Stamm einsammeln.
fn collect(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    let around = job.tree.as_ref().map_or(v.feet, Tree::base);
    job.collect += 1;
    if job.collect > COLLECT_TICKS || !go_collect(host, state, v, job, around, 6) {
        job.collect = 0;
        job.tree = None;
        keys(host, &mut state.miner, false, false, false);
        set_phase(job, Phase::Choose);
    }
}

/// Zum nächsten Drop (Item) im Umkreis `r` um `around` laufen. `false`: keiner, an den er kommt.
fn go_collect(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob, around: [i32; 3], r: i32) -> bool {
    let near = {
        let h: &dyn Host = &*host;
        let (rf, a) = (f64::from(r), center(around));
        v.level
            .entities_in(h, [a[0] - rf, a[1] - 4.0, a[2] - rf], [a[0] + rf, a[1] + 6.0, a[2] + rf])
            .unwrap_or_default()
            .into_iter()
            .filter(|e| crate::compat::entity_id(h, *e).as_deref() == Some("minecraft:item"))
            .filter_map(|e| e.position(h))
            .filter(|p| dist(*p, v.pos) > 1.0)
            .min_by(|a, b| dist(*a, v.pos).total_cmp(&dist(*b, v.pos)))
    };
    let Some(near) = near else {
        return false;
    };
    if job.path.is_empty() {
        let h: &dyn Host = &*host;
        let at = [near[0].floor() as i32, near[1].floor() as i32, near[2].floor() as i32];
        job.path = find_path(h, v.level, v.feet, v.feet, 12, Want::Near { p: at, r: 0 }, false).unwrap_or_default();
        if job.path.is_empty() {
            return false;
        }
    }
    if follow(host, state, v, &mut job.path) == Some(false) {
        job.path.clear();
        return false;
    }
    true
}

/// Kein gewachsener Baum: Drops im Umkreis einsammeln und ab und zu neu suchen.
fn idle(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) {
    if !job.said_idle {
        say(host, "Tree Farm: no grown trees right now, waiting for them (and picking up drops)".to_owned());
        job.said_idle = true;
    }
    if maybe_store(host, state, v, job) || !state.miner.active {
        return;
    }
    let (c, r) = (job.center, radius(state));
    if go_collect(host, state, v, job, c, r) {
        return;
    }
    keys(host, &mut state.miner, false, false, false);
    if job.phase_ticks >= IDLE_SCAN {
        set_phase(job, Phase::Choose);
    }
}

/// Inventar fast voll: Stämme in eine Shulker-Kiste. `true`: beschäftigt (oder angehalten).
fn maybe_store(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TreeJob) -> bool {
    let free = kit::free(&*host);
    if free > 1 {
        return false;
    }
    let goal = kit::Goal::Deposit(is_any_log);
    if state.cfg.get_bool(TREES_STORE, true) && job.ticks >= job.store_retry {
        let h: &dyn Host = &*host;
        let spot = kit::box_spot(h, v, &|_| false);
        if let (Some(slot), Some(spot)) = (kit::pick_box(&*host, goal), spot) {
            job.stash = Some(kit::Stash::new(goal, slot, spot));
            return true;
        }
    }
    if free == 0 {
        stop(host, state, "Tree Farm stopped: inventory full (no shulker box with room)");
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_bases_in_a_square_are_one_big_tree() {
        let mut bases = HashMap::new();
        for c in [[10, 64, 10], [11, 64, 10], [10, 64, 11], [11, 64, 11], [20, 64, 5]] {
            bases.insert(c, 1); // Fichte
        }
        bases.insert([30, 64, 30], 0); // eine Eiche
        let mut trees = group(&bases, |c, _| c[1] + 10);
        trees.sort_by_key(|t| t.cols[0]);
        assert_eq!(trees.len(), 3);
        let big = trees.iter().find(|t| t.big()).unwrap();
        assert_eq!(big.cols, vec![[10, 10], [11, 10], [11, 11], [10, 11]]);
        assert_eq!((big.y0, big.top, big.kind), (64, 74, 1));
        // Im Kreis: jede Säule liegt neben der vorigen (und die letzte neben der ersten).
        for i in 0..4 {
            let (a, b) = (big.cols[i], big.cols[(i + 1) % 4]);
            assert_eq!((a[0] - b[0]).abs() + (a[1] - b[1]).abs(), 1);
        }
        assert_eq!(trees.iter().filter(|t| !t.big()).count(), 2);
    }

    #[test]
    fn different_kinds_never_make_a_big_tree() {
        let mut bases = HashMap::new();
        bases.insert([0, 70, 0], 1);
        bases.insert([1, 70, 0], 1);
        bases.insert([0, 70, 1], 3);
        bases.insert([1, 70, 1], 1);
        assert!(group(&bases, |c, _| c[1]).iter().all(|t| !t.big()));
    }

    #[test]
    fn the_staircase_spirals_up_one_block_per_column() {
        let cols = [[0, 0], [1, 0], [1, 1], [0, 1]];
        let stairs = stair_cells(&cols, 64, 94);
        // Bis der oberste Stamm (94) höchstens 4 über den Füßen liegt: Füße auf 90.
        assert_eq!(stairs.first(), Some(&[0, 64, 0]));
        assert_eq!(stairs.last().map(|c| c[1]), Some(90));
        for w in stairs.windows(2) {
            let (a, b) = (w[0], w[1]);
            assert_eq!(b[1], a[1] + 1, "one block up per step");
            assert_eq!((a[0] - b[0]).abs() + (a[2] - b[2]).abs(), 1, "next column is beside this one");
        }
        // Ein niedriger Baum: nur die unterste Stufe (alles von dort erreichbar).
        assert_eq!(stair_cells(&cols, 64, 67).len(), 1);
    }

    #[test]
    fn logs_and_soil() {
        assert_eq!(kind_of("minecraft:spruce_log"), Some(1));
        assert_eq!(kind_of("minecraft:crimson_stem"), Some(8));
        assert_eq!(kind_of("minecraft:stripped_oak_log"), None);
        assert!(is_any_log("minecraft:stripped_oak_log") && is_any_log("minecraft:warped_stem"));
        assert!(!is_any_log("minecraft:oak_sapling") && !is_any_log("minecraft:oak_planks"));
        assert!(soil("minecraft:podzol", false) && !soil("minecraft:stone", false));
        assert!(soil("minecraft:crimson_nylium", true) && !soil("minecraft:dirt", true));
        assert!(is_leaves("minecraft:spruce_leaves") && is_leaves("minecraft:nether_wart_block") && !is_leaves("minecraft:spruce_log"));
    }
}
