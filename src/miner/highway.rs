//! Highway Builder: baut eine Straße in die Blickrichtung (acht Richtungen, auch schräg), wie auf
//! Anarchy-Servern üblich: ein Boden aus dem gewählten Material, auf Wunsch eine Leitplanke an
//! beiden Seiten, und darüber alles frei bis zur eingestellten Höhe.
//!
//! - Lava an den Wänden, der Decke oder im Weg macht er zuerst mit dem Material zu.
//! - Geht das Material aus, holt er es aus Shulker-Kisten im Inventar (Kiste hinstellen, öffnen,
//!   herausnehmen, Kiste wieder abbauen). Bei Obsidian baut er sonst Endertruhen ab (je 8 Obsidian,
//!   mit einer Spitzhacke ohne Behutsamkeit), auch Endertruhen aus Shulker-Kisten.
//! - Auto Mend repariert die Spitzhacke mit Erfahrungsfläschchen, Auto Eat und Auto Log passen auf.

use super::kit::{self, Hold, Place};
use super::*;

pub const HW_WIDTH: &str = "highway.width";
pub const HW_HEIGHT: &str = "highway.height";
pub const HW_LENGTH: &str = "highway.length";
pub const HW_MATERIAL: &str = "highway.material";
pub const HW_RAILS: &str = "highway.rails";
pub const HW_REPLACE: &str = "highway.replace_floor";
pub const HW_SHULKERS: &str = "highway.shulkers";
pub const HW_ECHEST: &str = "highway.echest_farm";
/// Auch die Ecken unter den Leitplanken setzen (die sieht man später nicht; Standard: aus).
pub const HW_CORNERS: &str = "highway.corners";
/// Material „Held block“: der Gegenstand, den man dafür in der Hand hielt, und der Block, den er setzt.
pub const HW_CUSTOM_ITEM: &str = "highway.custom_item";
pub const HW_CUSTOM_BLOCK: &str = "highway.custom_block";
/// Der Platz von „Held block“ in `MATERIAL_NAMES`.
const CUSTOM: usize = 7;

pub const MATERIAL_NAMES: [&str; 8] = ["Obsidian", "Netherrack", "Cobblestone", "Stone", "Blackstone", "End Stone", "Deepslate", "Held block"];
const MATERIALS: [&str; 7] = [
    "minecraft:obsidian",
    "minecraft:netherrack",
    "minecraft:cobblestone",
    "minecraft:stone",
    "minecraft:blackstone",
    "minecraft:end_stone",
    "minecraft:cobbled_deepslate",
];
/// Dieselben als Funktionen (für die Shulker-Kisten, die eine einfache Funktion brauchen).
const MATERIAL_TESTS: [fn(&str) -> bool; 7] = [
    |id| id == "minecraft:obsidian",
    |id| id == "minecraft:netherrack",
    |id| id == "minecraft:cobblestone",
    |id| id == "minecraft:stone",
    |id| id == "minecraft:blackstone",
    |id| id == "minecraft:end_stone",
    |id| id == "minecraft:cobbled_deepslate",
];
const ECHEST: &str = "minecraft:ender_chest";

thread_local! {
    /// „Held block“: (Gegenstand, Block) aus den Einstellungen, für die einfachen Prüf-Funktionen.
    static CUSTOM_MAT: std::cell::RefCell<(String, String)> = const { std::cell::RefCell::new((String::new(), String::new())) };
}

fn is_custom_item(id: &str) -> bool {
    CUSTOM_MAT.with(|c| !c.borrow().0.is_empty() && c.borrow().0 == id)
}

/// Prüf-Funktion für den Gegenstand des Materials `m` (Inventar, Shulker-Kisten).
fn mat_test(m: usize) -> fn(&str) -> bool {
    if m < CUSTOM { MATERIAL_TESTS[m] } else { is_custom_item }
}

/// Die Block-ID des Materials `m` (so steht es nachher im Boden).
fn mat_block(m: usize) -> String {
    if m < CUSTOM { MATERIALS[m].to_owned() } else { CUSTOM_MAT.with(|c| c.borrow().1.clone()) }
}

/// Der Name des Materials `m` für Meldungen.
fn mat_name(m: usize) -> String {
    if m < CUSTOM {
        MATERIAL_NAMES[m].to_owned()
    } else {
        CUSTOM_MAT.with(|c| c.borrow().1.trim_start_matches("minecraft:").replace('_', " "))
    }
}

/// „Held block“ aus den Einstellungen übernehmen (vor jedem Start und jedem Tick).
fn load_custom(state: &State) {
    let item = state.cfg.get_str(HW_CUSTOM_ITEM).unwrap_or_default().to_owned();
    let block = state.cfg.get_str(HW_CUSTOM_BLOCK).unwrap_or_default().to_owned();
    CUSTOM_MAT.with(|c| *c.borrow_mut() = (item, block));
}

/// Was neben „Use held block“ im Menü steht: der gewählte Block.
pub fn custom_text(state: &State) -> String {
    state.cfg.get_str(HW_CUSTOM_BLOCK).map_or("-".to_owned(), |b| b.trim_start_matches("minecraft:").replace('_', " "))
}

/// Den Block in der Hand als Material nehmen (jeder Block aus dem Spiel). Knopf „Use held block“
/// und `.highway block`. Gibt die Meldung zurück.
pub fn use_held_block(client: &dyn ClientHost, state: &mut State) -> String {
    let h: &dyn Host = client;
    let picked = crate::held_stack(client).and_then(|stack| {
        let item = stack.item();
        let block = h.item_block(item)?.id(h)?.to_owned();
        Some((item.id(h)?.to_owned(), block))
    });
    match picked {
        Some((item, block)) if block != "minecraft:air" => {
            state.cfg.set(h, HW_CUSTOM_ITEM, item);
            state.cfg.set(h, HW_CUSTOM_BLOCK, block.clone());
            state.cfg.set(h, HW_MATERIAL, CUSTOM.to_string());
            format!("Highway Builder: material is now {}", block.trim_start_matches("minecraft:").replace('_', " "))
        }
        _ => "Highway Builder: hold the block you want to build with, then try again".to_owned(),
    }
}

fn is_echest(id: &str) -> bool {
    id == ECHEST
}

/// So lange darf eine Aufgabe dauern, bevor er aufgibt.
const TASK_TIMEOUT: u32 = 300;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Task {
    /// Lava zumachen (Material hineinsetzen).
    Seal([i32; 3]),
    Mine([i32; 3]),
    Place([i32; 3]),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Supply {
    None,
    /// Endertruhe: hinstellen, dann abbauen; der Platz.
    Echest([i32; 3]),
}

pub struct HighwayJob {
    pub built: u32,
    start: [i32; 3],
    dir: [i32; 2],
    /// Der Abschnitt, auf dem er steht.
    at: i32,
    material: usize,
    task: Option<(Task, u32)>,
    wait: u32,
    pub stash: Option<kit::Stash>,
    supply: Supply,
    supply_ticks: u32,
    echest_mined: u32,
    /// Gerade eine Endertruhe am Abbauen; Ticks Warten auf die letzten Drops.
    chest_down: bool,
    settle: u32,
    path: Vec<[i32; 3]>,
    ticks: u32,
    stuck: u32,
    retry_box: u32,
    /// Aufgaben, die von hier gerade nicht gehen, und bis wann sie warten.
    skip: std::collections::HashMap<[i32; 3], u32>,
    /// Schleicht gerade an der vorderen Kante (dort sieht er die Seiten, an die der nächste Boden kommt).
    leaning: Option<[f64; 2]>,
    leans: u32,
}

pub fn active(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Highway)
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State) {
    if active(state) {
        stop(host, state, "Highway Builder stopped");
        state.miner.guard = false;
    } else {
        start(host, state);
    }
}

/// Die acht Richtungen nach der Blickrichtung (0° = Süden, +z).
pub fn dir8(yaw: f32) -> [i32; 2] {
    const DIRS: [[i32; 2]; 8] = [[0, 1], [-1, 1], [-1, 0], [-1, -1], [0, -1], [1, -1], [1, 0], [1, 1]];
    let i = ((f64::from(yaw) / 45.0).round() as i64).rem_euclid(8) as usize;
    DIRS[i]
}

fn dir_name(d: [i32; 2]) -> &'static str {
    match d {
        [0, 1] => "south",
        [0, -1] => "north",
        [1, 0] => "east",
        [-1, 0] => "west",
        [1, 1] => "south-east",
        [-1, 1] => "south-west",
        [1, -1] => "north-east",
        _ => "north-west",
    }
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    if crate::miner::too_hurt_to_start(host, state, "Highway Builder") {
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
    if !kit::slots(client).iter().any(|s| s.slot <= 35 && s.id.ends_with("_pickaxe")) {
        say(host, "Highway Builder: you need a pickaxe".to_owned());
        return;
    }
    let material = state.cfg.get_usize(HW_MATERIAL, 0).min(CUSTOM);
    load_custom(state);
    if material == CUSTOM && mat_block(CUSTOM).is_empty() {
        say(host, "Highway Builder: no block picked - hold one and press 'Use held block' (or .highway block)".to_owned());
        return;
    }
    if state.miner.active {
        stop(host, state, "Legit Mine stopped");
    }
    let dir = dir8(rot[0]);
    state.miner = Miner { active: true, jitter_seed: state.miner.jitter_seed, mode: Mode::Highway, ..Miner::default() };
    state.miner.highway = Some(HighwayJob {
        built: 0,
        start: feet,
        dir,
        at: 0,
        material,
        task: None,
        wait: 0,
        stash: None,
        supply: Supply::None,
        supply_ticks: 0,
        echest_mined: 0,
        chest_down: false,
        settle: 0,
        path: Vec::new(),
        ticks: 0,
        stuck: 0,
        retry_box: 0,
        skip: std::collections::HashMap::new(),
        leaning: None,
        leans: 0,
    });
    let on = turn_on_farm_helpers(&*host, state, true);
    let w = width(state);
    let hgt = height(state);
    let n = kit::count(&*host, &mat_test(material));
    let mut line = format!(
        "Highway Builder started: {} wide, {} high, {} to the {} ({n} in the inventory)",
        w,
        hgt,
        mat_name(material),
        dir_name(dir)
    );
    if !on.is_empty() {
        line.push_str(&format!(", {} turned on", on.join(", ")));
    }
    say(host, line);
}

fn width(state: &State) -> i32 {
    state.cfg.get_f64(HW_WIDTH, 3.0).round().clamp(1.0, 7.0) as i32
}

fn height(state: &State) -> i32 {
    state.cfg.get_f64(HW_HEIGHT, 3.0).round().clamp(2.0, 5.0) as i32
}

/// Was zu einem Abschnitt gehört.
#[derive(Default, Debug, PartialEq)]
pub struct Slice {
    pub floor: Vec<[i32; 3]>,
    /// Der Boden unter den Planken (wie die Planken: wenn erreichbar, hält aber nicht auf).
    pub rail_floor: Vec<[i32; 3]>,
    pub rails: Vec<[i32; 3]>,
    pub clear: Vec<[i32; 3]>,
}

/// Abschnitt `d` einer Straße ab `start` (Füße) in Richtung `dir`.
pub fn slice(start: [i32; 3], dir: [i32; 2], d: i32, w: i32, h: i32, rails: bool) -> Slice {
    let c = [start[0] + dir[0] * d, start[2] + dir[1] * d];
    let perp = [-dir[1], dir[0]];
    let diagonal = dir[0] != 0 && dir[1] != 0;
    let (lo, hi) = (-(w - 1) / 2, w / 2);
    let y0 = start[1];
    let cols = |k: i32| {
        let mut v = vec![[c[0] + perp[0] * k, c[1] + perp[1] * k]];
        if diagonal {
            // Schräg: dazu das Feld daneben, sonst berühren sich die Felder nur an den Ecken.
            v.push([c[0] + dir[0] + perp[0] * k, c[1] + perp[1] * k]);
        }
        v
    };
    let mut s = Slice::default();
    for k in lo..=hi {
        for [x, z] in cols(k) {
            s.floor.push([x, y0 - 1, z]);
            for y in y0..y0 + h {
                s.clear.push([x, y, z]);
            }
        }
    }
    if rails {
        for k in [lo - 1, hi + 1] {
            for [x, z] in cols(k) {
                // Die Planke steht auf dem Boden (der reicht unter ihr durch).
                s.rail_floor.push([x, y0 - 1, z]);
                s.rails.push([x, y0, z]);
                for y in y0 + 1..y0 + h {
                    s.clear.push([x, y, z]);
                }
            }
        }
    }
    s
}

fn center_of(job: &HighwayJob, d: i32) -> [i32; 3] {
    [job.start[0] + job.dir[0] * d, job.start[1], job.start[2] + job.dir[1] * d]
}

pub fn work(host: &mut dyn ClientHost, state: &mut State, v: &View) {
    load_custom(state);
    let Some(mut job) = state.miner.highway.take() else {
        stop(host, state, "Highway Builder stopped");
        return;
    };
    state.miner.farm_note = Some(format!("{} blocks of highway", job.built));
    highway_tick(host, state, v, &mut job);
    if state.miner.active && state.miner.highway.is_none() {
        state.miner.highway = Some(job);
    }
}

pub fn menu(host: &mut dyn ClientHost, state: &mut State) -> bool {
    let Some(stash) = state.miner.highway.as_mut().and_then(|j| j.stash.as_mut()).filter(|s| s.in_menu()) else {
        return false;
    };
    stash.menu(host);
    true
}

fn highway_tick(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut HighwayJob) {
    job.ticks = job.ticks.wrapping_add(1);
    state.tool_lock = false;
    let now = job.ticks;
    job.skip.retain(|_, until| *until > now);
    if job.wait > 0 && job.task.is_none() {
        job.wait -= 1;
        keys(host, &mut state.miner, false, false, false);
        return;
    }
    // Kiste in Arbeit.
    if let Some(mut stash) = job.stash.take() {
        match stash.tick(host, state, v) {
            kit::Flow::Busy => job.stash = Some(stash),
            kit::Flow::Done(n) => say(host, format!("Highway Builder: took {n} items out of a shulker box")),
            kit::Flow::Fail(why) => {
                job.retry_box = job.ticks.wrapping_add(1200);
                say(host, format!("Highway Builder: {why}"));
            }
        }
        return;
    }
    if let Supply::Echest(spot) = job.supply {
        echest_tick(host, state, v, job, spot);
        return;
    }
    let length = state.cfg.get_f64(HW_LENGTH, 0.0).round() as i32;
    if length > 0 && job.at >= length {
        stop(host, state, &format!("Highway Builder: done, {length} blocks built"));
        return;
    }
    if job.ticks % 40 == 0 && !pickaxe_ok(host, state) {
        return;
    }
    let mat = mat_test(job.material);
    if job.task.is_none() && kit::count(&*host, &mat) == 0 {
        restock(host, state, v, job);
        return;
    }

    // Zurück auf die Straße (nach einer Flucht, weggeschoben …).
    let here = center_of(job, job.at);
    let lean_cell = center_of(job, job.at + 1);
    // Auf dem Weg zum nächsten Abschnitt steht er schon in dessen Feld: auch das ist die Straße.
    if v.feet != here && v.feet != lean_cell && job.leaning.is_none() {
        let close = (v.feet[0] - here[0]).abs() <= 1 && (v.feet[2] - here[2]).abs() <= 1 && (v.feet[1] - here[1]).abs() <= 1;
        if close {
            job.path = vec![here];
        } else if job.path.is_empty() {
            let h: &dyn Host = &*host;
            job.path = find_path(h, v.level, v.feet, here, 24, Want::Home(here), false).unwrap_or_default();
            if job.path.is_empty() {
                stop(host, state, "Highway Builder stopped: can't get back onto the highway");
                return;
            }
        }
        if let Some(&next) = job.path.first() {
            match step_then(host, state, v, next, job.path.get(1).copied()) {
                Step::Arrived => {
                    job.path.remove(0);
                }
                Step::Blocked(_) => job.path.clear(),
                Step::Working => {}
            }
        }
        return;
    }
    job.path.clear();

    // Die Aufgabe in Arbeit.
    if let Some((task, since)) = job.task {
        if job.ticks.wrapping_sub(since) > TASK_TIMEOUT {
            let p = match task {
                Task::Seal(p) | Task::Mine(p) | Task::Place(p) => p,
            };
            job.skip.insert(p, job.ticks.wrapping_add(200));
            job.task = None;
            job.stuck += 1;
            if job.stuck > 6 {
                stop(host, state, "Highway Builder stopped: a block won't go away (or can't be placed), take over");
            }
            return;
        }
        if do_task(host, state, v, job, task) {
            job.task = None;
            job.stuck = 0;
        }
        return;
    }

    let w = width(state);
    let hgt = height(state);
    let rails = state.cfg.get_bool(HW_RAILS, true);
    let replace = state.cfg.get_bool(HW_REPLACE, true);
    let material_id = mat_block(job.material);
    let material = material_id.as_str();
    // Die Ecken unter den Leitplanken (sieht man später nicht) nur, wenn eingeschaltet.
    let corners = state.cfg.get_bool(HW_CORNERS, false);
    let mut next_done = true;
    let mut found: Option<Task> = None;
    {
        let h: &dyn Host = &*host;
        'slices: for d in job.at..=job.at + 2 {
            let mut s = slice(job.start, job.dir, d, w, hgt, rails);
            if !corners {
                s.rail_floor.clear();
            }
            // Den Boden unter den eigenen Füßen nicht austauschen (er fiele hinein).
            let tasks = tasks_for(h, v, &s, material, replace && d > job.at);
            if d == job.at + 1 && tasks.iter().any(|t| essential(&s, t)) {
                next_done = false;
            }
            for t in tasks {
                let p = match t {
                    Task::Seal(p) | Task::Mine(p) | Task::Place(p) => p,
                };
                if dist(center(p), v.eye) <= 4.6 && !job.skip.contains_key(&p) {
                    found = Some(t);
                    break 'slices;
                }
            }
            // Erst den nächsten Abschnitt ganz fertig, bevor er weiter vorne arbeitet.
            if d > job.at && !next_done {
                break;
            }
        }
    }
    if let Some(t) = found {
        if let Task::Mine(p) = t {
            let h: &dyn Host = &*host;
            if block_id(h, v.level, p).as_ref() == "minecraft:bedrock" {
                stop(host, state, "Highway Builder stopped: bedrock in the way");
                return;
            }
        }
        job.task = Some((t, job.ticks));
        return;
    }
    // Nichts mehr von hier zu erreichen, der nächste Abschnitt aber nicht fertig: auf einem Bodenblock
    // neben dem fehlenden Block an dessen Kante schleichen und sich hinüberlehnen (wie ein Spieler beim
    // Brückenbau), so dass die Seite, an die er kommt, zu sehen ist; dann noch einmal.
    if !next_done {
        if job.leaning.is_none() && job.leans < 6 {
            let h: &dyn Host = &*host;
            let mut s1 = slice(job.start, job.dir, job.at + 1, w, hgt, rails);
            if !corners {
                s1.rail_floor.clear();
            }
            let spot = tasks_for(h, v, &s1, material, replace).into_iter().filter(|t| essential(&s1, t)).find_map(|t| {
                let Task::Place(p) = t else { return None };
                FLAT.iter().find_map(|d| {
                    let n = [p[0] - d[0], p[1], p[2] - d[2]];
                    let stand = add(n, [0, 1, 0]);
                    let ok = n[1] == job.start[1] - 1
                        && cell(h, v.level, n) == Cell::Solid
                        && cell(h, v.level, stand) == Cell::Open
                        && cell(h, v.level, add(stand, [0, 1, 0])) == Cell::Open;
                    ok.then(|| [f64::from(n[0]) + 0.5 + f64::from(d[0]) * 0.78, f64::from(n[2]) + 0.5 + f64::from(d[2]) * 0.78])
                })
            });
            if let Some(spot) = spot {
                job.leaning = Some(spot);
                job.leans += 1;
                job.skip.clear();
            }
        }
        if let Some(spot) = job.leaning {
            let off = [spot[0] - v.pos[0], spot[1] - v.pos[2]];
            if off[0].abs() + off[1].abs() > 0.1 && job.stuck < 60 {
                job.stuck += 1;
                let walk = walk_keys(v.rot[0], off);
                move_keys(host, &mut state.miner, false, walk, false);
                let _ = host.set_mapping_down("key.sneak", true);
                return;
            }
            keys(host, &mut state.miner, false, false, false);
            let _ = host.set_mapping_down("key.sneak", true);
            // Dort gewesen: das nächste Mal (nach den Versuchen von hier) eine andere Stelle.
            if job.skip.len() >= 2 || job.stuck > 120 {
                job.leaning = None;
                job.stuck = 0;
            }
        }
    }
    if !next_done {
        job.stuck += 1;
        keys(host, &mut state.miner, false, false, false);
        if job.stuck > 200 {
            let which = job.skip.keys().next().map_or(String::new(), |p| format!(" ({} {} {})", p[0], p[1], p[2]));
            stop(host, state, &format!("Highway Builder stopped: can't reach or place the next part{which}, take over"));
        }
        return;
    }
    // Nächster Abschnitt fertig: einen Schritt vor.
    if job.leaning.take().is_some() {
        let _ = host.set_mapping_down("key.sneak", false);
    }
    let next = center_of(job, job.at + 1);
    let r = step(host, state, v, next);
    match r {
        Step::Arrived => {
            job.at += 1;
            job.built += 1;
            job.stuck = 0;
            job.leans = 0;
            if job.built % 100 == 0 {
                say(host, format!("Highway Builder: {} blocks built", job.built));
            }
        }
        Step::Blocked(why) => {
            job.stuck += 1;
            if job.stuck > 40 {
                stop(host, state, why.message().replace("Legit Mine", "Highway Builder").as_str());
            }
        }
        Step::Working => {}
    }
}

/// Die offenen Aufgaben eines Abschnitts, in der Reihenfolge: Lava zu, freiräumen, Boden und Planke.
fn tasks_for(h: &dyn Host, v: &View, s: &Slice, material: &str, replace: bool) -> Vec<Task> {
    let mut out = Vec::new();
    let inside = |p: &[i32; 3]| s.clear.contains(p) || s.floor.contains(p) || s.rails.contains(p) || s.rail_floor.contains(p);
    // Lava rund um den Abschnitt (Wände, Decke, unter dem Boden) und darin.
    for p in s.clear.iter().chain(s.floor.iter()).chain(s.rails.iter()) {
        for d in SIDES {
            let n = add(*p, d);
            if cell(h, v.level, n) == Cell::Lava && !out.contains(&Task::Seal(n)) && (!inside(&n) || !s.clear.contains(&n)) {
                out.push(Task::Seal(n));
            }
        }
        if s.clear.contains(p) && cell(h, v.level, *p) == Cell::Lava && !out.contains(&Task::Seal(*p)) {
            out.push(Task::Seal(*p));
        }
    }
    for p in &s.clear {
        if cell(h, v.level, *p) == Cell::Solid {
            out.push(Task::Mine(*p));
        }
    }
    // Erst alles Fremde abbauen (die Planke vor ihrem Eckblock darunter: sonst ist die Ecke rundum
    // eingeschlossen und nicht zu treffen), dann setzen (Boden und Ecke vor der Planke darüber).
    if replace {
        for p in s.rails.iter().chain(s.floor.iter()).chain(s.rail_floor.iter()) {
            if cell(h, v.level, *p) == Cell::Solid && block_id(h, v.level, *p).as_ref() != material {
                out.push(Task::Mine(*p));
            }
        }
    }
    for p in s.floor.iter().chain(s.rail_floor.iter()).chain(s.rails.iter()) {
        if matches!(cell(h, v.level, *p), Cell::Open | Cell::Lava) {
            out.push(Task::Place(*p));
        }
    }
    out
}

/// Muss diese Aufgabe fertig sein, bevor er weitergeht? Planken und ihr Boden nicht (die kommen,
/// wenn sie zu erreichen sind).
fn essential(s: &Slice, t: &Task) -> bool {
    match t {
        Task::Place(p) | Task::Mine(p) => !s.rails.contains(p) && !s.rail_floor.contains(p),
        Task::Seal(_) => true,
    }
}

/// Eine Aufgabe einen Tick weiter; `true`: erledigt.
fn do_task(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut HighwayJob, task: Task) -> bool {
    let h: &dyn Host = &*host;
    match task {
        Task::Mine(p) => {
            if cell(h, v.level, p) != Cell::Solid {
                keys(host, &mut state.miner, false, false, false);
                return true;
            }
            let _ = kit::hold(host, &|id| id.ends_with("_pickaxe"));
            if !kit::mine(host, state, v, p) {
                // Von hier ist kein Punkt des Blocks zu treffen (z. B. rundum eingeschlossen): eine
                // Weile auslassen, sonst wählt er ihn sofort wieder und steht für immer still.
                job.skip.insert(p, job.ticks.wrapping_add(100));
                keys(host, &mut state.miner, false, false, false);
                return true;
            }
            if job.leaning.is_some() {
                // An der Kante: geduckt bleiben.
                let _ = host.set_mapping_down("key.sneak", true);
            }
            false
        }
        Task::Seal(p) | Task::Place(p) => {
            if cell(h, v.level, p) == Cell::Solid {
                let _ = host.set_mapping_down("key.sneak", false);
                return true;
            }
            let mat = mat_test(job.material);
            match kit::hold(host, &mat) {
                Hold::Held => {}
                Hold::Wait => {
                    job.wait = 3;
                    return false;
                }
                Hold::Missing => return true,
            }
            match kit::place(host, state, v, p, &mut job.wait) {
                Place::Done => true,
                Place::Busy => false,
                // Von hier nicht: eine Weile auslassen.
                Place::Unreachable => {
                    job.skip.insert(p, job.ticks.wrapping_add(100));
                    true
                }
            }
        }
    }
}

/// Eine brauchbare Spitzhacke da? Sonst Auto Mend bitten oder anhalten.
fn pickaxe_ok(host: &mut dyn ClientHost, state: &mut State) -> bool {
    let h: &dyn Host = &*host;
    let picks: Vec<(u32, u32)> = kit::slots(&*host)
        .iter()
        .filter(|s| s.slot <= 35 && s.id.ends_with("_pickaxe"))
        .filter_map(|s| h.max_damage(s.stack.item()).map(|max| (max.saturating_sub(s.stack.damage()), max)))
        .collect();
    if picks.iter().any(|(left, _)| *left > 20) {
        return true;
    }
    if state.cfg.get_bool(crate::mend::MEND_ON, true) && kit::count(&*host, &|id| id == "minecraft:experience_bottle") > 0 {
        state.mend.request = true;
        return false;
    }
    stop(host, state, "Highway Builder stopped: pickaxe almost broken (no spare, no bottles o' enchanting)");
    false
}

/// Kein Material mehr: aus einer Kiste holen, Endertruhen abbauen, oder anhalten.
fn restock(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut HighwayJob) {
    keys(host, &mut state.miner, false, false, false);
    let mat = mat_test(job.material);
    let obsidian = job.material == 0;
    let shulkers = state.cfg.get_bool(HW_SHULKERS, true) && job.ticks >= job.retry_box;
    let echest = obsidian && state.cfg.get_bool(HW_ECHEST, true);
    let spot = {
        let h: &dyn Host = &*host;
        let ahead = slice(job.start, job.dir, job.at + 1, width(state), height(state), state.cfg.get_bool(HW_RAILS, true));
        kit::box_spot(h, v, &|c| ahead.clear.contains(&c))
    };
    let Some(spot) = spot else {
        stop(host, state, "Highway Builder stopped: out of material and no room to unpack");
        return;
    };
    if shulkers {
        let goal = kit::Goal::Withdraw(mat, 1);
        if let Some(slot) = kit::pick_box(&*host, goal) {
            job.stash = Some(kit::Stash::new(goal, slot, spot));
            say(host, format!("Highway Builder: out of {}, unpacking a shulker box", mat_name(job.material)));
            return;
        }
    }
    if echest && kit::count(&*host, &is_echest) > 0 && non_silk_pickaxe(&*host).is_some() {
        job.supply = Supply::Echest(spot);
        job.supply_ticks = 0;
        job.echest_mined = 0;
        job.chest_down = false;
        job.settle = 0;
        say(host, "Highway Builder: out of obsidian, farming ender chests".to_owned());
        return;
    }
    if echest && shulkers {
        let goal = kit::Goal::Withdraw(is_echest, 1);
        if let Some(slot) = kit::pick_box(&*host, goal) {
            job.stash = Some(kit::Stash::new(goal, slot, spot));
            say(host, "Highway Builder: unpacking ender chests from a shulker box".to_owned());
            return;
        }
    }
    stop(host, state, &format!("Highway Builder stopped: out of {}", mat_name(job.material)));
}

/// Eine Spitzhacke ohne Behutsamkeit (sonst gibt die Endertruhe kein Obsidian).
fn non_silk_pickaxe(client: &dyn ClientHost) -> Option<u32> {
    let h: &dyn Host = client;
    kit::slots(client)
        .into_iter()
        .filter(|s| s.slot <= 35 && s.id.ends_with("_pickaxe") && !kit::has_enchant(h, &s.stack, "minecraft:silk_touch"))
        .filter(|s| h.max_damage(s.stack.item()).is_some_and(|max| max.saturating_sub(s.stack.damage()) > 10))
        .max_by_key(|s| s.id.contains("netherite") as u8 * 2 + s.id.contains("diamond") as u8)
        .map(|s| s.slot)
}

/// Endertruhen hinstellen und abbauen, bis das Inventar fast voll ist oder keine mehr da sind.
fn echest_tick(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut HighwayJob, spot: [i32; 3]) {
    job.supply_ticks += 1;
    let h: &dyn Host = &*host;
    let here = block_id(h, v.level, spot);
    let enough = kit::free(&*host) <= 1 || kit::count(&*host, &MATERIAL_TESTS[0]) >= 64 * 6;
    let none_left = kit::count(&*host, &is_echest) == 0;
    if here.as_ref() != ECHEST && job.chest_down {
        job.chest_down = false;
        job.echest_mined += 1;
        // Die Truhe ist weg: sofort loslassen. Sonst schlägt der nächste Tick in den Boden
        // darunter (Netherrack bricht mit einer schnellen Spitzhacke sofort), und die nächste
        // Truhe hat keinen Platz mehr (im Test passiert: Loch im Boden, „no room“).
        keys(host, &mut state.miner, false, false, false);
    }
    if here.as_ref() != ECHEST && (enough || none_left || job.supply_ticks > 20 * 60 * 5) {
        // Fertig (die Drops der letzten liegen gleich neben ihm).
        if job.settle < 25 {
            job.settle += 1;
            keys(host, &mut state.miner, false, false, false);
            return;
        }
        state.tool_lock = false;
        job.supply = Supply::None;
        job.wait = 0;
        say(host, format!("Highway Builder: farmed {} ender chests", job.echest_mined));
        return;
    }
    if here.as_ref() == ECHEST {
        // Abbauen, mit der Spitzhacke ohne Behutsamkeit (Auto Tool darf nicht wechseln).
        let Some(slot) = non_silk_pickaxe(&*host) else {
            job.supply = Supply::None;
            return;
        };
        state.tool_lock = true;
        job.chest_down = true;
        if kit::hold_slot(host, slot) != Hold::Held {
            return;
        }
        let _ = host.set_mapping_down("key.sneak", false);
        if !kit::mine(host, state, v, spot) {
            job.supply = Supply::None;
            state.tool_lock = false;
        }
        job.wait = 0;
        return;
    }
    // Nächste hinstellen.
    state.tool_lock = false;
    keys(host, &mut state.miner, false, false, false);
    match kit::hold(host, &is_echest) {
        Hold::Held => {}
        Hold::Wait => return,
        Hold::Missing => {
            job.supply = Supply::None;
            return;
        }
    }
    if kit::place_on_floor(host, state, v, spot, &mut job.wait) == Place::Unreachable {
        job.supply = Supply::None;
        say(host, "Highway Builder: no room for the ender chest".to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_directions_from_the_view() {
        assert_eq!(dir8(0.0), [0, 1]);
        assert_eq!(dir8(90.0), [-1, 0]);
        assert_eq!(dir8(-90.0), [1, 0]);
        assert_eq!(dir8(180.0), [0, -1]);
        assert_eq!(dir8(-135.0), [1, -1]);
        assert_eq!(dir8(44.0), [-1, 1]);
    }

    #[test]
    fn a_straight_slice_has_floor_rails_and_room() {
        let s = slice([0, 64, 0], [0, 1], 2, 3, 3, true);
        assert_eq!(s.floor, vec![[1, 63, 2], [0, 63, 2], [-1, 63, 2]]);
        assert_eq!(s.rail_floor, vec![[2, 63, 2], [-2, 63, 2]]);
        assert_eq!(s.rails, vec![[2, 64, 2], [-2, 64, 2]]);
        // 3 breit × 3 hoch, dazu über jeder Planke 2.
        assert_eq!(s.clear.len(), 9 + 4);
        assert!(s.clear.contains(&[0, 66, 2]));
        assert!(!s.clear.contains(&[0, 67, 2]));
    }

    #[test]
    fn a_diagonal_highway_has_no_corner_gaps() {
        let w = 1;
        let mut floor = Vec::new();
        for d in 0..4 {
            floor.extend(slice([0, 64, 0], [1, 1], d, w, 2, false).floor);
        }
        // Jedes Feld hat einen Nachbarn an einer Seite (nicht nur an der Ecke).
        for p in &floor {
            let side = floor.iter().any(|q| (q[0] - p[0]).abs() + (q[2] - p[2]).abs() == 1);
            assert!(side, "{p:?}");
        }
    }
}
