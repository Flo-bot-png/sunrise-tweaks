//! Clear Area: baut einen gewählten Quader ab, Schicht für Schicht von oben nach unten.
//!
//! - **Auswahl:** zwei Ecken, `.sel 1` und `.sel 2` im Chat (oder die Tasten, oder die Knöpfe im
//!   Menü): der Block, auf den man schaut (auch weit weg, bis 64 Blöcke), sonst die eigene Position.
//!   Der Bereich ist als Rahmen in der Welt zu sehen.
//! - **Abbauen:** mit den Teilen von Legit Mine (Wegsuche, Laufen, Kopfdrehung, Monster, Essen,
//!   Spitzhacke). Von seinem Platz aus baut er alles ab, was er sieht und erreicht, die höchsten
//!   Blöcke zuerst; dann geht er neben einen der obersten Blöcke, die noch stehen. Für den Weg gräbt
//!   er nur innerhalb des Bereichs.
//! - **Bleibt stehen:** Bedrock und alles Unzerstörbare, Flüssigkeiten, Blöcke neben Lava, und Blöcke,
//!   die er nicht erreicht. Den Block unter seinen Füßen holt er von daneben.

use std::collections::{HashMap, HashSet};
use crate::compat::ClipCompat;

use super::*;

/// Die Ecken („x y z“) und die Dimension, in der sie gesetzt wurden.
pub const CLEAR_P1: &str = "clear.p1";
pub const CLEAR_P2: &str = "clear.p2";
const CLEAR_P1_DIM: &str = "clear.p1.dim";
const CLEAR_P2_DIM: &str = "clear.p2.dim";
/// Den Rahmen um den Bereich zeichnen.
pub const CLEAR_SHOW: &str = "clear.show_frame";

/// Größter Bereich (Blöcke) und größte Seitenlänge (waagerecht).
const MAX_VOLUME: i64 = 250_000;
const MAX_SIDE: i32 = 160;
/// So weit (Blöcke) darf man beim Start höchstens vom Bereich weg sein.
const MAX_START_DIST: i32 = 48;
/// So viele Felder liest die Suche nach Blöcken pro Tick.
const SCAN_PER_TICK: i64 = 4_096;
/// So oft sucht er am Ende den Bereich neu ab (nachgerutschter Kies, eigene Säulen), bevor er aufhört.
const MAX_RESCANS: u32 = 12;
/// So lange darf ein Block dauern (Ticks), bevor er ihn stehen lässt.
const BLOCK_TIMEOUT: u32 = 400;
/// So oft darf der Weg zu einem Block scheitern, bevor er ihn stehen lässt.
const MAX_FAILS: u8 = 2;
/// So viele Wegsuchen hintereinander dürfen scheitern, bevor er aufgibt.
const MAX_PLAN_FAILS: u32 = 16;
/// So lange (Ticks) ohne einen abgebauten Block: dann hält er an (3 Minuten).
const NO_PROGRESS: u32 = 3600;
/// So weit reicht `.sel` (Blöcke).
const SELECT_RANGE: f64 = 64.0;

/// Farben (ARGB): Rahmen, Ecke 1, Ecke 2, der Block in Arbeit.
const BOX_COLOR: u32 = 0xFF4F_C3F7;
const CORNER1_COLOR: u32 = 0xFF66_FF66;
const CORNER2_COLOR: u32 = 0xFFFF_9F40;
const TARGET_COLOR: u32 = 0xFFFF_E040;

/// Ersetzbares, das er nicht anfasst (alles andere Ersetzbare, also Gras, Blumen, Schnee, räumt er weg).
const KEEP: [&str; 10] = [
    "minecraft:air",
    "minecraft:cave_air",
    "minecraft:void_air",
    "minecraft:water",
    "minecraft:bubble_column",
    "minecraft:light",
    "minecraft:structure_void",
    "minecraft:moving_piston",
    "minecraft:fire",
    "minecraft:soul_fire",
];

const USAGE: &str = "Clear Area: .sel 1 / .sel 2 (the block you look at), .sel 1 here, .sel 1 x y z, .sel (show), .sel reset, .clear (start/stop)";

// ------------------------------------------------------------------ Auswahl

/// Woher eine Ecke kommt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    /// Der Block, auf den man schaut (sonst die eigene Position).
    Look,
    /// Die eigene Position.
    Here,
    /// Genau dort.
    At([i32; 3]),
}

/// Was im Menü angeklickt wurde (wird im nächsten Tick erledigt, dort darf in den Chat geschrieben werden).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Request {
    Corner(u8),
    Reset,
    Toggle,
}

fn corner_key(which: u8) -> &'static str {
    if which == 1 { CLEAR_P1 } else { CLEAR_P2 }
}

fn dim_key(which: u8) -> &'static str {
    if which == 1 { CLEAR_P1_DIM } else { CLEAR_P2_DIM }
}

/// „x y z“ → Position.
pub fn parse_pos(text: &str) -> Option<[i32; 3]> {
    let v: Vec<i32> = text.split_whitespace().map(|t| t.parse().ok()).collect::<Option<_>>()?;
    match v.as_slice() {
        [x, y, z] => Some([*x, *y, *z]),
        _ => None,
    }
}

pub fn corner(state: &State, which: u8) -> Option<[i32; 3]> {
    state.cfg.get_str(corner_key(which)).and_then(parse_pos)
}

fn corner_dim(state: &State, which: u8) -> Option<&str> {
    state.cfg.get_str(dim_key(which)).filter(|d| !d.is_empty())
}

/// Liegt die Ecke in `dim` (oder ist eins von beiden unbekannt)?
fn corner_in(state: &State, which: u8, dim: Option<&str>) -> bool {
    match (corner_dim(state, which), dim) {
        (Some(c), Some(d)) => c == d,
        _ => true,
    }
}

/// Kleinste und größte Ecke des Quaders zwischen `a` und `b`.
pub fn bounds(a: [i32; 3], b: [i32; 3]) -> ([i32; 3], [i32; 3]) {
    ([a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])], [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])])
}

pub fn size(min: [i32; 3], max: [i32; 3]) -> [i32; 3] {
    [max[0] - min[0] + 1, max[1] - min[1] + 1, max[2] - min[2] + 1]
}

pub fn volume(min: [i32; 3], max: [i32; 3]) -> i64 {
    size(min, max).iter().map(|s| i64::from(*s)).product()
}

/// Der Bereich, wenn beide Ecken gesetzt sind (und in `dim` liegen, wenn angegeben).
pub fn selection(state: &State, dim: Option<&str>) -> Option<([i32; 3], [i32; 3])> {
    let (a, b) = (corner(state, 1)?, corner(state, 2)?);
    (corner_in(state, 1, dim) && corner_in(state, 2, dim)).then(|| bounds(a, b))
}

/// So weit (größte Achse) ist `p` vom Quader weg; 0 = drin.
pub fn box_distance(p: [i32; 3], min: [i32; 3], max: [i32; 3]) -> i32 {
    (0..3).map(|i| (min[i] - p[i]).max(p[i] - max[i]).max(0)).max().unwrap_or(0)
}

/// Für das Menü: „x y z“ oder „not set“.
pub fn corner_text(state: &State, which: u8) -> String {
    corner(state, which).map_or_else(|| "not set".to_owned(), |p| format!("{} {} {}", p[0], p[1], p[2]))
}

/// Für das Menü: die Größe des Bereichs („12x5x8“) oder „-“.
pub fn size_text(state: &State) -> String {
    match selection(state, None) {
        Some((a, b)) => {
            let s = size(a, b);
            format!("{}x{}x{}", s[0], s[1], s[2])
        }
        None => "-".to_owned(),
    }
}

/// Der Name der Dimension, in der man gerade ist.
pub fn current_dim(client: &dyn ClientHost) -> Option<String> {
    let h: &dyn Host = client;
    client.local_player()?.level(h)?.dimension().id(h).map(str::to_owned)
}

/// Der Block, auf den man schaut: was das Fadenkreuz zeigt, sonst bis 64 Blöcke weit (ohne Gras und
/// Flüssigkeiten). `None`: nichts in Sicht.
pub(crate) fn looked_at(client: &dyn ClientHost) -> Option<[i32; 3]> {
    if let Some(CrosshairTarget::Block { pos, .. }) = client.crosshair_target() {
        return Some([pos.x, pos.y, pos.z]);
    }
    let h: &dyn Host = client;
    let player = client.local_player()?;
    let level = player.level(h)?;
    let eye = player.entity().eye_position(h)?;
    let rot = player.entity().rotation(h)?;
    let d = crate::look_dir(rot[0], rot[1]);
    let to = [eye[0] + d[0] * SELECT_RANGE, eye[1] + d[1] * SELECT_RANGE, eye[2] + d[2] * SELECT_RANGE];
    let hit = level.clip_old(h, eye, to, ClipBlock::Collider, ClipFluid::None)?;
    (!hit.miss).then_some(hit.block)
}

/// Eine Ecke setzen und im Chat melden (mit der Größe, wenn beide gesetzt sind).
pub fn select(host: &mut dyn ClientHost, state: &mut State, which: u8, how: Pick) {
    let client: &dyn ClientHost = &*host;
    let h: &dyn Host = client;
    let feet = client.local_player().and_then(|p| p.entity().block_position(h));
    let dim = current_dim(client).unwrap_or_default();
    let (pos, note) = match how {
        Pick::At(p) => (Some(p), ""),
        Pick::Here => (feet, " (your position)"),
        Pick::Look => match looked_at(client) {
            Some(p) => (Some(p), ""),
            None => (feet, " (nothing in sight: your position)"),
        },
    };
    let Some(p) = pos else {
        return;
    };
    state.cfg.set(h, corner_key(which), format!("{} {} {}", p[0], p[1], p[2]));
    state.cfg.set(h, dim_key(which), dim.clone());
    let mut line = format!("Clear Area: corner {which} at {} {} {}{note}", p[0], p[1], p[2]);
    if let Some((a, b)) = selection(state, Some(&dim)) {
        let s = size(a, b);
        line.push_str(&format!(", area {}x{}x{} ({} blocks)", s[0], s[1], s[2], volume(a, b)));
    } else if corner(state, 3 - which).is_none() {
        line.push_str(&format!(" - now the other corner: .sel {}", 3 - which));
    }
    say(host, line);
}

/// Die Auswahl vergessen.
pub fn reset(host: &mut dyn ClientHost, state: &mut State) {
    for which in [1, 2] {
        state.cfg.set(&*host, corner_key(which), String::new());
        state.cfg.set(&*host, dim_key(which), String::new());
    }
    say(host, "Clear Area: selection removed".to_owned());
}

/// Was gerade gewählt ist, im Chat.
fn show(host: &mut dyn ClientHost, state: &State) {
    let text = |p: Option<[i32; 3]>| p.map_or_else(|| "not set".to_owned(), |p| format!("{} {} {}", p[0], p[1], p[2]));
    let line = match (corner(state, 1), corner(state, 2)) {
        (None, None) => "Clear Area: nothing selected. Look at one corner and type .sel 1, then at the other corner and .sel 2".to_owned(),
        (a, b) => {
            let mut line = format!("Clear Area: corner 1 {}, corner 2 {}", text(a), text(b));
            if let Some((lo, hi)) = selection(state, None) {
                let s = size(lo, hi);
                line.push_str(&format!(", area {}x{}x{} ({} blocks)", s[0], s[1], s[2], volume(lo, hi)));
            }
            line
        }
    };
    say(host, line);
}

/// Was im Menü angeklickt wurde.
pub fn request(host: &mut dyn ClientHost, state: &mut State, req: Request) {
    match req {
        Request::Corner(which) => select(host, state, which, Pick::Look),
        Request::Reset => reset(host, state),
        Request::Toggle => toggle(host, state),
    }
}

/// Chat-Befehle (werden nicht gesendet). `true`: es war einer davon.
pub fn chat(host: &mut dyn ClientHost, state: &mut State, text: &str) -> bool {
    let mut words = text.split_whitespace();
    let Some(cmd) = words.next() else {
        return false;
    };
    let args: Vec<&str> = words.collect();
    match cmd {
        ".sel" => match args.as_slice() {
            [] => show(host, state),
            ["reset" | "clear" | "none" | "off"] => reset(host, state),
            ["1", rest @ ..] => corner_command(host, state, 1, rest),
            ["2", rest @ ..] => corner_command(host, state, 2, rest),
            _ => say(host, USAGE.to_owned()),
        },
        ".pos1" => corner_command(host, state, 1, &args),
        ".pos2" => corner_command(host, state, 2, &args),
        ".clear" => match args.as_slice() {
            [] => toggle(host, state),
            ["start"] if !active(state) => start(host, state),
            ["stop"] => {
                if active(state) {
                    stop(host, state, "Clear Area stopped");
                    state.miner.guard = false;
                }
            }
            ["start"] => {}
            _ => say(host, USAGE.to_owned()),
        },
        _ => return false,
    }
    true
}

fn corner_command(host: &mut dyn ClientHost, state: &mut State, which: u8, args: &[&str]) {
    match args {
        [] => select(host, state, which, Pick::Look),
        ["here"] => select(host, state, which, Pick::Here),
        [x, y, z] => match parse_pos(&format!("{x} {y} {z}")) {
            Some(p) => select(host, state, which, Pick::At(p)),
            None => say(host, USAGE.to_owned()),
        },
        _ => say(host, USAGE.to_owned()),
    }
}

// ------------------------------------------------------------------ An und aus

pub fn active(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Clear { .. })
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State) {
    if active(state) {
        stop(host, state, "Clear Area stopped");
        state.miner.guard = false;
    } else {
        start(host, state);
    }
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    if super::too_hurt_to_start(host, state, "Clear Area") {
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
    let dim = current_dim(client);
    let Some((mut min, mut max)) = selection(state, None) else {
        say(host, "Clear Area: select an area first: look at one corner and type .sel 1, then at the other corner and .sel 2".to_owned());
        return;
    };
    if selection(state, dim.as_deref()).is_none() {
        say(host, "Clear Area: the selected area is in another dimension".to_owned());
        return;
    }
    // Nur innerhalb der Welthöhe (darüber und darunter gibt es nichts abzubauen).
    if let Some((low, height)) = player.level(h).and_then(|l| l.height(h)) {
        min[1] = min[1].max(low);
        max[1] = max[1].min(low + height - 1);
        if min[1] > max[1] {
            say(host, "Clear Area: the selected area is outside the world height".to_owned());
            return;
        }
    }
    let s = size(min, max);
    if volume(min, max) > MAX_VOLUME || s[0] > MAX_SIDE || s[2] > MAX_SIDE {
        let line = format!(
            "Clear Area: the area is too big ({}x{}x{}; at most {MAX_VOLUME} blocks and {MAX_SIDE} wide)",
            s[0], s[1], s[2]
        );
        say(host, line);
        return;
    }
    let away = box_distance(feet, min, max);
    if away > MAX_START_DIST {
        say(host, format!("Clear Area: walk closer to the area first ({away} blocks away)"));
        return;
    }
    if state.miner.active {
        stop(host, state, "Legit Mine stopped");
    }
    state.miner = Miner {
        active: true,
        dir: horizontal_dir(rot[0]),
        want_dir: horizontal_dir(rot[0]),
        tunnel_y: feet[1],
        jitter_seed: state.miner.jitter_seed,
        ..Miner::default()
    };
    state.miner.mode = Mode::Clear { path: Vec::new() };
    state.miner.clear = Some(ClearJob::new(min, max));
    let turned_on = turn_on_helpers(&*host, state);
    let mut line = format!("Clear Area started: {}x{}x{}, top layer first", s[0], s[1], s[2]);
    if !turned_on.is_empty() {
        line.push_str(&format!(" ({} turned on)", turned_on.join(" and ")));
    }
    say(host, line);
}

// ------------------------------------------------------------------ Der Auftrag

/// Was Clear Area über seinen Bereich weiß.
pub struct ClearJob {
    pub min: [i32; 3],
    pub max: [i32; 3],
    /// Die Blöcke, die (nach der letzten Suche) noch stehen; abgebaute werden gestrichen.
    todo: HashSet<[i32; 3]>,
    /// Die Suche nach Blöcken im Bereich, die gerade läuft.
    scan: Option<Scan>,
    rescans: u32,
    /// Blöcke, die er stehen lässt (Lava daneben, dauert zu lange, nicht erreichbar).
    skipped: HashSet<[i32; 3]>,
    /// Gescheiterte Wege je Block.
    fails: HashMap<[i32; 3], u8>,
    /// Gescheiterte Wegsuchen hintereinander.
    plan_fails: u32,
    /// Der Block in Arbeit, wie lange schon, und wie lange das Fadenkreuz ihn schon verfehlt.
    pub target: Option<[i32; 3]>,
    target_ticks: u32,
    unseen_ticks: u32,
    /// Blöcke, die er von diesem Platz (`here`) aus nicht treffen konnte.
    not_here: Vec<[i32; 3]>,
    here: [i32; 3],
    /// Der Block, zu dem der aktuelle Weg führt.
    goal: Option<[i32; 3]>,
    /// Die oberste Schicht, die zuletzt gemeldet wurde.
    said_y: Option<i32>,
    pub cleared: u32,
    /// Wann (Tick) zuletzt ein Block weg war, und wie viele es da waren.
    progress_tick: u32,
    progress_count: u32,
    /// Bei der letzten Suche: Felder, die nicht geladen waren, und stehen gelassene Blöcke.
    unloaded: u32,
    leftover: usize,
    full_said: bool,
}

/// Die Suche nach Blöcken im Bereich, über Ticks verteilt (von oben nach unten).
#[derive(Default)]
struct Scan {
    next: i64,
    found: HashSet<[i32; 3]>,
    unloaded: u32,
}

impl ClearJob {
    fn new(min: [i32; 3], max: [i32; 3]) -> Self {
        ClearJob {
            min,
            max,
            todo: HashSet::new(),
            scan: Some(Scan::default()),
            rescans: 0,
            skipped: HashSet::new(),
            fails: HashMap::new(),
            plan_fails: 0,
            target: None,
            target_ticks: 0,
            unseen_ticks: 0,
            not_here: Vec::new(),
            here: [i32::MIN; 3],
            goal: None,
            said_y: None,
            cleared: 0,
            progress_tick: 0,
            progress_count: 0,
            unloaded: 0,
            leftover: 0,
            full_said: false,
        }
    }

    fn area(&self) -> ([i32; 3], [i32; 3]) {
        (self.min, self.max)
    }

    /// Ein Block ist weg: streichen und zählen.
    fn gone(&mut self, p: [i32; 3]) {
        self.todo.remove(&p);
        self.cleared += 1;
    }

    /// Den Block stehen lassen.
    fn skip(&mut self, p: [i32; 3]) {
        self.todo.remove(&p);
        self.skipped.insert(p);
    }

    /// Ein Weg zu `p` ist gescheitert; zu oft: stehen lassen.
    fn fail(&mut self, p: [i32; 3]) {
        let n = self.fails.entry(p).or_insert(0);
        *n += 1;
        if *n >= MAX_FAILS {
            self.skip(p);
        }
    }
}

/// Das `i`-te Feld der Suche: oberste Schicht zuerst, darin Reihe für Reihe.
pub fn scan_pos(min: [i32; 3], max: [i32; 3], i: i64) -> [i32; 3] {
    let s = size(min, max);
    let layer = i64::from(s[0]) * i64::from(s[2]);
    let r = i % layer;
    [min[0] + (r / i64::from(s[2])) as i32, max[1] - (i / layer) as i32, min[2] + (r % i64::from(s[2])) as i32]
}

/// Baut er diesen Blockzustand ab? Feste Blöcke, die zerstörbar sind, und Ersetzbares wie Gras,
/// Blumen und Schnee. Luft, Wasser, Lava und Bedrock nicht.
fn clearable_state(h: &dyn Host, s: BlockState) -> bool {
    let (kind, id) = info(h, s);
    match kind {
        Cell::Solid => hardness(h, s) >= 0.0,
        Cell::Open => !KEEP.contains(&id.as_ref()),
        _ => false,
    }
}

/// Ein Stück der Suche. `true`: fertig (dann steht in `todo`, was noch abzubauen ist).
fn scan_step(h: &dyn Host, level: LevelRef, job: &mut ClearJob) -> bool {
    let (min, max) = job.area();
    let Some(scan) = job.scan.as_mut() else {
        return true;
    };
    let total = volume(min, max);
    let end = (scan.next + SCAN_PER_TICK).min(total);
    for i in scan.next..end {
        let p = scan_pos(min, max, i);
        // Direkt beim Spiel fragen (nicht über den Zwischenspeicher, der sonst riesig würde).
        match level.block_state(h, p) {
            None => scan.unloaded += 1,
            Some(s) if clearable_state(h, s) => {
                scan.found.insert(p);
            }
            Some(_) => {}
        }
    }
    scan.next = end;
    if end < total {
        return false;
    }
    if let Some(scan) = job.scan.take() {
        job.finish_scan(scan.found, scan.unloaded);
    }
    true
}

impl ClearJob {
    /// Das Ergebnis einer Suche übernehmen: was steht und nicht übersprungen ist, kommt in `todo`.
    fn finish_scan(&mut self, found: HashSet<[i32; 3]>, unloaded: u32) {
        let skipped = &self.skipped;
        self.leftover = found.iter().filter(|p| skipped.contains(*p)).count();
        self.todo = found.into_iter().filter(|p| !skipped.contains(p)).collect();
        self.unloaded = unloaded;
    }
}

/// Die Schlussmeldung.
fn finish_text(job: &ClearJob) -> String {
    let mut extra = Vec::new();
    if job.leftover > 0 {
        extra.push(format!("{} blocks left (next to lava or out of reach)", job.leftover));
    }
    if job.unloaded > 0 {
        extra.push(format!("{} blocks not loaded", job.unloaded));
    }
    if extra.is_empty() { "Clear Area: done".to_owned() } else { format!("Clear Area: done, {}", extra.join(", ")) }
}

// ------------------------------------------------------------------ Die Welt

/// Was Clear Area über die Welt fragt: im Spiel über den Host (`Game`), in den Tests eine Karte.
trait Look {
    fn cell(&self, p: [i32; 3]) -> Cell;
    /// Steht an `p` etwas, das er abbaut? `None`: nicht geladen.
    fn clearable(&self, p: [i32; 3]) -> Option<bool>;
    /// Rutscht `p` nach, wenn darunter Platz wird (Kies, Sand)?
    fn falls(&self, p: [i32; 3]) -> bool;
    /// Ticks zum Abbauen (`None`: unzerstörbar), für die Wegsuche (im Spiel fragt sie selbst).
    #[cfg_attr(not(test), allow(dead_code))]
    fn ticks(&self, p: [i32; 3]) -> Option<u32>;
}

/// Die echte Welt (über den Zwischenspeicher der Wegsuche).
struct Game<'a> {
    h: &'a dyn Host,
    level: LevelRef,
}

impl Look for Game<'_> {
    fn cell(&self, p: [i32; 3]) -> Cell {
        cell(self.h, self.level, p)
    }
    fn clearable(&self, p: [i32; 3]) -> Option<bool> {
        state_at(self.h, self.level, p).map(|s| clearable_state(self.h, s))
    }
    fn falls(&self, p: [i32; 3]) -> bool {
        falls(self.h, self.level, p)
    }
    fn ticks(&self, p: [i32; 3]) -> Option<u32> {
        break_ticks(self.h, self.level, p)
    }
}

fn game(host: &dyn ClientHost, level: LevelRef) -> Game<'_> {
    Game { h: host, level }
}

/// Wo der Spieler steht: Feld der Füße, genaue Position, Augen.
#[derive(Clone, Copy, Debug)]
struct Spot {
    feet: [i32; 3],
    pos: [f64; 3],
    eye: [f64; 3],
}

impl Spot {
    fn of(v: &View) -> Self {
        Spot { feet: v.feet, pos: v.pos, eye: v.eye }
    }
}

fn is_clearable(w: &dyn Look, p: [i32; 3]) -> bool {
    w.clearable(p) == Some(true)
}

/// Grenzt Lava an `p` (dann bleibt er stehen, sonst flösse sie herein)?
fn lava_next(w: &dyn Look, p: [i32; 3]) -> bool {
    SIDES.iter().any(|d| w.cell(add(p, *d)) == Cell::Lava)
}

/// Grenzt `p` an ein offenes Feld (nur dann kann er es sehen)?
fn open_side(w: &dyn Look, p: [i32; 3]) -> bool {
    SIDES.iter().any(|d| w.cell(add(p, *d)) == Cell::Open)
}

/// Wohin er schaut, um `p` zu treffen: die Mitte einer freien Seite; bei Gras, Blumen und Schnee
/// (ersetzbar, also „offen“) knapp über dem Boden des Feldes, dort ist ihr Umriss.
fn aim_point(w: &dyn Look, eye: [f64; 3], p: [i32; 3]) -> Option<[f64; 3]> {
    let look = |q: [i32; 3]| w.cell(q);
    if w.cell(p) == Cell::Open {
        let point = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.1, f64::from(p[2]) + 0.5];
        return sight_by(&look, eye, point, p).then_some(point);
    }
    face_point_by(&look, p, eye)
}

/// Die Felder (x, z), über denen die Füße gerade stehen (die Hitbox ist 0,6 breit).
pub fn footprint(pos: [f64; 3]) -> Vec<[i32; 2]> {
    let mut cells = Vec::with_capacity(4);
    for dx in [-0.3, 0.3] {
        for dz in [-0.3, 0.3] {
            let c = [(pos[0] + dx).floor() as i32, (pos[2] + dz).floor() as i32];
            if !cells.contains(&c) {
                cells.push(c);
            }
        }
    }
    cells
}

/// Ohne Weltzugriff: darf `p` von hier aus weg? Nicht tiefer als einen Block unter den Füßen, nicht
/// das, worauf er steht, und nichts über dem Kopf, wenn darüber Kies oder Sand nachrutschen würde.
pub fn may_break(p: [i32; 3], feet: [i32; 3], under: &[[i32; 2]], sand_above: bool) -> bool {
    if p[1] < feet[1] - 1 {
        return false;
    }
    let over_me = under.contains(&[p[0], p[2]]);
    !(over_me && (p[1] == feet[1] - 1 || (p[1] >= feet[1] + 2 && sand_above)))
}

fn allowed(w: &dyn Look, at: &Spot, p: [i32; 3]) -> bool {
    let under = footprint(at.pos);
    let over_me = under.contains(&[p[0], p[2]]) && p[1] >= at.feet[1] + 2;
    may_break(p, at.feet, &under, over_me && w.falls(add(p, [0, 1, 0])))
}

/// Ordnung der Ziele in Reichweite: die höchsten zuerst, bei gleicher Höhe die nächsten.
pub fn target_order(cands: &mut [([i32; 3], f64)]) {
    cands.sort_by(|a, b| b.0[1].cmp(&a.0[1]).then(a.1.total_cmp(&b.1)));
}

/// Der nächste Block, den er von hier aus abbaut: im Bereich, in Reichweite und zu sehen.
fn pick_target(w: &dyn Look, at: &Spot, job: &ClearJob) -> Option<[i32; 3]> {
    let r = REACH.ceil() as i32 + 1;
    let mut cands: Vec<([i32; 3], f64)> = Vec::new();
    for dy in -1..=r {
        for dx in -r..=r {
            for dz in -r..=r {
                let p = [at.feet[0] + dx, at.feet[1] + dy, at.feet[2] + dz];
                if !in_box(p, job.area()) || job.skipped.contains(&p) || job.not_here.contains(&p) {
                    continue;
                }
                let d = dist(center(p), at.eye);
                if d > REACH || !is_clearable(w, p) || !open_side(w, p) {
                    continue;
                }
                cands.push((p, d));
            }
        }
    }
    target_order(&mut cands);
    cands
        .into_iter()
        .take(128)
        .find(|(p, _)| allowed(w, at, *p) && !lava_next(w, *p) && aim_point(w, at.eye, *p).is_some())
        .map(|(p, _)| p)
}

/// Blöcke in der Nähe, die nicht mehr da sind, aus der Liste streichen.
fn prune(w: &dyn Look, feet: [i32; 3], job: &mut ClearJob) {
    let r = 6;
    for dy in -r..=r {
        for dx in -r..=r {
            for dz in -r..=r {
                let p = [feet[0] + dx, feet[1] + dy, feet[2] + dz];
                if job.todo.contains(&p) && w.clearable(p) == Some(false) {
                    job.gone(p);
                }
            }
        }
    }
}

/// Die nächste Arbeitsstelle: neben einem Block der obersten zwei Schichten, die noch stehen (der
/// nächste zuerst, Blöcke mit gescheiterten Wegen zuletzt). Liefert den Block und die oberste Schicht.
fn next_goal(w: &dyn Look, feet: [i32; 3], job: &mut ClearJob) -> Option<([i32; 3], i32)> {
    loop {
        let top = job.todo.iter().map(|p| p[1]).max()?;
        let best = goal_choice(&job.todo, &job.fails, top, feet)?;
        match w.clearable(best) {
            // Nicht geladen: am Ende noch einmal.
            None => {
                job.todo.remove(&best);
            }
            Some(false) => job.gone(best),
            Some(true) if lava_next(w, best) => job.skip(best),
            Some(true) => return Some((best, top)),
        }
    }
}

/// Ohne Weltzugriff: welcher der obersten Blöcke als Nächstes (die zwei obersten Schichten, wenig
/// gescheiterte Wege, am nächsten an `feet`).
pub fn goal_choice(todo: &HashSet<[i32; 3]>, fails: &HashMap<[i32; 3], u8>, top: i32, feet: [i32; 3]) -> Option<[i32; 3]> {
    todo.iter()
        .filter(|p| p[1] >= top - 1)
        .min_by_key(|p| {
            let d = [p[0] - feet[0], p[1] - feet[1], p[2] - feet[2]];
            (fails.get(*p).copied().unwrap_or(0), d[0] * d[0] + d[1] * d[1] + d[2] * d[2], -p[1], p[0], p[2])
        })
        .copied()
}

/// Die Wegsuche zu einem Platz neben `goal`: graben nur im Bereich, zielstrebig, und ein Teilweg
/// (ein gutes Stück näher) zählt auch.
fn search_for(goal: [i32; 3], feet: [i32; 3], area: ([i32; 3], [i32; 3])) -> Search {
    let radius = (goal[0] - feet[0]).abs().max((goal[2] - feet[2]).abs()) + 6;
    let mut s = Search::new(Want::Side(goal), Goal::None, feet, feet, radius, true, false);
    s.dig_box = Some(area);
    s.vband = (goal[1] - feet[1]).abs() + 6;
    s.limit = 3000;
    s.weight = 2;
    s.partial = true;
    // Die Startschätzung mit dem neuen Gewicht neu einsortieren.
    s.open.clear();
    let g = s.guess(feet);
    s.open.push(Reverse((g, feet)));
    s
}

// ------------------------------------------------------------------ Ein Tick

/// Ein Tick des Clear Area (aus `tick`, nach Sicherheit, Monstern, Essen und Spitzhacke).
pub(super) fn work(host: &mut dyn ClientHost, state: &mut State, v: &View, path: Vec<[i32; 3]>) {
    let Some(mut job) = state.miner.clear.take() else {
        stop(host, state, "Clear Area stopped");
        return;
    };
    let end = run(host, state, v, &mut job, path);
    state.miner.clear = Some(job);
    if let Some(why) = end {
        stop(host, state, &why);
    }
}

/// `Some(Meldung)`: fertig oder aufgegeben.
fn run(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut ClearJob, path: Vec<[i32; 3]>) -> Option<String> {
    let ticks = state.miner.ticks;
    let at = Spot::of(v);
    // Den Bereich absuchen (am Anfang, und am Ende noch einmal): solange stehen bleiben.
    if job.scan.is_some() {
        keys(host, &mut state.miner, false, false, false);
        let h: &dyn Host = &*host;
        if !scan_step(h, v.level, job) {
            return None;
        }
        if job.todo.is_empty() {
            return Some(finish_text(job));
        }
        let top = job.todo.iter().map(|p| p[1]).max().unwrap_or(v.feet[1]);
        job.said_y = Some(top);
        job.progress_tick = ticks;
        let line = if job.rescans == 0 {
            let mut line = format!("Clear Area: {} blocks to clear, starting at Y {top}", job.todo.len());
            if job.unloaded > 0 {
                line.push_str(&format!(" ({} not loaded yet, checked again at the end)", job.unloaded));
            }
            line
        } else {
            format!("Clear Area: {} more blocks found", job.todo.len())
        };
        say(host, line);
        return None;
    }

    // Was in der Nähe weg ist (abgebaut, beim Graben des Weges, heruntergefallen): streichen.
    if ticks % 4 == 0 {
        prune(&game(&*host, v.level), v.feet, job);
    }
    if job.cleared != job.progress_count {
        job.progress_count = job.cleared;
        job.progress_tick = ticks;
    } else if ticks.wrapping_sub(job.progress_tick) > NO_PROGRESS {
        return Some(format!("Clear Area stopped: no progress for 3 minutes ({} blocks left)", job.todo.len()));
    }
    if ticks % 20 == 0 {
        match free_slots(&*host) {
            Some(0) if !job.full_said => {
                job.full_said = true;
                say(host, "Clear Area: inventory full, the drops stay on the ground".to_owned());
            }
            Some(n) if n >= 4 => job.full_said = false,
            _ => {}
        }
    }
    if job.here != v.feet {
        job.here = v.feet;
        job.not_here.clear();
    }

    // Der Block in Arbeit: weg, stehen lassen oder weiter.
    if let Some(p) = job.target {
        job.target_ticks += 1;
        let w = game(&*host, v.level);
        if w.clearable(p) != Some(true) {
            job.gone(p);
            job.target = None;
            state.miner.way_ticks = 0;
        } else if lava_next(&w, p) {
            job.skip(p);
            job.target = None;
            release(host, &mut state.miner);
            say(host, format!("Clear Area: lava next to {} {} {}, leaving it", p[0], p[1], p[2]));
        } else if job.target_ticks > BLOCK_TIMEOUT {
            job.skip(p);
            job.target = None;
            release(host, &mut state.miner);
            let name = block_id(&*host, v.level, p).trim_start_matches("minecraft:").to_owned();
            say(host, format!("Clear Area: leaving the {name} at {} {} {} (takes too long)", p[0], p[1], p[2]));
        } else if job.unseen_ticks > UNSEEN_TIMEOUT || !allowed(&w, &at, p) {
            // Von hier nicht zu treffen: später von woanders.
            job.not_here.push(p);
            job.target = None;
        }
    }

    // Unterwegs zur nächsten Stelle: erst ankommen.
    if !path.is_empty() {
        walk(host, state, v, job, path);
        return None;
    }
    if job.target.is_none() && state.miner.search.is_none() {
        job.target = pick_target(&game(&*host, v.level), &at, job);
        job.target_ticks = 0;
        job.unseen_ticks = 0;
    }
    if let Some(p) = job.target {
        hit(host, state, v, job, p);
        return None;
    }
    plan(host, state, v, job)
}

/// Den Block abbauen: hinschauen, Angriff halten, solange das Fadenkreuz auf ihm liegt (oder auf
/// einem anderen Block im Bereich, den er von hier abbauen darf: der käme ohnehin dran).
fn hit(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut ClearJob, p: [i32; 3]) {
    let at = Spot::of(v);
    // Trifft das Fadenkreuz ihn nicht (Stufen, Platten, Zäune: kein voller Würfel), andere Stellen
    // probieren: erst die Seite, dann die Mitte, dann knapp über dem Boden des Feldes.
    let face = aim_point(&game(&*host, v.level), v.eye, p).unwrap_or(center(p));
    let c = center(p);
    let point = match job.unseen_ticks / 8 % 3 {
        0 => face,
        1 => c,
        _ => [c[0], f64::from(p[1]) + 0.2, c[2]],
    };
    let aimed = look_at(host, state, v.rot, aim_angles(v.eye, point));
    let seen = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, .. }) => Some([pos.x, pos.y, pos.z]),
        _ => None,
    };
    let w = game(&*host, v.level);
    let ok = seen.is_some_and(|b| {
        b == p
            || (in_box(b, job.area())
                && !job.skipped.contains(&b)
                && is_clearable(&w, b)
                && allowed(&w, &at, b)
                && !lava_next(&w, b))
    });
    if ok {
        job.unseen_ticks = 0;
        // Ein anderer Block davor: der ist jetzt das Ziel (mit eigener Zeit).
        if let Some(b) = seen.filter(|b| *b != p) {
            job.target = Some(b);
            job.target_ticks = 0;
        }
    } else if aimed {
        job.unseen_ticks += 1;
    }
    keys(host, &mut state.miner, aimed && ok, false, false);
}

/// Nichts mehr in Reichweite: den Weg zur nächsten Stelle suchen (über Ticks verteilt).
fn plan(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut ClearJob) -> Option<String> {
    keys(host, &mut state.miner, false, false, false);
    if let Some(mut search) = state.miner.search.take() {
        let h: &dyn Host = &*host;
        let Some(result) = search.step(h, v.level, SEARCH_PER_TICK) else {
            state.miner.search = Some(search);
            return None;
        };
        match result {
            Some(p) if !p.is_empty() => {
                job.plan_fails = 0;
                state.miner.path_from = Some(v.feet);
                state.miner.way_ticks = 0;
                state.miner.stuck_ticks = 0;
                state.miner.mode = Mode::Clear { path: p };
            }
            Some(_) => {
                // Steht schon daneben und trifft ihn trotzdem nicht: von hier geht es nicht.
                if let Some(g) = job.goal {
                    job.fail(g);
                }
            }
            None => {
                if let Some(g) = job.goal {
                    job.fail(g);
                }
                job.plan_fails += 1;
                if job.plan_fails >= MAX_PLAN_FAILS {
                    return Some(format!("Clear Area stopped: can't get to the rest ({} blocks left)", job.todo.len()));
                }
            }
        }
        return None;
    }
    let Some((goal, top)) = next_goal(&game(&*host, v.level), v.feet, job) else {
        // Nichts mehr bekannt: den Bereich noch einmal absuchen (Kies rutscht nach, eigene Säulen …).
        if job.rescans >= MAX_RESCANS {
            return Some(finish_text(job));
        }
        job.rescans += 1;
        job.scan = Some(Scan::default());
        return None;
    };
    if job.said_y.is_some_and(|y| top < y) {
        job.said_y = Some(top);
        say(host, format!("Clear Area: down to Y {top} ({} blocks left)", job.todo.len()));
    }
    job.goal = Some(goal);
    state.miner.search = Some(search_for(goal, v.feet, job.area()));
    None
}

/// Den Weg zur nächsten Stelle gehen (gräbt, wo nötig, nur im Bereich: so wurde er geplant).
fn walk(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut ClearJob, mut path: Vec<[i32; 3]>) {
    // Vom Weg abgekommen (gefallen, geschoben): neu planen.
    if v.feet != path[0] && Some(v.feet) != state.miner.path_from && !path.contains(&v.feet) {
        state.miner.mode = Mode::Clear { path: Vec::new() };
        return;
    }
    if let Some(i) = path.iter().position(|c| *c == v.feet)
        && i > 0
    {
        path.drain(..i);
    }
    match step_then(host, state, v, path[0], path.get(1).copied()) {
        Step::Arrived => {
            state.miner.path_from = Some(path.remove(0));
            state.miner.mode = Mode::Clear { path };
        }
        Step::Blocked(_) => {
            if let Some(g) = job.goal {
                job.fail(g);
            }
            state.miner.mode = Mode::Clear { path: Vec::new() };
        }
        Step::Working => state.miner.mode = Mode::Clear { path },
    }
}

// ------------------------------------------------------------------ Zeichnen

/// Die zwölf Kanten des Quaders von `lo` bis `hi`.
pub fn box_edges(lo: [f64; 3], hi: [f64; 3]) -> Vec<([f64; 3], [f64; 3])> {
    let mut edges = Vec::with_capacity(12);
    for axis in 0..3 {
        let (o1, o2) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        for a in [lo[o1], hi[o1]] {
            for b in [lo[o2], hi[o2]] {
                let mut from = [0.0; 3];
                from[axis] = lo[axis];
                from[o1] = a;
                from[o2] = b;
                let mut to = from;
                to[axis] = hi[axis];
                edges.push((from, to));
            }
        }
    }
    edges
}

/// Ein Quader als Linien: blass durch Wände, kräftig, wo er zu sehen ist.
fn push_box(out: &mut Vec<WorldLine>, lo: [f64; 3], hi: [f64; 3], color: u32, width: f32) {
    for (a, b) in box_edges(lo, hi) {
        out.push(WorldLine::new(a, b, (color & 0x00FF_FFFF) | 0x6000_0000, width, WorldDepth::ThroughWalls));
        out.push(WorldLine::new(a, b, color, width, WorldDepth::Tested));
    }
}

/// Der Umriss eines Blocks, etwas größer als der Block.
fn push_block(out: &mut Vec<WorldLine>, p: [i32; 3], grow: f64, color: u32, width: f32) {
    let lo = [f64::from(p[0]) - grow, f64::from(p[1]) - grow, f64::from(p[2]) - grow];
    let hi = [f64::from(p[0]) + 1.0 + grow, f64::from(p[1]) + 1.0 + grow, f64::from(p[2]) + 1.0 + grow];
    push_box(out, lo, hi, color, width);
}

/// Die Linien für den Rahmen, die beiden Ecken und den Block in Arbeit (nur in der Dimension `dim`).
pub fn frame_lines(state: &State, dim: Option<&str>) -> Vec<WorldLine> {
    let mut lines = Vec::new();
    if !state.cfg.get_bool(CLEAR_SHOW, true) {
        return lines;
    }
    let p1 = corner(state, 1).filter(|_| corner_in(state, 1, dim));
    let p2 = corner(state, 2).filter(|_| corner_in(state, 2, dim));
    if let (Some(a), Some(b)) = (p1, p2) {
        let (lo, hi) = bounds(a, b);
        let lo = [f64::from(lo[0]) - 0.01, f64::from(lo[1]) - 0.01, f64::from(lo[2]) - 0.01];
        let hi = [f64::from(hi[0]) + 1.01, f64::from(hi[1]) + 1.01, f64::from(hi[2]) + 1.01];
        push_box(&mut lines, lo, hi, BOX_COLOR, 2.0);
    }
    if let Some(p) = p1 {
        push_block(&mut lines, p, 0.03, CORNER1_COLOR, 2.0);
    }
    if let Some(p) = p2 {
        push_block(&mut lines, p, 0.03, CORNER2_COLOR, 2.0);
    }
    if active(state)
        && let Some(t) = state.miner.clear.as_ref().and_then(|j| j.target)
    {
        push_block(&mut lines, t, 0.005, TARGET_COLOR, 2.5);
    }
    lines
}

/// Die Beschriftungen „1“ und „2“ über den Ecken (nur in der Dimension `dim`).
pub fn corner_labels(state: &State, dim: Option<&str>) -> Vec<([f64; 3], &'static str)> {
    if !state.cfg.get_bool(CLEAR_SHOW, true) {
        return Vec::new();
    }
    [(1u8, "1"), (2u8, "2")]
        .into_iter()
        .filter(|(w, _)| corner_in(state, *w, dim))
        .filter_map(|(w, label)| corner(state, w).map(|p| ([f64::from(p[0]) + 0.5, f64::from(p[1]) + 1.05, f64::from(p[2]) + 0.5], label)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_parse_and_order() {
        assert_eq!(parse_pos("12 64 -30"), Some([12, 64, -30]));
        assert_eq!(parse_pos(" 1  2 3 "), Some([1, 2, 3]));
        assert_eq!(parse_pos(""), None);
        assert_eq!(parse_pos("1 2"), None);
        assert_eq!(parse_pos("1 2 x"), None);
        let (lo, hi) = bounds([5, 70, -2], [-3, 60, 4]);
        assert_eq!((lo, hi), ([-3, 60, -2], [5, 70, 4]));
        assert_eq!(size(lo, hi), [9, 11, 7]);
        assert_eq!(volume(lo, hi), 9 * 11 * 7);
        assert_eq!(volume([0, 0, 0], [0, 0, 0]), 1);
    }

    #[test]
    fn distance_to_the_area() {
        let (lo, hi) = ([0, 60, 0], [9, 64, 9]);
        assert_eq!(box_distance([5, 62, 5], lo, hi), 0);
        assert_eq!(box_distance([-4, 62, 5], lo, hi), 4);
        assert_eq!(box_distance([12, 70, -1], lo, hi), 6);
    }

    #[test]
    fn the_scan_covers_the_area_top_down() {
        let (lo, hi) = ([-2, 10, 5], [1, 12, 7]);
        let total = volume(lo, hi);
        let cells: Vec<[i32; 3]> = (0..total).map(|i| scan_pos(lo, hi, i)).collect();
        let unique: HashSet<[i32; 3]> = cells.iter().copied().collect();
        assert_eq!(unique.len() as i64, total);
        assert!(cells.iter().all(|p| in_box(*p, (lo, hi))));
        assert_eq!(cells[0][1], 12);
        assert_eq!(cells[cells.len() - 1][1], 10);
        assert!(cells.windows(2).all(|w| w[0][1] >= w[1][1]));
    }

    #[test]
    fn never_the_block_underfoot_nor_deeper() {
        let feet = [0, 64, 0];
        let under = footprint([0.5, 64.0, 0.5]);
        assert_eq!(under, vec![[0, 0]]);
        assert!(!may_break([0, 63, 0], feet, &under, false));
        assert!(may_break([1, 63, 0], feet, &under, false));
        assert!(!may_break([1, 62, 0], feet, &under, false));
        assert!(may_break([0, 65, 0], feet, &under, true));
        assert!(may_break([0, 66, 0], feet, &under, false));
        assert!(!may_break([0, 66, 0], feet, &under, true));
        assert!(may_break([1, 66, 0], feet, &under, true));
        // An der Kante steht er auf zwei Blöcken: beide bleiben.
        let edge = footprint([0.9, 64.0, 0.5]);
        assert_eq!(edge.len(), 2);
        assert!(!may_break([1, 63, 0], feet, &edge, false));
    }

    #[test]
    fn highest_targets_first_then_nearest() {
        let mut cands = vec![([0, 63, 0], 2.0), ([0, 65, 1], 3.5), ([1, 65, 0], 1.5), ([3, 64, 0], 1.0)];
        target_order(&mut cands);
        let order: Vec<[i32; 3]> = cands.iter().map(|c| c.0).collect();
        assert_eq!(order, vec![[1, 65, 0], [0, 65, 1], [3, 64, 0], [0, 63, 0]]);
    }

    #[test]
    fn the_next_goal_is_the_nearest_of_the_top_layers() {
        let todo: HashSet<[i32; 3]> = [[0, 70, 0], [9, 70, 9], [1, 69, 1], [0, 60, 0]].into_iter().collect();
        let mut fails = HashMap::new();
        assert_eq!(goal_choice(&todo, &fails, 70, [2, 69, 2]), Some([1, 69, 1]));
        assert_eq!(goal_choice(&todo, &fails, 70, [9, 69, 8]), Some([9, 70, 9]));
        // Der tiefe Block kommt erst dran, wenn oben nichts mehr steht.
        assert_ne!(goal_choice(&todo, &fails, 70, [0, 61, 0]), Some([0, 60, 0]));
        fails.insert([1, 69, 1], 1);
        assert_eq!(goal_choice(&todo, &fails, 70, [2, 69, 2]), Some([0, 70, 0]));
        assert_eq!(goal_choice(&HashSet::new(), &fails, 70, [0, 0, 0]), None);
    }

    #[test]
    fn a_job_skips_after_repeated_failures() {
        let mut job = ClearJob::new([0, 0, 0], [3, 3, 3]);
        job.todo.insert([1, 1, 1]);
        job.fail([1, 1, 1]);
        assert!(job.todo.contains(&[1, 1, 1]));
        job.fail([1, 1, 1]);
        assert!(!job.todo.contains(&[1, 1, 1]) && job.skipped.contains(&[1, 1, 1]));
        job.todo.insert([2, 2, 2]);
        job.gone([2, 2, 2]);
        assert_eq!(job.cleared, 1);
        assert!(job.todo.is_empty());
    }

    #[test]
    fn standing_beside_a_block_counts_not_under_it() {
        let p = [5, 64, 5];
        assert!(Want::Side(p).reached([4, 64, 5]));
        assert!(Want::Side(p).reached([5, 63, 6]));
        assert!(!Want::Side(p).reached([5, 62, 5]));
        assert!(!Want::Side(p).reached([5, 65, 5]));
        assert!(!Want::Side(p).reached([4, 64, 4]));
        assert!(!Want::Side(p).reached([3, 64, 5]));
    }

    /// Eine kleine Welt für die Wegsuche: Stein überall bis y 63, darüber Luft; `extra` ändert Felder.
    fn world(extra: &HashMap<[i32; 3], Cell>) -> impl Fn([i32; 3]) -> Cell + '_ {
        move |p: [i32; 3]| extra.get(&p).copied().unwrap_or(if p[1] <= 63 { Cell::Solid } else { Cell::Open })
    }

    #[test]
    fn path_maker_swims_across_open_water_but_never_under_it() {
        // Ein Graben x = 2..=5, Wasser von y = 60 bis 63 (Oberfläche 63), kein Landweg drumherum.
        let mut extra = HashMap::new();
        let mut water = std::collections::HashSet::new();
        for x in 2..=5 {
            for z in -9..=9 {
                for y in 60..=63 {
                    extra.insert([x, y, z], Cell::Open);
                    water.insert([x, y, z]);
                }
            }
        }
        let look = world(&extra);
        let wet = |p: [i32; 3]| water.contains(&p);
        let run = |swim: bool| {
            let mut s = Search::new(Want::Home([8, 64, 0]), Goal::None, [0, 64, 0], [0, 64, 0], 9, false, false);
            s.swim = swim;
            loop {
                if let Some(r) = s.step_in(&look, &|_| Some(6), &|_| false, &|_| false, &|_, _| true, &wet, 500) {
                    break r;
                }
            }
        };
        assert!(run(false).is_none(), "without swimming there is no way");
        let path = run(true).expect("a way through the water");
        assert!(path.iter().any(|c| wet(*c)), "it swims");
        for c in &path {
            assert!(!wet(add(*c, [0, 1, 0])), "{c:?}: head under water");
        }
    }

    #[test]
    fn the_way_keeps_away_from_falling_lava() {
        // Eine Lavasäule bei x = 3 neben der geraden Linie (z = 1, zwei Blöcke hoch über dem Boden):
        // der Weg macht einen Bogen, kein Feld des Weges liegt in ihrer Nähe.
        let mut extra = HashMap::new();
        for y in 64..=67 {
            extra.insert([3, y, 1], Cell::Lava);
        }
        let look = world(&extra);
        let mut s = Search::new(Want::Home([6, 64, 0]), Goal::None, [0, 64, 0], [0, 64, 0], 8, false, false);
        let path = loop {
            if let Some(r) = s.step_in(&look, &|_| Some(6), &|_| false, &|_| false, &|_, _| true, &|_| false, 500) {
                break r;
            }
        };
        let path = path.expect("a way around the lava");
        for c in &path {
            for d in LAVA_ZONE {
                assert_ne!(look(add(*c, d)), Cell::Lava, "{c:?} is next to the lava");
            }
        }
    }

    #[test]
    fn the_way_never_steps_onto_a_fence() {
        // Ein Graben bei x = 3 (zwei tief), überbrückt nur von einem Zaunpfosten: ohne Graben
        // und ohne Zaunspitze als Trittstufe gibt es keinen Weg auf die andere Seite.
        let mut extra = HashMap::new();
        for z in -6..=6 {
            extra.insert([3, 63, z], Cell::Open);
            extra.insert([3, 62, z], Cell::Open);
        }
        extra.insert([3, 64, 0], Cell::Solid);
        extra.insert([3, 63, 0], Cell::Solid);
        let look = world(&extra);
        let run = |tall: &dyn Fn([i32; 3]) -> bool| {
            let mut s = Search::new(Want::Home([6, 64, 0]), Goal::None, [0, 64, 0], [0, 64, 0], 6, false, false);
            loop {
                if let Some(r) = s.step_in(&look, &|_| Some(6), &|_| false, tall, &|_, _| true, &|_| false, 500) {
                    break r;
                }
            }
        };
        assert!(run(&|_| false).is_some(), "over an ordinary block it finds the way");
        assert!(run(&|p| p == [3, 64, 0]).is_none(), "the fence top is no step");
    }

    #[test]
    fn the_way_digs_only_inside_the_area() {
        PILLAR_OK.with(|p| p.set(false));
        let area = ([0, 61, 0], [9, 63, 9]);
        // Von außen (Füße auf y 64, auf dem Boden) zu einem Block mitten im Bereich, eine Schicht tiefer.
        let goal = [5, 62, 5];
        let extra = HashMap::new();
        let look = world(&extra);
        let ticks = |_: [i32; 3]| Some(6);
        let mut s = search_for(goal, [-3, 64, 5], area);
        let path = loop {
            if let Some(r) = s.step_in(&look, &ticks, &|_| false, &|_| false, &|_, _| true, &|_| false, 500) {
                break r;
            }
        };
        let path = path.expect("a way into the area");
        let end = *path.last().unwrap();
        assert!(Want::Side(goal).reached(end), "{end:?}");
        // Jeder Block, den er auf dem Weg wegräumen muss, liegt im Bereich.
        let mut from = [-3, 64, 5];
        for &to in &path {
            for c in step_cells(from, to) {
                if look(c) == Cell::Solid {
                    assert!(in_box(c, area), "digs {c:?} outside on the step {from:?} -> {to:?}");
                }
            }
            from = to;
        }
    }

    #[test]
    fn no_way_when_only_digging_outside_would_help() {
        PILLAR_OK.with(|p| p.set(false));
        // Der Bereich liegt ganz im Stein, mit zwei Blöcken Stein drumherum: hinein ginge nur durch Graben
        // außerhalb.
        let area = ([0, 50, 0], [4, 54, 4]);
        let goal = [2, 54, 2];
        let extra = HashMap::new();
        let look = world(&extra);
        let ticks = |_: [i32; 3]| Some(6);
        let mut s = search_for(goal, [2, 64, -6], area);
        let result = loop {
            if let Some(r) = s.step_in(&look, &ticks, &|_| false, &|_| false, &|_, _| true, &|_| false, 500) {
                break r;
            }
        };
        assert!(result.as_ref().is_none_or(|p| p.iter().all(|c| !in_box(*c, area))), "{result:?}");
    }

    #[test]
    fn the_frame_has_twelve_edges() {
        let edges = box_edges([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]);
        assert_eq!(edges.len(), 12);
        let mut lengths: Vec<f64> = edges.iter().map(|(a, b)| dist(*a, *b)).collect();
        lengths.sort_by(f64::total_cmp);
        assert_eq!(lengths, vec![2.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0, 3.0, 4.0, 4.0, 4.0, 4.0]);
        let unique: HashSet<String> = edges.iter().map(|e| format!("{e:?}")).collect();
        assert_eq!(unique.len(), 12);
    }
    // ---------------------------------------------------------- Simulation

    /// Eine kleine Welt: Stein bis `ground`, darüber Luft; einzelne Felder anders.
    struct Map {
        ground: i32,
        cells: HashMap<[i32; 3], Cell>,
        sand: HashSet<[i32; 3]>,
        bedrock: HashSet<[i32; 3]>,
    }

    impl Map {
        fn new(ground: i32) -> Self {
            Map { ground, cells: HashMap::new(), sand: HashSet::new(), bedrock: HashSet::new() }
        }
        fn get(&self, p: [i32; 3]) -> Cell {
            self.cells.get(&p).copied().unwrap_or(if p[1] <= self.ground { Cell::Solid } else { Cell::Open })
        }
        fn put(&mut self, p: [i32; 3], c: Cell) {
            self.cells.insert(p, c);
            if c != Cell::Solid {
                self.sand.remove(&p);
            }
        }
        /// Abbauen; Sand darüber rutscht nach unten, bis Boden kommt.
        fn dig(&mut self, p: [i32; 3]) {
            self.put(p, Cell::Open);
            let mut at = p;
            while self.sand.contains(&add(at, [0, 1, 0])) {
                let above = add(at, [0, 1, 0]);
                let mut to = at;
                while self.get(add(to, [0, -1, 0])) == Cell::Open {
                    to = add(to, [0, -1, 0]);
                }
                self.put(above, Cell::Open);
                self.put(to, Cell::Solid);
                self.sand.insert(to);
                at = above;
            }
        }
    }

    impl Look for Map {
        fn cell(&self, p: [i32; 3]) -> Cell {
            self.get(p)
        }
        fn clearable(&self, p: [i32; 3]) -> Option<bool> {
            Some(self.get(p) == Cell::Solid && !self.bedrock.contains(&p))
        }
        fn falls(&self, p: [i32; 3]) -> bool {
            self.sand.contains(&p)
        }
        fn ticks(&self, p: [i32; 3]) -> Option<u32> {
            (!self.bedrock.contains(&p)).then_some(6)
        }
    }

    fn scan_map(map: &Map, area: ([i32; 3], [i32; 3])) -> HashSet<[i32; 3]> {
        (0..volume(area.0, area.1)).map(|i| scan_pos(area.0, area.1, i)).filter(|p| is_clearable(map, *p)).collect()
    }

    /// Fallen, bis Boden kommt (nie mehr als 3 Blöcke: das täte weh).
    fn fall(map: &Map, mut feet: [i32; 3]) -> [i32; 3] {
        let start = feet[1];
        while map.get(add(feet, [0, -1, 0])) == Cell::Open {
            feet = add(feet, [0, -1, 0]);
        }
        assert!(start - feet[1] <= 3, "fell {} blocks to {feet:?}", start - feet[1]);
        feet
    }

    /// Spielt Clear Area auf der Karte durch wie `run`: Ziele in Reichweite sind sofort weg, Wege werden
    /// sofort gegangen (mit dem Graben, das sie brauchen). Prüft dabei: nie außerhalb graben, nie den
    /// Block unter den Füßen, nie verschüttet werden, nie tief fallen. Gibt den Auftrag zurück.
    fn simulate(map: &mut Map, area: ([i32; 3], [i32; 3]), start: [i32; 3]) -> ClearJob {
        simulate_with(map, area, start, false)
    }

    fn simulate_with(map: &mut Map, area: ([i32; 3], [i32; 3]), start: [i32; 3], pillars: bool) -> ClearJob {
        PILLAR_OK.with(|p| p.set(pillars));
        let mut job = ClearJob::new(area.0, area.1);
        job.scan = None;
        job.finish_scan(scan_map(map, area), 0);
        let mut feet = start;
        let mut rescans = 0;
        let mut plan_fails = 0;
        for _round in 0..50_000 {
            let at = Spot { feet, pos: [f64::from(feet[0]) + 0.5, f64::from(feet[1]), f64::from(feet[2]) + 0.5], eye: eye_at(feet) };
            prune(map, feet, &mut job);
            if let Some(t) = pick_target(map, &at, &job) {
                assert!(in_box(t, area), "mined {t:?} outside the area");
                assert!(t != add(feet, [0, -1, 0]), "mined the block under the feet at {feet:?}");
                assert!(dist(center(t), at.eye) <= REACH);
                map.dig(t);
                job.gone(t);
                assert!(map.get(feet) == Cell::Open && map.get(add(feet, [0, 1, 0])) == Cell::Open, "buried at {feet:?}");
                feet = fall(map, feet);
                continue;
            }
            let Some((goal, _)) = next_goal(map, feet, &mut job) else {
                if rescans >= MAX_RESCANS {
                    return job;
                }
                rescans += 1;
                job.finish_scan(scan_map(map, area), 0);
                if job.todo.is_empty() {
                    return job;
                }
                continue;
            };
            let mut s = search_for(goal, feet, area);
            let result = loop {
                if let Some(r) = s.step_in(&|p| map.get(p), &|p| map.ticks(p), &|p| map.falls(p), &|_| false, &|_, _| true, &|_| false, 400) {
                    break r;
                }
            };
            match result {
                Some(path) if !path.is_empty() => {
                    plan_fails = 0;
                    let mut from = feet;
                    for to in path {
                        // Wie `step_then`: freigraben, bis alles offen ist (nachrutschender Sand).
                        for _ in 0..20 {
                            let Some(c) = step_cells(from, to).into_iter().find(|c| map.get(*c) == Cell::Solid) else {
                                break;
                            };
                            assert!(in_box(c, area), "dug {c:?} outside on the way {from:?} -> {to:?}");
                            assert!(!lava_next(map, c), "dug next to lava at {c:?}");
                            map.dig(c);
                            if job.todo.remove(&c) {
                                job.cleared += 1;
                            }
                            assert!(map.get(from) == Cell::Open && map.get(add(from, [0, 1, 0])) == Cell::Open, "buried at {from:?}");
                        }
                        assert!(from[1] - to[1] <= 3, "dropped from {from:?} to {to:?}");
                        if [to[0], to[2]] == [from[0], from[2]] && to[1] == from[1] + 1 {
                            // Säule: springen und einen Block unter sich setzen (nur im Bereich).
                            assert!(in_box(from, area), "pillar outside at {from:?}");
                            map.put(from, Cell::Solid);
                        }
                        from = to;
                        assert!(map.get(from) == Cell::Open && map.get(add(from, [0, 1, 0])) == Cell::Open, "walked into a block at {from:?}");
                    }
                    feet = fall(map, from);
                }
                _ => {
                    job.fail(goal);
                    plan_fails += 1;
                    assert!(plan_fails < MAX_PLAN_FAILS, "gave up: {} blocks left, at {feet:?}", job.todo.len());
                }
            }
        }
        panic!("no end: {} blocks left", job.todo.len());
    }

    /// Alle Felder außerhalb des Bereichs sind wie vorher (bis auf `except`).
    fn untouched_outside(map: &Map, area: ([i32; 3], [i32; 3]), except: &[[i32; 3]]) {
        for (p, c) in &map.cells {
            if in_box(*p, area) || except.contains(p) {
                continue;
            }
            let before = if p[1] <= map.ground { Cell::Solid } else { Cell::Open };
            assert_eq!(*c, before, "changed outside at {p:?}");
        }
    }

    fn left_in(map: &Map, area: ([i32; 3], [i32; 3])) -> Vec<[i32; 3]> {
        let mut left: Vec<[i32; 3]> = scan_map(map, area).into_iter().collect();
        left.sort();
        left
    }

    #[test]
    fn simulation_clears_flat_ground_from_outside() {
        let mut map = Map::new(63);
        let area = ([0, 61, 0], [6, 63, 6]);
        let job = simulate(&mut map, area, [-2, 64, 3]);
        assert_eq!(left_in(&map, area), Vec::<[i32; 3]>::new());
        assert_eq!(job.cleared, 7 * 3 * 7);
        untouched_outside(&map, area, &[]);
    }

    #[test]
    fn simulation_clears_from_inside_and_takes_its_own_floor() {
        let mut map = Map::new(63);
        let area = ([0, 60, 0], [5, 63, 5]);
        simulate(&mut map, area, [2, 64, 3]);
        assert_eq!(left_in(&map, area), Vec::<[i32; 3]>::new());
        untouched_outside(&map, area, &[]);
    }

    #[test]
    fn simulation_takes_a_hill_down_first() {
        let mut map = Map::new(62);
        // Ein Hügel bis y 66 in der Mitte, rundherum Boden auf y 62.
        for x in 1..=5 {
            for z in 1..=5 {
                let top = 63 + (2 - (x - 3i32).abs().max((z - 3i32).abs())).max(0) * 2;
                for y in 63..=top {
                    map.put([x, y, z], Cell::Solid);
                }
            }
        }
        let area = ([0, 60, 0], [6, 68, 6]);
        simulate(&mut map, area, [-2, 63, 3]);
        assert_eq!(left_in(&map, area), Vec::<[i32; 3]>::new());
        untouched_outside(&map, area, &[]);
    }

    #[test]
    fn simulation_goes_deep_without_long_falls() {
        let mut map = Map::new(63);
        let area = ([0, 54, 0], [4, 63, 4]);
        simulate(&mut map, area, [-1, 64, 2]);
        assert_eq!(left_in(&map, area), Vec::<[i32; 3]>::new());
        untouched_outside(&map, area, &[]);
    }

    #[test]
    fn simulation_leaves_blocks_next_to_lava_and_bedrock() {
        let mut map = Map::new(63);
        let area = ([0, 61, 0], [6, 63, 6]);
        // Lava außerhalb, an der Kante des Bereichs, und Bedrock in der Mitte.
        map.put([7, 62, 3], Cell::Lava);
        map.bedrock.insert([3, 61, 3]);
        let job = simulate(&mut map, area, [-2, 64, 3]);
        let left = left_in(&map, area);
        assert!(left.contains(&[6, 62, 3]), "{left:?}");
        assert!(!left.contains(&[3, 61, 3]), "bedrock is not clearable");
        assert_eq!(map.get([3, 61, 3]), Cell::Solid);
        // Sonst bleibt höchstens stehen, was ohne Graben neben der Lava nicht zu erreichen ist.
        assert!(left.len() <= 4, "{left:?}");
        assert!(left.iter().all(|p| (p[0] - 6).abs() + (p[2] - 3).abs() <= 2), "{left:?}");
        assert!(job.skipped.contains(&[6, 62, 3]));
        untouched_outside(&map, area, &[[7, 62, 3]]);
    }

    #[test]
    fn simulation_never_digs_out_sand_over_its_head() {
        let mut map = Map::new(63);
        let area = ([0, 61, 0], [5, 63, 5]);
        // Sand über dem Bereich (außerhalb): rutscht beim Abbauen hinein und wird mit abgebaut.
        let mut sand = Vec::new();
        for (x, z) in [(2, 2), (3, 2), (2, 3)] {
            for y in 64..=66 {
                map.put([x, y, z], Cell::Solid);
                map.sand.insert([x, y, z]);
                sand.push([x, y, z]);
            }
        }
        simulate(&mut map, area, [2, 64, -2]);
        assert_eq!(left_in(&map, area), Vec::<[i32; 3]>::new());
        untouched_outside(&map, area, &sand);
    }

    #[test]
    fn simulation_survives_rough_ground_with_caves() {
        // Unebener Boden, Höhlen, Lava- und Bedrock-Flecken, Sand obendrauf (immer gleich „zufällig“).
        for seed in 1..=6u64 {
            let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut next = move |n: i32| {
                rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                ((rng >> 33) % n as u64) as i32
            };
            let mut map = Map::new(58);
            let area = ([0, 57, 0], [11, 66, 11]);
            let mut lava = Vec::new();
            let mut sand = Vec::new();
            for x in -3..=14 {
                for z in -3..=14 {
                    let top = 60 + next(5);
                    for y in 59..=top {
                        map.put([x, y, z], Cell::Solid);
                    }
                    if next(6) == 0 {
                        map.put([x, top + 1, z], Cell::Solid);
                        map.sand.insert([x, top + 1, z]);
                        sand.push([x, top + 1, z]);
                    }
                }
            }
            for _ in 0..4 {
                // Eine Höhle: ein Klumpen Luft im Stein.
                let c = [next(12), 58 + next(4), next(12)];
                for dx in -1..=1 {
                    for dy in 0..=1 {
                        for dz in -1..=1 {
                            map.put(add(c, [dx, dy, dz]), Cell::Open);
                        }
                    }
                }
            }
            for _ in 0..2 {
                let p = [next(12), 57 + next(3), next(12)];
                map.put(p, Cell::Lava);
                lava.push(p);
            }
            map.bedrock.insert([next(12), 57, next(12)]);
            // Start: außen an der Westseite, auf dem Boden.
            let mut start = [-2, 70, 5];
            while map.get(add(start, [0, -1, 0])) == Cell::Open {
                start = add(start, [0, -1, 0]);
            }
            let before: HashMap<[i32; 3], Cell> = map.cells.clone();
            let job = simulate(&mut map, area, start);
            let left = left_in(&map, area);
            // Was bleibt, grenzt an Lava, oder kommt nur durch Graben neben Lava heran.
            for p in &left {
                let near = lava.iter().any(|l| (l[0] - p[0]).abs() + (l[1] - p[1]).abs() + (l[2] - p[2]).abs() <= 3);
                assert!(near, "seed {seed}: {p:?} left, skipped {:?}", job.skipped);
            }
            // Außerhalb ist alles wie vorher (nur Sand darf von oben hineingerutscht sein).
            for (p, c) in &map.cells {
                if in_box(*p, area) || sand.contains(p) {
                    continue;
                }
                let was = before.get(p).copied().unwrap_or(if p[1] <= map.ground { Cell::Solid } else { Cell::Open });
                assert_eq!(*c, was, "seed {seed}: changed outside at {p:?}");
            }
        }
    }

    #[test]
    fn simulation_with_pillars_builds_only_inside() {
        // Ein hoher, schmaler Turm im Bereich: mit Füllblöcken darf er sich hochbauen (nur im Bereich).
        let mut map = Map::new(63);
        for y in 64..=71 {
            map.put([3, y, 3], Cell::Solid);
        }
        map.put([4, 71, 3], Cell::Solid);
        let area = ([0, 62, 0], [6, 72, 6]);
        simulate_with(&mut map, area, [-2, 64, 3], true);
        assert_eq!(left_in(&map, area), Vec::<[i32; 3]>::new());
        untouched_outside(&map, area, &[]);
        let mut map = Map::new(62);
        for x in 1..=5 {
            for z in 1..=5 {
                let top = 63 + (2 - (x - 3i32).abs().max((z - 3i32).abs())).max(0) * 2;
                for y in 63..=top {
                    map.put([x, y, z], Cell::Solid);
                }
            }
        }
        let area = ([0, 60, 0], [6, 68, 6]);
        simulate_with(&mut map, area, [-2, 63, 3], true);
        assert_eq!(left_in(&map, area), Vec::<[i32; 3]>::new());
        untouched_outside(&map, area, &[]);
    }

}
