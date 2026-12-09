//! Legit Mine: gräbt einen normalen 1×2-Tunnel in die Richtung, in die man beim Start schaut.
//! Sieht er ein gewähltes Erz in der Nähe, geht er auf dem kürzesten Weg hin (gräbt sich dafür
//! auch Stufen hinauf oder hinab), baut es und die ganze Ader ab, sammelt die Drops ein und
//! kehrt erst dann zum Tunnel zurück.
//!
//! Alles läuft über die normalen Tasten (`key.attack`, `key.forward`, `key.jump`) und eine sanfte
//! Kopfdrehung: der Server sieht dasselbe wie bei einem Spieler, der selbst gräbt.
//! Sicherheit: kein Weg neben Lava, stoppt bei wenig Leben, Pause, wenn ein Menü offen ist.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::rc::Rc;

use mod_api::*;
use crate::compat::ClipCompat;
#[allow(unused_imports)]
use crate::compat::{InputCompat, InventoryCompat, LevelCompat};

use crate::{State, horizontal_dir};

pub mod clear;
pub mod highway;
pub mod kit;
pub mod paths;
pub mod pillar;
pub mod raid;
pub mod trader;
pub mod trees;

pub const MINER_SMOOTH: &str = "miner.smooth";
pub const MINER_SPEED: &str = "miner.turn_speed";
pub const MINER_MIN_HEALTH: &str = "miner.min_health";
pub const MINER_DETOUR: &str = "miner.detour";
/// Nur Erze abbauen, die an Luft (oder Flüssigkeit) grenzen. Ganz eingeschlossene Erze können
/// Attrappen eines Anti-X-Ray-Plugins sein (Paper/Spigot zeigen dort falsche Erze an).
pub const MINER_EXPOSED: &str = "miner.exposed_only";
/// Erst auf eine feste Höhe graben (Treppe), dann dort den Tunnel.
pub const MINER_HEIGHT_ON: &str = "miner.height_on";
pub const MINER_HEIGHT: &str = "miner.height";
/// Ist das Inventar voll, Stein/Deepslate & Co. wegwerfen.
pub const MINER_DUMP: &str = "miner.drop_junk";
/// Eine fast kaputte Spitzhacke gegen eine andere aus dem Inventar tauschen.
pub const MINER_SWAP_PICK: &str = "miner.swap_pickaxe";
/// Vor Creepern (und anderen Monstern) weglaufen.
pub const MINER_FLEE: &str = "miner.flee";
/// Monster, die zu nahe kommen, mit dem Schwert schlagen (statt wegzulaufen).
pub const MINER_FIGHT: &str = "miner.fight";
/// So weit weg (Blöcke) läuft er vor einem Creeper.
pub const MINER_SAFE_DIST: &str = "miner.safe_distance";
/// Return Home: der Wegpunkt (gesetzt?, x, y, z) und ob er erst an die Oberfläche soll.
pub const HOME_SET: &str = "home.set";
pub const HOME_X: &str = "home.x";
pub const HOME_Y: &str = "home.y";
pub const HOME_Z: &str = "home.z";
pub const HOME_SURFACE: &str = "home.surface_first";
/// Lava im Weg mit Füllblöcken zumachen, statt abzubiegen.
pub const MINER_PLUG: &str = "miner.plug_lava";
/// Ist das Inventar voll, Erze an einer mitgebrachten Werkbank zu Blöcken machen (spart Platz).
pub const MINER_PACK: &str = "miner.pack_blocks";
/// Bei so wenig Leben (oder weniger) verlässt er den Server / die Welt (0 = aus).
pub const MINER_LOGOUT: &str = "miner.logout_health";
/// Keine brauchbare Spitzhacke mehr: an der Werkbank eine neue machen (bestes Material zuerst).
pub const MINER_CRAFT_PICK: &str = "miner.craft_pickaxe";

/// Ab so wenig Haltbarkeit gilt eine Spitzhacke als fast kaputt.
const PICK_LOW: u32 = 15;

/// Monster, auf die er achtet.
const HOSTILE: [&str; 22] = [
    "minecraft:creeper",
    "minecraft:zombie",
    "minecraft:husk",
    "minecraft:drowned",
    "minecraft:zombie_villager",
    "minecraft:skeleton",
    "minecraft:stray",
    "minecraft:bogged",
    "minecraft:spider",
    "minecraft:cave_spider",
    "minecraft:witch",
    "minecraft:slime",
    "minecraft:magma_cube",
    "minecraft:silverfish",
    "minecraft:endermite",
    "minecraft:pillager",
    "minecraft:vindicator",
    "minecraft:blaze",
    "minecraft:piglin_brute",
    "minecraft:hoglin",
    "minecraft:breeze",
    "minecraft:warden",
];

/// Was beim Graben anfällt und weg darf, wenn das Inventar voll ist (ein Stapel Füllblöcke
/// in der Hotbar bleibt immer für Säulen).
const JUNK: [&str; 19] = [
    "minecraft:flint",
    "minecraft:pointed_dripstone",
    "minecraft:cobbled_deepslate_slab",
    "minecraft:deepslate",
    "minecraft:cobbled_deepslate",
    "minecraft:stone",
    "minecraft:cobblestone",
    "minecraft:tuff",
    "minecraft:gravel",
    "minecraft:dirt",
    "minecraft:andesite",
    "minecraft:diorite",
    "minecraft:granite",
    "minecraft:calcite",
    "minecraft:netherrack",
    "minecraft:basalt",
    "minecraft:smooth_basalt",
    "minecraft:blackstone",
    "minecraft:dripstone_block",
];

/// Die wählbaren Erze: Einstellung und Teile der Block-IDs.
pub const ORES: [(&str, &[&str]); 9] = [
    ("miner.ore.diamond", &["diamond_ore"]),
    ("miner.ore.emerald", &["emerald_ore"]),
    ("miner.ore.gold", &["gold_ore"]),
    ("miner.ore.iron", &["iron_ore"]),
    ("miner.ore.copper", &["copper_ore"]),
    ("miner.ore.redstone", &["redstone_ore"]),
    ("miner.ore.lapis", &["lapis_ore"]),
    ("miner.ore.coal", &["coal_ore"]),
    ("miner.ore.debris", &["ancient_debris"]),
];
/// Standard: an für Diamant, Smaragd, Gold, Eisen, Antiken Schrott.
pub fn ore_default(key: &str) -> bool {
    matches!(
        key,
        "miner.ore.diamond" | "miner.ore.emerald" | "miner.ore.gold" | "miner.ore.iron" | "miner.ore.debris"
    )
}

/// So weit (Augen bis Blockmitte) baut der Bot ab; Überlebens-Reichweite ist 4,5.
const REACH: f64 = 4.2;
/// So lange darf ein Erz dauern, bevor es übersprungen wird (Ticks).
const TARGET_TIMEOUT: u32 = 300;
/// So lange darf das Fadenkreuz das Erz verfehlen, bevor es als „nicht erreichbar“ gilt.
const UNSEEN_TIMEOUT: u32 = 30;
/// So lange darf das Freigraben eines Feldes dauern (60 s; reicht auch für lange Kiessäulen).
const WAY_TIMEOUT: u32 = 1200;
/// So viele Blöcke räumt der Bot höchstens weg, um an ein verdecktes Erz einer Ader zu kommen.
const MAX_BLOCKERS: u32 = 0;
/// So viele Blöcke gräbt er den Tunnel noch weiter, nachdem er das letzte Erz einer Ader
/// gesehen hat, bevor er zurückgeht und die Ader abbaut.
const VEIN_OVERSHOOT: i32 = 3;
/// Höchstens so viele Felder prüft die Wegsuche.
const SEARCH_LIMIT: usize = 900;

#[derive(Default)]
pub struct Miner {
    pub active: bool,
    /// Tunnelrichtung (x, z).
    dir: [i32; 2],
    /// Die Richtung, in die du ihn losgeschickt hast. Nach einem Umweg um Lava kehrt er dorthin
    /// zurück, statt im Zickzack (oder rückwärts) weiterzugraben.
    want_dir: [i32; 2],
    /// Wo er vom gewünschten Kurs abgebogen ist.
    turned_at: Option<[i32; 3]>,
    /// Stellen, an denen Lava/Löcher ihn aufgehalten haben (damit er nicht wieder hinläuft).
    blocked_at: Vec<[i32; 3]>,
    /// Wann er zuletzt wegen Lava/Löchern abbiegen musste (Ticks).
    turn_ticks: Vec<u32>,
    /// Gerade beim Ausmisten des Inventars (dreht sich um und wirft Stapel weg).
    dumping: bool,
    /// Beim Ausmisten: das Loch, in dem der Abfall verschwindet.
    pit: Option<Pit>,
    dump_cooldown: u32,
    /// „Inventar voll“ schon gemeldet.
    full_said: bool,
    /// Wann „dropping junk“ zuletzt im Chat stand (nicht bei jedem Stapel melden).
    dump_said: u32,
    /// Auf der Flucht: wohin danach zurück, der Fluchtweg, und wie lange es schon ruhig ist.
    flee: Option<Flee>,
    /// Leben vom letzten Tick (Treffer erkennen).
    last_health: f32,
    /// Ticks seit dem letzten eigenen Schlag.
    since_hit: u32,
    /// „Spitzhacke fast kaputt“ schon gemeldet.
    pick_said: bool,
    /// Fluchten kurz hintereinander (Monster kommt immer wieder): Anzahl und Tick der letzten.
    flee_count: u32,
    last_flee: u32,
    /// Auf der Flucht: in Feldern nicht anhalten und mittig ausrichten, sondern durchrennen.
    hurry: bool,
    /// Nur unterwegs (keine Arbeit in Reichweite): auf geraden Strecken Sprint-Sprünge wie ein Mensch.
    pub travel: bool,
    /// Drehgeschwindigkeit des Kopfes (Grad pro Tick, Gier/Neigung): Drehungen laufen an und bremsen.
    turn_vel: [f32; 2],
    /// Tick des letzten Sprint-Sprungs.
    last_hop: u32,
    /// Gerade am Schwimmen (zum Ufer), und wann er es zuletzt gemeldet hat.
    swimming: bool,
    swim_said: u32,
    /// Path Maker läuft weg: das Ziel.
    pub flee_to: Option<[i32; 3]>,
    /// Path Maker schwimmt gerade einen geplanten Weg übers Wasser (Tick des letzten Zugs).
    pub crossing: u32,
    /// Gleiten (gerade Linie über mehrere Wegfelder): so lange aus (Ticks), wie oft hängengeblieben.
    glide_off_until: u32,
    glide_stuck: u32,
    /// Return Home: fehlgeschlagene Wegsuchen in Folge.
    home_fails: u32,
    /// Heimweg: die kleinste waagerechte Entfernung zum Zuhause bisher und wann sie erreicht war.
    home_best: Option<(i32, u32)>,
    /// Erze, zu denen er schon einmal näher hingelaufen ist, weil er sie nicht treffen konnte.
    approached: Vec<[i32; 3]>,
    /// Lava zumachen: Ticks ohne Erfolg, Wartezeit bis zum nächsten Block, gesetzte Blöcke
    /// (die letzten Zeitpunkte, um endloses Zuschütten zu begrenzen).
    plug_ticks: u32,
    plug_cooldown: u32,
    plug_times: Vec<u32>,
    /// Wann „full of loot“ zuletzt gemeldet wurde.
    loot_said: u32,
    /// Das Erz, das gerade abgebaut wird.
    target: Option<[i32; 3]>,
    target_ticks: u32,
    unseen_ticks: u32,
    /// Erze und Item-Stellen, die der Bot nicht erreicht: nicht noch einmal versuchen.
    skipped: Vec<[i32; 3]>,
    /// Hält der Bot gerade Tasten? (zum sauberen Loslassen)
    holding: bool,
    pub mode: Mode,
    /// Ticks am Freigraben des nächsten Feldes, und wo er dabei stand.
    way_ticks: u32,
    last_feet: Option<[i32; 3]>,
    /// Höhe des Tunnels (Füße).
    tunnel_y: i32,
    /// Wo und wann (Tick) Erze abgebaut wurden (dort liegen ihre Drops).
    mined_at: Vec<([i32; 3], u32)>,
    /// Bekannte Erze einer Ader (neben schon abgebauten Erzen).
    vein: Vec<[i32; 3]>,
    /// Kies/Sand fällt gleich nach: so viele Ticks warten.
    settle: u32,
    /// Eine Wegsuche, die über mehrere Ticks läuft.
    search: Option<Search>,
    /// Wie weit der Tunnel war (entlang der Richtung), als zuletzt ein Erz abseits gesehen wurde.
    vein_seen: Option<i32>,
    /// Wegverfolgung: das Feld, von dem aus der aktuelle Schritt begann, und ein Ziel, für das
    /// nach dem Abkommen vom Weg neu geplant wird.
    path_from: Option<[i32; 3]>,
    replan: Option<Goal>,
    /// Säule in Arbeit: das Feld, in das er sich gerade hochbaut, und seit wie vielen Ticks.
    pillaring: Option<[i32; 3]>,
    pillar_ticks: u32,
    /// Abgebaute Erze, deren Drops noch eingesammelt werden sollen, und Warten beim Aufheben.
    drops: Vec<[i32; 3]>,
    pickup_wait: u32,
    /// Wo er im letzten Tick stand und wie lange er sich schon kaum bewegt.
    last_pos: [f64; 3],
    stuck_ticks: u32,
    /// Für das aktuelle Erz schon weggeräumte Sicht-Blöcke.
    blockers: u32,
    last_blocker: Option<[i32; 3]>,
    ticks: u32,
    jitter_seed: u32,
    mined: u32,
    /// Der Weg, den er im Tunnel gegangen ist (die letzten Felder): dorthin geht er zurück, wenn
    /// vorne und an beiden Seiten Lava ist.
    trail: Vec<[i32; 3]>,
    /// Nach dem Rückzug: in diese Richtung einen neuen Tunnel beginnen.
    reroute: Option<[i32; 2]>,
    /// Wann er sich zuletzt so zurückziehen musste (Ticks): zu oft hintereinander, dann anhalten.
    reroutes: Vec<u32>,
    /// Erze zu Blöcken machen: läuft gerade, und ab wann es wieder versucht werden darf (Ticks).
    pack: Option<Pack>,
    pack_retry: u32,
    /// Hat er von selbst angehalten (wenig Leben, Monster …), passt er weiter auf: fällt das
    /// Leben dann auf die Ausloggen-Grenze, loggt er aus. Bis du selbst eine Taste drückst.
    guard: bool,
    /// Ab wann er wieder versuchen darf, eine Spitzhacke zu machen (Ticks).
    pick_retry: u32,
    /// Clear Area: der Auftrag (Bereich, was noch steht, …), solange er läuft.
    pub clear: Option<clear::ClearJob>,
    /// Path Maker: der Auftrag, solange er läuft.
    pub paths: Option<paths::PathJob>,
    /// Raid Farmer, Pillar Farmer, Highway Builder: ihr Auftrag, solange er läuft.
    pub raid: Option<raid::RaidJob>,
    pub pillar: Option<pillar::PillarJob>,
    pub highway: Option<highway::HighwayJob>,
    pub trees: Option<trees::TreeJob>,
    pub trader: Option<trader::TraderJob>,
    /// Was der laufende Farm-Bot geschafft hat (sein Auftrag ist während seines Ticks ausgeliehen).
    pub farm_note: Option<String>,
}

/// Was der Bot gerade macht.
#[derive(Default, Clone)]
pub enum Mode {
    /// Tunnel geradeaus graben.
    #[default]
    Tunnel,
    /// Erze holen und Drops einsammeln; `resume` ist das Tunnelfeld, an dem es weitergeht.
    Vein { resume: [i32; 3], path: Vec<[i32; 3]>, goal: Goal },
    /// Zurück zum Tunnelfeld `resume`.
    Return { resume: [i32; 3], path: Vec<[i32; 3]> },
    /// Return Home: Stück für Stück (je ~10 Blöcke) zum Wegpunkt.
    Home { path: Vec<[i32; 3]> },
    /// Clear Area: den gewählten Bereich abbauen; `path` führt zur nächsten Arbeitsstelle.
    Clear { path: Vec<[i32; 3]> },
    /// Path Maker: Myzel zu Trampelpfad; `path` führt zur nächsten Arbeitsstelle.
    Path { path: Vec<[i32; 3]> },
    /// Raid Farmer: an der Stelle stehen und Räuber schlagen.
    Raid,
    /// Pillar Farmer: Obsidian-Säulen im End abbauen.
    Pillar,
    /// Highway Builder: eine Straße bauen.
    Highway,
    /// Tree Farm: Bäume im Umkreis fällen und nachpflanzen.
    Trees,
    /// Villager Trader: von Dorfbewohner zu Dorfbewohner, den gemerkten Handel handeln.
    Trader,
}

impl Mode {
    /// Einer der Farm-Bots (eigene Regeln: kein Erz-Suchen, kein Verpacken, Auto Log passt auf).
    pub fn farm(&self) -> bool {
        matches!(self, Mode::Raid | Mode::Pillar | Mode::Highway | Mode::Trees | Mode::Trader)
    }

    fn bot_name(&self) -> Option<&'static str> {
        match self {
            Mode::Raid => Some("Raid Farmer"),
            Mode::Pillar => Some("Pillar Farmer"),
            Mode::Highway => Some("Highway Builder"),
            Mode::Trees => Some("Tree Farm"),
            Mode::Trader => Some("Villager Trader"),
            // Unterwegs heim melden sich die gemeinsamen Teile (Hochbauen, Monster …) als Return Home.
            Mode::Home { .. } => Some("Return Home"),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Flee {
    resume: [i32; 3],
    path: Vec<[i32; 3]>,
    /// War er auf dem Heimweg (danach dort weitermachen statt zurück zum Tunnel)?
    home: bool,
    /// War er beim Clear Area (danach dort weitermachen)?
    clear: bool,
    /// War er beim Path Maker?
    paths: bool,
    /// War er bei einem Farm-Bot (danach dort weitermachen)?
    other: Option<Mode>,
    calm: u32,
    replan: u32,
    /// Wie lange die Flucht schon dauert.
    ticks: u32,
}

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Goal {
    #[default]
    None,
    Ore([i32; 3]),
    Item([i32; 3]),
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State) {
    if state.miner.active {
        stop(host, state, "Legit Mine stopped");
        state.miner.guard = false;
    } else {
        start(host, state);
    }
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    if too_hurt_to_start(host, state, "Legit Mine") {
        return;
    }
    let client: &dyn ClientHost = &*host;
    let h: &dyn Host = client;
    let Some(rot) = client.local_player().and_then(|p| p.entity().rotation(h)) else {
        return;
    };
    let feet_y = client.local_player().and_then(|p| p.entity().block_position(h)).map_or(0, |f| f[1]);
    // Feste Höhe gewählt: erst per Treppe dorthin, dann dort der Tunnel.
    let height = state.cfg.get_bool(MINER_HEIGHT_ON, false).then(|| state.cfg.get_f64(MINER_HEIGHT, -58.0).round() as i32);
    state.miner = Miner {
        active: true,
        dir: horizontal_dir(rot[0]),
        want_dir: horizontal_dir(rot[0]),
        tunnel_y: height.unwrap_or(feet_y),
        jitter_seed: state.miner.jitter_seed,
        ..Miner::default()
    };
    // Noch kein Zuhause gesetzt: die Startstelle merken (Return Home führt dann hierher zurück).
    if !state.cfg.get_bool(HOME_SET, false)
        && let Some(f) = client.local_player().and_then(|p| p.entity().block_position(h))
    {
        set_home(&*host, state, f);
    }
    let turned_on = turn_on_helpers(&*host, state);
    let way = direction_name(state.miner.dir);
    let mut line = match height {
        Some(y) if y != feet_y => format!("Legit Mine started: stairs to Y {y}, then tunnel to the {way}"),
        _ => format!("Legit Mine started: tunnel to the {way}"),
    };
    if !turned_on.is_empty() {
        line.push_str(&format!(" ({} turned on)", turned_on.join(" and ")));
    }
    let _ = host.chat_line(Text::literal(line));
}

/// Der Bot braucht Auto Eat (sonst verhungert er) und Auto Tool (richtiges Werkzeug): beide an.
/// Gibt zurück, welche es gerade angeschaltet hat.
fn turn_on_helpers(host: &dyn ClientHost, state: &mut State) -> Vec<&'static str> {
    let mut turned_on = Vec::new();
    for (key, default, name) in [(crate::AUTOEAT_ON, false, "Auto Eat"), (crate::AUTOTOOL_ON, true, "Auto Tool")] {
        if !state.cfg.get_bool(key, default) {
            state.cfg.set(host, key, "true".to_owned());
            turned_on.push(name);
        }
    }
    turned_on
}

/// Die Farm-Bots laufen ohne dich: Auto Eat, Auto Tool und Auto Log an (Highway Builder auch
/// Auto Mend). Gibt zurück, welche es gerade angeschaltet hat.
pub fn turn_on_farm_helpers(host: &dyn ClientHost, state: &mut State, mend: bool) -> Vec<&'static str> {
    let mut turned_on = Vec::new();
    let mut list = vec![(crate::AUTOEAT_ON, false, "Auto Eat"), (crate::AUTOTOOL_ON, true, "Auto Tool"), (crate::AUTOLOG_ON, false, "Auto Log")];
    if mend {
        list.push((crate::mend::MEND_ON, true, "Auto Mend"));
    }
    for (key, default, name) in list {
        if !state.cfg.get_bool(key, default) {
            state.cfg.set(host, key, "true".to_owned());
            turned_on.push(name);
        }
    }
    turned_on
}

/// Was der Bot bisher geschafft hat (für die Meldung beim Anhalten).
fn progress(miner: &mut Miner) -> String {
    if let Some(job) = miner.clear.take() {
        return format!("{} blocks cleared", job.cleared);
    }
    if let Some(job) = miner.paths.take() {
        return format!("{} paths made", job.made);
    }
    if let Some(note) = miner.farm_note.take().filter(|_| miner.mode.farm()) {
        miner.raid = None;
        miner.pillar = None;
        miner.highway = None;
        return note;
    }
    if let Some(job) = miner.raid.take() {
        return format!("{} raiders killed, {} bottles drunk", job.kills, job.drinks);
    }
    if let Some(job) = miner.pillar.take() {
        return format!("{} obsidian", job.mined);
    }
    if let Some(job) = miner.highway.take() {
        return format!("{} blocks of highway", job.built);
    }
    format!("{} ores mined", miner.mined)
}

pub fn stop(host: &mut dyn ClientHost, state: &mut State, why: &str) {
    if !state.miner.active {
        return;
    }
    state.miner.active = false;
    state.miner.target = None;
    state.miner.pack = None;
    state.miner.guard = true;
    release(host, &mut state.miner);
    state.tool_lock = false;
    let _ = host.set_mapping_down("key.use", false);
    let line = format!("{why} ({})", progress(&mut state.miner));
    let _ = host.chat_line(Text::literal(named(line)));
}

/// Alles anhalten und nicht weiter aufpassen (vor dem Ausloggen durch Auto Log, `.stop`).
pub fn stop_all(host: &mut dyn ClientHost, state: &mut State, why: &str) {
    stop(host, state, why);
    state.miner.guard = false;
}

/// Gibt die Tasten an den Spieler zurück (so wie seine echten Tasten gerade sind).
fn release(host: &mut dyn ClientHost, miner: &mut Miner) {
    if !miner.holding {
        return;
    }
    miner.holding = false;
    for key in ["key.attack", "key.forward", "key.back", "key.left", "key.right", "key.jump", "key.sprint", "key.sneak"] {
        let held = host.mapping_physical_down(key) == Ok(Some(true));
        let _ = host.set_mapping_down(key, held);
    }
}

fn keys(host: &mut dyn ClientHost, miner: &mut Miner, attack: bool, forward: bool, jump: bool) {
    move_keys(host, miner, attack, [forward, false, false, false], jump);
}

/// Alle Tasten auf einmal: Angriff, [vor, zurück, links, rechts], Sprung.
fn move_keys(host: &mut dyn ClientHost, miner: &mut Miner, attack: bool, walk: [bool; 4], jump: bool) {
    miner.holding = true;
    let _ = host.set_mapping_down("key.attack", attack);
    for (key, down) in ["key.forward", "key.back", "key.left", "key.right"].into_iter().zip(walk) {
        let _ = host.set_mapping_down(key, down);
    }
    let _ = host.set_mapping_down("key.jump", jump);
    let _ = host.set_mapping_down("key.sprint", false);
}

/// Welche Lauftasten bringen einen mit Blickrichtung `yaw` zu `d` (x, z)? Ohne den Kopf zu drehen:
/// vor/zurück und seitwärts (links/rechts) einzeln.
pub fn walk_keys(yaw: f32, d: [f64; 2]) -> [bool; 4] {
    let y = f64::from(yaw).to_radians();
    let forward = -y.sin() * d[0] + y.cos() * d[1];
    let left = y.cos() * d[0] + y.sin() * d[1];
    let t = 0.08;
    [forward > t, forward < -t, left > t, left < -t]
}

// ------------------------------------------------------------------ Welt lesen

#[derive(PartialEq, Clone, Copy, Debug)]
enum Cell {
    Open,
    Solid,
    Lava,
    Unknown,
}

// Zwischenspeicher, damit die Wegsuche nicht jeden Block hundertmal beim Spiel erfragt:
// welcher Zustand an welcher Stelle steht (nur für diesen Tick) und was ein Zustand ist (immer).
thread_local! {
    static AT: RefCell<HashMap<[i32; 3], (Option<BlockState>, u32)>> = RefCell::new(HashMap::new());
    /// Der aktuelle Tick und wo der Spieler steht (dort ändert sich die Welt durch den Bot).
    static NOW: std::cell::Cell<(u32, [i32; 3])> = const { std::cell::Cell::new((0, [0; 3])) };
    /// Hat der Spieler gerade Füllblöcke in der Hotbar (für Säulen)?
    static PILLAR_OK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Nur freiliegende Erze (gegen Anti-X-Ray)?
    static EXPOSED_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Läuft gerade Clear Area (dann melden sich die gemeinsamen Teile unter diesem Namen)?
    static CLEARING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Läuft gerade Path Maker?
    static PATHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Läuft gerade ein Farm-Bot (sein Name für die gemeinsamen Meldungen)?
    static BOT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    /// Zuletzt angeklickte Tür und wann (nicht gleich noch einmal klicken, sonst geht sie wieder zu).
    static DOOR_CLICK: std::cell::Cell<Option<([i32; 3], u32)>> = const { std::cell::Cell::new(None) };
    static INFO: RefCell<HashMap<BlockState, (Cell, Rc<str>)>> = RefCell::new(HashMap::new());
    static HARD: RefCell<HashMap<BlockState, f32>> = RefCell::new(HashMap::new());
}

/// Wo die Drops eines abgebauten Blocks liegen: sie fallen nach unten, bis Boden kommt.
fn landing(h: &dyn Host, level: LevelRef, pos: [i32; 3]) -> [i32; 3] {
    let mut at = pos;
    for _ in 0..6 {
        if cell(h, level, add(at, [0, -1, 0])) != Cell::Open {
            break;
        }
        at = add(at, [0, -1, 0]);
    }
    at
}

/// Am Anfang jedes Ticks. Blöcke in der Nähe (dort gräbt der Bot, fällt Kies) werden jeden Tick
/// neu gelesen, alles weiter weg höchstens alle 2 Sekunden.
fn forget_blocks(tick: u32, feet: [i32; 3]) {
    NOW.with(|n| n.set((tick, feet)));
    // Ganz selten aufräumen, damit der Speicher nicht wächst (alte Einträge laufen sonst nur ab).
    if tick % 1200 == 0 {
        AT.with(|at| at.borrow_mut().clear());
    }
}

fn state_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<BlockState> {
    let (tick, feet) = NOW.with(|n| n.get());
    let near = (pos[0] - feet[0]).abs() <= 6 && (pos[1] - feet[1]).abs() <= 6 && (pos[2] - feet[2]).abs() <= 6;
    if let Some((known, at_tick)) = AT.with(|at| at.borrow().get(&pos).copied())
        && (if near { at_tick == tick } else { tick.wrapping_sub(at_tick) < 100 })
    {
        return known;
    }
    let state = level.block_state(host, pos);
    AT.with(|at| at.borrow_mut().insert(pos, (state, tick)));
    state
}

fn info(host: &dyn Host, state: BlockState) -> (Cell, Rc<str>) {
    if let Some(known) = INFO.with(|i| i.borrow().get(&state).cloned()) {
        return known;
    }
    let full = host.block_state_string(state).unwrap_or_default();
    let id: Rc<str> = Rc::from(full.split('[').next().unwrap_or_default());
    let kind = if id.as_ref() == "minecraft:lava" {
        Cell::Lava
    } else if host.block_states().replaceable(state) == Some(true) || hand_door(&id) || flat(&id) {
        // Holztüren und Zauntore macht er per Rechtsklick auf (`open_door`): für die Wegsuche frei.
        // Teppiche und Druckplatten sind flach: man läuft einfach darüber.
        Cell::Open
    } else {
        Cell::Solid
    };
    INFO.with(|i| i.borrow_mut().insert(state, (kind, id.clone())));
    (kind, id)
}

/// Flach (1/16 Block hoch, ohne Sprung zu betreten): Teppiche und Druckplatten.
fn flat(id: &str) -> bool {
    id.ends_with("_carpet") || id.ends_with("_pressure_plate")
}

/// Holztür oder Zauntor: mit der Hand zu öffnen (Eisentüren brauchen Redstone).
fn hand_door(id: &str) -> bool {
    (id.ends_with("_door") && !id.ends_with("iron_door")) || id.ends_with("_fence_gate")
}

/// Zaun, Mauer oder Zauntor: 1,5 Blöcke hoch, darauf kann man nicht springen.
fn tall(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let id = block_id(host, level, pos);
    id.ends_with("_fence") || id.ends_with("_wall") || id.ends_with("_fence_gate")
}

/// Eine geschlossene Holztür (oder ein Zauntor) an `pos`.
fn closed_door(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    state_at(host, level, pos).is_some_and(|st| {
        hand_door(&info(host, st).1) && host.block_state_string(st).is_some_and(|f| f.contains("open=false"))
    })
}

/// Eine geschlossene Tür im Weg: hinschauen und einmal rechtsklicken. `true`: kümmert sich darum.
fn open_door(host: &mut dyn ClientHost, state: &mut State, v: &View, cells: &[[i32; 3]]) -> bool {
    let h: &dyn Host = &*host;
    let Some(door) = cells.iter().copied().find(|p| closed_door(h, v.level, *p)) else {
        return false;
    };
    keys(host, &mut state.miner, false, false, false);
    let now = state.miner.ticks;
    // Gerade geklickt: auf die Antwort des Servers warten (die Tür geht dann auf).
    if DOOR_CLICK.with(|c| c.get()).is_some_and(|(p, t)| p == door && now.wrapping_sub(t) < 15) {
        return true;
    }
    // Auf das Türblatt zielen, nicht auf die Blockmitte: das Blatt füllt nur einen Rand des Blocks.
    // Punkte im Block durchprobieren, bis ein Strahl wirklich die Tür trifft (beide Hälften).
    let halves = [door, add(door, [0, 1, 0]), add(door, [0, -1, 0])];
    let point = halves
        .iter()
        .filter(|p| hand_door(&block_id(&*host, v.level, **p)))
        .find_map(|p| visible_point(&*host, v, *p))
        .unwrap_or(center(door));
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 30.0);
    let on_door = matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos, .. })
        if [pos.x, pos.z] == [door[0], door[2]] && (pos.y - door[1]).abs() <= 1);
    if aimed && on_door {
        let _ = host.click_mapping("key.use");
        DOOR_CLICK.with(|c| c.set(Some((door, now))));
    }
    true
}

// ------------------------------------------------------------------ Echte Kollision

/// Halbe Breite des Spielers (0,6) und seine Höhe; Stufenhöhe (darüber läuft er ohne Sprung).
const HALF_W: f64 = 0.3;
const BODY_H: f64 = 1.79;
const STEP_H: f64 = 0.6;

/// Die echten Kollisionskästen in `bx` (Weltkoordinaten), ohne die von Holztüren und Zauntoren (die
/// macht er auf). `None`: nicht geladen.
fn solid_boxes(h: &dyn Host, level: LevelRef, bx: [f64; 6]) -> Option<Vec<[f64; 6]>> {
    let boxes = level.collision_boxes(h, bx)?;
    Some(
        boxes
            .into_iter()
            .filter(|b| {
                let cell = [b[0].floor() as i32, b[1].floor() as i32, b[2].floor() as i32];
                // Zauntore sind zu 1,5 Blöcke hoch (der Kasten ragt ins Feld darüber).
                let inside = b[3] <= f64::from(cell[0]) + 1.0 + 1e-6
                    && b[4] <= f64::from(cell[1]) + 1.5 + 1e-6
                    && b[5] <= f64::from(cell[2]) + 1.0 + 1e-6;
                !(inside && hand_door(&block_id(h, level, cell)))
            })
            .collect(),
    )
}

fn overlaps(a: &[f64; 6], b: &[f64; 6]) -> bool {
    a[0] < b[3] - 1e-4 && a[3] > b[0] + 1e-4 && a[1] < b[4] - 1e-4 && a[4] > b[1] + 1e-4 && a[2] < b[5] - 1e-4 && a[5] > b[2] + 1e-4
}

/// Ist der Raum `bx` frei (nichts, woran der Körper stößt)?
fn space_free(h: &dyn Host, level: LevelRef, bx: [f64; 6]) -> bool {
    space_free_from(h, level, bx, None)
}

/// Wie `space_free`, aber was in der Säule `from` (x, z) steht, zählt nicht: dort steht er schon
/// (z. B. dicht neben einem Zaunpfosten, nicht in der Feldmitte), also ist er daran vorbei.
fn space_free_from(h: &dyn Host, level: LevelRef, bx: [f64; 6], from: Option<[i32; 2]>) -> bool {
    solid_boxes(h, level, bx).is_some_and(|boxes| {
        boxes.iter().all(|b| {
            let own = from.is_some_and(|f| {
                let mid = [(b[0] + b[3]) / 2.0, (b[2] + b[5]) / 2.0];
                [mid[0].floor() as i32, mid[1].floor() as i32] == f
            });
            own || !overlaps(b, &bx)
        })
    })
}

/// Der Körper, wenn er auf Höhe `y0` (Füße) die Strecke von Feldmitte `a` nach Feldmitte `b` geht.
fn swept(a: [f64; 2], b: [f64; 2], y0: f64, y1: f64) -> [f64; 6] {
    [a[0].min(b[0]) - HALF_W, y0, a[1].min(b[1]) - HALF_W, a[0].max(b[0]) + HALF_W, y1, a[1].max(b[1]) + HALF_W]
}

/// Passt der Schritt von Feld `c` nach Feld `to` wirklich, mit den echten Formen (Türblätter,
/// Zäune, Glasscheiben, Falltüren halten auf; Teppiche, Schilder, Stufen bis 0,6 nicht)?
fn body_fits(h: &dyn Host, level: LevelRef, c: [i32; 3], to: [i32; 3]) -> bool {
    // Nie tiefer als 1 Block ins Wasser: waten (Füße nass, Kopf trocken, fester Grund) geht, schwimmen
    // nicht (dort ertrinkt er).
    if wet(h, level, add(to, [0, 1, 0])) || (wet(h, level, to) && (cell(h, level, add(to, [0, -1, 0])) != Cell::Solid || wet(h, level, add(to, [0, -1, 0])))) {
        return false;
    }
    let mid = |p: [i32; 3]| [f64::from(p[0]) + 0.5, f64::from(p[2]) + 0.5];
    let (a, b) = (mid(c), mid(to));
    let (cy, ty) = (f64::from(c[1]), f64::from(to[1]));
    if [c[0], c[2]] == [to[0], to[2]] {
        return true; // gerade hoch/runter: Säule oder Graben, das prüft die Wegsuche selbst
    }
    let own = Some([c[0], c[2]]);
    match to[1] - c[1] {
        // eben: oberhalb der Stufenhöhe frei
        0 => space_free_from(h, level, swept(a, b, cy + STEP_H, cy + BODY_H), own),
        // hoch: erst in die Höhe (über dem eigenen Feld frei), dann hinüber
        1 => space_free_from(h, level, swept(a, a, cy + 1.0, ty + BODY_H), own) && space_free_from(h, level, swept(a, b, ty + 0.01, ty + BODY_H), own),
        // runter: hinüber auf alter Höhe, dann im Zielfeld frei bis unten
        _ => space_free_from(h, level, swept(a, b, cy + STEP_H, cy + BODY_H), own) && space_free(h, level, swept(b, b, ty + 0.01, cy + BODY_H)),
    }
}

/// Natürlich gewachsen (darf Path Maker zum Freigraben abbauen): Erde, Stein, Sand, Kies,
/// Riesenpilze … nie Gebautes (Bretter, Glas, Ziegel, Türen, Zäune).
pub fn natural(id: &str) -> bool {
    let n = id.strip_prefix("minecraft:").unwrap_or(id);
    [
        "dirt", "coarse_dirt", "rooted_dirt", "mycelium", "grass_block", "podzol", "dirt_path", "mud", "clay", "gravel", "sand", "red_sand",
        "stone", "andesite", "diorite", "granite", "deepslate", "tuff", "calcite", "netherrack", "sandstone", "red_sandstone",
        "brown_mushroom_block", "red_mushroom_block", "mushroom_stem", "snow_block", "ice", "moss_block",
    ]
    .contains(&n)
}

/// Welches Werkzeug für einen Block beim Freigraben: Spitzhacke, Axt oder Schaufel.
pub fn tool_kind(id: &str) -> &'static str {
    let n = id.strip_prefix("minecraft:").unwrap_or(id);
    if n.contains("stone") || n.contains("ore") || ["andesite", "diorite", "granite", "deepslate", "tuff", "calcite", "netherrack", "ice"].iter().any(|s| n.contains(s)) {
        "_pickaxe"
    } else if n.contains("mushroom") {
        "_axe"
    } else {
        "_shovel"
    }
}

thread_local! {
    /// Path Maker darf gerade graben (um sich aus einer Sackgasse zu befreien).
    pub static DIG_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    // Sperrzonen (x1 z1 x2 z2, alle Höhen), z. B. das Bienenhaus: da geht der Bot nie hindurch.
    pub static AVOID: RefCell<Vec<[i32; 4]>> = const { RefCell::new(Vec::new()) };
}

/// Liegt das Feld in einer Sperrzone?
pub fn avoided(p: [i32; 3]) -> bool {
    AVOID.with(|a| a.borrow().iter().any(|z| p[0] >= z[0] && p[0] <= z[2] && p[2] >= z[1] && p[2] <= z[3]))
}

/// Eine gerade Linie von `from` (Füße) zur Mitte von `to` auf gleicher Höhe: frei für den Körper,
/// mit festem Boden darunter und ohne Lava in der Nähe?
fn line_walkable(h: &dyn Host, level: LevelRef, from: [f64; 3], to: [i32; 3]) -> bool {
    let target = [f64::from(to[0]) + 0.5, f64::from(to[2]) + 0.5];
    let y = f64::from(to[1]);
    let (dx, dz) = (target[0] - from[0], target[1] - from[2]);
    let len = (dx * dx + dz * dz).sqrt();
    let steps = (len / 0.25).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = f64::from(i) / f64::from(steps);
        let p = [from[0] + dx * t, from[2] + dz * t];
        let cellp = [p[0].floor() as i32, to[1], p[1].floor() as i32];
        // Boden unter allen vier Ecken des Körpers (er soll nicht über eine Kante rutschen).
        for (ox, oz) in [(-HALF_W, -HALF_W), (HALF_W, -HALF_W), (-HALF_W, HALF_W), (HALF_W, HALF_W)] {
            let q = [(p[0] + ox).floor() as i32, to[1] - 1, (p[1] + oz).floor() as i32];
            if cell(h, level, q) != Cell::Solid || tall(h, level, q) {
                return false;
            }
        }
        // Geschlossene Tür oder Zauntor: erst aufmachen (das macht `step_then`), nicht hineinrennen.
        if lava_zone(h, level, cellp) || wet(h, level, add(cellp, [0, 1, 0])) || avoided(cellp) || closed_door(h, level, cellp) || closed_door(h, level, add(cellp, [0, 1, 0])) {
            return false;
        }
    }
    space_free(h, level, swept([from[0], from[2]], target, y + STEP_H, y + BODY_H))
}

/// Fließend laufen: statt Feld für Feld anzuhalten und mittig auszurichten, auf den fernsten
/// Wegpunkt zielen, den er in gerader Linie (frei, mit Boden, ohne Lava) erreicht, und sprinten.
/// Erreichte Wegfelder fallen vorn weg. `false`: hier nicht (Stufe, Tür, Ecke) - dann `step_then`.
fn glide(host: &mut dyn ClientHost, state: &mut State, v: &View, path: &mut Vec<[i32; 3]>) -> bool {
    let now = state.miner.ticks;
    if now < state.miner.glide_off_until || path.len() < 3 {
        return false;
    }
    // Schon ein Stück weiter auf dem Weg (abgekürzt): die Felder davor streichen.
    if let Some(i) = path.iter().take(12).position(|c| *c == v.feet) {
        path.drain(..=i);
        state.miner.path_from = Some(v.feet);
        if path.len() < 3 {
            return false;
        }
    }
    let h: &dyn Host = &*host;
    // Der fernste Punkt auf gleicher Höhe, den er geradeaus erreicht.
    let mut far = None;
    for (i, c) in path.iter().enumerate().take(10) {
        if c[1] != v.feet[1] || cell(h, v.level, *c) != Cell::Open || cell(h, v.level, add(*c, [0, 1, 0])) != Cell::Open {
            break;
        }
        if line_walkable(h, v.level, v.pos, *c) {
            far = Some(i);
        } else if i >= 2 {
            break;
        }
    }
    let Some(k) = far.filter(|k| *k >= 1) else {
        return false;
    };
    let goal = path[k];
    let room = |p: [i32; 3]| cell(h, v.level, add(p, [0, 2, 0])) == Cell::Open && cell(h, v.level, add(p, [0, 3, 0])) == Cell::Open;
    let roomy = k >= 4 && room(v.feet) && path.iter().take(k + 1).all(|c| room(*c));
    // Ein wenig über den Punkt hinaus zielen (er soll durchlaufen, nicht abbremsen).
    let aim = [f64::from(goal[0]) + 0.5, v.eye[1] - 0.6, f64::from(goal[2]) + 0.5];
    let mut want = aim_angles(v.eye, aim);
    want[1] = want[1].clamp(8.0, 25.0);
    look_at_speed(host, state, v.rot, want, 24.0);
    // Erst losrennen, wenn er grob in die Richtung schaut (sonst läuft er einen Bogen).
    let facing = angle_diff(v.rot[0], want[0]).abs() < 35.0;
    // Hängengeblieben (Kante, Ecke): eine Weile wieder Feld für Feld.
    let moved = dist(v.pos, state.miner.last_pos);
    state.miner.last_pos = v.pos;
    if facing && moved < 0.03 {
        state.miner.glide_stuck += 1;
        if state.miner.glide_stuck > 8 {
            state.miner.glide_stuck = 0;
            state.miner.glide_off_until = now.wrapping_add(60);
            return false;
        }
    } else {
        state.miner.glide_stuck = 0;
    }
    // Sprint-Sprünge auf langen freien Strecken mit Platz nach oben.
    let hop_gap = 30 + (state.miner.jitter_seed >> 20) % 30;
    let hop = facing && roomy && now.wrapping_sub(state.miner.last_hop) > hop_gap;
    if hop {
        state.miner.last_hop = now;
    }
    keys(host, &mut state.miner, false, facing, hop);
    let _ = host.set_mapping_down("key.sprint", facing);
    true
}

/// Ein Punkt in Block `pos`, den ein Strahl von den Augen aus zuerst trifft (für Türen, Betten …:
/// Formen, die den Block nicht ganz füllen); der dem Blick am nächsten. `None`: von hier unsichtbar.
fn visible_point(host: &dyn ClientHost, v: &View, pos: [i32; 3]) -> Option<[f64; 3]> {
    let h: &dyn Host = host;
    let look = crate::look_dir(v.rot[0], v.rot[1]);
    let steps = [0.1, 0.3, 0.5, 0.7, 0.9];
    let mut best: Option<([f64; 3], f64)> = None;
    for fx in steps {
        for fy in steps {
            for fz in steps {
                let point = [f64::from(pos[0]) + fx, f64::from(pos[1]) + fy, f64::from(pos[2]) + fz];
                let d = dist(point, v.eye);
                if !(0.1..=4.2).contains(&d) {
                    continue;
                }
                let far = [
                    v.eye[0] + (point[0] - v.eye[0]) * 1.5,
                    v.eye[1] + (point[1] - v.eye[1]) * 1.5,
                    v.eye[2] + (point[2] - v.eye[2]) * 1.5,
                ];
                let Some(hit) = v.level.clip_old(h, v.eye, far, ClipBlock::Outline, ClipFluid::None) else {
                    continue;
                };
                if hit.miss || hit.block != pos {
                    continue;
                }
                let dir = [(point[0] - v.eye[0]) / d, (point[1] - v.eye[1]) / d, (point[2] - v.eye[2]) / d];
                // Etwas in die Form hinein zielen (nicht auf die Kante, die streift das Fadenkreuz nur),
                // und nur, wo auch die Nachbarstrahlen treffen (fester Treffer statt Streifschuss).
                let inner = [hit.location[0] + dir[0] * 0.06, hit.location[1] + dir[1] * 0.06, hit.location[2] + dir[2] * 0.06];
                let solid = [[0.04, 0.0, 0.0], [-0.04, 0.0, 0.0], [0.0, 0.04, 0.0], [0.0, -0.04, 0.0], [0.0, 0.0, 0.04], [0.0, 0.0, -0.04]]
                    .iter()
                    .all(|o| {
                        let q = [inner[0] + o[0], inner[1] + o[1], inner[2] + o[2]];
                        let qf = [v.eye[0] + (q[0] - v.eye[0]) * 1.5, v.eye[1] + (q[1] - v.eye[1]) * 1.5, v.eye[2] + (q[2] - v.eye[2]) * 1.5];
                        v.level.clip_old(h, v.eye, qf, ClipBlock::Outline, ClipFluid::None).is_some_and(|c| !c.miss && c.block == pos)
                    });
                if !solid {
                    continue;
                }
                let off = 1.0 - (dir[0] * look[0] + dir[1] * look[1] + dir[2] * look[2]);
                if best.is_none_or(|(_, b)| off < b) {
                    best = Some((inner, off));
                }
            }
        }
    }
    best.map(|(p, _)| p)
}

/// Wie lange (in Ticks, ungefähr) das Abbauen von `pos` dauert, wie bei Baritone: Härte durch
/// Werkzeug-Tempo. Unzerstörbares (Härte < 0) kostet unendlich.
fn break_ticks(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<u32> {
    let state = state_at(host, level, pos)?;
    let hard = hardness(host, state);
    if hard < 0.0 {
        return None;
    }
    // Spitzhacke/Schaufel aus Eisen bis Diamant: Tempo ~6–8 → Stein ≈ 6 Ticks, Tiefenschiefer ≈ 12.
    Some(2 + (hard * 30.0 / 7.0).ceil() as u32)
}

/// Härte eines Blockzustands (gemerkt); kleiner 0 heißt unzerstörbar (Bedrock, Barriere …).
fn hardness(host: &dyn Host, state: BlockState) -> f32 {
    HARD.with(|m| m.borrow().get(&state).copied()).unwrap_or_else(|| {
        let v = host.block_states().destroy_speed(state).unwrap_or(1.5);
        HARD.with(|m| m.borrow_mut().insert(state, v));
        v
    })
}

fn cell(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Cell {
    match state_at(host, level, pos) {
        Some(state) => match info(host, state) {
            (Cell::Solid, id) if passable(host, level, pos, state, &id) => Cell::Open,
            (kind, _) => kind,
        },
        None => Cell::Unknown,
    }
}

thread_local! {
    /// Blockzustände ohne Kollision (Schilder, Fackeln, Knöpfe, Banner …): gemerkt.
    static PASS: RefCell<HashMap<BlockState, bool>> = RefCell::new(HashMap::new());
}

/// Ohne Kollision: man läuft hindurch (ein Wandschild auf Kopfhöhe hält niemanden auf). Nicht
/// Spinnennetz, Pulverschnee und Beerenbüsche: die halten fest oder tun weh.
fn passable(host: &dyn Host, level: LevelRef, pos: [i32; 3], state: BlockState, id: &str) -> bool {
    if let Some(known) = PASS.with(|m| m.borrow().get(&state).copied()) {
        return known;
    }
    let trap = ["minecraft:cobweb", "minecraft:powder_snow", "minecraft:sweet_berry_bush"].contains(&id);
    // `block_shape` gibt es auf dem Client nicht: den Platz des Blocks auf Kollisionen prüfen.
    let [x, y, z] = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
    let cell_box = [x + 0.01, y + 0.01, z + 0.01, x + 0.99, y + 0.99, z + 0.99];
    let free = !trap && level.has_collisions(host, cell_box) == Some(false);
    PASS.with(|m| m.borrow_mut().insert(state, free));
    free
}

fn block_id(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Rc<str> {
    match state_at(host, level, pos) {
        Some(state) => info(host, state).1,
        None => Rc::from(""),
    }
}

fn falls(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let id = block_id(host, level, pos);
    id.ends_with("gravel") || id.ends_with("sand") || id.ends_with("concrete_powder")
}

/// Lava an `pos` oder direkt daneben (6 Seiten).
fn near_lava(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    std::iter::once([0, 0, 0])
        .chain(SIDES)
        .any(|d| cell(host, level, add(pos, d)) == Cell::Lava)
}

/// Grenzt der Block an mindestens einer Seite an Luft oder Flüssigkeit? Nur solche Erze zeigt
/// ein Anti-X-Ray-Plugin echt an; ganz eingeschlossene können Attrappen sein.
fn exposed(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    SIDES.iter().any(|d| matches!(cell(host, level, add(pos, *d)), Cell::Open | Cell::Lava))
}

/// Steht an `pos` (noch) ein gewähltes Erz? Anti-X-Ray-Plugins zeigen aus der Ferne falsche Erze,
/// die sich beim Näherkommen in Stein/Deepslate/Tuff verwandeln: dann ist das Ziel hinfällig.
fn still_ore(state: &State, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    is_wanted(&block_id(host, level, pos), &wanted_ores(state))
}

/// Darf dieses Erz angegangen werden? Nicht, wenn Lava daran grenzt (beim Abbauen flösse sie in
/// das Loch), und mit „Only exposed ores“ nur freiliegende.
fn minable_ore(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    !lava_touches(host, level, pos) && (!EXPOSED_ONLY.with(|e| e.get()) || exposed(host, level, pos))
}

/// Grenzt Lava an einer der sechs Seiten an `pos` (dahinter, darüber, daneben)?
/// Rund um ein Feld, in dem er laufen will: 1 Block zur Seite (auch schräg), von 1 darunter bis
/// 3 darüber. Fließende und herabfallende Lava breitet sich aus; da hält er Abstand.
const LAVA_ZONE: [[i32; 3]; 45] = {
    let mut out = [[0; 3]; 45];
    let mut i = 0;
    let mut dy = -1;
    while dy <= 3 {
        let mut dx = -1;
        while dx <= 1 {
            let mut dz = -1;
            while dz <= 1 {
                out[i] = [dx, dy, dz];
                i += 1;
                dz += 1;
            }
            dx += 1;
        }
        dy += 1;
    }
    out
};

fn lava_zone(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    LAVA_ZONE.iter().any(|d| cell(host, level, add(pos, *d)) == Cell::Lava)
}

/// Lava nah an ihm (wie `LAVA_ZONE`: 1 Block zur Seite, auch schräg, von 1 darunter bis 3 über den
/// Füßen): die nächste, wenn es eine gibt.
pub(crate) fn lava_close(host: &dyn Host, level: LevelRef, feet: [i32; 3]) -> Option<[i32; 3]> {
    let mut best: Option<([i32; 3], i32)> = None;
    for dx in -1..=1 {
        for dz in -1..=1 {
            for dy in -1..=3 {
                let p = add(feet, [dx, dy, dz]);
                if cell(host, level, p) == Cell::Lava {
                    let d = dx * dx + dz * dz;
                    if best.is_none_or(|(_, b)| d < b) {
                        best = Some((p, d));
                    }
                }
            }
        }
    }
    best.map(|(p, _)| p)
}

fn lava_touches(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    SIDES.iter().any(|d| cell(host, level, add(pos, *d)) == Cell::Lava)
}

/// Wasser (auch Seegras, Kelp, Blasensäulen): da läuft er nicht hinein.
fn wet(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let id = block_id(host, level, pos);
    id.ends_with("water") || id.contains("seagrass") || id.contains("kelp") || id.ends_with("bubble_column")
}

/// Im Wasser: Kopf hoch, springen (schwimmt nach oben) und zum nächsten trockenen Ufer.
/// `true`: kümmert sich gerade darum.
fn swim(host: &mut dyn ClientHost, state: &mut State, v: &View) -> bool {
    let (under, in_water, air) = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        let Some(e) = client.local_player().map(|p| p.entity()) else {
            return false;
        };
        (e.is_under_water(h).unwrap_or(false), e.is_in_water(h).unwrap_or(false), e.air_supply(h).unwrap_or(300))
    };
    // Waten (nur die Füße nass) ist in Ordnung: erst wenn der Kopf untertaucht oder die Luft knapp wird.
    let _ = in_water;
    // Schwimmt er gerade einen geplanten Weg übers Wasser: weiter so, solange genug Luft da ist.
    if state.miner.crossing != 0 && state.miner.ticks.wrapping_sub(state.miner.crossing) < 10 && air >= 150 {
        return false;
    }
    if !under && air >= 300 {
        if state.miner.swimming {
            state.miner.swimming = false;
            state.miner.search = None;
            state.miner.path_from = None;
            reset_mode_path(state);
        }
        return false;
    }
    if !state.miner.swimming {
        state.miner.swimming = true;
        // Höchstens alle 30 s melden (beim Waten taucht der Kopf manchmal kurz unter).
        if state.miner.swim_said == 0 || state.miner.ticks.wrapping_sub(state.miner.swim_said) > 600 {
            state.miner.swim_said = state.miner.ticks.max(1);
            say(host, "Legit Mine: in the water, swimming to the shore".to_owned());
        }
    }
    // Das nächste trockene Ufer: Feld mit festem Boden, Füße und Kopf frei und nicht nass. Ufer, an
    // die er nicht herankommt (Wand zu hoch, Überhang), werden für eine Weile übergangen.
    let now = state.miner.ticks;
    let h: &dyn Host = &*host;
    let bad = SWIM_TRACK.with(|t| t.borrow().bad.clone());
    let mut shore: Option<([i32; 3], i32)> = None;
    for dx in -10..=10 {
        for dz in -10..=10 {
            for dy in -1..=4 {
                let p = add(v.feet, [dx, dy, dz]);
                if bad.iter().any(|(b, until)| *b == p && now.wrapping_sub(*until) > u32::MAX / 2) {
                    continue;
                }
                let ok = cell(h, v.level, add(p, [0, -1, 0])) == Cell::Solid
                    && !wet(h, v.level, add(p, [0, -1, 0]))
                    && cell(h, v.level, p) == Cell::Open
                    && cell(h, v.level, add(p, [0, 1, 0])) == Cell::Open
                    && !wet(h, v.level, p)
                    && !wet(h, v.level, add(p, [0, 1, 0]))
                    && !lava_zone(h, v.level, p);
                let d = dx * dx + dz * dz + dy * dy * 2;
                if ok && shore.is_none_or(|(_, b)| d < b) {
                    shore = Some((p, d));
                }
            }
        }
    }
    // Luft zum Atmen: das nächste freie, trockene Feld, zu dem ein gerader Weg nur durch Wasser oder
    // Luft führt (direkt nach oben, wenn da nichts im Weg ist).
    let breath = if under {
        let mut best: Option<([i32; 3], i32)> = None;
        for dx in -6..=6 {
            for dz in -6..=6 {
                for dy in -1..=8 {
                    let p = add(v.feet, [dx, dy, dz]);
                    if cell(h, v.level, p) != Cell::Open || wet(h, v.level, p) {
                        continue;
                    }
                    let d = dx * dx + dz * dz + dy * dy;
                    if best.is_some_and(|(_, b)| d >= b) {
                        continue;
                    }
                    let from = v.eye;
                    let to = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5];
                    let len = ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
                    let n = (len * 4.0).ceil().max(1.0) as i32;
                    let clear = (1..n).all(|i| {
                        let t = f64::from(i) / f64::from(n);
                        let q = [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, from[2] + (to[2] - from[2]) * t];
                        cell(h, v.level, [q[0].floor() as i32, q[1].floor() as i32, q[2].floor() as i32]) != Cell::Solid
                    });
                    if clear {
                        best = Some((p, d));
                    }
                }
            }
        }
        best.map(|(p, _)| p)
    } else {
        None
    };
    // Fortschritt: kommt er dem Ufer nicht näher (oder taucht er nicht auf), anderes Ziel.
    let urgent = under && air < 200;
    SWIM_TRACK.with(|t| {
        let mut t = t.borrow_mut();
        t.bad.retain(|(_, until)| now.wrapping_sub(*until) > u32::MAX / 2);
        if let Some((p, _)) = shore {
            let c = [f64::from(p[0]) + 0.5, f64::from(p[2]) + 0.5];
            let d = ((c[0] - v.pos[0]).powi(2) + (c[1] - v.pos[2]).powi(2)).sqrt();
            match t.shore {
                Some((q, best, at)) if q == p => {
                    if d < best - 0.3 {
                        t.shore = Some((p, d, now));
                    } else if now.wrapping_sub(at) > SWIM_GIVE_UP {
                        t.bad.push((p, now.wrapping_add(1200)));
                        t.shore = None;
                    }
                }
                _ => t.shore = Some((p, d, now)),
            }
        }
        if under {
            match t.rise {
                Some((y, _)) if v.eye[1] > y + 0.3 => t.rise = Some((v.eye[1], now)),
                Some((y, at)) => {
                    if now.wrapping_sub(at) > 20 {
                        t.blocked = now;
                    }
                    t.rise = Some((y, at));
                }
                None => t.rise = Some((v.eye[1], now)),
            }
        } else {
            t.rise = None;
        }
    });
    let blocked = SWIM_TRACK.with(|t| t.borrow().blocked != 0 && now.wrapping_sub(t.borrow().blocked) < 100);
    if blocked {
        SWIM_TRACK.with(|t| t.borrow_mut().rise = Some((v.eye[1], now)));
    }
    // Ganz unten oder keine Luft mehr: erst nach oben (oder, wenn darüber etwas ist, zur nächsten
    // Luft hin); sonst schwimmend zum Ufer (Kopf leicht hoch).
    let (want, forward) = if urgent && (blocked || air < 100) && let Some(p) = breath.filter(|p| p[0] != v.feet[0] || p[2] != v.feet[2]) {
        (aim_angles(v.eye, [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5]), true)
    } else {
        match shore {
            Some((p, _)) if !urgent => {
                let mut a = aim_angles(v.eye, [f64::from(p[0]) + 0.5, f64::from(p[1]) + 1.0, f64::from(p[2]) + 0.5]);
                a[1] = a[1].min(-10.0);
                (a, true)
            }
            _ => ([v.rot[0], -70.0], false),
        }
    };
    if urgent && air < 60 && state.miner.swim_said != 0 && now.wrapping_sub(state.miner.swim_said) > 100 && breath.is_none() {
        state.miner.swim_said = now.max(1);
        say(host, "Legit Mine: under water and no air in reach, help!".to_owned());
    }
    look_at_speed(host, state, v.rot, want, 30.0);
    keys(host, &mut state.miner, false, forward, true);
    let _ = host.set_mapping_down("key.sprint", false);
    true
}

/// Wie lange er ohne näherzukommen auf ein Ufer zuschwimmt, bevor er ein anderes nimmt.
const SWIM_GIVE_UP: u32 = 100;

#[derive(Default)]
struct SwimTrack {
    shore: Option<([i32; 3], f64, u32)>,
    bad: Vec<([i32; 3], u32)>,
    rise: Option<(f64, u32)>,
    blocked: u32,
}

thread_local! {
    static SWIM_TRACK: RefCell<SwimTrack> = RefCell::new(SwimTrack::default());
}

/// Nach dem Schwimmen: der alte Weg gilt nicht mehr.
fn reset_mode_path(state: &mut State) {
    if let Mode::Path { path } = &mut state.miner.mode {
        path.clear();
    }
}

/// Ausloggen, wenn das Leben auf die Grenze (Standard 8 = 4 Herzen) oder darunter fällt.
fn should_log_out(state: &State, health: f32) -> bool {
    let limit = state.cfg.get_f64(MINER_LOGOUT, 8.0) as f32;
    limit > 0.0 && health > 0.0 && health <= limit
}

/// Vor dem Start eines Bots: liegt das Leben schon auf oder unter der Ausloggrenze, würde er
/// sofort ausloggen. Dann nicht starten, sondern Bescheid sagen. `true`: nicht starten.
pub fn too_hurt_to_start(host: &mut dyn ClientHost, state: &State, bot: &str) -> bool {
    let health = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        client.local_player().and_then(|p| LivingRef::new(p.entity()).health(h))
    };
    let Some(health) = health else {
        return false;
    };
    if should_log_out(state, health) {
        let limit = state.cfg.get_f64(MINER_LOGOUT, 8.0) / 2.0;
        say(host, format!("{bot}: only {:.1} hearts - the bots log out at {limit:.1}. Heal first.", health / 2.0));
        return true;
    }
    // Legit Mine und Clear Area halten bei „wenig Leben“ an (Path Maker ruht, die Farm-Bots machen
    // weiter): dann gar nicht erst anfangen.
    let min_health = state.cfg.get_f64(MINER_MIN_HEALTH, 10.0) as f32;
    if matches!(bot, "Legit Mine" | "Clear Area") && health <= min_health {
        say(host, format!("{bot}: only {:.1} hearts - it stops at {:.1}. Heal first.", health / 2.0, min_health / 2.0));
        return true;
    }
    false
}

/// Nicht aktiv, aber von selbst angehalten: weiter aufpassen, bis du selbst übernimmst.
fn guard(host: &mut dyn ClientHost, state: &mut State) {
    if !state.miner.guard {
        return;
    }
    let you = ["key.forward", "key.back", "key.left", "key.right", "key.jump", "key.attack", "key.use"]
        .iter()
        .any(|k| host.mapping_physical_down(k) == Ok(Some(true)));
    if you || host.local_player().is_none() {
        state.miner.guard = false;
        return;
    }
    let health = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        client.local_player().and_then(|p| LivingRef::new(p.entity()).health(h))
    };
    if let Some(health) = health
        && should_log_out(state, health)
    {
        log_out(host, state, health);
    }
}

/// Server (oder Einzelspielerwelt) verlassen, wie „Trennen“ im Pausenmenü, mit Grund.
fn log_out(host: &mut dyn ClientHost, state: &mut State, health: f32) {
    if state.miner.active {
        state.miner.active = false;
        state.miner.target = None;
        state.miner.pack = None;
        release(host, &mut state.miner);
    }
    state.miner.guard = false;
    let hearts = health / 2.0;
    let done = progress(&mut state.miner);
    let line = format!("Legit Mine logged you out at {hearts:.1} hearts ({done})");
    let _ = host.disconnect(Some(Text::literal(named(line))));
}

const SIDES: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
const FLAT: [[i32; 3]; 4] = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];

fn add(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// Liegt `p` im Quader `b` (kleinste und größte Ecke, beide eingeschlossen)?
fn in_box(p: [i32; 3], b: ([i32; 3], [i32; 3])) -> bool {
    (0..3).all(|i| p[i] >= b.0[i] && p[i] <= b.1[i])
}

fn center(p: [i32; 3]) -> [f64; 3] {
    [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5]
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Die Augen, wenn man in Feld `c` steht.
fn eye_at(c: [i32; 3]) -> [f64; 3] {
    [f64::from(c[0]) + 0.5, f64::from(c[1]) + 1.62, f64::from(c[2]) + 0.5]
}

// ------------------------------------------------------------------ Kopf drehen

/// Yaw/Pitch, um von `eye` auf `at` zu schauen (Minecraft-Winkel in Grad).
pub fn aim_angles(eye: [f64; 3], at: [f64; 3]) -> [f32; 2] {
    let (dx, dy, dz) = (at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]);
    let flat = (dx * dx + dz * dz).sqrt();
    let yaw = (-dx).atan2(dz).to_degrees();
    let pitch = -(dy.atan2(flat).to_degrees());
    [yaw as f32, pitch as f32]
}

/// Kleinster Winkelunterschied von `from` nach `to` (-180..180).
pub fn angle_diff(from: f32, to: f32) -> f32 {
    let mut d = (to - from) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    d
}

/// Ein Schritt der Kopfdrehung: menschlich (schnell am Anfang, langsam am Ende, mit Höchsttempo)
/// oder sofort.
pub fn turn_step(diff: f32, smooth: bool, max_speed: f32) -> f32 {
    if !smooth {
        return diff;
    }
    let eased = diff * 0.45;
    let min = 0.8_f32.min(diff.abs());
    let step = eased.abs().clamp(min, max_speed.max(1.0));
    step.copysign(diff)
}

/// Beschleunigung der Kopfdrehung (Grad/Tick²): aus einer Aufnahme echter Drehungen, die in
/// 2–3 Ticks ihre Spitze (30–60 °/Tick) erreichen und gegen Ende abbremsen.
const TURN_ACCEL: f32 = 8.0;

/// Ein Tick einer menschlichen Drehung um `diff` Grad bei Geschwindigkeit `vel`: anlaufen, höchstens
/// `max_speed`, und so bremsen, dass er am Ziel ankommt (Glockenkurve statt „erst schnell, dann
/// langsam“). Gibt (Schritt, neue Geschwindigkeit).
pub fn human_turn(diff: f32, vel: f32, max_speed: f32) -> (f32, f32) {
    if diff.abs() < 0.8 {
        return (diff, 0.0);
    }
    let want = (2.0 * TURN_ACCEL * diff.abs()).sqrt().min(max_speed.max(1.0)).copysign(diff);
    // Gegen die alte Richtung: erst bremsen.
    let vel = vel + (want - vel).clamp(-TURN_ACCEL, TURN_ACCEL);
    let step = if vel.abs() > diff.abs() && vel.signum() == diff.signum() { diff } else { vel };
    (step, vel)
}

/// Dreht den Kopf zu `want`; true, wenn er (fast) da ist.
#[track_caller]
fn look_at(host: &mut dyn ClientHost, state: &mut State, rot: [f32; 2], want: [f32; 2]) -> bool {
    let speed = state.cfg.get_f64(MINER_SPEED, 18.0) as f32;
    look_at_speed(host, state, rot, want, speed)
}

/// Wie `look_at`, mit eigenem Höchsttempo (Grad pro Tick).
#[track_caller]
fn look_at_speed(host: &mut dyn ClientHost, state: &mut State, rot: [f32; 2], want: [f32; 2], speed: f32) -> bool {
    let caller = std::panic::Location::caller();
    AIM_TRACE.with(|t| {
        let mut t = t.borrow_mut();
        t.push(format!("{}:{} want[{:.0},{:.0}]", caller.file().rsplit('/').next().unwrap_or(""), caller.line(), want[0], want[1]));
        if t.len() > 6 {
            t.remove(0);
        }
    });
    let smooth = state.cfg.get_bool(MINER_SMOOTH, true);
    let dy = angle_diff(rot[0], want[0]);
    let dp = want[1] - rot[1];
    state.miner.jitter_seed = state.miner.jitter_seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
    let jitter = if smooth {
        ((state.miner.jitter_seed >> 16) % 100) as f32 / 100.0 * 0.4 - 0.2
    } else {
        0.0
    };
    let (sy, sp) = if smooth {
        let [vy, vp] = state.miner.turn_vel;
        let (sy, vy) = human_turn(dy, vy, speed);
        let (sp, vp) = human_turn(dp, vp, speed);
        state.miner.turn_vel = [vy, vp];
        (sy, sp)
    } else {
        (dy, dp)
    };
    let yaw = rot[0] + sy + jitter;
    let pitch = (rot[1] + sp).clamp(-90.0, 90.0);
    let _ = host.set_local_rotation(yaw, pitch);
    dy.abs() < 4.0 && dp.abs() < 4.0
}

// ------------------------------------------------------------------ Ein Tick

/// Das Feld der Füße. Auf Trampelpfad, Ackerboden, Seelensand (etwas niedriger als ein Block)
/// stehen die Füße knapp unter der Blockgrenze: das ist trotzdem das Feld darüber, nicht der Block,
/// auf dem er steht (sonst „steht“ er in festem Boden und findet keinen Weg).
pub fn feet_cell(block: [i32; 3], pos: [f64; 3]) -> [i32; 3] {
    let y = (pos[1] + 0.07).floor() as i32;
    [block[0], y.max(block[1]), block[2]]
}

/// Steht er auf der Kante eines Nachbarblocks (unter dem eigenen Feld ist Luft): das Feld, auf dessen
/// Boden er wirklich steht (die Hitbox ist 0,6 breit und ragt hinüber). Sonst `feet`.
fn support_cell(h: &dyn Host, level: LevelRef, feet: [i32; 3], pos: [f64; 3]) -> [i32; 3] {
    let floor = |c: [i32; 3]| cell(h, level, add(c, [0, -1, 0])) == Cell::Solid;
    // Mitten im Sprung oder auf einer Stufe (Halbblock): so lassen. Knapp über einer Blockgrenze oder
    // knapp darunter (Trampelpfad und Ackerboden sind 15/16 hoch) steht er auf einer Kante.
    let frac = pos[1] - pos[1].floor();
    if floor(feet) || (frac > 0.07 && frac < 0.9) {
        return feet;
    }
    let mut best: Option<([i32; 3], f64)> = None;
    for dx in [-1, 0, 1] {
        for dz in [-1, 0, 1] {
            let c = add(feet, [dx, 0, dz]);
            // Nur Felder, in die die Hitbox wirklich hineinragt (Abstand zur Feldkante < 0,3).
            let near_x = (pos[0] - (f64::from(c[0]) + 0.5)).abs() < 0.8;
            let near_z = (pos[2] - (f64::from(c[2]) + 0.5)).abs() < 0.8;
            if c == feet || !near_x || !near_z || !floor(c) || cell(h, level, c) != Cell::Open {
                continue;
            }
            let d = (pos[0] - (f64::from(c[0]) + 0.5)).powi(2) + (pos[2] - (f64::from(c[2]) + 0.5)).powi(2);
            if best.is_none_or(|(_, b)| d < b) {
                best = Some((c, d));
            }
        }
    }
    best.map_or(feet, |(c, _)| c)
}

/// Alles, was ein Tick über den Spieler weiß.
pub(crate) struct View {
    level: LevelRef,
    feet: [i32; 3],
    pos: [f64; 3],
    eye: [f64; 3],
    rot: [f32; 2],
}

pub fn tick(host: &mut dyn ClientHost, state: &mut State) {
    if !state.miner.active {
        guard(host, state);
        // Auch angehalten (bis du übernimmst): nicht im Wasser stehen bleiben und ertrinken.
        if state.miner.guard && host.playing() && host.mod_screen().is_none() {
            let view = {
                let client: &dyn ClientHost = &*host;
                let h: &dyn Host = client;
                client.local_player().and_then(|player| {
                    let entity = player.entity();
                    Some(View {
                        level: player.level(h)?,
                        feet: feet_cell(entity.block_position(h)?, entity.position(h)?),
                        pos: entity.position(h)?,
                        eye: entity.eye_position(h)?,
                        rot: entity.rotation(h)?,
                    })
                })
            };
            if let Some(v) = view {
                let was = state.miner.swimming;
                if !swim(host, state, &v) && was {
                    release(host, &mut state.miner);
                }
            }
        }
        return;
    }
    CLEARING.with(|c| c.set(matches!(state.miner.mode, Mode::Clear { .. })));
    PATHING.with(|c| c.set(matches!(state.miner.mode, Mode::Path { .. })));
    BOT.with(|b| b.set(state.miner.mode.bot_name()));
    // Gestorben (Creeper, Sturz …): anhalten. Sonst ginge es nach dem Wiederbeleben vom Spawnpunkt
    // aus weiter, quer durch die Welt zurück zur alten Stelle.
    let dead = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        client.local_player().and_then(|p| LivingRef::new(p.entity()).health(h)).is_some_and(|hp| hp <= 0.0)
    };
    if dead {
        stop_all(host, state, "Legit Mine stopped: you died");
        return;
    }
    if host.local_player().is_none() {
        stop(host, state, "Legit Mine stopped: left the world");
        return;
    }
    // Die Werkbank, die er zum Verpacken geöffnet hat: dort weiterklicken.
    if host.mod_screen().is_none()
        && !host.playing()
        && state.miner.pack.as_ref().is_some_and(|p| matches!(p.step, PackStep::Open | PackStep::Craft))
    {
        pack_menu(host, state);
        return;
    }
    // Ein Farm-Bot hat eine Shulker-Kiste geöffnet: dort weiterklicken.
    if host.mod_screen().is_none() && !host.playing() && (pillar::menu(host, state) || highway::menu(host, state) || trees::menu(host, state) || trader::menu(host, state)) {
        release(host, &mut state.miner);
        return;
    }
    // Path Maker liegt im Bett (der Bett-Bildschirm ist offen): liegen lassen, dann aufstehen.
    if paths::bed_tick(host, state) {
        return;
    }
    // Ein Menü offen (auch das Klick-Menü, aus dem man ihn gerade gestartet hat): Pause.
    if host.mod_screen().is_some() || !host.playing() {
        release(host, &mut state.miner);
        return;
    }

    let read = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        (|| {
            let player = client.local_player()?;
            let entity = player.entity();
            let level = player.level(h)?;
            let pos = entity.position(h)?;
            Some((
                View {
                    level,
                    feet: support_cell(h, level, feet_cell(entity.block_position(h)?, pos), pos),
                    pos: entity.position(h)?,
                    eye: entity.eye_position(h)?,
                    rot: entity.rotation(h)?,
                },
                LivingRef::new(entity).health(h).unwrap_or(20.0),
            ))
        })()
    };
    let Some((v, health)) = read else {
        return;
    };
    state.miner.ticks = state.miner.ticks.wrapping_add(1);
    // Fast tot: sofort ausloggen, das geht vor allem anderen, auch unter Wasser (ausgeloggt mit
    // allen Sachen ist besser als tot; beim Einloggen bist du selbst am Zug).
    if should_log_out(state, health) {
        log_out(host, state, health);
        return;
    }
    // Unter Wasser oder die Luft wird knapp: sofort auftauchen und ans Ufer.
    if swim(host, state, &v) {
        return;
    }
    // Monster: weglaufen oder kämpfen, das geht vor allem anderen (auch vor „wenig Leben“).
    let hurt = health + 0.5 < state.miner.last_health;
    state.miner.last_health = health;
    // Path Maker kämpft nie und läuft nicht weg: getroffen, dann aufhören und dir die Steuerung geben.
    // Path Maker greift nie von sich aus an: nur zurück, wenn ihn etwas ohne Namensschild trifft.
    // Raid Farmer kümmert sich selbst um die Räuber (und läuft nie weg).
    if matches!(state.miner.mode, Mode::Raid) {
    } else if matches!(state.miner.mode, Mode::Path { .. }) {
        if paths::defend(host, state, &v, hurt) {
            return;
        }
    } else if mobs(host, state, &v, hurt) {
        return;
    }
    let min_health = state.cfg.get_f64(MINER_MIN_HEALTH, 10.0) as f32;
    // Path Maker: bei wenig Leben nicht aufhören, sondern stillhalten und heilen (Auto Eat hält
    // den Hunger voll), bis er fast wieder voll ist; dann geht es von selbst weiter.
    if let Some(job) = state.miner.paths.as_mut()
        && matches!(state.miner.mode, Mode::Path { .. })
    {
        if !job.resting && health <= min_health {
            job.resting = true;
            say(host, format!("Path Maker: low health ({:.1} hearts), resting until healed", health / 2.0));
        } else if job.resting && health >= 18.0 {
            job.resting = false;
            say(host, "Path Maker: healed, back to work".to_owned());
        }
        if state.miner.paths.as_ref().is_some_and(|j| j.resting) {
            release(host, &mut state.miner);
            return;
        }
    } else if health <= min_health && !state.miner.mode.farm() {
        // Die Farm-Bots machen weiter (Auto Eat heilt, Auto Log passt auf).
        stop(host, state, "Legit Mine stopped: low health");
        return;
    }
    // Auto Eat isst gerade: stillhalten. Würde er weitergraben, wechselte Auto Tool zur Spitzhacke
    // und das Essen bräche jedes Mal ab.
    if state.eating.is_some() {
        release(host, &mut state.miner);
        return;
    }
    // Auto Mend wirft gerade Flaschen: stillhalten.
    if state.mend.busy() {
        release(host, &mut state.miner);
        return;
    }
    // Keine brauchbare Spitzhacke mehr: an der Werkbank eine neue machen.
    // Path Maker und die Farm-Bots machen keine Spitzhacken, verpacken nichts und werfen nichts weg.
    let pathing = matches!(state.miner.mode, Mode::Path { .. }) || state.miner.mode.farm();
    if !pathing
        && state.miner.pack.is_none()
        && state.miner.target.is_none()
        && state.miner.ticks % 20 == 15
        && pickaxe_ready(&*host, state)
    {
        release(host, &mut state.miner);
        state.miner.pack = Some(Pack { job: Job::Pickaxe, ..Pack::default() });
        say(host, "Legit Mine: no good pickaxe left, crafting a new one".to_owned());
        return;
    }
    if !pathing
        && state.cfg.get_bool(MINER_SWAP_PICK, true)
        && state.miner.pack.is_none()
        && state.miner.ticks % 20 == 5
        && !swap_pickaxe(host, state)
    {
        stop(host, state, "Legit Mine stopped: pickaxe almost broken (no spare)");
        return;
    }
    forget_blocks(state.miner.ticks, v.feet);
    let has_filler = filler_slot(&*host).is_some();
    PILLAR_OK.with(|p| p.set(has_filler));
    let exposed_only = state.cfg.get_bool(MINER_EXPOSED, true);
    EXPOSED_ONLY.with(|e| e.set(exposed_only));
    if state.miner.last_feet != Some(v.feet) {
        state.miner.last_feet = Some(v.feet);
        state.miner.way_ticks = 0;
    }

    // 0) Inventar voll und kein Abfall mehr zum Wegwerfen: Erze an der Werkbank zu Blöcken machen.
    if state.miner.pack.is_some() {
        pack_tick(host, state, &v);
        return;
    }
    if !pathing
        && state.miner.target.is_none()
        && !state.miner.dumping
        && state.miner.ticks % 20 == 10
        && free_slots(&*host) == Some(0)
        && junk_slots(&*host).len() <= 3
        && pack_ready(&*host, state)
    {
        release(host, &mut state.miner);
        state.miner.pack = Some(Pack::default());
        say(host, "Legit Mine: inventory full, packing ores into blocks at a crafting table".to_owned());
        return;
    }

    // Inventar voll: Abfall wegwerfen (alle Sekunde prüfen; beim Ausmisten jeden Tick). Nicht beim
    // Clear Area: dort käme gleich neuer Abfall nach; die Drops bleiben dann einfach liegen.
    if state.cfg.get_bool(MINER_DUMP, true)
        && !matches!(state.miner.mode, Mode::Clear { .. } | Mode::Path { .. })
        && !state.miner.mode.farm()
        && state.miner.target.is_none()
        && (state.miner.dumping || state.miner.ticks % 20 == 0)
        && dump_junk(host, state, &v)
    {
        return;
    }

    // 1) Das Erz in Arbeit: fertig (Ader merken), übersprungen oder weiter abbauen.
    if let Some(pos) = state.miner.target {
        state.miner.target_ticks += 1;
        let h: &dyn Host = &*host;
        if cell(h, v.level, pos) == Cell::Open {
            state.miner.mined += 1;
            remember_vein(h, &v, state, pos);
            // Erze direkt an der Tunnelwand: die Drops sammelt er beim Weitergraben im Vorbeigehen
            // ein, dafür muss er später nicht zurück.
            let at_wall = matches!(state.miner.mode, Mode::Tunnel) && dist(center(pos), v.eye) < 2.3;
            if !at_wall {
                state.miner.drops.push(pos);
            }
            state.miner.mined_at.push((pos, state.miner.ticks));
            if state.miner.mined_at.len() > 32 {
                state.miner.mined_at.remove(0);
            }
            state.miner.target = None;
        } else if !still_ore(state, h, v.level, pos) {
            // War eine Attrappe (Anti-X-Ray): nicht abbauen.
            state.miner.skipped.push(pos);
            state.miner.target = None;
            release(host, &mut state.miner);
        } else if lava_touches(h, v.level, pos) {
            // Hinter (oder neben) dem Erz ist Lava aufgetaucht: liegen lassen, sonst fließt sie herein.
            state.miner.skipped.push(pos);
            state.miner.target = None;
            release(host, &mut state.miner);
            let name = block_id(&*host, v.level, pos).trim_start_matches("minecraft:").to_owned();
            say(host, format!("Legit Mine: lava behind the {name}, leaving it"));
        } else if state.miner.target_ticks > TARGET_TIMEOUT || state.miner.unseen_ticks > UNSEEN_TIMEOUT {
            // Von hier nicht zu treffen (z. B. schräg an einer Höhlenwand): nicht gleich aufgeben,
            // sondern einmal direkt danebenlaufen (Wegsuche) und es von dort versuchen.
            state.miner.target = None;
            release(host, &mut state.miner);
            let name = block_id(&*host, v.level, pos).trim_start_matches("minecraft:").to_owned();
            let walk_closer = !state.miner.approached.contains(&pos)
                && matches!(state.miner.mode, Mode::Tunnel | Mode::Vein { .. });
            if walk_closer {
                state.miner.approached.push(pos);
                if !state.miner.vein.contains(&pos) {
                    state.miner.vein.push(pos);
                }
                let resume = match &state.miner.mode {
                    Mode::Vein { resume, .. } => *resume,
                    _ => v.feet,
                };
                state.miner.search = None;
                state.miner.replan = Some(Goal::Ore(pos));
                state.miner.mode = Mode::Vein { resume, path: Vec::new(), goal: Goal::None };
                say(host, format!("Legit Mine: can't hit the {name} from here, walking closer"));
            } else {
                state.miner.skipped.push(pos);
                say(host, format!("Legit Mine: skipping the {name} at {} {} {} (can't hit it)", pos[0], pos[1], pos[2]));
            }
        }
    }

    // 2) Ein Erz in Reichweite (sichtbar oder bekannter Teil einer Ader): abbauen.
    // Im Tunnel bleibt der Boden der Spur vor dir, damit er geradeaus weiterlaufen kann.
    let tunnel_floor = tunnel_floor_rule(state, &v);
    if state.miner.target.is_none()
        && !matches!(state.miner.mode, Mode::Home { .. } | Mode::Clear { .. } | Mode::Path { .. })
        && !state.miner.mode.farm()
    {
        let h: &dyn Host = &*host;
        let wanted_now = wanted_ores(state);
        state.miner.vein.retain(|p| is_wanted(&block_id(h, v.level, *p), &wanted_now));
        let wanted = wanted_ores(state);
        // Nur Erze, die er von hier aus wirklich sieht. Verdeckte Ader-Teile geht er über die
        // Wegsuche an (hinlaufen), statt Blöcke drumherum wegzuhacken.
        let ore = find_ore(h, &v, &wanted, &state.miner.skipped, REACH, v.eye, &tunnel_floor)
            .or_else(|| {
                nearest_vein(h, v.level, &state.miner, v.eye, REACH, &tunnel_floor)
                    .filter(|o| face_point(h, v.level, *o, v.eye).is_some())
            })
            // Eins, das er von weiter weg nicht treffen konnte: erst wenn er direkt daneben steht.
            .filter(|o| !state.miner.approached.contains(o) || Want::Ore(*o).reached(v.feet));
        if let Some(ore) = ore {
            state.miner.target = Some(ore);
            state.miner.target_ticks = 0;
            state.miner.unseen_ticks = 0;
            state.miner.blockers = 0;
            state.miner.last_blocker = None;
        }
    }
    if let Some(pos) = state.miner.target {
        mine_ore(host, state, &v, pos);
        return;
    }

    // 3) Laufen.
    match state.miner.mode.clone() {
        Mode::Tunnel => tunnel(host, state, &v, &tunnel_floor),
        Mode::Vein { resume, path, goal } => vein(host, state, &v, resume, path, goal),
        Mode::Return { resume, path } => go_back(host, state, &v, resume, path),
        Mode::Home { path } => home(host, state, &v, path),
        Mode::Clear { path } => clear::work(host, state, &v, path),
        Mode::Path { path } => paths::work(host, state, &v, path),
        Mode::Raid => raid::work(host, state, &v),
        Mode::Pillar => pillar::work(host, state, &v),
        Mode::Highway => highway::work(host, state, &v),
        Mode::Trees => trees::work(host, state, &v),
        Mode::Trader => trader::work(host, state, &v),
    }
}

/// Im Tunnel: Erze unter der Spur vor dir (und unter dir) bleiben liegen.
fn tunnel_floor_rule(state: &State, v: &View) -> impl Fn([i32; 3]) -> bool + use<> {
    let tunnel = matches!(state.miner.mode, Mode::Tunnel);
    let [dx, dz] = state.miner.dir;
    let feet = v.feet;
    move |p: [i32; 3]| {
        if p[1] >= feet[1] {
            return false;
        }
        let under_me = [p[0], p[2]] == [feet[0], feet[2]];
        let on_line = if dx == 0 { p[0] == feet[0] } else { p[2] == feet[2] };
        let ahead = (p[0] - feet[0]) * dx + (p[2] - feet[2]) * dz >= 0;
        let _ = (tunnel, on_line, ahead);
        under_me
    }
}

fn tunnel(host: &mut dyn ClientHost, state: &mut State, v: &View, tunnel_floor: &dyn Fn([i32; 3]) -> bool) {
    state.miner.search = None;
    if state.miner.trail.last() != Some(&v.feet) {
        state.miner.trail.push(v.feet);
        if state.miner.trail.len() > 96 {
            state.miner.trail.remove(0);
        }
    }
    // Erze oder Drops in der Nähe: losgehen (vom Tunnel aus gemessen).
    let h: &dyn Host = &*host;
    let range = state.cfg.get_f64(MINER_DETOUR, 5.0).clamp(0.0, 8.0);
    // Nur alle 4 Ticks umsehen (das Absuchen der Umgebung kostet Zeit).
    // Erst den Tunnel graben: Erze abseits (und Drops) nur merken. Ist er ein paar Blöcke über
    // das zuletzt gesehene Erz hinaus, kehrt er um, baut die ganze Ader ab und läuft dann zurück
    // ans Tunnelende.
    let progress = v.feet[0] * state.miner.dir[0] + v.feet[2] * state.miner.dir[1];
    if range > 0.0 && v.feet[1] == state.miner.tunnel_y {
        if state.miner.ticks % 8 == 0 {
            let wanted = wanted_ores(state);
            let far = find_ore(h, v, &wanted, &state.miner.skipped, REACH + range, v.eye, tunnel_floor)
                .or_else(|| nearest_vein(h, v.level, &state.miner, v.eye, REACH + range, tunnel_floor));
            if let Some(ore) = far {
                if !state.miner.vein.contains(&ore) {
                    state.miner.vein.push(ore);
                }
                state.miner.vein_seen = Some(progress);
            }
        }
        // Drops, an denen er im Tunnel schon vorbeigelaufen ist (nah dran, Aufhebe-Verzögerung
        // vorbei), hat er eingesammelt: dafür muss er nicht zurück.
        {
            let ticks = state.miner.ticks;
            let mined_at = &state.miner.mined_at;
            state.miner.drops.retain(|d| {
                let old = mined_at.iter().any(|(p, t)| p == d && ticks.saturating_sub(*t) > 20);
                let near = dist(center(landing(h, v.level, *d)), [v.pos[0], v.pos[1] + 0.5, v.pos[2]]) < 1.8;
                !(old && near)
            });
        }
        if state.miner.vein_seen.is_none() && !state.miner.drops.is_empty() {
            state.miner.vein_seen = Some(progress);
        }
        if let Some(seen) = state.miner.vein_seen
            && progress >= seen + VEIN_OVERSHOOT
        {
            state.miner.vein_seen = None;
            // Nur umkehren, wenn es dort wirklich etwas zu holen gibt (abbaubare Erze in Reichweite
            // oder Drops), sonst nur Hin und Her.
            let skipped = &state.miner.skipped;
            let reach = REACH + range + f64::from(VEIN_OVERSHOOT) + 2.0;
            let pending = !state.miner.drops.is_empty()
                || state.miner.vein.iter().any(|p| {
                    !skipped.contains(p)
                        && still_ore(state, h, v.level, *p)
                        && minable_ore(h, v.level, *p)
                        && dist(center(*p), v.eye) <= reach
                });
            if pending {
                state.miner.mode = Mode::Vein { resume: v.feet, path: Vec::new(), goal: Goal::None };
                say(host, "Legit Mine: past the vein, going back to mine it".to_owned());
                return;
            }
        }
    }

    // Um Lava herum: nach ein paar Blöcken Umweg wieder auf den gewünschten Kurs, sobald dort
    // vorne (3 Blöcke) keine Lava und kein Loch zu sehen ist.
    if state.miner.turned_at.is_some()
        && state.miner.dir != state.miner.want_dir
        && v.feet[1] == state.miner.tunnel_y
        && centered(v, v.feet)
    {
        let h: &dyn Host = &*host;
        let w = [state.miner.want_dir[0], 0, state.miner.want_dir[1]];
        // Liegt vor ihm (auf dieser Linie, bis 12 Blöcke) eine Stelle, an der er schon nicht
        // weiterkam, ist er noch nicht vorbei: weiter seitlich ausweichen.
        let feet = v.feet;
        let passed = !state.miner.blocked_at.iter().any(|b| {
            let d = [b[0] - feet[0], b[2] - feet[2]];
            let ahead = d[0] * w[0] + d[1] * w[2];
            let side = (d[0] * -w[2] + d[1] * w[0]).abs();
            (-1..=12).contains(&ahead) && side <= 1
        });
        let clear = passed && (1..=5).all(|i| {
            let c = add(v.feet, [w[0] * i, 0, w[2] * i]);
            !near_lava(h, v.level, c)
                && !near_lava(h, v.level, add(c, [0, 1, 0]))
                && cell(h, v.level, add(c, [0, -1, 0])) != Cell::Lava
                && cell(h, v.level, add(c, [0, -1, 0])) != Cell::Open
        });
        if clear {
            state.miner.dir = state.miner.want_dir;
            state.miner.turned_at = None;
            state.miner.vein_seen = None;
            let line = format!("Legit Mine: around the lava, back to the {}", direction_name(state.miner.dir));
            say(host, line);
            return;
        }
    }
    let [dx, dz] = state.miner.dir;
    let dir = [dx, 0, dz];
    let h: &dyn Host = &*host;
    let step_block = cell(h, v.level, add(v.feet, dir));
    let result = if v.feet[1] < state.miner.tunnel_y && step_block != Cell::Open {
        // Tiefer als der Tunnel: eine Treppenstufe hoch (vorne oben freigraben, hochspringen).
        step(host, state, v, add(add(v.feet, dir), [0, 1, 0]))
    } else if v.feet[1] > state.miner.tunnel_y {
        step(host, state, v, add(add(v.feet, dir), [0, -1, 0]))
    } else {
        tunnel_ahead(host, state, v, dir)
    };
    if let Step::Blocked(why) = result {
        if matches!(why, Stop::Lava | Stop::Hole) {
            turn(host, state, v, why);
        } else if why == Stop::Stuck && state.miner.way_ticks <= WAY_TIMEOUT {
            // Nur kurz festgehangen (beim Laufen, nicht beim Graben): einfach weiter versuchen.
        } else {
            stop(host, state, why.message());
        }
    }
}

/// Geradeaus: Lava und Löcher prüfen, Kopf- dann Fußblock freigraben, durchlaufen.
fn tunnel_ahead(host: &mut dyn ClientHost, state: &mut State, v: &View, dir: [i32; 3]) -> Step {
    let h: &dyn Host = &*host;
    let next = add(v.feet, dir);
    let head = add(next, [0, 1, 0]);
    let side = [dir[2], 0, -dir[0]];
    let back = [-side[0], 0, -side[2]];
    let below = add(next, [0, -1, 0]);
    let danger = [
        next,
        head,
        add(next, dir),
        add(head, dir),
        add(head, [0, 1, 0]),
        add(next, side),
        add(next, back),
        add(head, side),
        add(head, back),
        below,
        add(below, [0, -1, 0]),
    ];
    let lava: Vec<[i32; 3]> = danger.into_iter().filter(|p| cell(h, v.level, *p) == Cell::Lava).collect();
    if !lava.is_empty() {
        // Wie ein Spieler: die Lava mit einem Füllblock zumachen und weitergraben. Geht das
        // nicht (keine Blöcke, nicht zu treffen, zu viel Lava), abbiegen.
        if state.cfg.get_bool(MINER_PLUG, true)
            && let Some(step) = plug_lava(host, state, v, &lava)
        {
            return step;
        }
        state.miner.plug_ticks = 0;
        return Step::Blocked(Stop::Lava);
    }
    state.miner.plug_ticks = 0;
    if cell(h, v.level, below) == Cell::Open {
        // Eine Stufe tief: hinunter (danach geht es wieder hoch); tiefer: abbiegen.
        if cell(h, v.level, add(below, [0, -1, 0])) == Cell::Solid {
            return step(host, state, v, below);
        }
        return Step::Blocked(Stop::Hole);
    }
    let own_head = add(v.feet, [0, 1, 0]);
    if let Some(block) = [own_head, head, next].into_iter().find(|p| cell(h, v.level, *p) == Cell::Solid) {
        if block == head && falls(h, v.level, add(head, [0, 1, 0])) {
            state.miner.settle = 12;
        }
        return dig(host, state, v, block);
    }
    if state.miner.settle > 0 {
        state.miner.settle -= 1;
        keys(host, &mut state.miner, false, false, false);
        return Step::Working;
    }
    let goal = [
        f64::from(next[0]) + 0.5 + f64::from(dir[0]) * 4.0,
        v.eye[1] - 0.6,
        f64::from(next[2]) + 0.5 + f64::from(dir[2]) * 4.0,
    ];
    look_at(host, state, v.rot, aim_angles(v.eye, goal));
    keys(host, &mut state.miner, false, true, false);
    Step::Working
}

/// Erze holen: nächstes Ziel wählen (Erz, sonst Drop, sonst zurück) und den Weg dorthin gehen.
fn vein(host: &mut dyn ClientHost, state: &mut State, v: &View, resume: [i32; 3], mut path: Vec<[i32; 3]>, goal: Goal) {
    let h: &dyn Host = &*host;
    let range = state.cfg.get_f64(MINER_DETOUR, 5.0).clamp(0.0, 8.0);
    let none = |_: [i32; 3]| false;
    let goal_alive = match goal {
        Goal::None => false,
        Goal::Ore(p) => still_ore(state, h, v.level, p) && !state.miner.skipped.contains(&p),
        Goal::Item(c) => state.miner.drops.contains(&c),
    };
    if !goal_alive || path.is_empty() {
        if let Goal::Item(c) = goal
            && path.is_empty()
            && goal_alive
        {
            // Am Drop angekommen: kurz stehen bleiben, damit die Items eingesammelt werden.
            if state.miner.pickup_wait < 6 {
                state.miner.pickup_wait += 1;
                keys(host, &mut state.miner, false, false, false);
                return;
            }
            state.miner.pickup_wait = 0;
            state.miner.drops.retain(|d| *d != c);
        }
        // Eine Wegsuche läuft (über mehrere Ticks verteilt): weiterrechnen, solange stehen bleiben.
        if let Some(mut search) = state.miner.search.take() {
            keys(host, &mut state.miner, false, false, false);
            let h: &dyn Host = &*host;
            let Some(result) = search.step(h, v.level, SEARCH_PER_TICK) else {
                state.miner.search = Some(search);
                return;
            };
            if let Goal::Ore(ore) = search.purpose
                && !still_ore(state, h, v.level, ore)
            {
                // Unterwegs als Attrappe entlarvt: vergessen, nächstes Ziel.
                state.miner.skipped.push(ore);
                return;
            }
            match (result, search.purpose) {
                (Some(p), Goal::Ore(ore)) if p.is_empty() => {
                    // Schon am richtigen Platz: sieht er es, baut er es im nächsten Tick ab;
                    // sonst überspringen (nichts drumherum weghacken).
                    if face_point(h, v.level, ore, v.eye).is_none() {
                        state.miner.skipped.push(ore);
                    }
                }
                (Some(p), Goal::Item(ore)) if p.is_empty() => {
                    // Steht schon bei den Drops: kurz warten, bis sie eingesammelt sind (ohne Meldung).
                    state.miner.pickup_wait = 0;
                    state.miner.mode = Mode::Vein { resume, path: p, goal: Goal::Item(ore) };
                }
                (Some(p), purpose) => {
                    let line = match purpose {
                        Goal::Ore(ore) => {
                            let id = block_id(h, v.level, ore);
                            format!("Legit Mine: going to {} at {} {} {} ({} steps)", id.trim_start_matches("minecraft:"), ore[0], ore[1], ore[2], p.len())
                        }
                        _ => format!("Legit Mine: collecting drops ({} steps)", p.len()),
                    };
                    state.miner.pickup_wait = 0;
                    state.miner.path_from = Some(v.feet);
                    state.miner.mode = Mode::Vein { resume, path: p, goal: purpose };
                    say(host, line);
                }
                (None, _) if search.retry_dig => {
                    // Ohne Graben kein Weg: noch einmal, diesmal darf er graben.
                    state.miner.search = Some(Search::new(search.want, search.purpose, v.feet, search.home, search.radius, true, false));
                }
                (None, Goal::Ore(ore)) => {
                    state.miner.skipped.push(ore);
                    say(host, format!("Legit Mine: no way to the ore at {} {} {}, skipping it", ore[0], ore[1], ore[2]));
                }
                (None, Goal::Item(ore)) => {
                    state.miner.drops.retain(|d| *d != ore);
                    say(host, "Legit Mine: can't reach those drops, skipping them".to_owned());
                }
                (None, Goal::None) => {}
            }
            return;
        }
        // Nächstes Ziel: ein Erz in Reichweite vom Tunnel aus, sonst ein Drop, sonst zurück.
        state.miner.path_from = Some(v.feet);
        let wanted = wanted_ores(state);
        let from = eye_at(resume);
        // Die Ader liegt jetzt ein paar Blöcke hinter dem Tunnelende: entsprechend weiter suchen.
        let back = REACH + range + f64::from(VEIN_OVERSHOOT) + 2.0;
        let again = match state.miner.replan.take() {
            Some(Goal::Ore(p)) if still_ore(state, h, v.level, p) && !state.miner.skipped.contains(&p) && minable_ore(h, v.level, p) => Some(p),
            _ => None,
        };
        let ore = again
            .or_else(|| {
                find_ore(h, v, &wanted, &state.miner.skipped, back, from, &none)
                    .filter(|o| dist(center(*o), from) <= back)
            })
            .or_else(|| nearest_vein(h, v.level, &state.miner, from, back, &none));
        if let Some(ore) = ore {
            // Wie Baritones Abbau-Ziel: so stehen, dass das Erz direkt an Füßen oder Kopf liegt.
            // Erst ohne Graben (vorhandene Gänge), dann mit.
            state.miner.search = Some(Search::new(Want::Ore(ore), Goal::Ore(ore), v.feet, resume, range as i32 + 5 + VEIN_OVERSHOOT + 2, false, true));
            return;
        }
        // Alle Erze weg: zu den Stellen, an denen abgebaute Erze liegen (nächste zuerst).
        let mut drops = state.miner.drops.clone();
        drops.sort_by_key(|d| (d[0] - v.feet[0]).abs() + (d[1] - v.feet[1]).abs() + (d[2] - v.feet[2]).abs());
        if let Some(&ore) = drops.first() {
            let land = landing(h, v.level, ore);
            // Von dort (oder direkt daneben, gleich hoch oder eine Stufe tiefer) hebt man es auf.
            let r = range as i32 + 6 + VEIN_OVERSHOOT + 2;
            state.miner.search = Some(Search::new(Want::Pick(land), Goal::Item(ore), v.feet, resume, r, false, true));
            return;
        }
        // Alles erledigt: wie Baritone über den schon gegrabenen Weg zurück in den Tunnel laufen
        // (statt sich von hier aus quer durch den Stein zu graben).
        state.miner.stuck_ticks = 0;
        if v.feet != resume {
            state.miner.mode = Mode::Return { resume, path: Vec::new() };
            say(host, "Legit Mine: vein done, walking back to the tunnel".to_owned());
            return;
        }
        state.miner.mode = Mode::Tunnel;
        state.miner.stuck_ticks = 0;
        let below = state.miner.tunnel_y - v.feet[1];
        let line = match below {
            0 => "Legit Mine: vein done, tunnel goes on".to_owned(),
            n if n > 0 => format!("Legit Mine: vein done, stairs up {n} to the tunnel height"),
            n => format!("Legit Mine: vein done, stairs down {} to the tunnel height", -n),
        };
        say(host, line);
        return;
    }
    // Vom Weg abgekommen (gefallen, geschoben)? Wie Baritone: neu planen.
    if v.feet != path[0] && Some(v.feet) != state.miner.path_from && !path.contains(&v.feet) {
        state.miner.mode = Mode::Vein { resume, path: Vec::new(), goal };
        state.miner.replan = Some(goal);
        return;
    }
    if let Some(i) = path.iter().position(|c| *c == v.feet)
        && i > 0
    {
        // Schon weiter als gedacht (z. B. mitgerutscht): den Rest nehmen.
        path.drain(..i);
    }
    match step_then(host, state, v, path[0], path.get(1).copied()) {
        Step::Arrived => {
            state.miner.path_from = Some(path.remove(0));
            state.miner.mode = Mode::Vein { resume, path, goal };
        }
        Step::Blocked(_) => {
            match goal {
                Goal::Ore(p) => state.miner.skipped.push(p),
                Goal::Item(c) => state.miner.drops.retain(|d| *d != c),
                Goal::None => {}
            }
            state.miner.mode = Mode::Vein { resume, path: Vec::new(), goal: Goal::None };
        }
        Step::Working => {}
    }
}

fn go_back(host: &mut dyn ClientHost, state: &mut State, v: &View, resume: [i32; 3], mut path: Vec<[i32; 3]>) {
    if v.feet == resume && centered(v, resume) {
        state.miner.mode = Mode::Tunnel;
        keys(host, &mut state.miner, false, false, false);
        new_course(host, state);
        return;
    }
    if path.is_empty() {
        let h: &dyn Host = &*host;
        let path_back = find_path(h, v.level, v.feet, resume, 16, Want::Home(resume), false)
            .or_else(|| find_path(h, v.level, v.feet, resume, 16, Want::Home(resume), true));
        match path_back {
            Some(p) if !p.is_empty() => path = p,
            _ if v.feet == resume => path = vec![resume],
            _ => {
                // Kein Weg zurück: dann eben von hier aus weitergraben (Treppe zur Tunnelhöhe).
                state.miner.mode = Mode::Tunnel;
                say(host, "Legit Mine: no way back, digging on from here".to_owned());
                new_course(host, state);
                return;
            }
        }
    }
    match step_then(host, state, v, path[0], path.get(1).copied()) {
        Step::Arrived => {
            path.remove(0);
            state.miner.mode = Mode::Return { resume, path };
        }
        Step::Blocked(_) => {
            // Weg versperrt (Kies, Lava, festgehangen): nicht ewig probieren, von hier weitergraben.
            state.miner.stuck_ticks = 0;
            state.miner.mode = Mode::Tunnel;
            new_course(host, state);
        }
        Step::Working => state.miner.mode = Mode::Return { resume, path },
    }
}

// ------------------------------------------------------------------ Schritte

enum Step {
    /// Im Feld angekommen (mittig).
    Arrived,
    /// Gräbt oder läuft noch.
    Working,
    /// Geht nicht weiter.
    Blocked(Stop),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stop {
    Lava,
    Hole,
    Bedrock,
    Stuck,
}

impl Stop {
    fn message(self) -> &'static str {
        match self {
            Stop::Lava => "Legit Mine stopped: lava ahead",
            Stop::Hole => "Legit Mine stopped: hole in the floor",
            Stop::Bedrock => "Legit Mine stopped: bedrock",
            Stop::Stuck => "Legit Mine stopped: can't break the way",
        }
    }
}

fn centered(v: &View, c: [i32; 3]) -> bool {
    let cx = f64::from(c[0]) + 0.5 - v.pos[0];
    let cz = f64::from(c[2]) + 0.5 - v.pos[2];
    cx.abs() < 0.3 && cz.abs() < 0.3
}

/// Die Blöcke, die für einen Schritt von `from` nach `to` frei sein müssen (ohne `from`s
/// eigenen Platz): gleich hoch = Fuß und Kopf vorne; hoch = über dem Kopf und vorne oben;
/// runter = vorne auf Fuß-, Kopf- und Zielhöhe.
fn step_cells(from: [i32; 3], to: [i32; 3]) -> Vec<[i32; 3]> {
    let up = [0, 1, 0];
    let dy = to[1] - from[1];
    if [to[0], to[2]] == [from[0], from[2]] {
        // Gerade hoch (Säule: springen und einen Block unter sich setzen) oder gerade runter
        // (den Block unter den Füßen abbauen).
        return match dy {
            1 => vec![add(from, [0, 2, 0])],
            _ => vec![to],
        };
    }
    match dy {
        1 => vec![add(from, [0, 2, 0]), add(to, up), to],
        -1 => vec![add(to, [0, 2, 0]), add(to, up), to],
        0 => vec![add(to, up), to],
        _ => {
            // Herunterfallen (2–3 Blöcke): vorne auf Kopf- und Fußhöhe hinein, dann frei bis unten.
            let n = [to[0], from[1], to[2]];
            let mut cells = vec![add(n, up)];
            let mut y = from[1];
            while y >= to[1] {
                cells.push([to[0], y, to[2]]);
                y -= 1;
            }
            cells
        }
    }
}

/// Blöcke, die man zum Hochbauen (Säule) unter sich setzen kann (aus der Hotbar).
const FILLERS: [&str; 11] = [
    "minecraft:cobblestone",
    "minecraft:cobbled_deepslate",
    "minecraft:stone",
    "minecraft:deepslate",
    "minecraft:dirt",
    "minecraft:netherrack",
    "minecraft:tuff",
    "minecraft:andesite",
    "minecraft:diorite",
    "minecraft:granite",
    "minecraft:blackstone",
];

/// Der Hotbar-Slot mit einem Füllblock.
fn filler_slot(client: &dyn ClientHost) -> Option<u8> {
    let host: &dyn Host = client;
    let slots = client.local_player()?.inventory_slots(host)?;
    slots
        .into_iter()
        .filter(|(slot, _)| *slot <= 8)
        .find(|(_, stack)| FILLERS.contains(&stack.item().id(host).unwrap_or("")))
        .map(|(slot, _)| slot as u8)
}

/// Inventar ausmisten: ist kein Platz mehr frei, wirft er Stapel aus der Liste `JUNK` weg.
/// Damit er sie nicht gleich wieder aufsammelt, wenn er durch den Gang zurückgeht, gräbt er
/// hinter sich ein Loch 2 Blöcke tief in den Boden, wirft den Abfall hinein und macht es mit einem
/// Füllblock wieder zu (zwei Blöcke unter den Füßen hebt man nichts mehr auf). Geht das nicht
/// (Lava, kein Füllblock …), wirft er wie früher nach hinten in den Gang. `true`: beschäftigt.
fn dump_junk(host: &mut dyn ClientHost, state: &mut State, v: &View) -> bool {
    if let Some(pit) = state.miner.pit.take() {
        return pit_tick(host, state, v, pit);
    }
    let client: &dyn ClientHost = &*host;
    let h: &dyn Host = client;
    let Some(player) = client.local_player() else {
        return false;
    };
    let Some(slots) = player.inventory_slots(h) else {
        return false;
    };
    let free = 36usize.saturating_sub(slots.iter().filter(|(s, _)| *s <= 35).count());
    if free >= 6 {
        state.miner.full_said = false;
    }
    if !state.miner.dumping && free > 0 {
        return false;
    }
    if state.miner.dumping && free >= 3 {
        state.miner.dumping = false;
        return false;
    }
    let junk = junk_slots(client);
    // Fast alles Beute (höchstens 3 Stapel Abfall): erst die Erze zu Blöcken machen.
    if !state.miner.dumping && junk.len() <= 3 && (state.miner.pack.is_some() || pack_ready(client, state)) {
        return false;
    }
    let menu = player.container_menu(h);
    let Some(&slot) = junk.first() else {
        let was_dumping = std::mem::take(&mut state.miner.dumping);
        let quiet = state.miner.loot_said != 0 && state.miner.ticks.wrapping_sub(state.miner.loot_said) < 2400;
        // Kann er Erze zu Blöcken machen, macht das Platz: dann (noch) nicht „voll“ melden.
        let packing = state.miner.pack.is_some() || pack_ready(client, state);
        if (free == 0 || was_dumping) && !state.miner.full_said && !quiet && !packing {
            state.miner.full_said = true;
            state.miner.loot_said = state.miner.ticks.max(1);
            say(host, "Legit Mine: inventory is full of loot (no junk left to drop) - empty it soon".to_owned());
        }
        return false;
    };
    if !state.miner.dumping {
        state.miner.dumping = true;
        state.miner.dump_cooldown = 0;
        let pit = pit_spot(h, v, state.miner.dir).filter(|_| filler_slot(client).is_some());
        // Höchstens einmal pro Minute melden.
        if state.miner.dump_said == 0 || state.miner.ticks.wrapping_sub(state.miner.dump_said) > 1200 {
            state.miner.dump_said = state.miner.ticks.max(1);
            let line = if pit.is_some() {
                "Legit Mine: inventory full, burying junk in a hole behind me"
            } else {
                "Legit Mine: inventory full, dropping junk"
            };
            say(host, line.to_owned());
        }
        if let Some(pit) = pit {
            state.miner.way_ticks = 0;
            state.miner.pit = Some(pit);
            keys(host, &mut state.miner, false, false, false);
            return true;
        }
    }
    // Kein Loch möglich: stehen bleiben, nach hinten (leicht nach unten) werfen.
    keys(host, &mut state.miner, false, false, false);
    let [dx, dz] = state.miner.dir;
    let behind = [v.eye[0] - f64::from(dx) * 3.0, v.eye[1] - 0.8, v.eye[2] - f64::from(dz) * 3.0];
    let aimed = look_at(host, state, v.rot, aim_angles(v.eye, behind));
    if state.miner.dump_cooldown > 0 {
        state.miner.dump_cooldown -= 1;
        return true;
    }
    if aimed && let Some(menu) = menu {
        throw_stack(host, menu, slot);
        state.miner.dump_cooldown = 6;
    }
    true
}

/// Einen ganzen Stapel aus Inventarplatz `slot` wegwerfen (über das Inventar-Menü: Plätze 9–35
/// heißen dort genauso, die Hotbar 0–8 ist 36–44).
fn throw_stack(host: &mut dyn ClientHost, menu: MenuRef, slot: u32) {
    let menu_slot = (if slot <= 8 { 36 + slot } else { slot }) as usize;
    let _ = menu.click(host, &[MenuClick::Throw { slot: menu_slot, whole_stack: true }]);
}

/// Das Abfall-Loch: `cell` ist das Gangfeld hinter ihm, das Loch die zwei Blöcke darunter.
#[derive(Clone, Copy, Debug)]
pub struct Pit {
    cell: [i32; 3],
    /// Wo er beim Graben steht, und die Richtung von dort nach hinten.
    stand: [i32; 3],
    back: [i32; 3],
    step: PitStep,
    ticks: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum PitStep {
    Dig,
    Throw,
    Cover,
}

/// Geht hinter ihm ein Abfall-Loch? Gangfeld frei, darunter zwei abbaubare Blöcke ohne Lava
/// daneben, und dahinter eine Wand, an die er den Deckel-Block setzen kann.
fn pit_spot(h: &dyn Host, v: &View, dir: [i32; 2]) -> Option<Pit> {
    let back = [-dir[0], 0, -dir[1]];
    let cell_b = add(v.feet, back);
    let b1 = add(cell_b, [0, -1, 0]);
    let b2 = add(b1, [0, -1, 0]);
    let wall = add(b1, back);
    let ok = cell(h, v.level, cell_b) == Cell::Open
        && cell(h, v.level, add(cell_b, [0, 1, 0])) == Cell::Open
        && cell(h, v.level, b1) == Cell::Solid
        && cell(h, v.level, b2) != Cell::Lava
        && cell(h, v.level, add(b2, [0, -1, 0])) != Cell::Lava
        && cell(h, v.level, wall) == Cell::Solid
        && cell(h, v.level, add(v.feet, [0, -1, 0])) == Cell::Solid
        && !near_lava(h, v.level, b1)
        && !near_lava(h, v.level, b2)
        && ![b1, b2].iter().any(|p| block_id(h, v.level, *p).as_ref() == "minecraft:bedrock");
    ok.then_some(Pit { cell: cell_b, stand: v.feet, back, step: PitStep::Dig, ticks: 0 })
}

/// Ein Tick am Abfall-Loch: graben, hineinwerfen, zumachen.
fn pit_tick(host: &mut dyn ClientHost, state: &mut State, v: &View, mut pit: Pit) -> bool {
    pit.ticks += 1;
    let b1 = add(pit.cell, [0, -1, 0]);
    let b2 = add(b1, [0, -1, 0]);
    let wall = add(b1, pit.back);
    // Weggeschoben (Monster, Wasser): Loch aufgeben; offen gebliebene Löcher umgeht die Wegsuche.
    if v.feet != pit.stand {
        state.miner.dumping = false;
        return false;
    }
    let h: &dyn Host = &*host;
    match pit.step {
        PitStep::Dig => {
            let lava = near_lava(h, v.level, b1) || near_lava(h, v.level, b2);
            let todo = [b1, b2].into_iter().find(|p| cell(h, v.level, *p) == Cell::Solid);
            if lava || pit.ticks > 400 {
                // Doch Lava (oder es geht nicht): zumachen, was schon offen ist, sonst wie früher werfen.
                pit.step = if cell(h, v.level, b1) == Cell::Solid { PitStep::Throw } else { PitStep::Cover };
                pit.ticks = 0;
                if pit.step == PitStep::Throw {
                    state.miner.dump_cooldown = 0;
                    return true; // ohne Loch: dump_junk wirft ab dem nächsten Tick nach hinten
                }
            } else if let Some(block) = todo {
                if let Step::Blocked(_) = dig(host, state, v, block) {
                    pit.step = if block == b1 { PitStep::Throw } else { PitStep::Cover };
                    pit.ticks = 0;
                    if pit.step == PitStep::Throw {
                        return true;
                    }
                }
            } else {
                pit.step = PitStep::Throw;
                pit.ticks = 0;
                state.miner.dump_cooldown = 4;
            }
        }
        PitStep::Throw => {
            // Aus der Feldmitte unter 45° in das Loch: so landet der Stapel genau darin.
            if !centered(v, pit.stand) && pit.ticks < 40 {
                let off = [f64::from(pit.stand[0]) + 0.5 - v.pos[0], f64::from(pit.stand[2]) + 0.5 - v.pos[2]];
                let walk = walk_keys(v.rot[0], off);
                move_keys(host, &mut state.miner, false, walk, false);
                state.miner.pit = Some(pit);
                return true;
            }
            keys(host, &mut state.miner, false, false, false);
            let aim = [f64::from(pit.cell[0]) + 0.5, f64::from(pit.stand[1]) + 0.62, f64::from(pit.cell[2]) + 0.5];
            let aimed = look_at(host, state, v.rot, aim_angles(v.eye, aim));
            if state.miner.dump_cooldown > 0 {
                state.miner.dump_cooldown -= 1;
            } else if let Some(&slot) = junk_slots(&*host).first() {
                let menu = host.local_player().and_then(|p| p.container_menu(&*host));
                if aimed && let Some(menu) = menu {
                    throw_stack(host, menu, slot);
                    state.miner.dump_cooldown = 6;
                }
            } else {
                // Aller Abfall drin (den einen Stapel Füllblöcke behält er): zumachen.
                pit.step = PitStep::Cover;
                pit.ticks = 0;
                state.miner.dump_cooldown = 10; // die letzten Items fallen noch
            }
        }
        PitStep::Cover => {
            if cell(h, v.level, b1) == Cell::Solid {
                state.miner.dumping = false;
                keys(host, &mut state.miner, false, false, false);
                return true;
            }
            if pit.ticks > 160 {
                state.miner.dumping = false;
                say(host, "Legit Mine: couldn't close the junk hole behind me".to_owned());
                return true;
            }
            keys(host, &mut state.miner, false, false, false);
            if state.miner.dump_cooldown > 0 {
                state.miner.dump_cooldown -= 1;
                state.miner.pit = Some(pit);
                return true;
            }
            let Some(slot) = filler_slot(&*host) else {
                state.miner.dumping = false;
                say(host, "Legit Mine: no block left to close the junk hole".to_owned());
                return true;
            };
            let current = host.local_player().and_then(|p| p.selected_slot(&*host)).and_then(|s| u8::try_from(s).ok());
            if current != Some(slot) {
                let _ = host.select_hotbar_slot(slot);
                state.miner.pit = Some(pit);
                return true;
            }
            // Auf die Wand hinter dem Loch schauen (ihre Seite zum Loch hin): der Block kommt in das Loch.
            let face = [-pit.back[0], 0, -pit.back[2]];
            let c = center(wall);
            let point = [c[0] + f64::from(face[0]) * 0.49, c[1], c[2] + f64::from(face[2]) * 0.49];
            let aimed = look_at(host, state, v.rot, aim_angles(v.eye, point));
            if aimed
                && let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target()
                && [pos.x, pos.y, pos.z] == wall
                && hit.face == face
            {
                let _ = host.click_mapping("key.use");
                state.miner.dump_cooldown = 6;
            }
        }
    }
    state.miner.pit = Some(pit);
    true
}

/// Freie Plätze im Inventar (Hotbar und die 27 darüber).
fn free_slots(client: &dyn ClientHost) -> Option<usize> {
    let h: &dyn Host = client;
    let slots = client.local_player()?.inventory_slots(h)?;
    Some(36usize.saturating_sub(slots.iter().filter(|(s, _)| *s <= 35).count()))
}

/// Die Plätze mit Abfall (`JUNK`), ohne den einen Stapel Füllblöcke für Säulen.
fn junk_slots(client: &dyn ClientHost) -> Vec<u32> {
    let h: &dyn Host = client;
    let Some(slots) = client.local_player().and_then(|p| p.inventory_slots(h)) else {
        return Vec::new();
    };
    let keep = filler_slot(client).map(u32::from);
    slots
        .iter()
        .filter(|(s, stack)| *s <= 35 && Some(*s) != keep && JUNK.contains(&stack.item().id(h).unwrap_or("")))
        .map(|(s, _)| *s)
        .collect()
}

// ------------------------------------------------------------------ Erze zu Blöcken

/// Was zu Blöcken wird: je neun gleiche in der 3×3-Werkbank.
const PACKABLE: [(&str, &str); 11] = [
    ("minecraft:raw_iron", "minecraft:raw_iron_block"),
    ("minecraft:raw_gold", "minecraft:raw_gold_block"),
    ("minecraft:raw_copper", "minecraft:raw_copper_block"),
    ("minecraft:iron_ingot", "minecraft:iron_block"),
    ("minecraft:gold_ingot", "minecraft:gold_block"),
    ("minecraft:copper_ingot", "minecraft:copper_block"),
    ("minecraft:diamond", "minecraft:diamond_block"),
    ("minecraft:emerald", "minecraft:emerald_block"),
    ("minecraft:redstone", "minecraft:redstone_block"),
    ("minecraft:lapis_lazuli", "minecraft:lapis_block"),
    ("minecraft:coal", "minecraft:coal_block"),
];
const TABLE: &str = "minecraft:crafting_table";

/// Verpacken, Schritt für Schritt.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum PackStep {
    /// Die Werkbank in die Hotbar holen und neben sich hinstellen (oder eine nahe nehmen).
    #[default]
    Place,
    /// Rechtsklick auf die Werkbank, bis ihr Menü offen ist.
    Open,
    /// Im Menü: einen Stapel auf die neun Felder verteilen, die Blöcke herausnehmen, nächster.
    Craft,
    /// Menü zu: die eigene Werkbank wieder abbauen und einsammeln.
    PickUp,
}

/// Was an der Werkbank gemacht wird.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Job {
    /// Erze zu Blöcken (Platz sparen).
    #[default]
    Blocks,
    /// Eine neue Spitzhacke (vorher, wenn nötig, Bretter und Stöcke).
    Pickaxe,
}

#[derive(Default)]
pub struct Pack {
    pub job: Job,
    pub step: PackStep,
    /// Wo die Werkbank steht, und ob er sie selbst hingestellt hat (dann nimmt er sie mit).
    table: Option<[i32; 3]>,
    placed: bool,
    /// Wo er sie hinstellen will, und Stellen, an denen das nicht ging.
    spot: Option<[i32; 3]>,
    tried: Vec<[i32; 3]>,
    /// Ticks im aktuellen Schritt, Wartezeit bis zur nächsten Aktion, Klicks im Menü.
    ticks: u32,
    wait: u32,
    clicks: u32,
    /// Der Platz (Menü-Reihenfolge), aus dem er gerade einen Stapel genommen hat: von dort sammelt
    /// er gleiche Items dazu (wie ein Doppelklick), bis er 64 hat.
    gather: Option<usize>,
    /// Gemachte Blöcke, und Ticks seit die Werkbank abgebaut ist (Einsammeln abwarten).
    made: u32,
    picked: u32,
}

enum PackFlow {
    Busy,
    Done,
    Fail(String),
}

/// Wie viele Inventarplätze das Verpacken von `raw` (zu `block`) spart, wenn alles verpackt wird,
/// was geht. `stacks`: (Item-ID, Anzahl) aller belegten Plätze. Neun Rohstoffe werden ein Block;
/// ein Rest bleibt liegen und braucht einen eigenen Platz, darum lohnt sich ein einzelner Stapel
/// von 64 (7 Blöcke + 1 Rest = 2 Plätze) nicht.
fn pack_gain(stacks: &[(String, u32)], raw: &str, block: &str) -> i32 {
    let (n, raw_slots) = stacks.iter().filter(|(id, _)| id == raw).fold((0, 0), |(n, k), (_, c)| (n + c, k + 1));
    if n < 9 {
        return 0;
    }
    let (m, block_slots) = stacks.iter().filter(|(id, _)| id == block).fold((0, 0), |(n, k), (_, c)| (n + c, k + 1));
    let after = (m + n / 9).div_ceil(64) as i32 + i32::from(n % 9 > 0);
    raw_slots + block_slots - after
}

/// Was sich am meisten lohnt (Rohstoff, Block), wenn überhaupt.
fn best_pack(stacks: &[(String, u32)]) -> Option<(&'static str, &'static str)> {
    PACKABLE
        .iter()
        .map(|(raw, block)| (pack_gain(stacks, raw, block), *raw, *block))
        .filter(|(gain, _, _)| *gain > 0)
        .max_by_key(|(gain, _, _)| *gain)
        .map(|(_, raw, block)| (raw, block))
}

/// (Platz, Item-ID, Anzahl) der Plätze 0–35, die etwas enthalten.
fn inventory(client: &dyn ClientHost) -> Option<Vec<(u32, String, u32)>> {
    let h: &dyn Host = client;
    let slots = client.local_player()?.inventory_slots(h)?;
    Some(slots.into_iter().filter(|(s, _)| *s <= 35).map(|(s, st)| (s, st.item().id(h).unwrap_or("").to_owned(), st.count())).collect())
}

/// Lohnt sich Verpacken jetzt, und hat er eine Werkbank dabei?
fn pack_ready(client: &dyn ClientHost, state: &State) -> bool {
    if !state.cfg.get_bool(MINER_PACK, true) || state.miner.ticks < state.miner.pack_retry {
        return false;
    }
    let Some(inv) = inventory(client) else {
        return false;
    };
    let stacks: Vec<(String, u32)> = inv.iter().map(|(_, id, n)| (id.clone(), *n)).collect();
    inv.iter().any(|(_, id, _)| id == TABLE) && best_pack(&stacks).is_some()
}

/// Ein Tick Verpacken, während kein Menü offen ist (hinstellen, öffnen, wieder abbauen).
fn pack_tick(host: &mut dyn ClientHost, state: &mut State, v: &View) {
    let Some(mut pack) = state.miner.pack.take() else {
        return;
    };
    pack.ticks += 1;
    let flow = if pack.wait > 0 {
        pack.wait -= 1;
        keys(host, &mut state.miner, false, false, false);
        PackFlow::Busy
    } else {
        match pack.step {
            PackStep::Place => pack_place(host, state, v, &mut pack),
            PackStep::Open => pack_open(host, state, v, &mut pack),
            PackStep::Craft => {
                // Das Menü ist zu (selbst geschlossen oder vom Server): die Werkbank mitnehmen.
                pack.step = PackStep::PickUp;
                pack.ticks = 0;
                PackFlow::Busy
            }
            PackStep::PickUp => pack_pick_up(host, state, v, &mut pack),
        }
    };
    pack_end(host, state, pack, flow);
}

fn pack_end(host: &mut dyn ClientHost, state: &mut State, pack: Pack, flow: PackFlow) {
    match flow {
        PackFlow::Busy => state.miner.pack = Some(pack),
        PackFlow::Done => {
            release(host, &mut state.miner);
            let line = match pack.job {
                Job::Blocks => {
                    state.miner.pack_retry = state.miner.ticks.saturating_add(200);
                    if pack.made > 0 {
                        format!("Legit Mine: packed {} blocks, back to work", pack.made)
                    } else {
                        "Legit Mine: nothing to pack, back to work".to_owned()
                    }
                }
                Job::Pickaxe if pack.made > 0 => {
                    state.miner.pick_retry = state.miner.ticks.saturating_add(200);
                    "Legit Mine: crafted a new pickaxe, back to work".to_owned()
                }
                Job::Pickaxe => {
                    state.miner.pick_retry = state.miner.ticks.saturating_add(6000);
                    "Legit Mine: couldn't craft a pickaxe".to_owned()
                }
            };
            say(host, line);
        }
        PackFlow::Fail(why) => {
            release(host, &mut state.miner);
            // Nicht gleich wieder versuchen (5 Minuten).
            let what = match pack.job {
                Job::Blocks => {
                    state.miner.pack_retry = state.miner.ticks.saturating_add(6000);
                    "pack ores into blocks"
                }
                Job::Pickaxe => {
                    state.miner.pick_retry = state.miner.ticks.saturating_add(6000);
                    "craft a pickaxe"
                }
            };
            say(host, format!("Legit Mine: can't {what}: {why}"));
        }
    }
}

/// Eine Werkbank in Reichweite, die er sieht.
fn near_table(h: &dyn Host, v: &View) -> Option<[i32; 3]> {
    let mut best: Option<([i32; 3], f64)> = None;
    for x in -4..=4 {
        for y in -2..=3 {
            for z in -4..=4 {
                let p = add(v.feet, [x, y, z]);
                let d = dist(center(p), v.eye);
                if d <= REACH
                    && best.is_none_or(|(_, b)| d < b)
                    && block_id(h, v.level, p).as_ref() == TABLE
                    && face_point(h, v.level, p, v.eye).is_some()
                {
                    best = Some((p, d));
                }
            }
        }
    }
    best.map(|(p, _)| p)
}

/// Der Hotbar-Platz für die Werkbank: ein freier, sonst einer ohne Werkzeug, Waffe, Füllblöcke
/// oder Essen.
fn hotbar_for_table(client: &dyn ClientHost) -> u8 {
    let h: &dyn Host = client;
    let Some(slots) = client.local_player().and_then(|p| p.inventory_slots(h)) else {
        return 8;
    };
    let at = |s: u32| slots.iter().find(|(i, _)| *i == s).map(|(_, st)| st);
    if let Some(free) = (0..9u32).find(|s| at(*s).is_none()) {
        return free as u8;
    }
    (0..9u32)
        .rev()
        .find(|s| {
            at(*s).is_some_and(|st| {
                let id = st.item().id(h).unwrap_or("");
                let tool = ["_pickaxe", "_sword", "_axe", "_shovel"].iter().any(|t| id.ends_with(t));
                !tool && !FILLERS.contains(&id) && crate::component(h, st, "minecraft:food").is_none()
            })
        })
        .unwrap_or(8) as u8
}

/// Werkbank holen und neben sich auf den Boden stellen (am liebsten in den Gang hinter sich).
fn pack_place(host: &mut dyn ClientHost, state: &mut State, v: &View, pack: &mut Pack) -> PackFlow {
    // Steht schon eine in Reichweite (fremde): die nehmen und stehen lassen.
    if pack.ticks == 1 && pack.spot.is_none() {
        if let Some(t) = near_table(&*host, v) {
            pack.table = Some(t);
            pack.step = PackStep::Open;
            pack.ticks = 0;
            return PackFlow::Busy;
        }
    }
    let Some(inv) = inventory(&*host) else {
        return PackFlow::Busy;
    };
    let table_slot = inv.iter().find(|(_, id, _)| id == TABLE).map(|(s, _, _)| *s);
    // Die eigene ist gerade hingestellt worden: das Inventar hat dann keine mehr.
    if let Some(spot) = pack.spot
        && block_id(&*host, v.level, spot).as_ref() == TABLE
    {
        pack.table = Some(spot);
        pack.placed = true;
        pack.step = PackStep::Open;
        pack.ticks = 0;
        pack.wait = 4;
        return PackFlow::Busy;
    }
    let Some(table_slot) = table_slot else {
        return PackFlow::Fail("no crafting table in the inventory".to_owned());
    };
    if table_slot > 8 {
        // Aus dem Inventar in die Hotbar (Tausch über das Inventar-Menü; Plätze 9–35 heißen dort gleich).
        let hot = hotbar_for_table(&*host);
        let menu = host.local_player().and_then(|p| p.container_menu(&*host));
        if let Some(menu) = menu {
            let _ = menu.click(host, &[MenuClick::Swap { slot: table_slot as usize, with: SwapWith::Hotbar(hot) }]);
        }
        pack.wait = 5;
        return PackFlow::Busy;
    }
    // Mittig im Feld stehen, sonst ragt er in den Stellplatz hinein.
    if !centered(v, v.feet) && pack.ticks < 40 {
        let off = [f64::from(v.feet[0]) + 0.5 - v.pos[0], f64::from(v.feet[2]) + 0.5 - v.pos[2]];
        let walk = walk_keys(v.rot[0], off);
        move_keys(host, &mut state.miner, false, walk, false);
        return PackFlow::Busy;
    }
    let spot = {
        let h: &dyn Host = &*host;
        let [dx, dz] = state.miner.dir;
        pack.spot.filter(|s| !pack.tried.contains(s)).or_else(|| {
            [[-dx, 0, -dz], [dz, 0, -dx], [-dz, 0, dx], [dx, 0, dz]].into_iter().map(|d| add(v.feet, d)).find(|c| {
                !pack.tried.contains(c)
                    && cell(h, v.level, *c) == Cell::Open
                    && cell(h, v.level, add(*c, [0, -1, 0])) == Cell::Solid
                    && !near_lava(h, v.level, *c)
            })
        })
    };
    let Some(spot) = spot else {
        return PackFlow::Fail("no room to put the crafting table down".to_owned());
    };
    pack.spot = Some(spot);
    if pack.ticks > 80 {
        // Hier klappt es nicht: anderer Platz.
        pack.tried.push(spot);
        pack.spot = None;
        pack.ticks = 0;
        if pack.tried.len() >= 4 {
            return PackFlow::Fail("can't put the crafting table down".to_owned());
        }
        return PackFlow::Busy;
    }
    let current = host.local_player().and_then(|p| p.selected_slot(&*host)).and_then(|s| u32::try_from(s).ok());
    if current != Some(table_slot) {
        let _ = host.select_hotbar_slot(table_slot as u8);
        pack.wait = 2;
        return PackFlow::Busy;
    }
    keys(host, &mut state.miner, false, false, false);
    // Auf die Oberseite des Bodens im Stellplatz schauen, dann Rechtsklick.
    let floor = add(spot, [0, -1, 0]);
    let aim = [f64::from(spot[0]) + 0.5, f64::from(spot[1]) + 0.05, f64::from(spot[2]) + 0.5];
    let aimed = look_at(host, state, v.rot, aim_angles(v.eye, aim));
    if aimed
        && let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target()
        && [pos.x, pos.y, pos.z] == floor
        && hit.face == [0, 1, 0]
    {
        let _ = host.click_mapping("key.use");
        pack.wait = 8;
    }
    PackFlow::Busy
}

/// Auf die Werkbank schauen und rechtsklicken (das Menü übernimmt dann `pack_menu`).
fn pack_open(host: &mut dyn ClientHost, state: &mut State, v: &View, pack: &mut Pack) -> PackFlow {
    let Some(table) = pack.table else {
        return PackFlow::Fail("no crafting table".to_owned());
    };
    let point = {
        let h: &dyn Host = &*host;
        if block_id(h, v.level, table).as_ref() != TABLE {
            return PackFlow::Fail("the crafting table is gone".to_owned());
        }
        if dist(center(table), v.eye) > REACH {
            return PackFlow::Fail(format!("left the crafting table at {} {} {}", table[0], table[1], table[2]));
        }
        face_point(h, v.level, table, v.eye).unwrap_or(center(table))
    };
    if pack.ticks > 120 {
        return PackFlow::Fail("the crafting table doesn't open".to_owned());
    }
    keys(host, &mut state.miner, false, false, false);
    let aimed = look_at(host, state, v.rot, aim_angles(v.eye, point));
    let on_it = matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos: p, .. }) if [p.x, p.y, p.z] == table);
    if aimed && on_it {
        let _ = host.click_mapping("key.use");
        // Auf das Menü warten (kommt es nicht, noch einmal).
        pack.wait = 20;
    }
    PackFlow::Busy
}

/// Im offenen Werkbank-Menü: ein Klick pro Aktion, mit kurzen Pausen wie ein Mensch.
fn pack_menu(host: &mut dyn ClientHost, state: &mut State) {
    release(host, &mut state.miner);
    let Some(mut pack) = state.miner.pack.take() else {
        return;
    };
    pack.ticks += 1;
    let flow = pack_menu_step(host, &mut pack);
    pack_end(host, state, pack, flow);
}

fn pack_menu_step(host: &mut dyn ClientHost, pack: &mut Pack) -> PackFlow {
    let next = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        let Some(menu) = client.local_player().and_then(|p| p.container_menu(h)) else {
            return if pack.ticks > 100 { PackFlow::Fail("the crafting table didn't open".to_owned()) } else { PackFlow::Busy };
        };
        let kinds = menu.slot_kinds(client).unwrap_or_default();
        let grid: Vec<usize> = (0..kinds.len()).filter(|i| kinds[*i] == MenuSlotKind::CraftingGrid).collect();
        let result = kinds.iter().position(|k| *k == MenuSlotKind::Result);
        let (Some(result), 9) = (result, grid.len()) else {
            // Noch nicht die Werkbank (oder ein anderes Menü): warten.
            if pack.ticks > 100 {
                return PackFlow::Fail("the crafting table didn't open".to_owned());
            }
            return PackFlow::Busy;
        };
        if pack.step != PackStep::Craft {
            pack.step = PackStep::Craft;
            pack.ticks = 0;
            pack.wait = 8;
        }
        if pack.wait > 0 {
            pack.wait -= 1;
            return PackFlow::Busy;
        }
        let read = |i: usize| menu.slot(h, i).flatten().map(|s| (s.item().id(h).unwrap_or("").to_owned(), s.count()));
        let player: Vec<(usize, Option<(String, u32)>)> = kinds
            .iter()
            .enumerate()
            .filter(|(_, k)| matches!(k, MenuSlotKind::Player(p) if *p <= 35))
            .map(|(i, _)| (i, read(i)))
            .collect();
        let grid_now: Vec<Option<(String, u32)>> = grid.iter().map(|i| read(*i)).collect();
        let carried = menu.carried(h).flatten().map(|s| (s.item().id(h).unwrap_or("").to_owned(), s.count()));
        let give_up = pack.ticks > 900 || pack.clicks > 120;
        let next = match pack.job {
            Job::Blocks => pack_decide(&player, &grid, &grid_now, result, read(result), carried, &mut pack.gather, &mut pack.made, give_up),
            Job::Pickaxe => recipe_decide(&player, &grid, &grid_now, result, read(result), carried, &mut pack.made, give_up),
        };
        (menu, next)
    };
    match next {
        (menu, Next::Click(click)) => {
            let _ = menu.click(host, &[click]);
            pack.clicks += 1;
            pack.wait = 3;
            PackFlow::Busy
        }
        (_, Next::Close) => {
            let _ = host.close_screen();
            pack.step = PackStep::PickUp;
            pack.ticks = 0;
            pack.wait = 6;
            PackFlow::Busy
        }
    }
}

/// Was im Werkbank-Menü als Nächstes zu tun ist.
#[derive(Debug, PartialEq)]
enum Next {
    Click(MenuClick),
    /// Fertig (oder nichts mehr zu tun): Menü zu.
    Close,
}

/// Der nächste Klick, nur aus dem, was im Menü liegt (Plätze in Menü-Reihenfolge):
/// `player` die Inventarplätze, `grid` die neun Felder und was darin liegt, `result` das
/// Ergebnisfeld, `carried` was er in der Hand (am Mauszeiger) hat.
#[allow(clippy::too_many_arguments)]
fn pack_decide(
    player: &[(usize, Option<(String, u32)>)],
    grid: &[usize],
    grid_now: &[Option<(String, u32)>],
    result: usize,
    result_now: Option<(String, u32)>,
    carried: Option<(String, u32)>,
    gather: &mut Option<usize>,
    made: &mut u32,
    give_up: bool,
) -> Next {
    let grid_any = grid_now.iter().any(Option::is_some);
    // 1) Ein Block liegt bereit: Shift-Klick nimmt alle heraus, die das Raster hergibt.
    if result_now.is_some() && grid_any {
        *made += grid_now.iter().map(|g| g.as_ref().map_or(0, |(_, n)| *n)).min().unwrap_or(0);
        return Next::Click(MenuClick::QuickMove { slot: result });
    }
    // 2) Reste im Raster: zurück ins Inventar.
    if let Some(i) = grid.iter().zip(grid_now).find(|(_, g)| g.is_some()).map(|(i, _)| *i) {
        return Next::Click(MenuClick::QuickMove { slot: i });
    }
    if let Some((id, n)) = &carried {
        // 3a) Gleiche Items aus dem Inventar dazunehmen (Doppelklick), bis 64.
        if let Some(from) = gather.take()
            && *n < 64
            && player.iter().any(|(_, s)| s.as_ref().is_some_and(|(sid, _)| sid == id))
        {
            return Next::Click(MenuClick::PickupAll { slot: from });
        }
        // 3b) Gleichmäßig auf die neun Felder verteilen; der Rest bleibt in der Hand.
        if *n >= 9 && !give_up && PACKABLE.iter().any(|(raw, _)| raw == id) {
            return Next::Click(MenuClick::Drag { kind: DragKind::Split, slots: grid.to_vec() });
        }
        // 3c) Den Rest zurücklegen: auf einen Stapel derselben Sorte mit Platz, sonst auf einen freien.
        let spot = player
            .iter()
            .find(|(_, s)| s.as_ref().is_some_and(|(sid, c)| sid == id && c + n <= 64))
            .or_else(|| player.iter().find(|(_, s)| s.is_none()))
            .map(|(i, _)| *i);
        return match spot {
            Some(i) => Next::Click(MenuClick::Pickup { slot: Some(i), button: MouseButton::Left }),
            None => Next::Close,
        };
    }
    if give_up {
        return Next::Close;
    }
    // 4) Die nächste Sorte, die am meisten Platz spart: ihren kleinsten Stapel nehmen.
    let stacks: Vec<(String, u32)> = player.iter().filter_map(|(_, s)| s.clone()).collect();
    let Some((raw, _)) = best_pack(&stacks) else {
        return Next::Close;
    };
    let from = player
        .iter()
        .filter_map(|(i, s)| s.as_ref().filter(|(id, _)| id == raw).map(|(_, n)| (*i, *n)))
        .min_by_key(|(_, n)| *n)
        .map(|(i, _)| i);
    match from {
        Some(i) => {
            *gather = Some(i);
            Next::Click(MenuClick::Pickup { slot: Some(i), button: MouseButton::Left })
        }
        None => Next::Close,
    }
}

// ------------------------------------------------------------------ Neue Spitzhacke

/// Spitzhacken-Material, das Beste zuerst (Gold bricht zu schnell und baut kein Eisen/Diamant ab;
/// Netherit gibt es nur am Schmiedetisch). Holz (Bretter) zuletzt.
const PICK_MATERIALS: [&str; 5] = [
    "minecraft:diamond",
    "minecraft:iron_ingot",
    "minecraft:cobblestone",
    "minecraft:cobbled_deepslate",
    "minecraft:blackstone",
];
const STICK: &str = "minecraft:stick";

fn is_planks(id: &str) -> bool {
    id.ends_with("_planks")
}

fn is_log(id: &str) -> bool {
    ["_log", "_wood", "_stem", "_hyphae"].iter().any(|e| id.ends_with(e))
}

/// Das nächste Rezept auf dem Weg zur Spitzhacke, als 3×3-Raster (oben links = 0): die Spitzhacke
/// selbst (3 Material oben, 2 Stöcke in der Mitte), sonst erst Stöcke (2 Bretter übereinander),
/// sonst erst Bretter (1 Stamm). `stacks`: alles, was er hat (Inventar, Raster, Hand).
fn pickaxe_plan(stacks: &[(String, u32)]) -> Option<[Option<String>; 9]> {
    let count = |id: &str| -> u32 { stacks.iter().filter(|(s, _)| s == id).map(|(_, n)| *n).sum() };
    // Von einer Sorte (z. B. Eichenbretter) die, von der am meisten da ist.
    let most = |f: fn(&str) -> bool| -> Option<(String, u32)> {
        let mut best: Option<(String, u32)> = None;
        for (id, _) in stacks.iter().filter(|(id, _)| f(id)) {
            let n = count(id);
            if best.as_ref().is_none_or(|(_, b)| n > *b) {
                best = Some((id.clone(), n));
            }
        }
        best
    };
    let grid = |cells: &[(usize, &str)]| {
        let mut g: [Option<String>; 9] = Default::default();
        for (i, id) in cells {
            g[*i] = Some((*id).to_owned());
        }
        g
    };
    let sticks = count(STICK);
    let planks = most(is_planks);
    let log = most(is_log);
    let mineral = PICK_MATERIALS.iter().find(|m| count(m) >= 3).map(|m| (*m).to_owned());
    if sticks >= 2 {
        let material = mineral.clone().or_else(|| planks.as_ref().filter(|(_, n)| *n >= 3).map(|(id, _)| id.clone()));
        if let Some(m) = material {
            return Some(grid(&[(0, &m), (1, &m), (2, &m), (4, STICK), (7, STICK)]));
        }
    }
    // Stöcke aus Brettern; für eine Holz-Spitzhacke müssen danach noch 3 Bretter übrig sein.
    let planks_needed = if mineral.is_some() { 2 } else { 5 };
    if sticks < 2
        && let Some((p, n)) = &planks
        && (*n >= planks_needed || (*n >= 2 && log.is_some()))
    {
        return Some(grid(&[(1, p), (4, p)]));
    }
    // Bretter aus einem Stamm.
    if let Some((l, _)) = &log {
        return Some(grid(&[(0, l)]));
    }
    None
}

/// Der nächste Klick für die Spitzhacke (Rezept für Rezept, ein Item pro Feld mit Rechtsklick).
/// `made` zählt fertige Spitzhacken; ist eine fertig, kommt alles weg und das Menü zu.
#[allow(clippy::too_many_arguments)]
fn recipe_decide(
    player: &[(usize, Option<(String, u32)>)],
    grid: &[usize],
    grid_now: &[Option<(String, u32)>],
    result: usize,
    result_now: Option<(String, u32)>,
    carried: Option<(String, u32)>,
    made: &mut u32,
    give_up: bool,
) -> Next {
    // Den Rest in der Hand zurücklegen (auf gleiche Items mit Platz, sonst einen freien Platz).
    let put_back = |id: &str, n: u32| {
        player
            .iter()
            .find(|(_, s)| s.as_ref().is_some_and(|(sid, c)| sid == id && c + n <= 64))
            .or_else(|| player.iter().find(|(_, s)| s.is_none()))
            .map_or(Next::Close, |(i, _)| Next::Click(MenuClick::Pickup { slot: Some(*i), button: MouseButton::Left }))
    };
    let plan = if *made > 0 || give_up {
        None
    } else {
        let mut all: Vec<(String, u32)> = player.iter().filter_map(|(_, s)| s.clone()).collect();
        all.extend(grid_now.iter().flatten().cloned());
        all.extend(carried.clone());
        pickaxe_plan(&all)
    };
    let fits = |k: usize| match (&plan, &grid_now[k]) {
        (Some(p), Some((id, _))) => p[k].as_deref() == Some(id.as_str()),
        (Some(p), None) => p[k].is_none(),
        (None, g) => g.is_none(),
    };
    // 1) Das Rezept liegt, das Ergebnis ist da: herausnehmen (Hand vorher leer machen).
    if let (Some(_), Some((out, _))) = (&plan, &result_now)
        && (0..9).all(|k| fits(k))
    {
        if let Some((id, n)) = &carried {
            return put_back(id, *n);
        }
        if out.ends_with("_pickaxe") {
            *made += 1;
        }
        return Next::Click(MenuClick::QuickMove { slot: result });
    }
    // 2) Was nicht ins Rezept gehört, raus aus dem Raster.
    if let Some(k) = (0..9).find(|k| grid_now[*k].is_some() && !fits(*k)) {
        return Next::Click(MenuClick::QuickMove { slot: grid[k] });
    }
    let Some(plan) = plan else {
        return match &carried {
            Some((id, n)) => put_back(id, *n),
            None => Next::Close,
        };
    };
    // 3) Das nächste leere Feld des Rezepts füllen: ein Item mit Rechtsklick.
    if let Some(k) = (0..9).find(|k| plan[*k].is_some() && grid_now[*k].is_none()) {
        let want = plan[k].as_deref().unwrap_or_default();
        return match &carried {
            Some((id, _)) if id == want => Next::Click(MenuClick::Pickup { slot: Some(grid[k]), button: MouseButton::Right }),
            Some((id, n)) => put_back(id, *n),
            None => player
                .iter()
                .filter_map(|(i, s)| s.as_ref().filter(|(id, _)| id == want).map(|(_, n)| (*i, *n)))
                .min_by_key(|(_, n)| *n)
                .map_or(Next::Close, |(i, _)| Next::Click(MenuClick::Pickup { slot: Some(i), button: MouseButton::Left })),
        };
    }
    // 4) Alles liegt, nur noch die Hand leer machen (dann erscheint das Ergebnis).
    match &carried {
        Some((id, n)) => put_back(id, *n),
        None => Next::Click(MenuClick::QuickMove { slot: result }),
    }
}

/// Braucht er eine neue Spitzhacke (keine mehr mit genug Haltbarkeit), und kann er eine machen
/// (Werkbank dabei, Material, ein freier Platz für das Ergebnis)?
fn pickaxe_ready(client: &dyn ClientHost, state: &State) -> bool {
    if !state.cfg.get_bool(MINER_CRAFT_PICK, true) || state.miner.ticks < state.miner.pick_retry {
        return false;
    }
    let h: &dyn Host = client;
    let Some(slots) = client.local_player().and_then(|p| p.inventory_slots(h)) else {
        return false;
    };
    let good = slots.iter().any(|(s, st)| {
        *s <= 35
            && st.item().id(h).unwrap_or("").ends_with("_pickaxe")
            && crate::remaining_durability(h, st).is_none_or(|left| left > PICK_LOW)
    });
    if good {
        return false;
    }
    let stacks: Vec<(String, u32)> = slots.iter().filter(|(s, _)| *s <= 35).map(|(_, st)| (st.item().id(h).unwrap_or("").to_owned(), st.count())).collect();
    stacks.iter().any(|(id, _)| id == TABLE) && free_slots(client).is_some_and(|f| f > 0) && pickaxe_plan(&stacks).is_some()
}

/// Menü zu: die eigene Werkbank abbauen und kurz warten, bis sie eingesammelt ist.
fn pack_pick_up(host: &mut dyn ClientHost, state: &mut State, v: &View, pack: &mut Pack) -> PackFlow {
    let Some(table) = pack.table.filter(|_| pack.placed) else {
        return PackFlow::Done;
    };
    if block_id(&*host, v.level, table).as_ref() != TABLE {
        keys(host, &mut state.miner, false, false, false);
        pack.picked += 1;
        return if pack.picked > 15 { PackFlow::Done } else { PackFlow::Busy };
    }
    if dist(center(table), v.eye) > REACH {
        return PackFlow::Fail(format!("left the crafting table at {} {} {}", table[0], table[1], table[2]));
    }
    if pack.ticks > 400 {
        return PackFlow::Fail("can't break the crafting table".to_owned());
    }
    if pack.ticks <= 1 {
        state.miner.way_ticks = 0;
    }
    match dig(host, state, v, table) {
        Step::Blocked(_) => PackFlow::Fail("can't break the crafting table".to_owned()),
        _ => PackFlow::Busy,
    }
}

// ------------------------------------------------------------------ Return Home

/// Den Wegpunkt speichern (bleibt auch nach einem Neustart).
pub fn set_home(host: &dyn ClientHost, state: &mut State, p: [i32; 3]) {
    state.cfg.set(host, HOME_X, p[0].to_string());
    state.cfg.set(host, HOME_Y, p[1].to_string());
    state.cfg.set(host, HOME_Z, p[2].to_string());
    state.cfg.set(host, HOME_SET, "true".to_owned());
}

/// Den Wegpunkt auf die eigene Position setzen.
pub fn set_home_here(host: &dyn ClientHost, state: &mut State) -> Option<[i32; 3]> {
    let h: &dyn Host = host;
    let p = host.local_player()?.entity().block_position(h)?;
    set_home(host, state, p);
    Some(p)
}

pub fn home_pos(state: &State) -> Option<[i32; 3]> {
    state.cfg.get_bool(HOME_SET, false).then(|| {
        [
            state.cfg.get_f64(HOME_X, 0.0).round() as i32,
            state.cfg.get_f64(HOME_Y, 64.0).round() as i32,
            state.cfg.get_f64(HOME_Z, 0.0).round() as i32,
        ]
    })
}

/// Für das Menü: „x y z“ oder „not set“.
pub fn home_text(state: &State) -> String {
    home_pos(state).map_or_else(|| "not set".to_owned(), |p| format!("{} {} {}", p[0], p[1], p[2]))
}

pub fn going_home(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Home { .. })
}

/// Return Home an/aus: läuft (und gräbt, wenn nötig) zum Wegpunkt.
pub fn go_home(host: &mut dyn ClientHost, state: &mut State) {
    if going_home(state) {
        stop(host, state, "Return Home stopped");
        state.miner.guard = false;
        return;
    }
    let Some(home) = home_pos(state) else {
        say(host, "Return Home: no home set (menu: Set home here, or chat: .home x y z)".to_owned());
        return;
    };
    if !state.miner.active {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        let Some(rot) = client.local_player().and_then(|p| p.entity().rotation(h)) else {
            return;
        };
        let feet_y = client.local_player().and_then(|p| p.entity().block_position(h)).map_or(0, |f| f[1]);
        state.miner = Miner {
            active: true,
            dir: horizontal_dir(rot[0]),
            want_dir: horizontal_dir(rot[0]),
            tunnel_y: feet_y,
            jitter_seed: state.miner.jitter_seed,
            ..Miner::default()
        };
    }
    state.miner.target = None;
    state.miner.search = None;
    state.miner.home_fails = 0;
    state.miner.home_best = None;
    state.miner.clear = None;
    state.miner.paths = None;
    state.miner.mode = Mode::Home { path: Vec::new() };
    say(host, format!("Return Home: going to {} {} {}", home[0], home[1], home[2]));
}

/// So lange darf der Heimweg dauern, ohne dass er näher kommt (90 s).
const HOME_STALL: u32 = 1800;

/// Steht er unter freiem Himmel (24 Blöcke über dem Kopf frei, kein Wasser)?
fn sky_above(h: &dyn Host, v: &View) -> bool {
    (2..=25).all(|i| {
        let p = add(v.feet, [0, i, 0]);
        cell(h, v.level, p) != Cell::Solid && !block_id(h, v.level, p).ends_with("water")
    })
}

/// Return Home: in Stücken von ~10 Blöcken (wie Baritone mit Zwischenzielen) zum Wegpunkt.
/// Jedes Stück sucht einen Weg (über Ticks verteilt), gräbt wenn nötig, baut sich hoch.
fn home(host: &mut dyn ClientHost, state: &mut State, v: &View, mut path: Vec<[i32; 3]>) {
    let Some(goal) = home_pos(state) else {
        stop(host, state, "Return Home stopped: no home set");
        return;
    };
    let d = [goal[0] - v.feet[0], goal[1] - v.feet[1], goal[2] - v.feet[2]];
    if d[0].abs() <= 1 && d[2].abs() <= 1 && d[1].abs() <= 2 {
        stop(host, state, "Return Home: arrived");
        return;
    }
    // Kommt er dem Zuhause 90 s lang nicht näher (z. B. im See: Säule bauen, ins Wasser fallen,
    // von vorn; im Test 5 Minuten lang, bis ein Monster kam): anhalten und Bescheid sagen.
    // Seitlich und in der Höhe (steigt er aus der Tiefe senkrecht hoch, ist das auch Fortschritt).
    let far = d[0].abs().max(d[2].abs()) + d[1].abs();
    let now = state.miner.ticks;
    match state.miner.home_best {
        Some((best, _)) if far >= best => {}
        _ => state.miner.home_best = Some((far, now)),
    }
    if let Some((_, since)) = state.miner.home_best
        && now.wrapping_sub(since) > HOME_STALL
    {
        let left = d[0].abs().max(d[2].abs());
        stop(host, state, &format!("Return Home stopped: not getting closer for 90 s ({left} blocks away, {} up/down), take over", d[1]));
        return;
    }
    // Eine Wegsuche läuft: weiterrechnen (stehen bleiben; im Wasser oben bleiben, sonst taucht er
    // unter und schwimmt zum nächsten Ufer zurück, und der Plan übers Wasser ist hin).
    if let Some(mut search) = state.miner.search.take() {
        let afloat = wet(&*host, v.level, v.feet);
        keys(host, &mut state.miner, false, false, afloat);
        let h: &dyn Host = &*host;
        let Some(result) = search.step(h, v.level, SEARCH_PER_TICK) else {
            state.miner.search = Some(search);
            return;
        };
        match result {
            Some(p) if !p.is_empty() => {
                state.miner.home_fails = 0;
                state.miner.path_from = Some(v.feet);
                state.miner.mode = Mode::Home { path: p };
            }
            _ => {
                state.miner.home_fails += 1;
                if state.miner.home_fails >= 6 {
                    stop(host, state, "Return Home stopped: can't find a way, take over");
                } else {
                    // Nächster Versuch mit einem anders gewählten Zwischenziel (siehe unten).
                    state.miner.mode = Mode::Home { path: Vec::new() };
                }
            }
        }
        return;
    }
    if path.is_empty() {
        // Zwischenziel: bis 10 Blöcke Richtung Zuhause, bis 3 hoch/runter. Erst an die
        // Oberfläche (Einstellung): solange kein Himmel, geht es vor allem nach oben.
        let h: &dyn Host = &*host;
        let up_first = state.cfg.get_bool(HOME_SURFACE, false) && !sky_above(h, v);
        let reach = if up_first { 5 } else { 10 };
        // Nach Fehlversuchen etwas seitlich ausweichen (links/rechts abwechselnd).
        let fails = state.miner.home_fails as i32;
        let side = if fails == 0 { 0 } else { (if fails % 2 == 1 { 1 } else { -1 }) * (3 + fails) };
        let step_x = d[0].clamp(-reach, reach);
        let step_z = d[2].clamp(-reach, reach);
        let (sx, sz) = if step_x.abs() >= step_z.abs() { (0, side) } else { (side, 0) };
        let dy = if up_first { 3 } else { d[1].clamp(-3, 3) };
        let target = [v.feet[0] + step_x + sx, v.feet[1] + dy, v.feet[2] + step_z + sz];
        let r = if target == [goal[0], target[1], goal[2]] { 1 } else { 2 };
        let mut search = Search::new(Want::Near { p: target, r }, Goal::None, v.feet, v.feet, 16, true, false);
        search.limit = 3000;
        search.weight = 3;
        search.partial = true;
        // Über Flüsse und Seen schwimmen wie Path Maker (vorher: Säulen im Wasser bauen,
        // hineinfallen, von vorn; im Test kam er so nicht über einen Fluss).
        search.swim = true;
        // Die Startschätzung mit dem neuen Gewicht neu einsortieren.
        search.open.clear();
        let g = search.guess(v.feet);
        search.open.push(Reverse((g, v.feet)));
        state.miner.search = Some(search);
        return;
    }
    // Vom Weg abgekommen: neu planen. (Beim Schwimmen sinkt er kurz einen Block tiefer: das zählt
    // noch als auf dem Weg.)
    let wet_feet = wet(&*host, v.level, v.feet);
    let on_path = |c: [i32; 3]| c == path[0] || Some(c) == state.miner.path_from || path.contains(&c);
    if !on_path(v.feet) && !(wet_feet && on_path(add(v.feet, [0, 1, 0]))) {
        state.miner.mode = Mode::Home { path: Vec::new() };
        return;
    }
    if let Some(i) = path.iter().position(|c| *c == v.feet)
        && i > 0
    {
        path.drain(..i);
    }
    // Geplanter Weg übers Wasser: schwimmen (springen hält ihn oben, am Ufer klettert er hinaus).
    if wet_feet || wet(&*host, v.level, path[0]) {
        paths::swim_step(host, state, v, &mut path);
        state.miner.mode = Mode::Home { path };
        return;
    }
    match step_then(host, state, v, path[0], path.get(1).copied()) {
        Step::Arrived => {
            state.miner.path_from = Some(path.remove(0));
            state.miner.mode = Mode::Home { path };
        }
        Step::Blocked(_) => {
            state.miner.home_fails += 1;
            state.miner.mode = Mode::Home { path: Vec::new() };
        }
        Step::Working => state.miner.mode = Mode::Home { path },
    }
}

/// Lava zumachen: auf die Lava schauen (der Blick geht durch Flüssigkeit hindurch auf den Block
/// dahinter); zeigt das Fadenkreuz so, dass der neue Block genau in die Lava käme, einen Füllblock
/// setzen. `None`: geht nicht (dann abbiegen).
fn plug_lava(host: &mut dyn ClientHost, state: &mut State, v: &View, lava: &[[i32; 3]]) -> Option<Step> {
    let now = state.miner.ticks;
    state.miner.plug_times.retain(|t| now.wrapping_sub(*t) < 600);
    // Höchstens 10 Blöcke in 30 s und 2 s ohne Erfolg: dann ist es ein Lavasee, lieber abbiegen.
    if state.miner.plug_times.len() >= 10 || state.miner.plug_ticks > 40 {
        return None;
    }
    let slot = filler_slot(&*host)?;
    let target = lava
        .iter()
        .copied()
        .filter(|p| dist(center(*p), v.eye) <= REACH)
        .min_by(|a, b| dist(center(*a), v.eye).total_cmp(&dist(center(*b), v.eye)))?;
    state.miner.plug_ticks += 1;
    if state.miner.plug_ticks == 1 && state.miner.plug_times.is_empty() {
        say(host, "Legit Mine: lava ahead, blocking it".to_owned());
    }
    let current = host.local_player().and_then(|p| p.selected_slot(&*host)).and_then(|s| u8::try_from(s).ok());
    if current != Some(slot) {
        let _ = host.select_hotbar_slot(slot);
    }
    keys(host, &mut state.miner, false, false, false);
    let aimed = look_at(host, state, v.rot, aim_angles(v.eye, center(target)));
    if state.miner.plug_cooldown > 0 {
        state.miner.plug_cooldown -= 1;
        return Some(Step::Working);
    }
    if aimed && let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target() {
        let place = [pos.x + hit.face[0], pos.y + hit.face[1], pos.z + hit.face[2]];
        let h: &dyn Host = &*host;
        if cell(h, v.level, place) == Cell::Lava && place != v.feet && place != add(v.feet, [0, 1, 0]) {
            let _ = host.click_mapping("key.use");
            state.miner.plug_cooldown = 5;
            state.miner.plug_ticks = 0;
            state.miner.plug_times.push(now);
        }
    }
    Some(Step::Working)
}

/// Haltbarkeit: ist die beste Spitzhacke in der Hotbar fast kaputt, holt er eine andere aus dem
/// Inventar in ihren Platz (Tausch über das Inventar-Menü). `false`: keine Spitzhacke mehr übrig.
fn swap_pickaxe(host: &mut dyn ClientHost, state: &mut State) -> bool {
    let client: &dyn ClientHost = &*host;
    let h: &dyn Host = client;
    let Some(player) = client.local_player() else {
        return true;
    };
    let Some(slots) = player.inventory_slots(h) else {
        return true;
    };
    let picks: Vec<(u32, u32)> = slots
        .iter()
        .filter(|(s, stack)| *s <= 35 && stack.item().id(h).unwrap_or("").ends_with("_pickaxe"))
        .filter_map(|(s, stack)| Some((*s, crate::remaining_durability(h, stack)?)))
        .collect();
    if picks.is_empty() {
        return true; // gar keine Spitzhacke: dann gräbt er eben, wie es geht
    }
    if picks.iter().any(|(s, left)| *s <= 8 && *left > PICK_LOW) {
        state.miner.pick_said = false;
        return true; // in der Hotbar ist noch eine gute
    }
    let spare = picks.iter().filter(|(s, left)| *s > 8 && *left > PICK_LOW).max_by_key(|(_, left)| *left).map(|(s, _)| *s);
    let worn = picks.iter().filter(|(s, _)| *s <= 8).min_by_key(|(_, left)| *left).map(|(s, _)| *s);
    let menu = player.container_menu(h);
    match (spare, menu) {
        (Some(spare), Some(menu)) => {
            // In den Platz der abgenutzten (oder den gerade gewählten, wenn keine in der Hotbar ist).
            let target = worn.or_else(|| player.selected_slot(h).and_then(|s| u32::try_from(s).ok())).unwrap_or(0).min(8);
            let ok = menu.click(host, &[MenuClick::Swap { slot: spare as usize, with: SwapWith::Hotbar(target as u8) }]);
            if ok {
                let _ = host.select_hotbar_slot(target as u8);
                say(host, "Legit Mine: pickaxe almost broken, took a fresh one".to_owned());
            }
            true
        }
        _ => {
            // Keine Ersatz-Spitzhacke: nur aufhören, wenn die letzte wirklich gleich bricht.
            let last = picks.iter().map(|(_, left)| *left).max().unwrap_or(0);
            if last <= 5 {
                return false;
            }
            if !state.miner.pick_said {
                state.miner.pick_said = true;
                say(host, "Legit Mine: pickaxe almost broken and no spare one".to_owned());
            }
            true
        }
    }
}

/// Die Gefahr in der Nähe: der nächste Creeper/Warden (weglaufen) oder das nächste Monster, das
/// zu nahe ist (kämpfen oder weglaufen). (Mitte, Abstand, Creeper/Warden?, Körpermitte)
fn threat(h: &dyn Host, v: &View, hurt: bool) -> Option<([i32; 3], f64, bool, [f64; 3])> {
    let r = 24.0;
    let min = [v.pos[0] - r, v.pos[1] - 8.0, v.pos[2] - r];
    let max = [v.pos[0] + r, v.pos[1] + 8.0, v.pos[2] + r];
    let mut best: Option<([i32; 3], f64, bool, [f64; 3])> = None;
    for e in v.level.entities_in(h, min, max)? {
        let Some(id) = crate::compat::entity_id(h, e) else {
            continue;
        };
        if !HOSTILE.contains(&id.as_str()) {
            continue;
        }
        let Some(p) = e.position(h) else {
            continue;
        };
        let d = dist(p, v.pos);
        let boom = id == "minecraft:creeper";
        let warden = id == "minecraft:warden";
        let cell = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
        let body = [p[0], p[1] + 0.9, p[2]];
        // Nur Monster, die ihn auch sehen/erreichen können (nicht hinter einer Wand in einer
        // Höhle nebenan). Ein Treffer zählt immer, der Warden auch ohne Sicht.
        let close = (boom && d <= 7.0) || d <= 3.5;
        let danger = (close && line_of_sight(h, v.level, v.eye, body, cell)) || (warden && d <= 16.0) || (hurt && d <= 8.0);
        if !danger {
            continue;
        }
        if best.is_none_or(|(_, bd, bb, _)| (boom || warden) && !bb || d < bd && (boom || warden) == bb) {
            best = Some((cell, d, boom || warden, body));
        }
    }
    best
}

/// Der Hotbar-Platz mit einem Schwert (sonst einer Axt).
fn weapon_slot(client: &dyn ClientHost) -> Option<u8> {
    let host: &dyn Host = client;
    let slots = client.local_player()?.inventory_slots(host)?;
    let find = |end: &str| {
        slots
            .iter()
            .find(|(s, stack)| *s <= 8 && stack.item().id(host).unwrap_or("").ends_with(end))
            .map(|(s, _)| *s as u8)
    };
    find("_sword").or_else(|| find("_axe"))
}

/// Monster in der Nähe: Creeper (und der Warden) → weglaufen; andere zu nahe → schlagen (wenn
/// eingeschaltet und ein Schwert da ist) oder weglaufen. Danach zurück an die alte Stelle.
/// `true`: kümmert sich gerade darum (sonst nichts tun).
fn mobs(host: &mut dyn ClientHost, state: &mut State, v: &View, hurt: bool) -> bool {
    if !state.cfg.get_bool(MINER_FLEE, true) && !state.cfg.get_bool(MINER_FIGHT, true) {
        return false;
    }
    state.miner.since_hit = state.miner.since_hit.saturating_add(1);
    let h: &dyn Host = &*host;
    let found = threat(h, v, hurt);
    let safe = state.cfg.get_f64(MINER_SAFE_DIST, 10.0).clamp(6.0, 16.0);
    let fight = state.cfg.get_bool(MINER_FIGHT, true);
    let flee_on = state.cfg.get_bool(MINER_FLEE, true);
    let weapon = weapon_slot(&*host);

    // Kämpfen: Monster (kein Creeper/Warden) nah dran. Mit Schwert/Axt, sonst mit dem, was er
    // in der Hand hat (auch eine Spitzhacke macht Schaden). Weglaufen hilft gegen Zombies nicht:
    // die laufen einem ewig hinterher.
    if let Some((_, d, false, body)) = found
        && fight
        && d <= 4.0
    {
        state.miner.target = None;
        state.miner.search = None;
        let current = host.local_player().and_then(|p| p.selected_slot(&*host)).and_then(|s| u8::try_from(s).ok());
        if let Some(slot) = weapon
            && current != Some(slot)
        {
            let _ = host.select_hotbar_slot(slot);
        }
        let aimed = look_at(host, state, v.rot, aim_angles(v.eye, body));
        keys(host, &mut state.miner, false, false, false);
        // Etwa alle 0,6 s zuschlagen (volle Kraft beim Schwert).
        if aimed && state.miner.since_hit >= 12 && d <= 3.2 {
            let _ = host.click_mapping("key.attack");
            state.miner.since_hit = 0;
        }
        return true;
    }

    let run = matches!(found, Some((_, d, boom, _)) if flee_on && (boom || d <= 3.5 || hurt));
    if let Some((from, d, boom, body)) = found.filter(|_| run) {
        state.miner.target = None;
        state.miner.search = None;
        if state.miner.flee.is_none() {
            // Kommt dasselbe immer wieder (3× in 30 s), lieber anhalten als endlos hin und her.
            if state.miner.ticks.wrapping_sub(state.miner.last_flee) < 600 {
                state.miner.flee_count += 1;
            } else {
                state.miner.flee_count = 1;
            }
            state.miner.last_flee = state.miner.ticks;
            if state.miner.flee_count > 3 {
                stop(host, state, "Legit Mine stopped: a mob keeps coming back, take over");
                return true;
            }
            let what = if boom { "creeper" } else { "mob" };
            say(host, format!("Legit Mine: {what} nearby, running away"));
            let home = matches!(state.miner.mode, Mode::Home { .. });
            let clear = matches!(state.miner.mode, Mode::Clear { .. });
            let paths = matches!(state.miner.mode, Mode::Path { .. });
            let other = state.miner.mode.farm().then(|| state.miner.mode.clone());
            state.miner.flee = Some(Flee { resume: v.feet, home, clear, paths, other, ..Flee::default() });
        }
        let h: &dyn Host = &*host;
        let mut fl = state.miner.flee.take().unwrap_or_default();
        fl.calm = 0;
        fl.ticks += 1;
        if fl.ticks > 400 {
            // 20 Sekunden ohne Erfolg: dem Spieler überlassen.
            stop(host, state, "Legit Mine stopped: can't get away from a mob, take over");
            return true;
        }
        fl.replan = fl.replan.saturating_sub(1);
        // Neu planen nur, wenn der Weg zu Ende ist oder alle 2 s (ständiges Neuplanen hat ihn
        // vorher immer wieder abbremsen lassen).
        if fl.path.is_empty() || fl.replan == 0 {
            let away = [v.feet[0] - from[0], v.feet[2] - from[2]];
            let len = ((away[0] * away[0] + away[1] * away[1]) as f64).sqrt().max(1.0);
            let hint = [
                v.feet[0] + (f64::from(away[0]) / len * safe) as i32,
                v.feet[1],
                v.feet[2] + (f64::from(away[1]) / len * safe) as i32,
            ];
            let d2 = (safe * safe) as i32;
            fl.path = find_path(h, v.level, v.feet, v.feet, 18, Want::Away { from, d2, hint }, false).unwrap_or_default();
            fl.replan = 40;
            if fl.path.is_empty() && dist(center(v.feet), [f64::from(from[0]) + 0.5, f64::from(from[1]), f64::from(from[2]) + 0.5]) < safe {
                // Kein Fluchtweg: wenn möglich zurückschlagen (wirft auch Creeper zurück), sonst
                // anhalten, damit du übernehmen kannst.
                let Some(slot) = weapon else {
                    stop(host, state, "Legit Mine stopped: no way to escape a mob, take over");
                    return true;
                };
                state.miner.flee = Some(fl);
                let _ = host.select_hotbar_slot(slot);
                let aimed = look_at(host, state, v.rot, aim_angles(v.eye, body));
                keys(host, &mut state.miner, false, false, false);
                if aimed && state.miner.since_hit >= 10 && d <= 3.2 {
                    let _ = host.click_mapping("key.attack");
                    state.miner.since_hit = 0;
                }
                return true;
            }
        }
        if let Some(&next) = fl.path.first() {
            let after = fl.path.get(1).copied();
            state.miner.hurry = true;
            let result = step_then(host, state, v, next, after);
            state.miner.hurry = false;
            match result {
                Step::Arrived => {
                    fl.path.remove(0);
                }
                Step::Blocked(_) => fl.path.clear(),
                Step::Working => {}
            }
            let _ = host.set_mapping_down("key.sprint", true);
        } else {
            keys(host, &mut state.miner, false, false, false);
        }
        state.miner.flee = Some(fl);
        return true;
    }

    // Keine Gefahr (mehr): noch kurz abwarten, dann zurück an die alte Stelle und weiter.
    if let Some(mut fl) = state.miner.flee.take() {
        fl.calm += 1;
        keys(host, &mut state.miner, false, false, false);
        if fl.calm < 40 {
            state.miner.flee = Some(fl);
            return true;
        }
        state.miner.stuck_ticks = 0;
        state.miner.mode = if let Some(other) = fl.other {
            other
        } else if fl.paths {
            Mode::Path { path: Vec::new() }
        } else if fl.clear {
            Mode::Clear { path: Vec::new() }
        } else if fl.home {
            Mode::Home { path: Vec::new() }
        } else {
            Mode::Return { resume: fl.resume, path: Vec::new() }
        };
        say(host, "Legit Mine: safe again, going on".to_owned());
        return true;
    }
    false
}

/// So lange darf ein Block Hochbauen höchstens dauern (normal unter 1 s): 10 s.
const PILLAR_TIMEOUT: u32 = 200;

/// Säule: gerade nach oben in `to` (Feld über den Füßen). Nach unten schauen, springen und im
/// Sprung einen Füllblock unter sich setzen, wie ein Spieler, der sich hochbaut.
fn pillar(host: &mut dyn ClientHost, state: &mut State, v: &View, to: [i32; 3]) -> Step {
    let below = add(to, [0, -1, 0]);
    if state.miner.pillaring != Some(to) {
        say(host, format!("Legit Mine: building up at {} {} {}", to[0], to[1], to[2]));
        state.miner.pillar_ticks = 0;
    }
    state.miner.pillaring = Some(to);
    state.miner.pillar_ticks += 1;
    if state.miner.pillar_ticks > PILLAR_TIMEOUT {
        // Klappt hier nicht (ein Block hat 10 s nicht gehalten): diesen Schritt merken und einen
        // anderen Weg nehmen, statt bis zur 3-Minuten-Sperre weiterzuspringen (im Test passiert).
        state.miner.pillaring = None;
        state.miner.pillar_ticks = 0;
        note_bad_step(below, to);
        note_bad_step(below, to);
        keys(host, &mut state.miner, false, false, false);
        return Step::Blocked(Stop::Stuck);
    }
    let Some(slot) = filler_slot(&*host) else {
        return Step::Blocked(Stop::Stuck);
    };
    let current = host.local_player().and_then(|p| p.selected_slot(&*host)).and_then(|s| u8::try_from(s).ok());
    if current != Some(slot) {
        let _ = host.select_hotbar_slot(slot);
    }
    let aimed = look_at(host, state, v.rot, [v.rot[0], 90.0]);
    let h: &dyn Host = &*host;
    let placed = cell(h, v.level, below) == Cell::Solid;
    if placed {
        state.miner.pillaring = None;
        keys(host, &mut state.miner, false, false, false);
        return Step::Working;
    }
    // Hoch genug in der Luft: Block unter sich setzen (auf die Oberseite des Blocks darunter).
    let high = v.pos[1] - f64::from(below[1]) > 0.95;
    if aimed && high {
        let _ = host.click_mapping("key.use");
    }
    keys(host, &mut state.miner, false, false, aimed);
    Step::Working
}

/// Einen Schritt ins Nachbarfeld `to` (gleich hoch, eine Stufe hoch oder runter):
/// freigraben, dann hinlaufen (hoch: mit Sprung).
fn step(host: &mut dyn ClientHost, state: &mut State, v: &View, to: [i32; 3]) -> Step {
    step_then(host, state, v, to, None)
}

/// Wie `step`; `then` ist das Feld danach. Geht es von dort gerade und eben weiter, wird nicht
/// in der Feldmitte angehalten, sondern durchgelaufen.
fn step_then(host: &mut dyn ClientHost, state: &mut State, v: &View, to: [i32; 3], then: Option<[i32; 3]>) -> Step {
    let h: &dyn Host = &*host;
    let d_in = [to[0] - v.feet[0], to[1] - v.feet[1], to[2] - v.feet[2]];
    let straight = then.is_some_and(|n| {
        let d_out = [n[0] - to[0], n[1] - to[1], n[2] - to[2]];
        d_out[1] == 0 && to[1] == v.feet[1] && (d_in == d_out || d_in == [0, 0, 0])
    });
    if v.feet == to && cell(h, v.level, add(to, [0, -1, 0])) == Cell::Open && state.miner.pillaring == Some(to) {
        // Mitten im Säulen-Sprung: der Block darunter fehlt noch.
        if PATHING.with(|c| c.get()) {
            return Step::Blocked(Stop::Stuck); // Path Maker gräbt und baut nie
        }
        return pillar(host, state, v, to);
    }
    if v.feet == to {
        if straight || centered(v, to) || state.miner.hurry {
            if !straight && !state.miner.hurry {
                keys(host, &mut state.miner, false, false, false);
            }
            return Step::Arrived;
        }
    } else {
        let cells = step_cells(v.feet, to);
        if cells.iter().any(|c| near_lava(h, v.level, *c) || lava_zone(h, v.level, *c)) {
            note_bad_step(v.feet, to);
            note_bad_step(v.feet, to);
            return Step::Blocked(Stop::Lava);
        }
        if cell(h, v.level, add(to, [0, -1, 0])) == Cell::Open && to[1] <= v.feet[1] {
            // Unter dem Ziel ist Luft (tiefer als eine Stufe).
            return Step::Blocked(Stop::Hole);
        }
        // Auch eine Tür im eigenen Feld (er steht in der Türöffnung, die Tür ist zu).
        let mut door_cells = cells.clone();
        door_cells.extend([v.feet, add(v.feet, [0, 1, 0])]);
        if open_door(host, state, v, &door_cells) {
            return Step::Working;
        }
        let h: &dyn Host = &*host;
        let own_head = add(v.feet, [0, 1, 0]);
        // Der eigene Kopfplatz zählt nur beim Hochsteigen (Sprung) oder wenn er graben darf: steht er
        // schon darin (z. B. unter einer offenen Falltür), hält ihn das beim Gehen nicht auf.
        let head_matters = to[1] > v.feet[1] || !PATHING.with(|c| c.get());
        let todo = head_matters.then_some(own_head).into_iter().chain(cells.iter().copied());
        if let Some(block) = todo.into_iter().find(|p| cell(h, v.level, *p) == Cell::Solid) {
            if falls(h, v.level, add(block, [0, 1, 0])) {
                state.miner.settle = 12;
            }
            if PATHING.with(|c| c.get()) && !(DIG_OUT.with(|d| d.get()) && natural(&block_id(h, v.level, block))) {
                return Step::Blocked(Stop::Stuck); // Path Maker gräbt sonst nie
            }
            return dig(host, state, v, block);
        }
        if state.miner.settle > 0 {
            state.miner.settle -= 1;
            keys(host, &mut state.miner, false, false, false);
            return Step::Working;
        }
        if [to[0], to[2]] == [v.feet[0], v.feet[2]] && to[1] == v.feet[1] + 1 {
            if PATHING.with(|c| c.get()) {
                return Step::Blocked(Stop::Stuck); // Path Maker gräbt und baut nie
            }
            return pillar(host, state, v, to);
        }
    }
    // Hinlaufen: auf die Feldmitte (geradeaus: ein Stück weiter) schauen, vorwärts;
    // eine Stufe hoch: springen.
    let ahead = if straight { 2.0 } else { 0.0 };
    let dir = then.map_or([0.0, 0.0], |n| [f64::from(n[0] - to[0]), f64::from(n[2] - to[2])]);
    let goal = [
        f64::from(to[0]) + 0.5 + dir[0] * ahead,
        v.eye[1] - 0.6,
        f64::from(to[2]) + 0.5 + dir[1] * ahead,
    ];
    let spot = [f64::from(to[0]) + 0.5, f64::from(to[2]) + 0.5];
    let off = [spot[0] - v.pos[0], spot[1] - v.pos[2]];
    let far = (off[0] * off[0] + off[1] * off[1]).sqrt();
    // Festhängen (an einer Kante, an einer Ecke): erkennen, wenn er sich kaum bewegt.
    let moved = dist(v.pos, state.miner.last_pos);
    state.miner.last_pos = v.pos;
    if moved < 0.03 {
        state.miner.stuck_ticks += 1;
    } else {
        state.miner.stuck_ticks = 0;
    }
    if state.miner.stuck_ticks > 70 {
        // Gar nichts geht: diesen Weg aufgeben (der Aufrufer plant neu).
        state.miner.stuck_ticks = 0;
        return Step::Blocked(Stop::Stuck);
    }
    let unstick = state.miner.stuck_ticks > 15;
    if unstick && v.feet == to {
        // Im richtigen Feld, nur nicht ganz mittig: gut genug.
        state.miner.stuck_ticks = 0;
        keys(host, &mut state.miner, false, false, false);
        return Step::Arrived;
    }
    // Ecken: vor einem Schritt ins Nachbarfeld erst quer zur Laufrichtung mittig rücken (so wie
    // Baritone in der Spur bleibt). Sonst streift die Hitbox die Ecke und er hängt fest.
    let hd = [to[0] - v.feet[0], to[2] - v.feet[2]];
    if v.feet != to && !straight && !unstick && (hd[0] == 0) != (hd[1] == 0) {
        let own = [f64::from(v.feet[0]) + 0.5 - v.pos[0], f64::from(v.feet[2]) + 0.5 - v.pos[2]];
        let side = if hd[0] != 0 { [0.0, own[1]] } else { [own[0], 0.0] };
        if side[0].abs() + side[1].abs() > 0.2 {
            let walk = walk_keys(v.rot[0], side);
            move_keys(host, &mut state.miner, false, walk, false);
            return Step::Working;
        }
    }
    let jump = to[1] > v.feet[1] || (unstick && state.miner.ticks % 10 < 5);
    if straight || jump || far > 0.9 || unstick {
        look_at(host, state, v.rot, aim_angles(v.eye, goal));
        // Unterwegs auf geraden Strecken mit Platz nach oben: Sprint-Sprünge (alle 1,5–3 s).
        let hop = {
            let h: &dyn Host = &*host;
            let roomy = |p: [i32; 3]| cell(h, v.level, add(p, [0, 2, 0])) == Cell::Open && cell(h, v.level, add(p, [0, 3, 0])) == Cell::Open;
        let hop_gap = 30 + (state.miner.jitter_seed >> 20) % 30;
        !jump
            && straight
            && (state.miner.travel || state.miner.hurry)
            && roomy(v.feet)
            && roomy(to)
            && then.is_some_and(roomy)
            && state.miner.ticks.wrapping_sub(state.miner.last_hop) > hop_gap
        };
        if hop {
            state.miner.last_hop = state.miner.ticks;
        }
        keys(host, &mut state.miner, false, true, jump || hop);
        // Auf geraden Strecken sprinten, wie Baritone.
        let _ = host.set_mapping_down("key.sprint", straight && !jump);
    } else {
        // Kurz vor der Feldmitte: nicht mehr drehen (sonst wirbelt der Kopf), nur mit den
        // Lauftasten mittig rücken.
        let walk = walk_keys(v.rot[0], off);
        move_keys(host, &mut state.miner, false, walk, false);
    }
    Step::Working
}

/// Einen Block im Weg abbauen (mit Geduld für Kies; Bedrock geht nicht).
fn dig(host: &mut dyn ClientHost, state: &mut State, v: &View, block: [i32; 3]) -> Step {
    let h: &dyn Host = &*host;
    if block_id(h, v.level, block).as_ref() == "minecraft:bedrock" {
        return Step::Blocked(Stop::Bedrock);
    }
    state.miner.way_ticks += 1;
    if state.miner.way_ticks > WAY_TIMEOUT {
        return Step::Blocked(Stop::Stuck);
    }
    // Path Maker beim Freigraben: das passende Werkzeug aus der Hotbar.
    if PATHING.with(|c| c.get()) {
        let kind = tool_kind(&block_id(h, v.level, block));
        let client: &dyn ClientHost = &*host;
        let held_ok = crate::held_stack(client).is_some_and(|s| s.item().id(h).unwrap_or("").ends_with(kind));
        if !held_ok {
            let slot = client.local_player().and_then(|p| p.inventory_slots(h)).unwrap_or_default().iter().find(|(s, st)| *s <= 8 && st.item().id(h).unwrap_or("").ends_with(kind)).map(|(s, _)| *s as u8);
            if let Some(slot) = slot {
                let _ = host.select_hotbar_slot(slot);
            }
        }
    }
    let h: &dyn Host = &*host;
    let point = face_point(h, v.level, block, v.eye).unwrap_or(center(block));
    let aimed = look_at(host, state, v.rot, aim_angles(v.eye, point));
    let seen = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos: p, .. }) => Some([p.x, p.y, p.z]),
        _ => None,
    };
    let on_it = seen == Some(block);
    // Eine Pflanze davor (Laubstreu, Gras, Blumen …) fängt das Fadenkreuz ab, obwohl man durch sie
    // hindurchläuft: wegschlagen (bricht sofort). Vorher stand er davor und schlug nie zu (im Test
    // blieb Return Home so an Laubstreu hängen).
    let plant = !on_it && seen.is_some_and(|p| plant_in_the_way(&block_id(&*host, v.level, p)));
    keys(host, &mut state.miner, aimed && (on_it || plant), false, false);
    Step::Working
}

/// Natürliche Pflanzen und Höhlendeko, die das Fadenkreuz vor dem Ziel abfangen (alle brechen
/// schnell). Keine Fackeln, kein Redstone und nichts Gebautes: das bleibt stehen.
fn plant_in_the_way(id: &str) -> bool {
    let n = id.strip_prefix("minecraft:").unwrap_or(id);
    [
        // Höhlen (im Test hielt ein Tropfsteinzapfen Legit Mine auf: „can't break the way“).
        "pointed_dripstone", "small_amethyst_bud", "medium_amethyst_bud", "large_amethyst_bud", "amethyst_cluster",
        "cave_vines", "cave_vines_plant", "spore_blossom", "moss_carpet", "small_dripleaf", "big_dripleaf",
        "big_dripleaf_stem", "azalea", "flowering_azalea", "weeping_vines", "weeping_vines_plant", "twisting_vines",
        "twisting_vines_plant",
        "leaf_litter", "short_grass", "tall_grass", "fern", "large_fern", "dead_bush", "bush", "firefly_bush",
        "short_dry_grass", "tall_dry_grass", "pink_petals", "wildflowers", "vine", "glow_lichen", "hanging_roots",
        "sculk_vein", "brown_mushroom", "red_mushroom", "snow", "dandelion", "poppy", "blue_orchid", "allium",
        "azure_bluet", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip", "oxeye_daisy", "cornflower",
        "lily_of_the_valley", "sunflower", "lilac", "rose_bush", "peony", "open_eyeblossom", "closed_eyeblossom",
    ]
    .contains(&n)
}

/// Was der Bot gerade vorhat, im Chat (zum Testen; nur dein eigener Chat).
fn say(host: &mut dyn ClientHost, line: String) {
    let _ = host.chat_line(Text::literal(named(line)));
}

/// Beim Clear Area melden sich die gemeinsamen Teile (Monster, Essen, Spitzhacke …) unter dessen
/// Namen statt als „Legit Mine“.
fn named(line: String) -> String {
    match line.strip_prefix("Legit Mine") {
        Some(rest) if CLEARING.with(|c| c.get()) => format!("Clear Area{rest}"),
        Some(rest) if PATHING.with(|c| c.get()) => format!("Path Maker{rest}"),
        Some(rest) => match BOT.with(|b| b.get()) {
            Some(name) => format!("{name}{rest}"),
            None => line,
        },
        _ => line,
    }
}

/// Lava oder ein tiefes Loch vor dem Tunnel: nach rechts oder links abbiegen, wenn es dort
/// sicher ist; sonst stoppen.
fn turn(host: &mut dyn ClientHost, state: &mut State, v: &View, why: Stop) {
    let [dx, dz] = state.miner.dir;
    // Merken, wo es nicht weiterging; zu oft hintereinander (8× in einer Minute): anhalten,
    // statt sich endlos im Kreis um einen Lavasee zu drehen.
    state.miner.blocked_at.push(v.feet);
    if state.miner.blocked_at.len() > 24 {
        state.miner.blocked_at.remove(0);
    }
    let now = state.miner.ticks;
    state.miner.turn_ticks.retain(|t| now.wrapping_sub(*t) < 1200);
    state.miner.turn_ticks.push(now);
    if state.miner.turn_ticks.len() >= 8 {
        // Dauernd Lava: ein Stück zurück und woanders weiter.
        reroute(host, state, v, why);
        return;
    }
    let h: &dyn Host = &*host;
    let want = state.miner.want_dir;
    // Erst die Seite, die zum gewünschten Kurs passt; zurück (entgegen dem Kurs) nur als Notlösung.
    // Nicht in schon gegrabene Gänge zurück (dort war er schon, da geht es nicht vorbei).
    let mut options = vec![[-dz, dx], [dz, -dx]];
    options.sort_by_key(|o| {
        let next = add(v.feet, [o[0], 0, o[1]]);
        let dug = cell(h, v.level, next) == Cell::Open && cell(h, v.level, add(next, [0, 1, 0])) == Cell::Open;
        (i32::from(dug), -(o[0] * want[0] + o[1] * want[1]))
    });
    let safe = options.into_iter().find(|[x, z]| {
        let next = add(v.feet, [*x, 0, *z]);
        let floor = add(next, [0, -1, 0]);
        !near_lava(h, v.level, next)
            && !near_lava(h, v.level, add(next, [0, 1, 0]))
            && cell(h, v.level, floor) == Cell::Solid
    });
    match safe {
        Some(dir) => {
            state.miner.dir = dir;
            state.miner.way_ticks = 0;
            state.miner.vein_seen = None;
            state.miner.turned_at = (dir != state.miner.want_dir).then_some(v.feet);
            let what = if why == Stop::Lava { "lava" } else { "a hole" };
            let line = format!("Legit Mine: {what} ahead, turning to the {}", direction_name(dir));
            let _ = host.chat_line(Text::literal(line));
        }
        // Vorne und an beiden Seiten geht es nicht weiter: zurück und woanders einen neuen Tunnel.
        None => reroute(host, state, v, why),
    }
}

/// Eingeschlossen (Lava oder Löcher vorne und an beiden Seiten): ein Stück den Tunnel zurück
/// (mindestens 8 Blöcke, weg von allen Stellen, an denen es nicht weiterging) und von dort quer
/// zum alten Kurs einen neuen Tunnel graben, auf der Seite, die von der Lava weg zeigt.
fn reroute(host: &mut dyn ClientHost, state: &mut State, v: &View, why: Stop) {
    let now = state.miner.ticks;
    state.miner.reroutes.retain(|t| now.wrapping_sub(*t) < 6000);
    if state.miner.reroutes.len() >= 4 {
        stop(host, state, "Legit Mine stopped: lava all around here, start again somewhere else");
        return;
    }
    let h: &dyn Host = &*host;
    let apart = |a: [i32; 3], b: [i32; 3], d: i32| (a[0] - b[0]).abs() + (a[2] - b[2]).abs() >= d;
    let blocked = &state.miner.blocked_at;
    let back = state.miner.trail.iter().rev().copied().find(|p| {
        apart(*p, v.feet, 8)
            && blocked.iter().all(|b| apart(*p, *b, 6))
            && !near_lava(h, v.level, *p)
            && !near_lava(h, v.level, add(*p, [0, 1, 0]))
    });
    let Some(back) = back else {
        stop(host, state, why.message());
        return;
    };
    let rel: Vec<[i32; 2]> = blocked.iter().map(|b| [b[0] - back[0], b[2] - back[2]]).collect();
    let safe = |d: [i32; 2]| {
        (1..=3).all(|i| {
            let c = [back[0] + d[0] * i, back[1], back[2] + d[1] * i];
            !near_lava(h, v.level, c) && !near_lava(h, v.level, add(c, [0, 1, 0]))
        })
    };
    let dug = |d: [i32; 2]| {
        let c = [back[0] + d[0], back[1], back[2] + d[1]];
        cell(h, v.level, c) == Cell::Open && cell(h, v.level, add(c, [0, 1, 0])) == Cell::Open
    };
    let Some(dir) = new_direction(state.miner.want_dir, &rel, safe, dug) else {
        stop(host, state, why.message());
        return;
    };
    let steps = (back[0] - v.feet[0]).abs() + (back[2] - v.feet[2]).abs();
    state.miner.reroutes.push(now);
    state.miner.reroute = Some(dir);
    state.miner.turn_ticks.clear();
    state.miner.turned_at = None;
    state.miner.vein_seen = None;
    state.miner.search = None;
    state.miner.stuck_ticks = 0;
    state.miner.mode = Mode::Return { resume: back, path: Vec::new() };
    release(host, &mut state.miner);
    let what = if why == Stop::Lava { "lava" } else { "holes" };
    let line = format!(
        "Legit Mine: {what} all around, going back {steps} blocks to dig a new tunnel to the {}",
        direction_name(dir)
    );
    say(host, line);
}

/// Die Richtung für den neuen Tunnel: quer zum bisherigen Kurs `want`, sicher (`safe`), nicht in
/// einen schon gegrabenen Gang (`dug`), und auf der Seite, auf der weniger der Sperrstellen `rel`
/// (relativ zum Startpunkt) liegen. Zurück (gegen den Kurs) nur, wenn quer nichts geht.
fn new_direction(
    want: [i32; 2],
    rel: &[[i32; 2]],
    safe: impl Fn([i32; 2]) -> bool,
    dug: impl Fn([i32; 2]) -> bool,
) -> Option<[i32; 2]> {
    let [wx, wz] = want;
    let back = [-wx, -wz];
    let mut options: Vec<[i32; 2]> = [[-wz, wx], [wz, -wx], back].into_iter().filter(|d| safe(*d)).collect();
    options.sort_by_key(|d| {
        let toward_lava: i32 = rel.iter().map(|b| b[0] * d[0] + b[1] * d[1]).sum();
        (i32::from(*d == back), i32::from(dug(*d)), toward_lava)
    });
    options.first().copied()
}

/// Nach dem Rückzug angekommen (oder kein Weg zurück): den neuen Kurs nehmen.
fn new_course(host: &mut dyn ClientHost, state: &mut State) {
    let Some(dir) = state.miner.reroute.take() else {
        return;
    };
    state.miner.dir = dir;
    state.miner.want_dir = dir;
    state.miner.turned_at = None;
    state.miner.vein_seen = None;
    state.miner.way_ticks = 0;
    say(host, format!("Legit Mine: new tunnel to the {}", direction_name(dir)));
}

fn direction_name(dir: [i32; 2]) -> &'static str {
    match dir {
        [0, 1] => "south",
        [0, -1] => "north",
        [1, 0] => "east",
        _ => "west",
    }
}

// ------------------------------------------------------------------ Wegsuche

/// Wohin die Wegsuche will (die Ziele, die Baritone für Abbauen und Aufheben nimmt).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Want {
    /// So stehen, dass das Erz direkt an Füßen oder Kopf liegt (daneben oder über dem Kopf).
    Ore([i32; 3]),
    /// Neben oder auf dem Feld, auf dem Drops liegen (gleich hoch oder eine Stufe tiefer).
    Pick([i32; 3]),
    /// Genau dieses Feld.
    Home([i32; 3]),
    /// Clear Area: so stehen, dass der Block direkt neben Füßen oder Kopf liegt (nicht darüber).
    Side([i32; 3]),
    /// Nahe an `p`: waagerecht höchstens `r` Felder daneben, höchstens 1 höher/tiefer.
    Near { p: [i32; 3], r: i32 },
    /// Weg von `from`: mindestens so weit (Quadrat der Blöcke); `hint` zeigt grob die Richtung.
    Away { from: [i32; 3], d2: i32, hint: [i32; 3] },
}

impl Want {
    fn reached(self, c: [i32; 3]) -> bool {
        match self {
            Want::Ore(ore) => {
                let head = add(c, [0, 1, 0]);
                ore == add(head, [0, 1, 0]) || FLAT.iter().any(|d| add(c, *d) == ore || add(head, *d) == ore)
            }
            Want::Pick(land) => {
                (c[0] - land[0]).abs() + (c[2] - land[2]).abs() <= 1 && (c[1] == land[1] || c[1] == land[1] - 1)
            }
            Want::Home(p) => c == p,
            Want::Side(p) => {
                let head = add(c, [0, 1, 0]);
                FLAT.iter().any(|d| add(c, *d) == p || add(head, *d) == p)
            }
            Want::Near { p, r } => (c[0] - p[0]).abs() <= r && (c[2] - p[2]).abs() <= r && (c[1] - p[1]).abs() <= 1,
            Want::Away { from, d2, .. } => {
                let d = [c[0] - from[0], c[1] - from[1], c[2] - from[2]];
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= d2
            }
        }
    }

    fn toward(self) -> [i32; 3] {
        match self {
            Want::Ore(p) | Want::Pick(p) | Want::Home(p) | Want::Side(p) => p,
            Want::Away { hint, .. } => hint,
            Want::Near { p, .. } => p,
        }
    }
}

/// Wegsuche, die wie Baritone über mehrere Ticks läuft: jeder Tick rechnet ein Stück weiter,
/// das Spiel bleibt flüssig (keine Denkpausen).
pub struct Search {
    want: Want,
    /// Wozu der Weg dient (Erz abbauen oder Drops aufheben).
    purpose: Goal,
    start: [i32; 3],
    home: [i32; 3],
    radius: i32,
    may_dig: bool,
    /// Ohne Graben nichts gefunden: dann noch einmal mit Graben versuchen?
    retry_dig: bool,
    can_pillar: bool,
    cost: HashMap<[i32; 3], u32>,
    parent: HashMap<[i32; 3], [i32; 3]>,
    open: BinaryHeap<Reverse<(u32, [i32; 3])>>,
    closed: std::collections::HashSet<[i32; 3]>,
    seen: usize,
    /// Wie viele Felder höchstens (Heimweg: mehr), Gewicht der Schätzung (Heimweg: zielstrebiger,
    /// wie Baritones Kosten-Heuristik), und ob ein Teilweg (näher dran) auch zählt.
    limit: usize,
    weight: u32,
    partial: bool,
    /// Das Feld mit der kleinsten Schätzung bisher (für den Teilweg).
    best: Option<(u32, [i32; 3])>,
    /// Clear Area: graben (und Säulen bauen) nur in diesem Quader; außerhalb bleibt alles stehen.
    dig_box: Option<([i32; 3], [i32; 3])>,
    /// So viele Blöcke höher/tiefer als `home` darf der Weg gehen.
    vband: i32,
    /// Path Maker: darf an der Wasseroberfläche schwimmen (Kopf über Wasser).
    pub swim: bool,
    /// Path Maker gräbt sich frei: nur natürliche Blöcke (nichts Gebautes).
    pub natural_only: bool,
    /// Path Maker: nie tiefer als diese Fußhöhe (nicht in Höhlen und Gruben).
    pub min_y: i32,
}

thread_local! {
    /// Schritte (von, nach), die in Wirklichkeit nicht klappen (hängengeblieben, vom Weg gerutscht),
    /// und wie oft: ab zwei Fehlschlägen plant die Wegsuche sie nicht mehr ein.
    static BAD_STEPS: RefCell<HashMap<([i32; 3], [i32; 3]), u32>> = RefCell::new(HashMap::new());
    /// Zum Fehlersuchen (`.path why`): wer zuletzt den Kopf gedreht hat und wohin.
    pub static AIM_TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Zum Fehlersuchen (`.path why`): wie oft die Wegsuche lief und was sie zuletzt ergab.
    pub static SEARCH_TRACE: RefCell<(u32, String)> = RefCell::new((0, String::new()));
}

/// Ein Schritt von `from` nach `to` hat nicht geklappt.
pub fn note_bad_step(from: [i32; 3], to: [i32; 3]) {
    if from != to {
        BAD_STEPS.with(|b| *b.borrow_mut().entry((from, to)).or_insert(0) += 1);
    }
}

/// Alle gemerkten Fehlschritte vergessen (neuer Auftrag).
pub fn forget_bad_steps() {
    BAD_STEPS.with(|b| b.borrow_mut().clear());
}

fn bad_step(from: [i32; 3], to: [i32; 3]) -> bool {
    BAD_STEPS.with(|b| b.borrow().get(&(from, to)).is_some_and(|n| *n >= 2))
}

/// So viele Felder rechnet die Wegsuche pro Tick (ein Bruchteil eines Ticks an Zeit).
const SEARCH_PER_TICK: usize = 150;

impl Search {
    fn new(want: Want, purpose: Goal, start: [i32; 3], home: [i32; 3], radius: i32, may_dig: bool, retry_dig: bool) -> Self {
        let mut s = Search {
            want,
            purpose,
            start,
            home,
            radius,
            may_dig,
            retry_dig,
            // Hochbauen nur mit Füllblöcken in der Hotbar (und nur, wenn er graben/bauen darf).
            // Für Drops nie hochbauen: Items fallen ohnehin nach unten.
            can_pillar: may_dig && !matches!(purpose, Goal::Item(_)) && PILLAR_OK.with(|p| p.get()),
            cost: HashMap::new(),
            parent: HashMap::new(),
            open: BinaryHeap::new(),
            closed: std::collections::HashSet::new(),
            seen: 0,
            limit: SEARCH_LIMIT,
            weight: 1,
            partial: false,
            best: None,
            dig_box: None,
            vband: 6,
            swim: false,
            natural_only: false,
            min_y: i32::MIN,
        };
        s.cost.insert(start, 0);
        let g = s.guess(start);
        s.open.push(Reverse((g, start)));
        s
    }

    /// Ein Heimweg-Stück, das wenigstens ein gutes Stück näher ans Ziel führt (wie Baritone, wenn
    /// das ganze Ziel zu weit ist); sonst nichts.
    fn partial_path(&self) -> Option<Vec<[i32; 3]>> {
        if !self.partial {
            return None;
        }
        let (g, best) = self.best?;
        let start = self.guess(self.start);
        (best != self.start && g + 46 * 3 * self.weight <= start).then(|| self.path_to(best))
    }

    /// Schätzung bis zum Ziel (zieht die Suche in die richtige Richtung, statt alles abzusuchen).
    fn guess(&self, c: [i32; 3]) -> u32 {
        let t = self.want.toward();
        let m = (c[0] - t[0]).abs() + (c[1] - t[1]).abs() + (c[2] - t[2]).abs();
        (m.max(3) - 3) as u32 * 46 * self.weight
    }

    fn path_to(&self, c: [i32; 3]) -> Vec<[i32; 3]> {
        let mut path = Vec::new();
        let mut at = c;
        while at != self.start {
            path.push(at);
            match self.parent.get(&at) {
                Some(&p) => at = p,
                None => break,
            }
        }
        path.reverse();
        path
    }

    /// Rechnet höchstens `budget` Felder weiter. `None`: noch nicht fertig; `Some(None)`: kein
    /// Weg; `Some(Some(weg))`: gefunden (leer, wenn er schon am Ziel steht).
    fn step(&mut self, h: &dyn Host, level: LevelRef, budget: usize) -> Option<Option<Vec<[i32; 3]>>> {
        let nat = self.natural_only;
        let ticks = |p: [i32; 3]| if nat && !natural(&block_id(h, level, p)) { None } else { break_ticks(h, level, p) };
        let r = self.step_in(&|p| cell(h, level, p), &ticks, &|p| falls(h, level, p), &|p| tall(h, level, p), &|a, b| body_fits(h, level, a, b), &|p| wet(h, level, p), budget);
        SEARCH_TRACE.with(|t| {
            let mut t = t.borrow_mut();
            t.0 += 1;
            t.1 = match &r {
                None => format!("running(seen={})", self.seen),
                Some(None) => format!("none(seen={})", self.seen),
                Some(Some(p)) => format!("path{}->{:?}", p.len(), p.last()),
            };
        });
        r
    }

    /// Wie `step`, die Welt über `look` (was in einem Feld ist), `ticks` (wie lange ein Block zum
    /// Abbauen braucht; `None`: unzerstörbar) und `falls` (Kies, Sand: rutscht nach).
    fn step_in(
        &mut self,
        look: &dyn Fn([i32; 3]) -> Cell,
        ticks: &dyn Fn([i32; 3]) -> Option<u32>,
        falls: &dyn Fn([i32; 3]) -> bool,
        tall: &dyn Fn([i32; 3]) -> bool,
        fits: &dyn Fn([i32; 3], [i32; 3]) -> bool,
        wet: &dyn Fn([i32; 3]) -> bool,
        budget: usize,
    ) -> Option<Option<Vec<[i32; 3]>>> {
        for _ in 0..budget {
            let Some(Reverse((_, c))) = self.open.pop() else {
                return Some(self.partial_path());
            };
            if self.want.reached(c) {
                return Some(Some(self.path_to(c)));
            }
            if !self.closed.insert(c) {
                continue;
            }
            self.seen += 1;
            if self.partial {
                let g = self.guess(c);
                if self.best.is_none_or(|(b, _)| g < b) {
                    self.best = Some((g, c));
                }
            }
            if self.seen > self.limit {
                return Some(self.partial_path());
            }
            let c_cost = self.cost.get(&c).copied().unwrap_or(0);
            // Wie Baritone: gehen, Stufe hoch, Stufe runter, 2–3 Blöcke herunterfallen,
            // gerade hoch bauen (Säule) und gerade runter graben.
            let mut moves: Vec<[i32; 3]> = Vec::with_capacity(22);
            for d in FLAT {
                for dy in [0, 1, -1, -2, -3] {
                    moves.push(add(add(c, d), [0, dy, 0]));
                }
            }
            // Beim Hochbauen kommt der Block dorthin, wo jetzt die Füße sind.
            if self.can_pillar && self.dig_box.is_none_or(|b| in_box(c, b)) {
                moves.push(add(c, [0, 1, 0]));
            }
            moves.push(add(c, [0, -1, 0]));
            for to in moves {
                let dy = to[1] - c[1];
                let column = [to[0], to[2]] == [c[0], c[2]];
                if self.closed.contains(&to)
                    || bad_step(c, to)
                    || (to[0] - self.home[0]).abs() > self.radius
                    || (to[2] - self.home[2]).abs() > self.radius
                    || (to[1] - self.home[1]).abs() > self.vband
                    // Sperrzone: nie hinein (steht er schon drin, darf er heraus).
                    || (avoided(to) && !avoided(self.start))
                    // Zu tief: nicht weiter hinunter (steht er schon tiefer, darf er nach oben).
                    || (to[1] < self.min_y && to[1] < c[1])
                {
                    continue;
                }
                // Fester Boden unter dem Ziel (bei der Säule setzt er ihn selbst).
                // Auf Zäune und Mauern (1,5 hoch) kommt er nicht hinauf.
                // Path Maker schwimmt auch: an der Oberfläche (Füße im Wasser, Kopf frei), nie
                // darunter, und nicht senkrecht (kein Hochbauen oder Graben aus dem Wasser).
                let surface = self.swim && !column && dy <= 0 && wet(to) && !wet(add(to, [0, 1, 0])) && look(add(to, [0, 1, 0])) == Cell::Open;
                if self.swim && wet(add(to, [0, 1, 0])) {
                    continue;
                }
                if !surface && !(column && dy == 1) && (look(add(to, [0, -1, 0])) != Cell::Solid || tall(add(to, [0, -1, 0]))) {
                    continue;
                }
                let cells = step_cells(c, to);
                let mut digs = 0;
                let mut dig_ticks = 0;
                let mut ok = true;
                for p in &cells {
                    match look(*p) {
                        Cell::Open => {}
                        Cell::Solid => {
                            digs += 1;
                            // Clear Area: nichts über dem eigenen Kopf wegräumen, auf dem Kies oder
                            // Sand liegt (der fiele auf ihn).
                            let over_head = [p[0], p[2]] == [c[0], c[2]] && p[1] >= c[1] + 2;
                            if self.dig_box.is_some_and(|b| !in_box(*p, b) || (over_head && falls(add(*p, [0, 1, 0])))) {
                                ok = false;
                            } else {
                                match ticks(*p) {
                                    Some(t) => dig_ticks += t,
                                    None => ok = false,
                                }
                            }
                        }
                        _ => ok = false,
                    }
                    // Nie neben Lava graben oder laufen (wie Baritone: keine Flüssigkeit freilegen).
                    if ok && (SIDES.iter().any(|s| look(add(*p, *s)) == Cell::Lava) || LAVA_ZONE.iter().any(|d| look(add(*p, *d)) == Cell::Lava)) {
                        ok = false;
                    }
                    if !ok {
                        break;
                    }
                }
                if !ok || (digs > 0 && !self.may_dig) || (dy <= -2 && digs > 0) {
                    continue;
                }
                // Ohne Graben: der Körper muss mit den echten Formen durchpassen.
                if digs == 0 && !surface && !fits(c, to) {
                    continue;
                }
                // Kosten in Zehntel-Ticks wie bei Baritone: gehen 4,6 Ticks, springen +2, Säule
                // (springen + Block setzen) 8, fallen 4,6 + 1 je Block; Abbauen nach Härte, dazu
                // ein Aufschlag, damit er vorhandene Gänge vorzieht.
                let base = match (column, dy) {
                    (true, 1) => 80,
                    (true, _) => 30,
                    (false, 0) => 46,
                    (false, 1) => 66,
                    (false, -1) => 50,
                    _ => 46 + 10 * dy.unsigned_abs(),
                };
                // Schwimmen ist etwa halb so schnell wie Gehen (und gefährlicher): teurer.
                let base = if surface { base * 2 + 20 } else { base };
                let new_cost = c_cost + base + dig_ticks * 10 + digs * 40;
                if self.cost.get(&to).is_none_or(|old| new_cost < *old) {
                    self.cost.insert(to, new_cost);
                    self.parent.insert(to, c);
                    let g = self.guess(to);
                    self.open.push(Reverse((new_cost + g, to)));
                }
            }
        }
        None
    }
}

/// Die ganze Suche auf einmal (für kurze Wege, z. B. zurück zu einem Feld).
fn find_path(h: &dyn Host, level: LevelRef, start: [i32; 3], home: [i32; 3], radius: i32, want: Want, may_dig: bool) -> Option<Vec<[i32; 3]>> {
    let mut s = Search::new(want, Goal::None, start, home, radius, may_dig, false);
    loop {
        if let Some(result) = s.step(h, level, SEARCH_LIMIT + 1) {
            return result;
        }
    }
}

// ------------------------------------------------------------------ Erze

fn wanted_ores(state: &State) -> Vec<&'static [&'static str]> {
    ORES.iter()
        .filter(|(key, _)| state.cfg.get_bool(key, ore_default(key)))
        .map(|(_, ids)| *ids)
        .collect()
}

fn is_wanted(id: &str, wanted: &[&[&str]]) -> bool {
    wanted.iter().any(|ids| ids.iter().any(|part| id.ends_with(part)))
}

/// Nach einem abgebauten Erz: die gewählten Erze rundherum (auch schräg) gehören zur Ader.
fn remember_vein(h: &dyn Host, v: &View, state: &mut State, pos: [i32; 3]) {
    let wanted = wanted_ores(state);
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                let n = add(pos, [dx, dy, dz]);
                if is_wanted(&block_id(h, v.level, n), &wanted)
                    && !state.miner.vein.contains(&n)
                    && !state.miner.skipped.contains(&n)
                {
                    state.miner.vein.push(n);
                }
            }
        }
    }
}

/// Das nächste bekannte Ader-Erz bis `range` von `from`.
fn nearest_vein(h: &dyn Host, level: LevelRef, miner: &Miner, from: [f64; 3], range: f64, keep: &dyn Fn([i32; 3]) -> bool) -> Option<[i32; 3]> {
    miner
        .vein
        .iter()
        .filter(|p| !miner.skipped.contains(*p) && !keep(**p) && minable_ore(h, level, **p))
        .map(|p| (*p, dist(center(*p), from)))
        .filter(|(_, d)| *d <= range)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| p)
}

/// Das nächste gewählte Erz bis `range` von `from`, das der Spieler gerade sehen kann.
fn find_ore(
    h: &dyn Host,
    v: &View,
    wanted: &[&[&str]],
    skipped: &[[i32; 3]],
    range: f64,
    from: [f64; 3],
    keep: &dyn Fn([i32; 3]) -> bool,
) -> Option<[i32; 3]> {
    if wanted.is_empty() {
        return None;
    }
    let r = range.ceil() as i32 + 1;
    let base = [v.feet[0], v.feet[1], v.feet[2]];
    let mut best: Option<([i32; 3], f64)> = None;
    for y in -5..=7 {
        for x in -r..=r {
            for z in -r..=r {
                let pos = [base[0] + x, base[1] + y, base[2] + z];
                let d = dist(center(pos), from);
                let mine = dist(center(pos), v.eye);
                if d > range || skipped.contains(&pos) || keep(pos) || best.is_some_and(|(_, b)| mine >= b) {
                    continue;
                }
                if !is_wanted(&block_id(h, v.level, pos), wanted) || !minable_ore(h, v.level, pos) {
                    continue;
                }
                if face_point(h, v.level, pos, v.eye).is_none() {
                    continue; // von hier nicht zu sehen
                }
                best = Some((pos, mine));
            }
        }
    }
    best.map(|(p, _)| p)
}

/// Ein Erz abbauen: auf eine sichtbare Seite schauen, Angriff halten, wenn das Fadenkreuz
/// darauf ist. Verdeckt ein Block direkt am Erz die Sicht, räumt er (höchstens 2) davon weg.
fn mine_ore(host: &mut dyn ClientHost, state: &mut State, v: &View, pos: [i32; 3]) {
    let h: &dyn Host = &*host;
    let point = face_point(h, v.level, pos, v.eye).unwrap_or(center(pos));
    let aimed = look_at(host, state, v.rot, aim_angles(v.eye, point));
    let seen = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos: p, .. }) => Some([p.x, p.y, p.z]),
        _ => None,
    };
    let on_it = seen == Some(pos);
    let h: &dyn Host = &*host;
    let blocker = seen.filter(|b| {
        aimed
            && *b != pos
            && (b[0] - pos[0]).abs() <= 1
            && (b[1] - pos[1]).abs() <= 1
            && (b[2] - pos[2]).abs() <= 1
            && *b != add(v.feet, [0, -1, 0])
            && state.miner.blockers + 1 <= MAX_BLOCKERS
            && cell(h, v.level, *b) == Cell::Solid
            && block_id(h, v.level, *b).as_ref() != "minecraft:bedrock"
            && !near_lava(h, v.level, *b)
    });
    if let Some(b) = blocker
        && state.miner.last_blocker != Some(b)
    {
        state.miner.last_blocker = Some(b);
        state.miner.blockers += 1;
    }
    if on_it || blocker.is_some() {
        state.miner.unseen_ticks = 0;
    } else if aimed {
        state.miner.unseen_ticks += 1;
    }
    keys(host, &mut state.miner, aimed && (on_it || blocker.is_some()), false, false);
}

/// Die Mitte der Seite von `pos`, die an Luft grenzt, vom Auge aus frei zu sehen ist und dem
/// Auge am nächsten liegt.
fn face_point(host: &dyn Host, level: LevelRef, pos: [i32; 3], eye: [f64; 3]) -> Option<[f64; 3]> {
    face_point_by(&|p| cell(host, level, p), pos, eye)
}

/// Wie `face_point`, die Welt über `look`.
fn face_point_by(look: &dyn Fn([i32; 3]) -> Cell, pos: [i32; 3], eye: [f64; 3]) -> Option<[f64; 3]> {
    let c = center(pos);
    let mut best: Option<([f64; 3], f64)> = None;
    for n in SIDES {
        if look(add(pos, n)) != Cell::Open {
            continue;
        }
        let point = [c[0] + f64::from(n[0]) * 0.49, c[1] + f64::from(n[1]) * 0.49, c[2] + f64::from(n[2]) * 0.49];
        let to_eye = [eye[0] - point[0], eye[1] - point[1], eye[2] - point[2]];
        if to_eye[0] * f64::from(n[0]) + to_eye[1] * f64::from(n[1]) + to_eye[2] * f64::from(n[2]) <= 0.0 {
            continue;
        }
        if !sight_by(look, eye, point, pos) {
            continue;
        }
        let d = dist(point, eye);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((point, d));
        }
    }
    best.map(|(p, _)| p)
}

/// Freie Sicht vom Auge bis `to` (nur durch offene Felder, das Ziel selbst ausgenommen).
fn line_of_sight(host: &dyn Host, level: LevelRef, from: [f64; 3], to: [f64; 3], target: [i32; 3]) -> bool {
    sight_by(&|p| cell(host, level, p), from, to, target)
}

/// Wie `line_of_sight`, die Welt über `look`.
fn sight_by(look: &dyn Fn([i32; 3]) -> Cell, from: [f64; 3], to: [f64; 3], target: [i32; 3]) -> bool {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let steps = (len / 0.2).ceil().max(1.0) as i32;
    let mut last = [i32::MIN; 3];
    for i in 1..steps {
        let t = f64::from(i) / f64::from(steps);
        let p = [from[0] + d[0] * t, from[1] + d[1] * t, from[2] + d[2] * t];
        let c = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
        if c == last || c == target {
            continue;
        }
        last = c;
        if look(c) != Cell::Open {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carpets_and_plates_are_walked_over() {
        assert!(flat("minecraft:red_carpet") && flat("minecraft:moss_carpet") && flat("minecraft:oak_pressure_plate"));
        assert!(!flat("minecraft:oak_planks") && !flat("minecraft:oak_trapdoor"));
    }

    #[test]
    fn turns_speed_up_then_brake_like_a_person() {
        // 120° mit Höchsttempo 60: Spitze in der Mitte, kein Überschießen, in 5–12 Ticks fertig.
        let (mut left, mut vel, mut steps) = (120.0f32, 0.0f32, Vec::new());
        while left.abs() > 0.01 && steps.len() < 40 {
            let (step, v) = human_turn(left, vel, 60.0);
            vel = v;
            left -= step;
            steps.push(step);
        }
        assert!((5..=12).contains(&steps.len()), "{steps:?}");
        let peak = steps.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert!(peak > 0 && peak < steps.len() - 1, "{steps:?}");
        assert!(steps.iter().all(|s| *s >= 0.0) && left.abs() < 0.01);
        // Ein Wechsel der Richtung bremst erst ab.
        let (step, _) = human_turn(-30.0, 40.0, 60.0);
        assert!(step > 0.0);
    }

    fn stacks(list: &[(&str, u32)]) -> Vec<(String, u32)> {
        list.iter().map(|(id, n)| ((*id).to_owned(), *n)).collect()
    }

    #[test]
    fn packing_only_when_it_saves_slots() {
        // Ein voller Stapel: 7 Blöcke + 1 Rest = 2 Plätze statt 1, lohnt nicht.
        assert!(pack_gain(&stacks(&[("minecraft:raw_iron", 64)]), "minecraft:raw_iron", "minecraft:raw_iron_block") <= 0);
        // Drei Stapel: 21 Blöcke + 3 Rest = 2 Plätze statt 3.
        let three = stacks(&[("minecraft:raw_iron", 64), ("minecraft:raw_iron", 64), ("minecraft:raw_iron", 64)]);
        assert_eq!(pack_gain(&three, "minecraft:raw_iron", "minecraft:raw_iron_block"), 1);
        // 63 Redstone in zwei Stapeln, schon Redstone-Blöcke da: alles in den einen Blockstapel.
        let red = stacks(&[("minecraft:redstone", 40), ("minecraft:redstone", 23), ("minecraft:redstone_block", 5)]);
        assert_eq!(pack_gain(&red, "minecraft:redstone", "minecraft:redstone_block"), 2);
        assert_eq!(best_pack(&red), Some(("minecraft:redstone", "minecraft:redstone_block")));
        // Weniger als neun: nichts.
        assert_eq!(best_pack(&stacks(&[("minecraft:diamond", 8), ("minecraft:diamond", 0)])), None);
    }

    #[test]
    fn packing_clicks_take_spread_craft_and_put_back() {
        // Werkbank-Menü: 0 Ergebnis, 1–9 Raster, 10–36 Inventar, 37–45 Hotbar.
        let grid: Vec<usize> = (1..=9).collect();
        let empty_grid: Vec<Option<(String, u32)>> = vec![None; 9];
        let mut player: Vec<(usize, Option<(String, u32)>)> = (10..=45).map(|i| (i, Some(("minecraft:cobblestone".to_owned(), 64)))).collect();
        player[0].1 = Some(("minecraft:raw_gold".to_owned(), 30));
        player[1].1 = Some(("minecraft:raw_gold".to_owned(), 34));
        player[2].1 = Some(("minecraft:raw_gold".to_owned(), 20));
        let (mut gather, mut made) = (None, 0);
        // Den kleinsten Stapel nehmen …
        let n = pack_decide(&player, &grid, &empty_grid, 0, None, None, &mut gather, &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::Pickup { slot: Some(12), button: MouseButton::Left }));
        player[2].1 = None;
        // … gleiche dazusammeln …
        let n = pack_decide(&player, &grid, &empty_grid, 0, None, Some(("minecraft:raw_gold".to_owned(), 20)), &mut gather, &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::PickupAll { slot: 12 }));
        // … auf die neun Felder verteilen …
        let n = pack_decide(&player, &grid, &empty_grid, 0, None, Some(("minecraft:raw_gold".to_owned(), 64)), &mut gather, &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::Drag { kind: DragKind::Split, slots: grid.clone() }));
        // … alle Blöcke herausnehmen …
        let full: Vec<Option<(String, u32)>> = vec![Some(("minecraft:raw_gold".to_owned(), 7)); 9];
        let out = Some(("minecraft:raw_gold_block".to_owned(), 1));
        let n = pack_decide(&player, &grid, &full, 0, out, Some(("minecraft:raw_gold".to_owned(), 1)), &mut gather, &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::QuickMove { slot: 0 }));
        assert_eq!(made, 7);
        // … und den Rest zurücklegen.
        let n = pack_decide(&player, &grid, &empty_grid, 0, None, Some(("minecraft:raw_gold".to_owned(), 1)), &mut gather, &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::Pickup { slot: Some(10), button: MouseButton::Left }));
        // Nichts mehr, das sich lohnt: Menü zu.
        player[0].1 = Some(("minecraft:raw_gold".to_owned(), 1));
        player[1].1 = Some(("minecraft:raw_gold_block".to_owned(), 7));
        let n = pack_decide(&player, &grid, &empty_grid, 0, None, None, &mut gather, &mut made, false);
        assert_eq!(n, Next::Close);
    }

    #[test]
    fn the_best_pickaxe_material_comes_first() {
        let p = |list: &[(&str, u32)]| pickaxe_plan(&stacks(list)).map(|g| g.map(|c| c.unwrap_or_default()));
        let s = |x: &str| x.to_owned();
        // Diamant vor Eisen vor Stein; mit Stöcken direkt die Spitzhacke.
        let g = p(&[("minecraft:cobblestone", 64), ("minecraft:diamond", 3), ("minecraft:stick", 2)]).unwrap();
        assert_eq!(g[0], s("minecraft:diamond"));
        assert_eq!([g[4].as_str(), g[7].as_str()], ["minecraft:stick", "minecraft:stick"]);
        // Ohne Stöcke: erst Stöcke aus Brettern, ohne Bretter erst Bretter aus einem Stamm.
        let g = p(&[("minecraft:cobblestone", 64), ("minecraft:oak_planks", 2)]).unwrap();
        assert_eq!([g[1].as_str(), g[4].as_str()], ["minecraft:oak_planks", "minecraft:oak_planks"]);
        let g = p(&[("minecraft:cobblestone", 64), ("minecraft:spruce_log", 1)]).unwrap();
        assert_eq!(g[0], s("minecraft:spruce_log"));
        // Nur Holz: 5 Bretter reichen für Stöcke und eine Holz-Spitzhacke, 3 nicht.
        assert!(p(&[("minecraft:oak_planks", 5)]).is_some());
        assert!(p(&[("minecraft:oak_planks", 3)]).is_none());
        // Nichts Brauchbares.
        assert!(p(&[("minecraft:raw_iron", 64), ("minecraft:stick", 8)]).is_none());
    }

    #[test]
    fn pickaxe_clicks_fill_the_recipe_one_item_at_a_time() {
        let grid: Vec<usize> = (1..=9).collect();
        let mut player: Vec<(usize, Option<(String, u32)>)> = (10..=45).map(|i| (i, None)).collect();
        player[0].1 = Some(("minecraft:cobblestone".to_owned(), 40));
        player[1].1 = Some(("minecraft:stick".to_owned(), 4));
        let mut made = 0;
        let empty: Vec<Option<(String, u32)>> = vec![None; 9];
        // Stein nehmen, dann je einen in die obere Reihe.
        let n = recipe_decide(&player, &grid, &empty, 0, None, None, &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::Pickup { slot: Some(10), button: MouseButton::Left }));
        let n = recipe_decide(&player, &grid, &empty, 0, None, Some(("minecraft:cobblestone".to_owned(), 40)), &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::Pickup { slot: Some(1), button: MouseButton::Right }));
        // Die obere Reihe liegt: der Rest Stein zurück, dann Stöcke.
        let mut g = empty.clone();
        for k in 0..3 {
            g[k] = Some(("minecraft:cobblestone".to_owned(), 1));
        }
        player[0].1 = None;
        let n = recipe_decide(&player, &grid, &g, 0, None, Some(("minecraft:cobblestone".to_owned(), 37)), &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::Pickup { slot: Some(10), button: MouseButton::Left }));
        // Alles liegt, Spitzhacke im Ergebnis: herausnehmen, dann ist er fertig.
        g[4] = Some(("minecraft:stick".to_owned(), 1));
        g[7] = Some(("minecraft:stick".to_owned(), 1));
        let out = Some(("minecraft:stone_pickaxe".to_owned(), 1));
        let n = recipe_decide(&player, &grid, &g, 0, out, None, &mut made, false);
        assert_eq!(n, Next::Click(MenuClick::QuickMove { slot: 0 }));
        assert_eq!(made, 1);
        let n = recipe_decide(&player, &grid, &empty, 0, None, None, &mut made, false);
        assert_eq!(n, Next::Close);
    }

    #[test]
    fn a_new_tunnel_goes_sideways_away_from_the_lava() {
        // Kurs Süden (+z); die Lava lag vorne rechts (Westen, -x): neuer Tunnel nach Osten.
        let lava = [[-2, 9], [-1, 10]];
        let dir = new_direction([0, 1], &lava, |_| true, |_| false);
        assert_eq!(dir, Some([1, 0]));
        // Osten ist nicht sicher: Westen. Quer gar nichts: zurück nach Norden.
        assert_eq!(new_direction([0, 1], &lava, |d| d != [1, 0], |_| false), Some([-1, 0]));
        assert_eq!(new_direction([0, 1], &lava, |d| d == [0, -1], |_| false), Some([0, -1]));
        assert_eq!(new_direction([0, 1], &lava, |_| false, |_| false), None);
    }

    #[test]
    fn aim_points_the_minecraft_way() {
        let eye = [0.5, 65.62, 0.5];
        let south = aim_angles(eye, [0.5, 65.62, 5.5]);
        assert!(south[0].abs() < 0.01 && south[1].abs() < 0.01);
        let west = aim_angles(eye, [-4.5, 65.62, 0.5]);
        assert!((west[0] - 90.0).abs() < 0.01);
        let down = aim_angles(eye, [0.5, 60.0, 0.6]);
        assert!(down[1] > 80.0);
    }

    #[test]
    fn angle_diff_takes_the_short_way() {
        assert_eq!(angle_diff(170.0, -170.0), 20.0);
        assert_eq!(angle_diff(-170.0, 170.0), -20.0);
        assert_eq!(angle_diff(720.0, 10.0), 10.0);
    }

    #[test]
    fn only_natural_plants_count_as_in_the_way() {
        for id in ["minecraft:leaf_litter", "minecraft:short_grass", "minecraft:poppy", "minecraft:snow", "minecraft:vine", "minecraft:pointed_dripstone"] {
            assert!(plant_in_the_way(id), "{id}");
        }
        for id in ["minecraft:torch", "minecraft:redstone_wire", "minecraft:grass_block", "minecraft:oak_sign", "minecraft:rail"] {
            assert!(!plant_in_the_way(id), "{id}");
        }
    }

    #[test]
    fn smooth_turns_are_capped_and_converge() {
        assert_eq!(turn_step(90.0, true, 18.0), 18.0);
        assert_eq!(turn_step(-90.0, true, 18.0), -18.0);
        assert_eq!(turn_step(0.5, true, 18.0), 0.5);
        assert_eq!(turn_step(90.0, false, 18.0), 90.0);
        let mut at = 0.0f32;
        for _ in 0..40 {
            at += turn_step(60.0 - at, true, 18.0);
        }
        assert!((at - 60.0).abs() < 0.01);
    }

    #[test]
    fn walk_keys_strafe_without_turning() {
        // Blick nach Süden (+z): Ziel vorne = vor; Osten (+x) liegt dann links, Westen rechts.
        assert_eq!(walk_keys(0.0, [0.0, 0.5]), [true, false, false, false]);
        assert_eq!(walk_keys(0.0, [0.5, 0.0]), [false, false, true, false]);
        assert_eq!(walk_keys(0.0, [-0.5, 0.0]), [false, false, false, true]);
        assert_eq!(walk_keys(0.0, [0.0, -0.5]), [false, true, false, false]);
        assert_eq!(walk_keys(90.0, [-0.5, 0.0]), [true, false, false, false]);
    }

    #[test]
    fn column_moves_and_falls() {
        let from = [0, 64, 0];
        assert_eq!(step_cells(from, [0, 65, 0]), vec![[0, 66, 0]]);
        assert_eq!(step_cells(from, [0, 63, 0]), vec![[0, 63, 0]]);
        assert_eq!(step_cells(from, [1, 62, 0]), vec![[1, 65, 0], [1, 64, 0], [1, 63, 0], [1, 62, 0]]);
    }

    #[test]
    fn steps_up_and_down_clear_the_right_blocks() {
        let from = [0, 64, 0];
        assert_eq!(step_cells(from, [1, 64, 0]), vec![[1, 65, 0], [1, 64, 0]]);
        assert_eq!(step_cells(from, [1, 65, 0]), vec![[0, 66, 0], [1, 66, 0], [1, 65, 0]]);
        assert_eq!(step_cells(from, [1, 63, 0]), vec![[1, 65, 0], [1, 64, 0], [1, 63, 0]]);
    }
}
