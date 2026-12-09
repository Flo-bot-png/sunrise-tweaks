//! Path Maker: macht aus Myzel (mit Luft darüber) Trampelpfad, mit der Schaufel per Rechtsklick.
//!
//! - **Start:** `.path` (Radius aus dem Menü), `.path 48` (eigener Radius), die Taste oder der
//!   Knopf im Menü. Der Bereich ist ein Quadrat um die Stelle, an der man startet.
//! - **Mähen:** er läuft in Bahnen (Schlangenlinie) durch den Bereich und lenkt nur mit den
//!   Lauftasten, damit der Kopf frei ist: der wischt immer zum Block mit der kleinsten Drehung,
//!   und ein Rechtsklick geht raus, sobald das Fadenkreuz auf Myzel liegt (nie auf etwas
//!   anderem). Wo viel zu tun ist, bleibt er kurz stehen; wo nichts ist, läuft er durch.
//!   Versperrte Stellen und Reste umgeht er mit der Wegsuche von Legit Mine (ohne zu graben).
//! - **Schaufel:** nimmt die beste Schaufel aus der Hotbar und hört auf, bevor sie unter die
//!   eingestellte Haltbarkeit fällt (Standard 100). Er gräbt nichts ab und baut nichts.

use std::collections::{HashMap, HashSet};
use crate::compat::ClipCompat;

use super::*;

pub const PATH_RADIUS: &str = "paths.radius";
pub const PATH_MIN_DUR: &str = "paths.min_durability";
pub const PATH_PACE: &str = "paths.pace";
pub const PATH_TURN: &str = "paths.turn_speed";
/// Zurückschlagen, wenn etwas ohne Namensschild angreift.
pub const PATH_DEFEND: &str = "paths.defend";
/// Nach drei Tagen ohne Schlaf nachts ins Bett (gegen Phantome), und wann zuletzt geschlafen.
pub const PATH_SLEEP: &str = "paths.sleep";
pub const PATH_REST_DAY: &str = "paths.rest_day";
/// Ein fest gewähltes Bett ("x y z", `.path bed`): dann schläft er nur dort (dort ist auch der Spawnpunkt).
pub const PATH_BED: &str = "paths.bed";
/// Wo er vor dem gewählten Bett steht (`.path bed spot`): von dort ist es sicher zu treffen.
pub const PATH_BED_SPOT: &str = "paths.bed_spot";
/// Sperrzonen: "x1 z1 x2 z2" getrennt durch ";". Ohne Einstellung: keine.
pub const PATH_AVOID: &str = "paths.avoid";
const DEFAULT_AVOID: &str = "";
/// Feinheiten fürs Tempo (auch per `.path set`): ab wie vielen Blöcken in Reichweite er anhält,
/// Bahnabstand, und ob er dann geduckt weiterschleicht statt anzuhalten.
pub const PATH_BUSY: &str = "paths.busy";
pub const PATH_LANE: &str = "paths.lane";
pub const PATH_CRAWL: &str = "paths.crawl";
/// Kleine Pilze auf dem Myzel abschlagen (sofort, kostet die Schaufel nichts) und dort auch Pfad machen.
pub const PATH_MUSH: &str = "paths.mushrooms";
/// Kleine Pilze: brechen sofort.
const SMALL: [&str; 2] = ["minecraft:brown_mushroom", "minecraft:red_mushroom"];
/// An/Aus-Werte unter den `.path set`-Werten.
const SWITCHES: [&str; 6] = [PATH_CRAWL, PATH_MUSH, PATH_SLEEP, PATH_DEFEND, PATH_ROAM, PATH_SPRINT];

/// Die Werte, die `.path set` kennt: (Name im Chat, Schlüssel, kleinster, größter Wert, Standard).
/// Path Maker geht (und gräbt) nie tiefer als diese Fußhöhe; Myzel darunter bleibt.
pub const PATH_MIN_Y: &str = "paths.min_y";
/// Bereich fertig: selbst neues Myzel in der Nähe suchen und dort weitermachen (statt aufzuhören).
pub const PATH_ROAM: &str = "paths.roam";
/// Auf der Bahn sprinten, wenn kaum etwas in Reichweite ist.
pub const PATH_SPRINT: &str = "paths.lane_sprint";
/// So weit (Blöcke, waagerecht) sucht er nach neuem Myzel, jede wievielte Spalte, Spalten pro Tick.
const HUNT_R: i32 = 160;
const HUNT_STEP: i32 = 2;
const HUNT_COLS_PER_TICK: i64 = 500;
const DEFAULT_MIN_Y: f64 = 62.0;

const TUNABLES: [(&str, &str, f64, f64, f64); 13] = [
    ("pace", PATH_PACE, 1.0, 10.0, 3.0),
    ("turn", PATH_TURN, 8.0, 90.0, 30.0),
    ("busy", PATH_BUSY, 0.0, 40.0, 4.0),
    ("lane", PATH_LANE, 2.0, 8.0, 4.0),
    ("crawl", PATH_CRAWL, 0.0, 1.0, 0.0),
    ("mush", PATH_MUSH, 0.0, 1.0, 1.0),
    ("radius", PATH_RADIUS, 4.0, 96.0, 32.0),
    ("keep", PATH_MIN_DUR, 10.0, 1000.0, 100.0),
    ("sleep", PATH_SLEEP, 0.0, 1.0, 1.0),
    ("defend", PATH_DEFEND, 0.0, 1.0, 1.0),
    ("miny", PATH_MIN_Y, -64.0, 320.0, DEFAULT_MIN_Y),
    ("roam", PATH_ROAM, 0.0, 1.0, 1.0),
    ("sprint", PATH_SPRINT, 0.0, 1.0, 1.0),
];

fn tunables_text(state: &State) -> String {
    let parts: Vec<String> = TUNABLES
        .iter()
        .map(|(n, k, _, _, d)| {
            if SWITCHES.contains(k) {
                format!("{n}={}", u8::from(state.cfg.get_bool(k, *d >= 0.5)))
            } else {
                format!("{n}={}", state.cfg.get_f64(k, *d))
            }
        })
        .collect();
    format!("Path Maker settings: {}", parts.join(" "))
}

const DEFAULT_RADIUS: f64 = 32.0;
const MAX_RADIUS: i32 = 96;
/// So weit über und unter der Startstelle sucht er.
const VBAND: i32 = 16;
/// Das wird zu Trampelpfad.
const SOURCE: &str = "minecraft:mycelium";
const RESULT: &str = "minecraft:dirt_path";
const AIR: [&str; 3] = ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"];
/// Reichweite für Rechtsklicks (Survival: 4,5; etwas Luft lassen).
const USE_REACH: f64 = 4.3;
/// So viele Felder liest die Suche pro Tick.
const SCAN_PER_TICK: i64 = 16_384;
/// So lange (Ticks) darf ein Block dauern, bevor er ihn von hier aus stehen lässt.
const TARGET_TIMEOUT: u32 = 40;
/// So oft darf der Weg zu einem Block scheitern.
const MAX_FAILS: u8 = 2;
const MAX_PLAN_FAILS: u32 = 60;
/// So lange (Ticks) ohne einen neuen Pfad: dann überspringt er die Stelle (15 s).
const NO_PROGRESS: u32 = 300;
/// So oft hintereinander ohne Fortschritt: dann aufhören.
const MAX_STALLS: u32 = 20;
/// Beim Hängen: alles in diesem Umkreis (waagerecht) überspringen.
const STALL_SKIP: i32 = 6;

// ------------------------------------------------------------------ Starten

pub fn active(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Path { .. })
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State, radius: Option<i32>) {
    if active(state) {
        stop(host, state, "Path Maker stopped");
        state.miner.guard = false;
    } else {
        start(host, state, radius);
    }
}

fn ray_text(host: &dyn ClientHost) -> String {
    let h: &dyn Host = host;
    let Some(p) = host.local_player() else { return "ray: no player".into() };
    let e = p.entity();
    let (Some(eye), Some(rot), Some(level)) = (e.eye_position(h), e.rotation(h), p.level(h)) else {
        return "ray: no view".into();
    };
    let d = crate::look_dir(rot[0], rot[1]);
    let to = [eye[0] + d[0] * 5.0, eye[1] + d[1] * 5.0, eye[2] + d[2] * 5.0];
    let hit = level.clip_old(h, eye, to, ClipBlock::Outline, ClipFluid::None);
    let shape = hit.filter(|c| !c.miss).and_then(|c| {
        let st = level.block_state(h, c.block)?;
        level.block_shape(h, st, c.block, BlockShapeKind::Outline)
    });
    format!("ray: {hit:?} shape={shape:?}")
}

/// `.path why`: was der Bot gerade intern vorhat (zum Fehlersuchen).
fn why_text(host: &dyn ClientHost, state: &State) -> String {
    let m = &state.miner;
    let mut out = format!("why: active={} ticks={} eating={} mend={}", m.active, m.ticks, state.eating.is_some(), state.mend.busy());
    match &m.mode {
        Mode::Path { path } => out.push_str(&format!(" path={}{:?}", path.len(), path.iter().take(3).collect::<Vec<_>>())),
        _ => out.push_str(" mode=other"),
    }
    if let Some(s) = &m.search {
        out.push_str(&format!(" search(seen={} open={} closed={} limit={} best={:?} want={:?})", s.seen, s.open.len(), s.closed.len(), s.limit, s.best, s.want));
    }
    if let Some(j) = &m.paths {
        out.push_str(&format!(
            " job(todo={} made={} target={:?} goal={:?} fails={} lane={}/{} sleep={:?} hidden={} foe={} scan={})",
            j.todo.len(), j.made, j.target, j.goal, j.plan_fails, j.lane_i, j.lanes.len(),
            j.sleep.as_ref().map(|s| match s { Sleep::Going(b) => format!("going{b:?}"), Sleep::Lying { ticks, .. } => format!("lying{ticks}") }),
            j.bed_hidden, j.foe.is_some(), j.scan.is_some()
        ));
    }
    let h: &dyn Host = host;
    if let Some(p) = host.local_player() {
        out.push_str(&format!(" feet={:?}", p.entity().block_position(h)));
    }
    super::SEARCH_TRACE.with(|t| {
        let t = t.borrow();
        out.push_str(&format!(" steps={} last={}", t.0, t.1));
    });
    super::AIM_TRACE.with(|t| out.push_str(&format!(" aims={:?}", t.borrow())));
    out
}

/// Ein Festhänger fürs Fehlersuchen: Ereignis, Zustand, genaue Position und die Blöcke rundherum
/// (7×6×7 um die Füße, Schicht für Schicht) ans Ende von `sunrise-mod-data/sunrise_tweaks/stuck.log`.
fn stuck_report(host: &dyn ClientHost, state: &State, v: &View, job: &PathJob, event: &str) {
    use std::io::Write;
    let h: &dyn Host = host;
    let m = &state.miner;
    let mut out = format!("== {} {event}\n", now_secs());
    let path = match &m.mode {
        Mode::Path { path } => format!("{}{:?}", path.len(), path.iter().take(4).collect::<Vec<_>>()),
        _ => "other".to_owned(),
    };
    out.push_str(&format!(
        "pos={:.2?} feet={:?} rot={:.0?} path={path} goal={:?} target={:?} todo={} made={} plan_fails={} lane={}/{} dig={:?} sleep={}\n",
        v.pos, v.feet, v.rot, job.goal, job.target, job.todo.len(), job.made, job.plan_fails, job.lane_i, job.lanes.len(), job.dig_goal, job.sleep.is_some()
    ));
    if let Some(sr) = &m.search {
        out.push_str(&format!("search seen={} open={} best={:?} want={:?}\n", sr.seen, sr.open.len(), sr.best, sr.want));
    }
    super::SEARCH_TRACE.with(|t| {
        let t = t.borrow();
        out.push_str(&format!("steps={} last={}\n", t.0, t.1));
    });
    super::AIM_TRACE.with(|t| out.push_str(&format!("aims={:?}\n", t.borrow())));
    for dy in (-2..=3).rev() {
        out.push_str(&format!("y{}{}\n", v.feet[1] + dy, if dy == 0 { " (feet)" } else { "" }));
        for dz in -3..=3 {
            let row: Vec<String> = (-3..=3)
                .map(|dx| {
                    let p = add(v.feet, [dx, dy, dz]);
                    let id = block_id(h, v.level, p);
                    let short = id.strip_prefix("minecraft:").unwrap_or(&id);
                    let mut t: String = if short == "air" || short.is_empty() { ".".to_owned() } else { short.chars().take(9).collect() };
                    if dx == 0 && dz == 0 && dy == 0 {
                        t = format!("*{t}");
                    }
                    format!("{t:<10}")
                })
                .collect();
            out.push_str(&row.join(""));
            out.push('\n');
        }
    }
    let dir = host.instance_dir().join("sunrise-mod-data").join(crate::MOD_ID);
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("stuck.log")) {
        let _ = f.write_all(out.as_bytes());
    }
}

/// `.path`, `.path 48`, `.path stop`. `true`: war ein Path-Maker-Befehl.
pub fn chat(host: &mut dyn ClientHost, state: &mut State, text: &str) -> bool {
    let Some(rest) = text.strip_prefix(".path").filter(|r| r.is_empty() || r.starts_with(' ')) else {
        return false;
    };
    match rest.split_whitespace().collect::<Vec<_>>().as_slice() {
        [] => toggle(host, state, None),
        ["stop"] => {
            if active(state) {
                toggle(host, state, None);
            }
        }
        ["ray"] => {
            // Zum Fehlersuchen: was ein Strahl (wie die Wegsuche ihn nutzt) in Blickrichtung trifft.
            let line = ray_text(&*host);
            say(host, line);
        }
        ["stats", "reset"] => {
            if let Some(job) = state.miner.paths.as_mut() {
                job.stats = [0; ACTS.len()];
                job.clicks = 0;
                job.plans = 0;
                job.plan_len = 0;
                job.trip_end = [0; 4];
                job.plan_failed = 0;
                job.air_waits = 0;
                job.made0 = job.made;
            }
            say(host, "Path Maker: stats reset".to_owned());
        }
        ["stats"] => {
            let line = state.miner.paths.as_ref().map_or("Path Maker: not running".to_owned(), stats_text);
            say(host, line);
        }
        ["why"] => {
            let line = why_text(&*host, state);
            say(host, line);
        }
        ["set"] => say(host, tunables_text(state)),
        ["set", name, value] => match (TUNABLES.iter().find(|t| t.0 == *name), value.parse::<f64>()) {
            (Some((n, key, lo, hi, _)), Ok(v)) => {
                let v = v.clamp(*lo, *hi);
                let text = if SWITCHES.contains(key) { (v >= 0.5).to_string() } else { v.to_string() };
                state.cfg.set(&*host, key, text);
                say(host, format!("Path Maker: {n} = {v}"));
            }
            _ => say(host, format!("Path Maker: .path set <{}> <number>", TUNABLES.map(|t| t.0).join("|"))),
        },
        [r] if r.parse::<i32>().is_ok_and(|r| (1..=MAX_RADIUS).contains(&r)) => {
            if active(state) {
                stop(host, state, "Path Maker stopped");
            }
            start(host, state, r.parse().ok());
        }
        ["bed"] => match host.crosshair_target() {
            Some(CrosshairTarget::Block { pos, .. }) => set_bed(host, state, Some([pos.x, pos.y, pos.z])),
            _ => say(host, "Path Maker: look at a bed and type .path bed (or .path bed <x> <y> <z>, .path bed off)".to_owned()),
        },
        ["bed", "spot"] => {
            let feet = host.local_player().and_then(|p| p.entity().block_position(&*host));
            set_bed_spot(host, state, feet);
        }
        ["bed", "spot", "off"] => set_bed_spot(host, state, None),
        ["bed", "spot", x, y, z] => match (x.parse(), y.parse(), z.parse()) {
            (Ok(x), Ok(y), Ok(z)) => set_bed_spot(host, state, Some([x, y, z])),
            _ => say(host, "Path Maker: .path bed spot <x> <y> <z>".to_owned()),
        },
        ["avoid"] => say_avoid(host, state),
        ["avoid", "off"] => {
            state.cfg.set(&*host, PATH_AVOID, String::new());
            load_avoid(state);
            say(host, "Path Maker: no no-go zones".to_owned());
        }
        ["avoid", "here", rest @ ..] => {
            let r = rest.first().and_then(|r| r.parse::<i32>().ok()).unwrap_or(8).clamp(1, 48);
            match host.local_player().and_then(|p| p.entity().block_position(&*host)) {
                Some(f) => add_avoid(host, state, [f[0] - r, f[2] - r, f[0] + r, f[2] + r]),
                None => {}
            }
        }
        ["avoid", x1, z1, x2, z2] => match (x1.parse(), z1.parse(), x2.parse(), z2.parse()) {
            (Ok(a), Ok(b), Ok(c), Ok(d)) => add_avoid(host, state, [a, b, c, d]),
            _ => say(host, "Path Maker: .path avoid <x1> <z1> <x2> <z2>  |  .path avoid here [r]  |  .path avoid off".to_owned()),
        },
        ["bed", "off"] => set_bed(host, state, None),
        ["bed", x, y, z] => match (x.parse(), y.parse(), z.parse()) {
            (Ok(x), Ok(y), Ok(z)) => set_bed(host, state, Some([x, y, z])),
            _ => say(host, "Path Maker: .path bed <x> <y> <z>".to_owned()),
        },
        _ => say(host, format!("Path Maker: .path  |  .path <radius 1-{MAX_RADIUS}>  |  .path stop  |  .path bed  |  .path avoid")),
    }
    true
}

fn set_bed(host: &mut dyn ClientHost, state: &mut State, bed: Option<[i32; 3]>) {
    let text = bed.map_or_else(String::new, |b| format!("{} {} {}", b[0], b[1], b[2]));
    state.cfg.set(&*host, PATH_BED, text);
    say(host, match bed {
        Some(b) => format!("Path Maker: sleeps only in the bed at {} {} {}", b[0], b[1], b[2]),
        None => "Path Maker: sleeps in the nearest bed again".to_owned(),
    });
}

fn set_bed_spot(host: &mut dyn ClientHost, state: &mut State, spot: Option<[i32; 3]>) {
    let text = spot.map_or_else(String::new, |b| format!("{} {} {}", b[0], b[1], b[2]));
    state.cfg.set(&*host, PATH_BED_SPOT, text);
    say(host, match spot {
        Some(b) => format!("Path Maker: stands at {} {} {} to get into the bed", b[0], b[1], b[2]),
        None => "Path Maker: finds its own spot by the bed again".to_owned(),
    });
}

/// Die Sperrzonen aus der Einstellung (ohne Einstellung: keine), je [x1 z1 x2 z2] sortiert.
pub fn avoid_zones(text: Option<&str>) -> Vec<[i32; 4]> {
    text.unwrap_or(DEFAULT_AVOID)
        .split(';')
        .filter_map(|z| {
            let v: Vec<i32> = z.split_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?;
            let [a, b, c, d] = <[i32; 4]>::try_from(v).ok()?;
            Some([a.min(c), b.min(d), a.max(c), b.max(d)])
        })
        .collect()
}

pub fn load_avoid(state: &State) {
    let zones = avoid_zones(state.cfg.get_str(PATH_AVOID));
    AVOID.with(|a| *a.borrow_mut() = zones);
}

fn add_avoid(host: &mut dyn ClientHost, state: &mut State, z: [i32; 4]) {
    let mut zones = avoid_zones(state.cfg.get_str(PATH_AVOID));
    zones.push([z[0].min(z[2]), z[1].min(z[3]), z[0].max(z[2]), z[1].max(z[3])]);
    let text = zones.iter().map(|z| format!("{} {} {} {}", z[0], z[1], z[2], z[3])).collect::<Vec<_>>().join(";");
    state.cfg.set(&*host, PATH_AVOID, text);
    load_avoid(state);
    say_avoid(host, state);
}

fn say_avoid(host: &mut dyn ClientHost, state: &mut State) {
    load_avoid(state);
    let zones = avoid_zones(state.cfg.get_str(PATH_AVOID));
    let list = zones.iter().map(|z| format!("x {}..{} z {}..{}", z[0], z[2], z[1], z[3])).collect::<Vec<_>>().join(", ");
    say(host, if zones.is_empty() { "Path Maker: no no-go zones (.path avoid <x1> <z1> <x2> <z2>)".to_owned() } else { format!("Path Maker: never goes into {list}") });
}

/// Das mit `.path bed` gewählte Bett.
pub fn chosen_bed(text: Option<&str>) -> Option<[i32; 3]> {
    let v: Vec<i32> = text?.split_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?;
    <[i32; 3]>::try_from(v).ok()
}

fn start(host: &mut dyn ClientHost, state: &mut State, radius: Option<i32>) {
    if super::too_hurt_to_start(host, state, "Path Maker") {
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
    let radius = radius.unwrap_or_else(|| state.cfg.get_f64(PATH_RADIUS, DEFAULT_RADIUS).round() as i32).clamp(1, MAX_RADIUS);
    load_avoid(state);
    let min_dur = min_durability(state);
    if best_shovel(client, min_dur).is_none() && !crate::mend::can_mend_shovel(client, state) {
        say(host, format!("Path Maker: put a shovel with more than {min_dur} durability in your hotbar"));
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
    state.miner.mode = Mode::Path { path: Vec::new() };
    // Tiefer als erlaubt (in einer Höhle): ab der erlaubten Höhe suchen, er gräbt sich hinauf.
    let min_y = state.cfg.get_f64(PATH_MIN_Y, DEFAULT_MIN_Y).round() as i32;
    let cy = feet[1].max(min_y);
    let min = [feet[0] - radius, cy - VBAND, feet[2] - radius];
    let max = [feet[0] + radius, cy + VBAND, feet[2] + radius];
    forget_bad_steps();
    let mut job = PathJob::new(min, max);
    job.min_y = min_y;
    job.mush = state.cfg.get_bool(PATH_MUSH, true);
    state.miner.paths = Some(job);
    // Nur Auto Eat (Auto Tool würde beim Rechtsklick ohnehin nichts tun).
    let mut line = format!("Path Maker started: mycelium within {radius} blocks");
    if !state.cfg.get_bool(crate::AUTOEAT_ON, false) {
        state.cfg.set(&*host, crate::AUTOEAT_ON, "true".to_owned());
        line.push_str(" (Auto Eat turned on)");
    }
    say(host, line);
}

fn min_durability(state: &State) -> u32 {
    state.cfg.get_f64(PATH_MIN_DUR, 100.0).max(1.0) as u32
}

/// Die Hotbar-Schaufel mit der meisten Haltbarkeit, wenn sie über `min` liegt: (Slot, Rest).
fn best_shovel(client: &dyn ClientHost, min: u32) -> Option<(u8, u32)> {
    let h: &dyn Host = client;
    client
        .local_player()?
        .inventory_slots(h)?
        .iter()
        .filter(|(s, stack)| *s <= 8 && stack.item().id(h).unwrap_or("").ends_with("_shovel"))
        .filter_map(|(s, stack)| Some((*s as u8, crate::remaining_durability(h, stack)?)))
        .filter(|(_, left)| *left > min)
        .max_by_key(|(_, left)| *left)
}

/// Die Schaufel in der Hand halten. `Err(Meldung)`: keine mehr, die gut genug ist.
fn hold_shovel(host: &mut dyn ClientHost, state: &State) -> Result<(), String> {
    let min = min_durability(state);
    let client: &dyn ClientHost = &*host;
    let h: &dyn Host = client;
    let held = crate::held_stack(client)
        .filter(|s| s.item().id(h).unwrap_or("").ends_with("_shovel"))
        .and_then(|s| crate::remaining_durability(h, &s));
    if held.is_some_and(|left| left > min) {
        return Ok(());
    }
    match best_shovel(client, min) {
        Some((slot, _)) => {
            let _ = host.select_hotbar_slot(slot);
            Ok(())
        }
        None => Err(format!("Path Maker stopped: shovel down to {min} durability (saved it)")),
    }
}

// ------------------------------------------------------------------ Der Auftrag

/// Abstand der Bahnen (Blöcke): mit 4,3 Reichweite deckt eine Bahn gut 2 Blöcke zu jeder Seite.
const LANE: i32 = 4;
/// Abstand der Wegpunkte auf einer Bahn.
const LANE_STEP: i32 = 2;
/// So viele Blöcke in Reichweite: dann bleibt er stehen und arbeitet sie ab (sonst läuft er weiter).
const MOW_BUSY: usize = 4;
/// So viele Ticks darf das Fadenkreuz (ausgerichtet) auf etwas anderem liegen, dann gibt er auf.
const WRONG_TICKS: u32 = 5;
/// So lange (Ticks) wartet er nach einem Klick auf den Server, bevor er denselben Block noch
/// einmal versucht.
const PENDING_TICKS: u32 = 10;

pub struct PathJob {
    min: [i32; 3],
    max: [i32; 3],
    todo: HashSet<[i32; 3]>,
    /// Die Spalten (x, z) der Blöcke in `todo` (für „gibt es hier noch Arbeit?“).
    cols: HashMap<[i32; 2], u8>,
    scan: Option<(i64, HashSet<[i32; 3]>)>,
    rescanned: bool,
    skipped: HashSet<[i32; 3]>,
    fails: HashMap<[i32; 3], u8>,
    plan_fails: u32,
    /// Blöcke, die er von diesem Platz (`here`) aus nicht getroffen hat.
    not_here: HashSet<[i32; 3]>,
    here: [i32; 3],
    target: Option<[i32; 3]>,
    target_ticks: u32,
    wrong_ticks: u32,
    /// Ticks bis zum nächsten Klick.
    cooldown: u32,
    goal: Option<[i32; 3]>,
    /// Die Bahnen durch den Bereich (Schlangenlinie) und der nächste Wegpunkt.
    lanes: Vec<[i32; 2]>,
    lane_i: usize,
    lane: i32,
    /// Kleine Pilze mitnehmen? Und wie viele er abgeschlagen hat.
    mush: bool,
    pub mushrooms: u32,
    /// Geklickt, die Antwort des Servers steht noch aus (erst er macht den Pfad): Block → Tick.
    /// Solange nicht noch einmal klicken, sondern gleich weiter zum nächsten.
    pending: HashMap<[i32; 3], u32>,
    now: u32,
    /// Mähen: wie lange er sich kaum bewegt, obwohl er läuft.
    still_ticks: u32,
    last_pos: [f64; 3],
    /// Betten im Bereich (aus der Suche).
    beds: Vec<[i32; 3]>,
    no_bed_said: bool,
    sleep: Option<Sleep>,
    sleep_retry: u32,
    /// Seit diesem Tick unterwegs zum Bett (nach `BED_TRIP_TICKS` aufgeben).
    sleep_since: u32,
    /// Mitgebrachtes Bett: wird gerade hingestellt / steht hier (danach wieder abbauen).
    bed_place: Option<BedPlace>,
    own_bed: Option<[i32; 3]>,
    own_bed_ticks: u32,
    /// Ticks, die er nahe am Bett darauf zielt, ohne es zu treffen (Wand, Tür davor): dann
    /// direkt danebengehen (`Want::Side`).
    bed_hidden: u32,
    /// Wer ihn angegriffen hat (wird zurückgeschlagen).
    foe: Option<Foe>,
    pub made: u32,
    progress_tick: u32,
    progress_count: u32,
    /// Hängepartien hintereinander ohne einen neuen Pfad dazwischen.
    stalls: u32,
    /// Wann er zuletzt „Lava!“ gemeldet hat.
    lava_said: u32,
    /// Fortschritt zum aktuellen Bahn-Wegpunkt: welcher, beste Entfernung, Ticks seitdem.
    wp_seen: Option<usize>,
    wp_best: f64,
    wp_ticks: u32,
    said: u32,
    /// Wenig Leben: stillhalten und heilen, bis wieder fast voll.
    pub resting: bool,
    /// Weglaufen (vor Monstern im Wasser): noch so viele Ticks, weg von diesem Punkt.
    flee: Option<(u32, [f64; 3])>,
    /// Eingesperrt: mit einer Enderperle hinaus (läuft gerade), und wie viele schon geworfen.
    pearl: Option<Pearl>,
    pearls: u32,
    /// Freigraben: bis zu diesem Tick darf er (natürliche Blöcke) abbauen; so oft versucht.
    dig_until: u32,
    dig_tries: u32,
    dig_goal: Option<[i32; 3]>,
    /// Wie geplante Wege endeten: Arbeit in Reichweite, vom Weg gerutscht, versperrt, angekommen.
    trip_end: [u32; 4],
    /// Fehlgeschlagene Wegsuchen und Ticks, in denen er vor dem Planen aufs Landen wartete.
    plan_failed: u32,
    air_waits: u32,
    air_streak: u32,
    /// Ergiebigkeit: Pfade beim letzten Blick (alle 3 Minuten) und wann das war, und ob der
    /// zweite Durchgang (Bereich neu absuchen) schon lief.
    sparse_made: u32,
    sparse_tick: u32,
    sparse_retry: bool,
    /// Wo er im letzten Tick stand (bewegt er sich auf dem Weg?).
    trip_pos: [f64; 3],
    /// Freigraben: beste Entfernung zum Ziel bisher und wann zuletzt näher gekommen.
    dig_best: i32,
    dig_best_tick: u32,
    /// So viele Pfade waren es beim letzten Freigraben (neue Versuche erst nach 50 weiteren).
    dig_made: u32,
    /// Nie tiefer als diese Fußhöhe.
    pub min_y: i32,
    /// Wofür die Ticks draufgehen (siehe `ACTS`), und was er in diesem Tick tut.
    stats: [u32; ACTS.len()],
    act: usize,
    clicks: u32,
    /// Geplante Wege und ihre Gesamtlänge (Felder), Pfade beim letzten `stats reset`.
    plans: u32,
    plan_len: u32,
    made0: u32,
    /// So viele Pfade waren es beim Einzug in diesen Bereich.
    made_here: u32,
    /// Neues Myzel suchen (nächste Spalte, bestes bisher mit Abstand²), fertige Bereiche, Umzüge.
    hunt: Option<(i64, Option<([i32; 3], i64)>)>,
    done_boxes: Vec<([i32; 3], [i32; 3])>,
    moves: u32,
}

/// Tätigkeiten für `.path stats`.
const ACTS: [&str; 8] = ["scan", "plan", "travel", "lane walk", "lane sprint", "mow still", "aim still", "other"];
const A_SCAN: usize = 0;
const A_PLAN: usize = 1;
const A_TRAVEL: usize = 2;
const A_WALK: usize = 3;
const A_SPRINT: usize = 4;
const A_MOW: usize = 5;
const A_AIM: usize = 6;
const A_OTHER: usize = 7;

/// Wofür die Ticks draufgingen (in %), und Pfade pro Minute.
fn stats_text(job: &PathJob) -> String {
    let total: u32 = job.stats.iter().sum();
    if total == 0 {
        return "Path Maker stats: nothing yet".to_owned();
    }
    let parts: Vec<String> = ACTS
        .iter()
        .zip(job.stats)
        .filter(|(_, n)| *n > 0)
        .map(|(a, n)| format!("{a} {:.0}%", f64::from(n) * 100.0 / f64::from(total)))
        .collect();
    let mins = f64::from(total) / 1200.0;
    format!(
        "Path Maker stats ({:.1} min): {} | {:.0} paths/min, {:.0} clicks/min, {} trips of {:.1} avg (ended: work {}, slipped {}, blocked {}, arrived {}), {} failed plans, {} ticks waiting to land",
        mins,
        parts.join(", "),
        f64::from(job.made - job.made0) / mins,
        f64::from(job.clicks) / mins,
        job.plans,
        f64::from(job.plan_len) / f64::from(job.plans.max(1)),
        job.trip_end[0],
        job.trip_end[1],
        job.trip_end[2],
        job.trip_end[3],
        job.plan_failed,
        job.air_waits
    )
}

/// Ein Bett aus dem Inventar hinstellen: Stellplatz (Fußteil), Ticks, versuchte Plätze, Tausch.
struct BedPlace {
    spot: Option<[i32; 3]>,
    ticks: u32,
    tried: Vec<[i32; 3]>,
    swap: Option<MenuClick>,
}

/// Ein Perlenwurf: Ziel (Standfeld), Blickrichtung, Startpunkt, Phase und der Tausch in die Hotbar.
struct Pearl {
    target: [i32; 3],
    aim: [f32; 2],
    from: [f64; 3],
    phase: u8,
    ticks: u32,
    swap: Option<MenuClick>,
}

/// Höchstens so viele Perlen je Lauf, und nur mit so viel Leben (die Landung kostet 2,5 Herzen).
const MAX_PEARLS: u32 = 4;
/// Freigraben: höchstens so oft je Lauf, und so lange (Ticks) darf er danach graben.
const MAX_DIG_TRIES: u32 = 3;
const DIG_TICKS: u32 = 2400;
/// Ergiebigkeit prüfen: alle 3 Minuten mindestens so viele neue Pfade, sonst umziehen.
const SPARSE_TICKS: u32 = 3_600;
const SPARSE_MIN: u32 = 15;
/// So lange (Ticks) darf das Freigraben ohne Annäherung ans Ziel dauern.
const DIG_STALL: u32 = 400;
const PEARL_MIN_HEALTH: f32 = 10.0;
const PEARL: &str = "minecraft:ender_pearl";

thread_local! {
    /// Übersprungene Blöcke über einen Auftrag hinaus (der Wächter startet Path Maker neu): Block →
    /// wann (Sekunden). Nach einer halben Stunde darf er es dort wieder versuchen.
    static SKIP_MEMORY: std::cell::RefCell<HashMap<[i32; 3], u64>> = std::cell::RefCell::new(HashMap::new());
}

const SKIP_MEMORY_SECS: u64 = 1800;

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn remember_skip(p: [i32; 3]) {
    SKIP_MEMORY.with(|m| {
        m.borrow_mut().insert(p, now_secs());
    });
}

/// Was in der letzten halben Stunde übersprungen wurde.
fn remembered_skips() -> HashSet<[i32; 3]> {
    let now = now_secs();
    SKIP_MEMORY.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|_, t| now.saturating_sub(*t) < SKIP_MEMORY_SECS);
        m.keys().copied().collect()
    })
}

impl PathJob {
    fn new(min: [i32; 3], max: [i32; 3]) -> Self {
        PathJob {
            min,
            max,
            todo: HashSet::new(),
            cols: HashMap::new(),
            scan: Some((0, HashSet::new())),
            rescanned: false,
            skipped: if cfg!(test) { HashSet::new() } else { remembered_skips() },
            fails: HashMap::new(),
            plan_fails: 0,
            not_here: HashSet::new(),
            here: [i32::MIN; 3],
            target: None,
            target_ticks: 0,
            wrong_ticks: 0,
            cooldown: 0,
            goal: None,
            lanes: Vec::new(),
            lane_i: 0,
            lane: LANE,
            mush: true,
            mushrooms: 0,
            pending: HashMap::new(),
            now: 0,
            still_ticks: 0,
            last_pos: [0.0; 3],
            beds: Vec::new(),
            no_bed_said: false,
            sleep: None,
            sleep_retry: 0,
            sleep_since: 0,
            bed_place: None,
            own_bed: None,
            own_bed_ticks: 0,
            bed_hidden: 0,
            foe: None,
            made: 0,
            progress_tick: 0,
            progress_count: 0,
            stalls: 0,
            lava_said: 0,
            wp_seen: None,
            wp_best: 0.0,
            wp_ticks: 0,
            said: 0,
            resting: false,
            flee: None,
            pearl: None,
            pearls: 0,
            dig_until: 0,
            dig_tries: 0,
            dig_goal: None,
            dig_best: i32::MAX,
            trip_pos: [0.0; 3],
            trip_end: [0; 4],
            plan_failed: 0,
            air_waits: 0,
            air_streak: 0,
            sparse_made: 0,
            sparse_tick: 0,
            sparse_retry: false,
            dig_best_tick: 0,
            dig_made: 0,
            min_y: i32::MIN,
            stats: [0; ACTS.len()],
            act: A_OTHER,
            clicks: 0,
            plans: 0,
            plan_len: 0,
            made0: 0,
            made_here: 0,
            hunt: None,
            done_boxes: Vec::new(),
            moves: 0,
        }
    }

    fn set_todo(&mut self, found: HashSet<[i32; 3]>) {
        let min_y = self.min_y;
        self.todo = found.into_iter().filter(|p| !avoided(*p) && p[1] + 1 >= min_y).collect();
        // Erst nach dem Aussortieren zählen (sonst führen die Bahnen zu Spalten ohne Arbeit).
        self.cols.clear();
        for p in &self.todo {
            *self.cols.entry([p[0], p[2]]).or_insert(0) += 1;
        }
    }

    fn remove(&mut self, p: [i32; 3]) {
        if self.todo.remove(&p)
            && let Some(n) = self.cols.get_mut(&[p[0], p[2]])
        {
            *n -= 1;
            if *n == 0 {
                self.cols.remove(&[p[0], p[2]]);
            }
        }
    }

    fn fail(&mut self, p: [i32; 3]) {
        let n = self.fails.entry(p).or_insert(0);
        *n += 1;
        if *n >= MAX_FAILS {
            self.remove(p);
            self.skipped.insert(p);
            remember_skip(p);
        }
    }

    /// Noch Arbeit in der Nähe des Wegpunkts (waagerecht höchstens `r`)?
    fn work_near(&self, at: [i32; 2], r: i32) -> bool {
        (-r..=r).any(|dx| (-r..=r).any(|dz| self.cols.contains_key(&[at[0] + dx, at[1] + dz])))
    }
}

/// Schlangenlinie durch den Bereich: Bahnen entlang x im Abstand `LANE`, abwechselnd hin und
/// zurück, beginnend an der Seite, die näher an `from` liegt.
pub fn make_lanes(min: [i32; 3], max: [i32; 3], from: [i32; 3], lane: i32) -> Vec<[i32; 2]> {
    let mut rows: Vec<i32> = (0..)
        .map(|i| min[2] + lane / 2 + i * lane)
        .take_while(|z| *z <= max[2])
        .collect();
    if (from[2] - min[2]).abs() > (from[2] - max[2]).abs() {
        rows.reverse();
    }
    let mut forward = (from[0] - min[0]).abs() <= (from[0] - max[0]).abs();
    let mut out = Vec::new();
    for z in rows {
        let xs: Vec<i32> = (0..).map(|i| min[0] + i * LANE_STEP).take_while(|x| *x <= max[0]).collect();
        if forward {
            out.extend(xs.iter().map(|x| [*x, z]));
        } else {
            out.extend(xs.iter().rev().map(|x| [*x, z]));
        }
        forward = !forward;
    }
    out
}

/// Ist `p` Myzel mit Luft darüber (nur dann wird Trampelpfad daraus)? `None`: nicht geladen.
fn convertible(h: &dyn Host, level: LevelRef, p: [i32; 3]) -> Option<bool> {
    let here = level.block_state(h, p)?;
    if info(h, here).1.as_ref() != SOURCE {
        return Some(false);
    }
    let above = level.block_state(h, add(p, [0, 1, 0]))?;
    Some(AIR.contains(&info(h, above).1.as_ref()))
}

/// Wie `convertible`, aber auch Myzel unter einem kleinen Pilz zählt (wenn `mush`): der Pilz
/// wird erst abgeschlagen.
fn candidate(h: &dyn Host, level: LevelRef, p: [i32; 3], mush: bool) -> Option<bool> {
    match convertible(h, level, p)? {
        true => Some(true),
        false if mush => {
            let here = level.block_state(h, p)?;
            let above = level.block_state(h, add(p, [0, 1, 0]))?;
            Some(info(h, here).1.as_ref() == SOURCE && SMALL.contains(&info(h, above).1.as_ref()))
        }
        false => Some(false),
    }
}

/// Feldfrüchte und Pflanzen, die jemand anbaut: Myzel daneben bleibt (und er läuft nicht hinein).
const FARM: [&str; 12] = [
    "bamboo", "farmland", "wheat", "carrots", "potatoes", "beetroots", "sugar_cane", "sapling", "melon_stem",
    "pumpkin_stem", "sweet_berry_bush", "nether_wart",
];

/// Liegt ein Feld (Bambus, Ackerboden, Saat …) höchstens 2 Blöcke neben `p` (auf Höhe der Oberseite)?
fn near_farm(h: &dyn Host, level: LevelRef, p: [i32; 3]) -> bool {
    (-2..=2).any(|dx| {
        (-2..=2).any(|dz| {
            (0..=1).any(|dy| {
                let id = block_id(h, level, add(p, [dx, dy, dz]));
                FARM.iter().any(|f| id.ends_with(f))
            })
        })
    })
}

fn small_mushroom(h: &dyn Host, level: LevelRef, p: [i32; 3]) -> bool {
    level.block_state(h, p).is_some_and(|s| SMALL.contains(&info(h, s).1.as_ref()))
}

fn is_path(h: &dyn Host, level: LevelRef, p: [i32; 3]) -> bool {
    level.block_state(h, p).is_some_and(|s| info(h, s).1.as_ref() == RESULT)
}

/// Der Bereich ist fertig (oder der Rest unerreichbar): mit `roam` neues Myzel suchen gehen,
/// sonst mit `line` aufhören.
fn area_done(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob, line: String, tried: bool) -> Option<String> {
    // Hier nichts geschafft und kein Weg weiter: wohl eingesperrt. Dann bringt Umziehen nichts
    // (jeder neue Bereich scheitert genauso und alles würde fälschlich als unerreichbar gemerkt).
    if !state.cfg.get_bool(PATH_ROAM, true) || (!tried && job.made == job.made_here) {
        return Some(line);
    }
    // Was hier übrig blieb und versucht wurde, ist unerreichbar: nicht gleich wieder ansteuern.
    if tried {
        for p in &job.todo {
            remember_skip(*p);
            job.skipped.insert(*p);
        }
    }
    job.done_boxes.push((job.min, job.max));
    job.hunt = Some((0, None));
    state.miner.search = None;
    state.miner.mode = Mode::Path { path: Vec::new() };
    let _ = v;
    say(host, format!("{line} here; looking for more mycelium nearby"));
    None
}

/// Ein Stück der Suche nach neuem Myzel um den Spieler (jede `HUNT_STEP`-te Spalte bis `HUNT_R`,
/// außerhalb der fertigen Bereiche). Fertig: dorthin umziehen, oder aufhören, wenn nichts mehr da ist.
fn hunt_step(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob) -> Option<String> {
    let side = i64::from(2 * HUNT_R / HUNT_STEP + 1);
    let total = side * side;
    let Some((next, mut best)) = job.hunt else {
        return None;
    };
    let end = (next + HUNT_COLS_PER_TICK).min(total);
    {
        let h: &dyn Host = &*host;
        for i in next..end {
            let x = v.feet[0] - HUNT_R + (i % side) as i32 * HUNT_STEP;
            let z = v.feet[2] - HUNT_R + (i / side) as i32 * HUNT_STEP;
            let (dx, dz) = (i64::from(x - v.feet[0]), i64::from(z - v.feet[2]));
            if dx * dx + dz * dz > i64::from(HUNT_R * HUNT_R) || avoided([x, 0, z]) {
                continue;
            }
            let cy = v.feet[1].max(job.min_y);
            for y in (cy - VBAND).max(job.min_y - 1)..=cy + VBAND {
                let p = [x, y, z];
                let inside = |(lo, hi): &([i32; 3], [i32; 3])| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]);
                if job.skipped.contains(&p) || job.done_boxes.iter().any(inside) {
                    continue;
                }
                if convertible(h, v.level, p) == Some(true) {
                    let dy = i64::from(p[1] + 1 - cy) * 3;
                    let d = dx * dx + dz * dz + dy * dy;
                    if best.is_none_or(|(_, top)| d < top) {
                        best = Some((p, d));
                    }
                }
            }
        }
    }
    if end < total {
        job.hunt = Some((end, best));
        return None;
    }
    job.hunt = None;
    let Some((found, _)) = best else {
        return Some(format!("Path Maker done: {} paths made, no more mycelium within {HUNT_R} blocks", job.made));
    };
    // Neuer Bereich um das gefundene Myzel, gleich groß wie der alte; alles andere läuft weiter.
    let r = (job.max[0] - job.min[0]) / 2;
    let mut fresh = PathJob::new([found[0] - r, found[1] - VBAND, found[2] - r], [found[0] + r, found[1] + VBAND, found[2] + r]);
    fresh.skipped = std::mem::take(&mut job.skipped);
    fresh.min_y = job.min_y;
    fresh.mush = job.mush;
    fresh.made = job.made;
    fresh.said = job.said;
    fresh.mushrooms = job.mushrooms;
    fresh.stats = job.stats;
    fresh.clicks = job.clicks;
    fresh.plans = job.plans;
    fresh.plan_len = job.plan_len;
    fresh.made0 = job.made0;
    fresh.made_here = job.made;
    fresh.pearls = job.pearls;
    fresh.dig_tries = job.dig_tries;
    fresh.dig_made = job.dig_made;
    fresh.beds = std::mem::take(&mut job.beds);
    fresh.done_boxes = std::mem::take(&mut job.done_boxes);
    fresh.moves = job.moves + 1;
    fresh.progress_tick = state.miner.ticks;
    fresh.progress_count = job.made;
    *job = fresh;
    let far = (found[0] - v.feet[0]).abs().max((found[2] - v.feet[2]).abs());
    say(host, format!("Path Maker: more mycelium at {} {} {} ({far} blocks away), moving there", found[0], found[1], found[2]));
    None
}

/// Ein Stück der Suche (Spalte für Spalte). `true`: fertig.
fn scan_step(h: &dyn Host, level: LevelRef, job: &mut PathJob) -> bool {
    let Some((next, found)) = job.scan.as_mut() else {
        return true;
    };
    let s = [job.max[0] - job.min[0] + 1, job.max[1] - job.min[1] + 1, job.max[2] - job.min[2] + 1];
    let total = i64::from(s[0]) * i64::from(s[1]) * i64::from(s[2]);
    let end = (*next + SCAN_PER_TICK).min(total);
    for i in *next..end {
        let y = (i % i64::from(s[1])) as i32;
        let col = i / i64::from(s[1]);
        let p = [job.min[0] + (col % i64::from(s[0])) as i32, job.min[1] + y, job.min[2] + (col / i64::from(s[0])) as i32];
        if !job.skipped.contains(&p) && candidate(h, level, p, job.mush) == Some(true) && !near_farm(h, level, p) {
            found.insert(p);
        } else if level.block_state(h, p).is_some_and(|s| info(h, s).1.ends_with("_bed")) && !job.beds.contains(&p) {
            job.beds.push(p);
        }
    }
    *next = end;
    if end < total {
        return false;
    }
    if let Some((_, found)) = job.scan.take() {
        job.set_todo(found);
    }
    true
}

/// Der Punkt, auf den er schaut, um `p` zu treffen: die Oberseite, sonst eine sichtbare Seite.
fn aim_point(h: &dyn Host, level: LevelRef, eye: [f64; 3], p: [i32; 3]) -> Option<[f64; 3]> {
    // Ranken (und anderes Durchlässige, das das Fadenkreuz trotzdem fängt) versperren die Sicht.
    let look = |q: [i32; 3]| match cell(h, level, q) {
        Cell::Open if CATCHES.iter().any(|c| block_id(h, level, q).ends_with(c)) => Cell::Solid,
        other => other,
    };
    // Ein kleiner Pilz obendrauf: erst auf den Pilz zielen (er wird abgeschlagen).
    let above = add(p, [0, 1, 0]);
    if small_mushroom(h, level, above) {
        let stalk = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 1.15, f64::from(p[2]) + 0.5];
        return sight_by(&look, eye, stalk, above).then_some(stalk);
    }
    let top = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.98, f64::from(p[2]) + 0.5];
    if eye[1] > top[1] && sight_by(&look, eye, top, p) {
        return Some(top);
    }
    face_point_by(&look, p, eye).filter(|f| f[1] > f64::from(p[1]) + 0.01)
}

/// Durchlässig (ersetzbar), aber das Fadenkreuz bleibt daran hängen.
const CATCHES: [&str; 4] = ["vine", "glow_lichen", "sculk_vein", "hanging_roots"];

/// Die Blöcke in Reichweite, die er von hier aus treffen kann: (Block, Drehung dorthin).
fn reachable(h: &dyn Host, v: &View, job: &PathJob) -> Vec<([i32; 3], f32)> {
    let r = USE_REACH.ceil() as i32 + 1;
    let mut out = Vec::new();
    for dy in -r..=2 {
        for dx in -r..=r {
            for dz in -r..=r {
                let p = [v.feet[0] + dx, v.feet[1] + dy, v.feet[2] + dz];
                if !job.todo.contains(&p) || job.not_here.contains(&p) || job.pending.contains_key(&p) {
                    continue;
                }
                let c = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.98, f64::from(p[2]) + 0.5];
                if dist(c, v.eye) > USE_REACH {
                    continue;
                }
                let Some(point) = aim_point(h, v.level, v.eye, p) else {
                    continue;
                };
                let want = aim_angles(v.eye, point);
                let turn = angle_diff(v.rot[0], want[0]).abs() + (want[1] - v.rot[1]).abs();
                out.push((p, turn));
            }
        }
    }
    out
}

// ------------------------------------------------------------------ Ein Tick

pub(super) fn work(host: &mut dyn ClientHost, state: &mut State, v: &View, path: Vec<[i32; 3]>) {
    let Some(mut job) = state.miner.paths.take() else {
        stop(host, state, "Path Maker stopped");
        return;
    };
    let end = run(host, state, v, &mut job, path);
    job.stats[job.act] += 1;
    state.miner.paths = Some(job);
    if let Some(why) = end {
        stop(host, state, &why);
    }
}

fn run(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob, path: Vec<[i32; 3]>) -> Option<String> {
    let ticks = state.miner.ticks;
    job.act = A_OTHER;
    if job.hunt.is_some() {
        job.act = A_SCAN;
        keys(host, &mut state.miner, false, false, false);
        return hunt_step(host, state, v, job);
    }
    if job.scan.is_some() {
        job.act = A_SCAN;
        keys(host, &mut state.miner, false, false, false);
        if !scan_step(&*host, v.level, job) {
            return None;
        }
        job.progress_tick = ticks;
        if job.todo.is_empty() {
            let line = format!("Path Maker done: {} paths made", job.made);
            return area_done(host, state, v, job, line, true);
        }
        let lane = state.cfg.get_f64(PATH_LANE, f64::from(LANE)).round() as i32;
        job.lane = lane.clamp(2, 8);
        job.lanes = make_lanes(job.min, job.max, v.feet, job.lane);
        job.lane_i = 0;
        let line = if job.rescanned {
            format!("Path Maker: {} more found", job.todo.len())
        } else {
            format!("Path Maker: {} mycelium blocks to do", job.todo.len())
        };
        say(host, line);
        return None;
    }

    // Lava in der Nähe: sofort weg davon, und alles rundherum bleibt liegen.
    if let Some(lava) = lava_close(&*host, v.level, v.feet) {
        let away = [v.pos[0] - (f64::from(lava[0]) + 0.5), v.pos[2] - (f64::from(lava[2]) + 0.5)];
        let walk = walk_keys(v.rot[0], away);
        move_keys(host, &mut state.miner, false, walk, false);
        let _ = host.set_mapping_down("key.sprint", false);
        let near: Vec<[i32; 3]> = job
            .todo
            .iter()
            .filter(|p| (p[0] - lava[0]).abs() <= 3 && (p[2] - lava[2]).abs() <= 3)
            .copied()
            .collect();
        for p in &near {
            job.remove(*p);
            job.skipped.insert(*p);
            remember_skip(*p);
        }
        if let Some(from) = state.miner.path_from {
            note_bad_step(from, v.feet);
            note_bad_step(from, v.feet);
        }
        job.target = None;
        state.miner.search = None;
        state.miner.mode = Mode::Path { path: Vec::new() };
        if ticks.wrapping_sub(job.lava_said) > 200 || job.lava_said == 0 {
            job.lava_said = ticks.max(1);
            say(host, format!("Path Maker: lava at {} {} {}, backing off and skipping that spot", lava[0], lava[1], lava[2]));
        }
        return None;
    }

    DIG_OUT.with(|d| d.set(job.dig_until != 0 && job.dig_until.wrapping_sub(ticks) <= DIG_TICKS));
    // Freigraben, ohne dem Ziel näher zu kommen: nach `DIG_STALL` Ticks aufgeben.
    if DIG_OUT.with(|d| d.get())
        && let Some(g) = job.dig_goal
    {
        let d = (g[0] - v.feet[0]).abs() + (g[2] - v.feet[2]).abs() + (g[1] + 1 - v.feet[1]).abs();
        if d < job.dig_best {
            job.dig_best = d;
            job.dig_best_tick = ticks;
        } else if ticks.wrapping_sub(job.dig_best_tick) > DIG_STALL {
            job.dig_goal = None;
            job.dig_until = 0;
            job.goal = None;
            state.miner.search = None;
            state.miner.mode = Mode::Path { path: Vec::new() };
            DIG_OUT.with(|d| d.set(false));
            say(host, format!("Path Maker: digging out toward {} {} {} isn't getting closer, giving up on it", g[0], g[1], g[2]));
            stuck_report(&*host, state, v, job, "dig not closer");
        }
    }

    // Kaum noch Ausbeute hier (weniger als `SPARSE_MIN` Pfade in 3 Minuten): woanders weitermachen.
    if job.sparse_tick == 0 {
        job.sparse_tick = ticks.max(1);
        job.sparse_made = job.made;
    } else if ticks.wrapping_sub(job.sparse_tick) > SPARSE_TICKS && job.sleep.is_none() && job.own_bed.is_none() {
        let few = job.made - job.sparse_made < SPARSE_MIN;
        job.sparse_tick = ticks.max(1);
        job.sparse_made = job.made;
        if few && !job.todo.is_empty() {
            // Erst noch ein Durchgang: den Bereich neu absuchen und die Bahnen von vorn gehen. Oft
            // lag es nur an Umwegen (Wasser, Freigraben), und der Rest ist gut zu erreichen (im
            // Test: 125 „unerreichbare“ Blöcke, beim Neustart in 2 Minuten erledigt). Erst wenn
            // auch das wenig bringt, gilt der Rest als unerreichbar.
            if !job.sparse_retry {
                job.sparse_retry = true;
                job.fails.clear();
                job.not_here.clear();
                job.target = None;
                job.goal = None;
                state.miner.search = None;
                state.miner.mode = Mode::Path { path: Vec::new() };
                job.scan = Some((0, HashSet::new()));
                say(host, format!("Path Maker: slow going here, looking over the area once more ({} left)", job.todo.len()));
                return None;
            }
            let line = format!("Path Maker: little left to do here ({} blocks, mostly out of reach)", job.todo.len());
            return area_done(host, state, v, job, line, true);
        }
    }

    // Gerade unterwegs per Enderperle.
    if job.pearl.is_some() {
        pearl_step(host, state, v, job);
        return None;
    }

    // Schlafenszeit (Phantome): geht vor.
    if sleep_step(host, state, v, job, &path) {
        return None;
    }

    // Die Schaufel: in der Hand und noch gut genug?
    if ticks % 5 == 0
        && !(DIG_OUT.with(|d| d.get()) && !path.is_empty())
        && let Err(why) = hold_shovel(host, state)
    {
        // Auto Mend kann sie reparieren: erst das, dann geht es weiter.
        if crate::mend::can_mend_shovel(&*host, state) {
            state.mend.request = true;
            keys(host, &mut state.miner, false, false, false);
            return None;
        }
        return Some(format!("{why} ({} left)", job.todo.len()));
    }

    // Was in der Nähe schon Pfad ist (oder nicht mehr geht): streichen.
    if ticks % 2 == 0 {
        let h: &dyn Host = &*host;
        let near: Vec<[i32; 3]> = job
            .todo
            .iter()
            .filter(|p| (p[0] - v.feet[0]).abs() <= 6 && (p[2] - v.feet[2]).abs() <= 6)
            .copied()
            .collect();
        let mush = job.mush;
        for p in near {
            if candidate(h, v.level, p, mush) == Some(false) {
                job.remove(p);
                if is_path(h, v.level, p) {
                    job.made += 1;
                }
            }
        }
    }
    if job.made != job.progress_count {
        job.progress_count = job.made;
        job.progress_tick = ticks;
        job.stalls = 0;
        if job.made >= job.dig_made + 50 {
            job.dig_tries = 0;
        }
        if job.made >= job.said + 250 {
            job.said = job.made - job.made % 250;
            say(host, format!("Path Maker: {} paths made, {} left", job.made, job.todo.len()));
        }
    } else if !path.is_empty() && dist(v.pos, job.trip_pos) > 0.05 {
        // Unterwegs auf einem geplanten Weg und er bewegt sich: das ist kein Festhängen.
        job.progress_tick = ticks;
    } else if DIG_OUT.with(|d| d.get()) && state.miner.search.is_some() || DIG_OUT.with(|d| d.get()) && matches!(&state.miner.mode, Mode::Path { path } if !path.is_empty()) {
        // Beim Freigraben entstehen keine Pfade: das ist kein Festhängen.
        job.progress_tick = ticks;
    } else if ticks.wrapping_sub(job.progress_tick) > NO_PROGRESS {
        // Hier geht nichts (Maschinen, Wasser, verbaute Ecken): die Blöcke in der Nähe überspringen
        // und anderswo weitermachen. Erst wenn das mehrmals hintereinander passiert, aufhören.
        job.stalls += 1;
        if job.stalls >= MAX_STALLS {
            return Some(format!("Path Maker stopped: stuck {MAX_STALLS} times in a row ({} left)", job.todo.len()));
        }
        // Schon wieder fest: freigraben statt nur überspringen.
        if job.stalls >= 2 && start_dig_out(host, state, v, job) {
            return None;
        }
        let goal = job.goal.unwrap_or(v.feet);
        let close = |p: &[i32; 3], c: [i32; 3]| (p[0] - c[0]).abs() <= STALL_SKIP && (p[2] - c[2]).abs() <= STALL_SKIP;
        let near: Vec<[i32; 3]> = job
            .todo
            .iter()
            .filter(|p| close(p, v.feet) || close(p, goal))
            .copied()
            .collect();
        for p in &near {
            job.remove(*p);
            job.skipped.insert(*p);
            remember_skip(*p);
        }
        if let Some(g) = job.goal.take() {
            job.remove(g);
            job.skipped.insert(g);
        }
        job.target = None;
        job.progress_tick = ticks;
        state.miner.search = None;
        state.miner.mode = Mode::Path { path: Vec::new() };
        stuck_report(&*host, state, v, job, "no progress");
        say(host, format!("Path Maker: stuck here, skipping {} blocks nearby and going on", near.len()));
        return None;
    }
    job.trip_pos = v.pos;
    if job.here != v.feet {
        job.here = v.feet;
        job.not_here.clear();
    }
    job.cooldown = job.cooldown.saturating_sub(1);
    job.now = ticks;
    job.pending.retain(|_, t| ticks.wrapping_sub(*t) < PENDING_TICKS);
    // Ducken nur, solange `advance` es in diesem Tick wieder setzt.
    let _ = host.set_mapping_down("key.sneak", host.mapping_physical_down("key.sneak") == Ok(Some(true)));

    // Unterwegs auf einem geplanten Weg (zu weit für die Bahn): ankommen, nebenbei mitnehmen.
    if !path.is_empty() {
        job.act = A_TRAVEL;
        // Erst klicken (das Fadenkreuz gehört zur Kopfhaltung dieses Ticks); in einem Tick mit
        // Klick den Kopf nicht drehen (die Tasten bleiben, wie sie sind), sonst laufen.
        let before = job.cooldown;
        if click_under_crosshair(host, state, v, job).is_some() && before == 0 {
            state.miner.mode = Mode::Path { path };
            return None;
        }
        walk(host, state, v, job, path);
        return None;
    }
    if state.miner.search.is_some() {
        job.act = A_PLAN;
        return plan(host, state, v, job, None);
    }
    mow(host, state, v, job)
}

/// Mähen: den Kopf über die Blöcke in Reichweite wischen, im Takt klicken und dabei auf der
/// Bahn weiterlaufen (langsam, wo viel zu tun ist).
fn mow(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob) -> Option<String> {
    let reach = reachable(&*host, v, job);

    // Das Ziel: weiter das alte, solange es geht; sonst der Block mit der kleinsten Kopfdrehung.
    if let Some(p) = job.target {
        job.target_ticks += 1;
        if !reach.iter().any(|(q, _)| *q == p) || job.target_ticks > TARGET_TIMEOUT {
            if job.target_ticks > TARGET_TIMEOUT {
                job.not_here.insert(p);
            }
            job.target = None;
        }
    }
    if job.target.is_none() {
        job.target = reach.iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|(p, _)| *p);
        job.target_ticks = 0;
        job.wrong_ticks = 0;
    }

    // Weiterlaufen? Nur wenn wenig in Reichweite ist.
    let busy = state.cfg.get_f64(PATH_BUSY, MOW_BUSY as f64).max(0.0) as usize;
    let crawl = reach.len() > busy && state.cfg.get_bool(PATH_CRAWL, false);
    let moving = (reach.len() <= busy || crawl) && advance(host, state, v, job, crawl);
    // Nichts zu tun in Reichweite, nur geradeaus zum nächsten Wegpunkt: sprinten.
    let sprint = moving && reach.len() <= 1 && !crawl && state.cfg.get_bool(PATH_SPRINT, true) && sprint_ok(host);
    let _ = host.set_mapping_down("key.sprint", sprint);
    job.act = match () {
        _ if sprint => A_SPRINT,
        _ if moving => A_WALK,
        _ if reach.is_empty() => A_PLAN,
        _ => A_AIM,
    };

    let speed = state.cfg.get_f64(PATH_TURN, 30.0) as f32;
    // Erst klicken, und in einem Tick mit Klick den Kopf nicht drehen: der Klick wird erst später
    // im Tick ausgeführt und träfe sonst, was nach der Drehung unter dem Fadenkreuz liegt (Boot, Mob).
    let before = job.cooldown;
    let hit = click_under_crosshair(host, state, v, job);
    let clicked = before == 0 && hit.is_some();
    if !moving && hit.is_some() {
        job.act = A_MOW;
    }
    match job.target {
        Some(p) if clicked => {
            if hit == Some(p) {
                job.target = None;
            }
        }
        Some(p) => {
            let point = aim_point(&*host, v.level, v.eye, p).unwrap_or(center(p));
            let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), speed);
            match hit {
                Some(b) if b == p => {}
                Some(_) => {}
                None if aimed => {
                    // Ausgerichtet, aber das Fadenkreuz liegt auf etwas anderem (Stamm, Zaun, Mob).
                    job.wrong_ticks += 1;
                    if job.wrong_ticks > WRONG_TICKS {
                        job.not_here.insert(p);
                        job.target = None;
                    }
                }
                None => {}
            }
        }
        None if moving && !clicked => {
            // Nichts in Reichweite: nach vorn auf den Boden schauen, wie beim Laufen.
            if let Some(wp) = job.lanes.get(job.lane_i) {
                let ahead = [f64::from(wp[0]) + 0.5, v.pos[1] - 0.2, f64::from(wp[1]) + 0.5];
                if dist([ahead[0], 0.0, ahead[2]], [v.pos[0], 0.0, v.pos[2]]) > 1.0 {
                    look_at_speed(host, state, v.rot, aim_angles(v.eye, ahead), speed * 0.6);
                }
            }
        }
        None => {}
    }
    if !moving {
        keys(host, &mut state.miner, false, false, false);
        if job.target.is_none() && reach.is_empty() {
            // Keine Bahn mehr (oder der Weg auf ihr ist versperrt): mit der Wegsuche weiter.
            return plan(host, state, v, job, job.lanes.get(job.lane_i).copied());
        }
    }
    None
}

/// Sprinten geht nur mit „vor“ (schräg ist gut), nicht rückwärts und nicht geduckt.
fn sprint_ok(host: &dyn ClientHost) -> bool {
    let down = |k: &str| host.mapping_is_down(k);
    down("key.forward") && !down("key.back") && !down("key.sneak")
}

/// Rechtsklick, wenn das Fadenkreuz auf einem Block der Liste liegt und der Takt es erlaubt.
/// Gibt den Block unter dem Fadenkreuz zurück, wenn er auf der Liste ist.
fn click_under_crosshair(host: &mut dyn ClientHost, state: &State, v: &View, job: &mut PathJob) -> Option<[i32; 3]> {
    let seen = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, .. }) => Some([pos.x, pos.y, pos.z]),
        _ => None,
    };
    let seen = seen?;
    let pace = state.cfg.get_f64(PATH_PACE, 3.0).clamp(1.0, 10.0) as u32;
    // Ein kleiner Pilz auf Myzel der Liste: abschlagen (Linksklick, bricht sofort).
    let below = add(seen, [0, -1, 0]);
    if job.mush && job.todo.contains(&below) && small_mushroom(&*host, v.level, seen) {
        if job.cooldown == 0 {
            let _ = host.click_mapping("key.attack");
            job.cooldown = pace;
            job.mushrooms += 1;
        }
        return Some(below);
    }
    if !(job.todo.contains(&seen) && convertible(&*host, v.level, seen) == Some(true)) || job.pending.contains_key(&seen) {
        return None;
    }
    if job.cooldown == 0 {
        let _ = host.click_mapping("key.use");
        job.cooldown = pace;
        job.clicks += 1;
        job.pending.insert(seen, job.now);
    }
    Some(seen)
}

/// Kann er von `feet` aus nach `next` (Nachbarfeld) gehen? `Some(springen)`, sonst `None`.
fn step_ok(h: &dyn Host, level: LevelRef, feet: [i32; 3], next: [i32; 3]) -> Option<bool> {
    let open = |p: [i32; 3]| cell(h, level, p) == Cell::Open && !block_id(h, level, p).contains("water");
    let solid = |p: [i32; 3]| cell(h, level, p) == Cell::Solid;
    if near_lava(h, level, next) || near_lava(h, level, add(next, [0, -1, 0])) {
        return None;
    }
    let up = |p: [i32; 3], n: i32| add(p, [0, n, 0]);
    if open(next) && open(up(next, 1)) {
        if solid(up(next, -1)) {
            return Some(false); // eben
        }
        if open(up(next, -1)) && solid(up(next, -2)) {
            return Some(false); // eine Stufe hinunter
        }
        return None; // Loch
    }
    if solid(next) && open(up(next, 1)) && open(up(next, 2)) && open(up(feet, 2)) {
        return Some(true); // eine Stufe hinauf
    }
    None
}

/// Auf der Bahn weiter zum nächsten Wegpunkt laufen (ohne den Kopf zu drehen: nur die
/// Lauftasten). `false`: steht (Bahn zu Ende oder der Weg ist versperrt).
fn advance(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob, sneak: bool) -> bool {
    // Wegpunkte überspringen, die erreicht sind oder bei denen nichts mehr zu tun ist.
    while let Some(wp) = job.lanes.get(job.lane_i).copied() {
        let d = ((f64::from(wp[0]) + 0.5 - v.pos[0]).powi(2) + (f64::from(wp[1]) + 0.5 - v.pos[2]).powi(2)).sqrt();
        if d < 0.9 || !job.work_near(wp, job.lane / 2 + 1) {
            job.lane_i += 1;
        } else {
            break;
        }
    }
    let Some(wp) = job.lanes.get(job.lane_i).copied() else {
        return false;
    };
    let dir = [f64::from(wp[0]) + 0.5 - v.pos[0], f64::from(wp[1]) + 0.5 - v.pos[2]];
    let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(0.001);
    // Weit weg (zwischen zwei Bahnen, nach der Wegsuche): mit der Wegsuche hin.
    if len > 6.0 {
        return false;
    }
    let probe = [v.pos[0] + dir[0] / len * 0.8, v.pos[2] + dir[1] / len * 0.8];
    let next = [probe[0].floor() as i32, v.feet[1], probe[1].floor() as i32];
    let jump = if [next[0], next[2]] == [v.feet[0], v.feet[2]] {
        Some(false)
    } else {
        step_ok(&*host, v.level, v.feet, next)
    };
    // Kaum vom Fleck, obwohl er läuft: versperrt. Nur waagerecht zählt (Hüpfen auf der Stelle ist
    // kein Vorankommen), und er muss dem Wegpunkt auch wirklich näher kommen.
    let moved = ((v.pos[0] - job.last_pos[0]).powi(2) + (v.pos[2] - job.last_pos[2]).powi(2)).sqrt();
    job.last_pos = v.pos;
    job.still_ticks = if moved < 0.02 { job.still_ticks + 1 } else { 0 };
    if job.wp_seen != Some(job.lane_i) || len < job.wp_best - 0.5 {
        job.wp_seen = Some(job.lane_i);
        job.wp_best = len;
        job.wp_ticks = 0;
    } else {
        job.wp_ticks += 1;
    }
    let Some(jump) = jump.filter(|_| job.still_ticks < 20 && job.wp_ticks < 40) else {
        job.wp_ticks = 0;
        job.wp_seen = None;
        // Diesen Wegpunkt auslassen; der nächste wird über die Wegsuche erreicht.
        job.lane_i += 1;
        job.still_ticks = 0;
        return false;
    };
    let walk = walk_keys(v.rot[0], [dir[0] / len, dir[1] / len]);
    move_keys(host, &mut state.miner, false, walk, jump || job.still_ticks > 8);
    // Geduckt: langsam weiter, während er viel in Reichweite hat (fällt auch nicht über Kanten).
    let _ = host.set_mapping_down("key.sneak", sneak && !jump);
    true
}

/// Weg zu einem Block, der noch fehlt (ohne zu graben, über Ticks verteilt): nahe am Wegpunkt
/// `near`, sonst nahe am Spieler.
fn plan(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob, near: Option<[i32; 2]>) -> Option<String> {
    keys(host, &mut state.miner, false, false, false);
    // In der Luft (Sprung, Fall): erst landen. Eine Suche von dort findet keinen einzigen Schritt
    // und zählt als Fehlschlag (das führte zu falschem „eingesperrt“ und Freigraben).
    if state.miner.search.is_none() {
        let h: &dyn Host = &*host;
        let grounded = cell(h, v.level, add(v.feet, [0, -1, 0])) == Cell::Solid
            || wet(h, v.level, v.feet)
            || wet(h, v.level, add(v.feet, [0, -1, 0]));
        // Höchstens 1 s warten: steht er in Wahrheit (Kante, seltsame Blockform), trotzdem planen.
        if !grounded && job.air_streak < 20 {
            job.air_waits += 1;
            job.air_streak += 1;
            return None;
        }
        job.air_streak = 0;
    }
    if let Some(mut search) = state.miner.search.take() {
        let Some(result) = search.step(&*host, v.level, SEARCH_PER_TICK * 12) else {
            state.miner.search = Some(search);
            return None;
        };
        match result {
            // Ein Weg, der nur „hier bleiben“ sagt, ist keiner (sonst steht er still, bis die Minute um ist).
            Some(p) if p.iter().any(|c| *c != v.feet) => {
                job.plan_fails = 0;
                job.plans += 1;
                job.plan_len += p.len() as u32;
                state.miner.path_from = Some(v.feet);
                state.miner.stuck_ticks = 0;
                state.miner.mode = Mode::Path { path: p };
            }
            _ => {
                if DIG_OUT.with(|d| d.get()) && job.dig_goal.is_some() {
                    // Auch mit Graben kein Weg dorthin: dieses Ziel aufgeben.
                    job.dig_goal = None;
                    job.dig_until = 0;
                }
                if let Some(g) = job.goal {
                    job.fail(g);
                    job.not_here.insert(g);
                    // Was direkt daneben liegt, ist meist genauso unerreichbar: auch überspringen.
                    let around: Vec<[i32; 3]> = job
                        .todo
                        .iter()
                        .filter(|p| (p[0] - g[0]).abs() <= 2 && (p[2] - g[2]).abs() <= 2 && (p[1] - g[1]).abs() <= 2)
                        .copied()
                        .collect();
                    job.not_here.extend(around);
                }
                job.plan_fails += 1;
                job.plan_failed += 1;
                // Eingesperrt: erst freigraben (zur nächsten großen Myzelfläche), dann die Perle.
                if job.plan_fails >= MAX_PLAN_FAILS && start_dig_out(host, state, v, job) {
                    // Klappt auch das nicht, landet er gleich wieder hier (nächster Versuch).
                    job.plan_fails = MAX_PLAN_FAILS - 1;
                    return None;
                }
                if job.plan_fails >= MAX_PLAN_FAILS && job.pearls < MAX_PEARLS && player_health(&*host) >= PEARL_MIN_HEALTH {
                    if let Some(p) = pearl_plan(&*host, v, job) {
                        say(host, format!("Path Maker: can't walk out of here, throwing an ender pearl to {} {} {}", p.target[0], p.target[1], p.target[2]));
                        job.pearl = Some(p);
                        job.plan_fails = 0;
                        job.not_here.clear();
                        job.fails.clear();
                        return None;
                    }
                }
                if job.plan_fails >= MAX_PLAN_FAILS {
                    for p in &job.not_here {
                        remember_skip(*p);
                    }
                    job.plan_fails = 0;
                    let line = format!("Path Maker stopped: can't get to the rest ({} left)", job.todo.len());
                    return area_done(host, state, v, job, line, false);
                }
            }
        }
        return None;
    }
    // Beim Freigraben: jede neue Wegsuche darf weiter graben, bis er dort ist (oder die Zeit um).
    if DIG_OUT.with(|d| d.get())
        && let Some(g) = job.dig_goal
    {
        let close = (g[0] - v.feet[0]).abs() <= 3 && (g[2] - v.feet[2]).abs() <= 3 && (g[1] + 1 - v.feet[1]).abs() <= 2;
        if close {
            job.dig_goal = None;
            job.dig_until = 0;
            say(host, "Path Maker: dug out, back to work".to_owned());
        } else {
            job.goal = Some(g);
            dig_search(state, v, g, job.min_y);
            return None;
        }
    }
    // Am Bahn-Wegpunkt weitermachen nur, wenn der in der Nähe ist; sonst beim Spieler (ein ferner
    // Wegpunkt schickte ihn immer wieder auf lange Wege, obwohl daneben noch Arbeit lag).
    let reach = job.lane * 2 + 4;
    let from = near
        .filter(|w| (w[0] - v.feet[0]).abs() <= reach && (w[1] - v.feet[2]).abs() <= reach)
        .unwrap_or([v.feet[0], v.feet[2]]);
    let goal = job
        .todo
        .iter()
        .filter(|p| !job.not_here.contains(*p))
        .min_by_key(|p| {
            let d = [p[0] - from[0], (p[1] + 1 - v.feet[1]) * 2, p[2] - from[1]];
            (job.fails.get(*p).copied().unwrap_or(0), d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
        })
        .copied();
    let Some(goal) = goal else {
        if !job.rescanned {
            // Zum Schluss einmal neu absuchen (Pilze abgebaut, Blöcke weggeräumt …).
            job.rescanned = true;
            job.scan = Some((0, HashSet::new()));
            return None;
        }
        let line = match job.todo.len() {
            0 => format!("Path Maker done: {} paths made, {} mushrooms cleared", job.made, job.mushrooms),
            n => format!("Path Maker done: {} paths made, {n} can't be reached", job.made),
        };
        return area_done(host, state, v, job, line, true);
    };
    // Die Bahn dort fortsetzen, wo das Ziel liegt (auf allen Bahnen suchen: nur die späteren zu
    // nehmen, schob den Zeiger mit der Zeit ans Ende, und dann ging alles nur noch über Wegsuche).
    if let Some(i) = job
        .lanes
        .iter()
        .enumerate()
        .min_by_key(|(_, w)| (w[0] - goal[0]).abs() + (w[1] - goal[2]).abs())
        .map(|(i, _)| i)
    {
        job.lane_i = i;
    }
    job.goal = Some(goal);
    let stand = add(goal, [0, 1, 0]);
    let radius = (goal[0] - v.feet[0]).abs().max((goal[2] - v.feet[2]).abs()) + 8;
    let mut s = Search::new(Want::Near { p: stand, r: 2 }, Goal::None, v.feet, v.feet, radius, false, false);
    s.vband = (stand[1] - v.feet[1]).abs() + 4;
    s.limit = 4000;
    s.weight = 2;
    s.partial = true;
    // Übers Wasser schwimmen, wo kein Landweg hinführt (Buchten, Flüsse, andere Inselteile).
    s.swim = true;
    s.min_y = job.min_y;
    s.open.clear();
    let g = s.guess(v.feet);
    s.open.push(Reverse((g, v.feet)));
    state.miner.search = Some(s);
    None
}

fn walk(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob, mut path: Vec<[i32; 3]>) {
    // Schon Arbeit in Reichweite: den Rest des Weges sparen und mähen.
    if !reachable(&*host, v, job).is_empty() {
        job.trip_end[0] += 1;
        keys(host, &mut state.miner, false, false, false);
        state.miner.mode = Mode::Path { path: Vec::new() };
        return;
    }
    // Fließend laufen, wo es geradeaus geht.
    if glide(host, state, v, &mut path) {
        state.miner.mode = Mode::Path { path };
        return;
    }
    if path.is_empty() {
        state.miner.mode = Mode::Path { path };
        return;
    }
    // Im Wasser sinkt er beim Schwimmen kurz einen Block tiefer: das zählt noch als auf dem Weg.
    let bobbed = add(v.feet, [0, 1, 0]);
    let on_path = |c: [i32; 3]| c == path[0] || Some(c) == state.miner.path_from || path.contains(&c);
    // Nur knapp daneben (beim fließenden Laufen um eine Ecke geschnitten): beim nächsten Wegfeld
    // wieder einsteigen, statt den Weg wegzuwerfen und einen guten Schritt als schlecht zu merken.
    if !on_path(v.feet) && !(wet(&*host, v.level, v.feet) && on_path(bobbed))
        && let Some(i) = path.iter().take(6).position(|c| (c[0] - v.feet[0]).abs() <= 1 && (c[2] - v.feet[2]).abs() <= 1 && (c[1] - v.feet[1]).abs() <= 1)
    {
        path.drain(..i);
        state.miner.path_from = Some(v.feet);
    }
    let on_path = |c: [i32; 3]| c == path[0] || Some(c) == state.miner.path_from || path.contains(&c);
    if !on_path(v.feet) && !(wet(&*host, v.level, v.feet) && on_path(bobbed)) {
        // Vom Weg gerutscht: dieser Schritt klappt so nicht.
        job.trip_end[1] += 1;
        if let Some(from) = state.miner.path_from {
            note_bad_step(from, path[0]);
        }
        state.miner.mode = Mode::Path { path: Vec::new() };
        return;
    }
    if let Some(i) = path.iter().position(|c| *c == v.feet)
        && i > 0
    {
        path.drain(..i);
    }
    // Schon Arbeit in Reichweite: den Rest des Weges sparen und mähen.
    if !reachable(&*host, v, job).is_empty() {
        job.trip_end[0] += 1;
        keys(host, &mut state.miner, false, false, false);
        state.miner.mode = Mode::Path { path: Vec::new() };
        return;
    }
    // Geplanter Weg übers Wasser: schwimmen (springen hält ihn oben) statt gehen.
    let h: &dyn Host = &*host;
    if wet(h, v.level, path[0]) || wet(h, v.level, v.feet) {
        swim_step(host, state, v, &mut path);
        state.miner.mode = Mode::Path { path };
        return;
    }
    state.miner.travel = true;
    let step = step_then(host, state, v, path[0], path.get(1).copied());
    state.miner.travel = false;
    match step {
        Step::Arrived => {
            state.miner.path_from = Some(path.remove(0));
            if path.is_empty() {
                job.trip_end[3] += 1;
            }
            state.miner.mode = Mode::Path { path };
        }
        Step::Blocked(_) => {
            job.trip_end[2] += 1;
            note_bad_step(v.feet, path[0]);
            if let Some(g) = job.goal {
                job.fail(g);
            }
            state.miner.mode = Mode::Path { path: Vec::new() };
        }
        Step::Working => state.miner.mode = Mode::Path { path },
    }
}

// ------------------------------------------------------------------ Enderperle

/// Wohin freigraben: ein Myzelblock mitten in einer großen Fläche, 6 bis 40 Blöcke weit, nicht in
/// einer Sperrzone.
/// Festgesteckt: einen Weg suchen, der (natürliche Blöcke) graben darf, zur nächsten großen
/// Myzelfläche. `false`: keine Versuche mehr übrig oder kein Ziel.
fn start_dig_out(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob) -> bool {
    if job.dig_tries >= MAX_DIG_TRIES {
        return false;
    }
    job.dig_tries += 1;
    job.dig_made = job.made;
    let Some(goal) = dig_goal(&*host, v, job) else {
        return false;
    };
    dig_search(state, v, goal, job.min_y);
    state.miner.mode = Mode::Path { path: Vec::new() };
    job.goal = Some(goal);
    job.dig_goal = Some(goal);
    job.dig_best = i32::MAX;
    job.dig_best_tick = state.miner.ticks;
    job.target = None;
    job.dig_until = state.miner.ticks.wrapping_add(DIG_TICKS);
    job.progress_tick = state.miner.ticks;
    job.not_here.clear();
    job.fails.clear();
    stuck_report(&*host, state, v, job, "plan fails, dig out");
    say(host, format!("Path Maker: stuck, digging a way out toward {} {} {}", goal[0], goal[1], goal[2]));
    true
}

/// Wegsuche, die (nur natürliche Blöcke) graben darf, zum Myzelblock `goal`.
fn dig_search(state: &mut State, v: &View, goal: [i32; 3], min_y: i32) {
    let stand = add(goal, [0, 1, 0]);
    let radius = (goal[0] - v.feet[0]).abs().max((goal[2] - v.feet[2]).abs()) + 8;
    let mut s = Search::new(Want::Near { p: stand, r: 2 }, Goal::None, v.feet, v.feet, radius, true, false);
    s.can_pillar = false;
    s.natural_only = true;
    s.swim = true;
    s.partial = true;
    s.limit = 20_000;
    s.vband = (stand[1] - v.feet[1]).abs() + 6;
    s.min_y = min_y;
    state.miner.search = Some(s);
}

fn dig_goal(client: &dyn ClientHost, v: &View, job: &PathJob) -> Option<[i32; 3]> {
    let _ = client;
    // Unter der erlaubten Höhe (in einer Höhle): auch weiter oben und weiter weg suchen.
    let up = (job.min_y - v.feet[1]).max(0);
    let far = 40.0 + f64::from(up);
    job.todo
        .iter()
        .filter(|p| !avoided(**p))
        .filter_map(|p| {
            let d = f64::from((p[0] - v.feet[0]).pow(2) + (p[2] - v.feet[2]).pow(2)).sqrt();
            if !(6.0..=far).contains(&d) || (p[1] - v.feet[1]).abs() > 10 + up || p[1] + 1 < job.min_y {
                return None;
            }
            let mut n = 0i64;
            for dx in -3..=3 {
                for dz in -3..=3 {
                    n += job.cols.get(&[p[0] + dx, p[2] + dz]).copied().unwrap_or(0) as i64;
                }
            }
            // Viel Myzel und nah: Punkte je Block minus Weg.
            Some((*p, n * 4 - d as i64 - i64::from(((p[1] - v.feet[1]).abs() - up).max(0)) * 6))
        })
        .max_by_key(|(_, score)| *score)
        .map(|(p, _)| p)
}

fn player_health(client: &dyn ClientHost) -> f32 {
    let h: &dyn Host = client;
    client.local_player().and_then(|p| LivingRef::new(p.entity()).health(h)).unwrap_or(0.0)
}

/// Wo eine Perle landet, geworfen aus Augenhöhe mit `yaw`/`pitch` (Minecraft: 1,5 Blöcke/Tick,
/// Luftwiderstand 0,99, Schwerkraft 0,03). `solid`: Feld hält die Perle auf. Ergebnis: der Punkt
/// direkt vor dem Aufprall und ob sie von oben auf einem Block landet.
pub fn pearl_flight(eye: [f64; 3], yaw: f32, pitch: f32, solid: &dyn Fn([i32; 3]) -> bool) -> Option<([f64; 3], bool)> {
    let (y, p) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    let mut vel = [-y.sin() * p.cos() * 1.5, -p.sin() * 1.5, y.cos() * p.cos() * 1.5];
    let mut pos = [eye[0], eye[1] - 0.1, eye[2]];
    let cell = |q: [f64; 3]| [q[0].floor() as i32, q[1].floor() as i32, q[2].floor() as i32];
    for _ in 0..200 {
        for i in 1..=10 {
            let t = f64::from(i) / 10.0;
            let q = [pos[0] + vel[0] * t, pos[1] + vel[1] * t, pos[2] + vel[2] * t];
            if solid(cell(q)) {
                let before = [pos[0] + vel[0] * (t - 0.1), pos[1] + vel[1] * (t - 0.1), pos[2] + vel[2] * (t - 0.1)];
                let from_above = cell(before)[1] > cell(q)[1] && [cell(before)[0], cell(before)[2]] == [cell(q)[0], cell(q)[2]];
                return Some((before, from_above));
            }
        }
        pos = [pos[0] + vel[0], pos[1] + vel[1], pos[2] + vel[2]];
        vel = [vel[0] * 0.99, vel[1] * 0.99 - 0.03, vel[2] * 0.99];
        if pos[1] < -64.0 {
            return None;
        }
    }
    None
}

/// Ein Wurf aus der Sackgasse: zu einer Stelle mit viel Myzel (8 bis 40 Blöcke weit), wo die Perle
/// sicher von oben auf trockenem Boden landet (keine Lava, kein Wasser, keine Sperrzone).
fn pearl_plan(client: &dyn ClientHost, v: &View, job: &PathJob) -> Option<Pearl> {
    let h: &dyn Host = client;
    let slots = client.local_player().and_then(|p| p.inventory_slots(h)).unwrap_or_default();
    if !slots.iter().any(|(s, st)| *s <= 35 && st.item().id(h).unwrap_or("") == PEARL) {
        return None;
    }
    let solid = |p: [i32; 3]| cell(h, v.level, p) == Cell::Solid;
    let mut spots: Vec<([i32; 3], i32)> = job
        .todo
        .iter()
        .filter_map(|p| {
            let d = ((p[0] - v.feet[0]).pow(2) + (p[2] - v.feet[2]).pow(2)) as f64;
            let d = d.sqrt();
            if !(8.0..=40.0).contains(&d) || (p[1] - v.feet[1]).abs() > 12 {
                return None;
            }
            let mut n = 0;
            for dx in -3..=3 {
                for dz in -3..=3 {
                    n += job.cols.get(&[p[0] + dx, p[2] + dz]).copied().unwrap_or(0) as i32;
                }
            }
            Some((*p, n))
        })
        .collect();
    spots.sort_by_key(|(p, n)| (-n, (p[0] - v.feet[0]).abs() + (p[2] - v.feet[2]).abs()));
    for (p, _) in spots.into_iter().take(40) {
        let stand = add(p, [0, 1, 0]);
        let safe = cell(h, v.level, stand) == Cell::Open
            && cell(h, v.level, add(stand, [0, 1, 0])) == Cell::Open
            && !wet(h, v.level, stand)
            && !wet(h, v.level, add(stand, [0, 1, 0]))
            && !lava_zone(h, v.level, stand)
            && !avoided(stand);
        if !safe {
            continue;
        }
        let c = center(stand);
        let yaw = aim_angles(v.eye, [c[0], v.eye[1], c[2]])[0];
        let mut best: Option<(f64, f32)> = None;
        let mut pitch = -60.0f32;
        while pitch <= 30.0 {
            if let Some((land, from_above)) = pearl_flight(v.eye, yaw, pitch, &solid) {
                let off = ((land[0] - c[0]).powi(2) + (land[2] - c[2]).powi(2)).sqrt();
                let lc = [land[0].floor() as i32, land[1].floor() as i32, land[2].floor() as i32];
                if from_above && lc[1] == stand[1] && off < 1.2 && best.is_none_or(|(o, _)| off < o) {
                    best = Some((off, pitch));
                }
            }
            pitch += 0.5;
        }
        if let Some((_, pitch)) = best {
            return Some(Pearl { target: stand, aim: [yaw, pitch], from: v.pos, phase: 0, ticks: 0, swap: None });
        }
    }
    None
}

/// Der Wurf: Perle in die Hotbar und in die Hand, genau zielen, werfen, auf die Landung warten,
/// dann die Hotbar wie vorher (die Schaufel nimmt `hold_shovel` danach von selbst).
fn pearl_step(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob) {
    keys(host, &mut state.miner, false, false, false);
    let _ = host.set_mapping_down("key.sneak", false);
    let Some(mut pearl) = job.pearl.take() else {
        return;
    };
    pearl.ticks += 1;
    let done = |host: &mut dyn ClientHost, pearl: &mut Pearl| {
        if let Some(swap) = pearl.swap.take() {
            let menu = host.local_player().and_then(|p| p.container_menu(&*host));
            let _ = menu.is_some_and(|m| m.click(host, std::slice::from_ref(&swap)));
        }
    };
    match pearl.phase {
        // Perle in die Hand.
        0 => {
            let client: &dyn ClientHost = &*host;
            let h: &dyn Host = client;
            let slots = client.local_player().and_then(|p| p.inventory_slots(h)).unwrap_or_default();
            let at = slots.iter().filter(|(s, st)| *s <= 35 && st.item().id(h).unwrap_or("") == PEARL).map(|(s, _)| *s).min();
            let Some(at) = at else {
                say(host, "Path Maker: no ender pearl left".to_owned());
                return;
            };
            let hot = if at <= 8 {
                at as u8
            } else {
                // Einen Hotbar-Platz ohne Schaufel nehmen (der letzte, sonst der davor).
                let shovel = |s: u32| slots.iter().any(|(i, st)| *i == s && st.item().id(h).unwrap_or("").ends_with("_shovel"));
                let free = (0..9u32).rev().find(|s| !shovel(*s)).unwrap_or(8) as u8;
                let swap = MenuClick::Swap { slot: at as usize, with: SwapWith::Hotbar(free) };
                let menu = client.local_player().and_then(|p| p.container_menu(h));
                if menu.is_some_and(|m| m.click(host, std::slice::from_ref(&swap))) {
                    pearl.swap = Some(swap);
                }
                free
            };
            let _ = host.select_hotbar_slot(hot);
            pearl.phase = 1;
        }
        // Zielen (menschlich drehen, am Ende genau).
        1 => {
            if look_at_speed(host, state, v.rot, pearl.aim, 30.0) || pearl.ticks > 60 {
                let _ = host.set_local_rotation(pearl.aim[0], pearl.aim[1]);
                pearl.phase = 2;
            }
        }
        // Werfen (nur mit der Perle in der Hand).
        2 => {
            let client: &dyn ClientHost = &*host;
            let h: &dyn Host = client;
            if crate::held_stack(client).is_some_and(|s| s.item().id(h).unwrap_or("") == PEARL) {
                let _ = host.set_local_rotation(pearl.aim[0], pearl.aim[1]);
                let _ = host.click_mapping("key.use");
                job.pearls += 1;
                pearl.phase = 3;
                pearl.ticks = 0;
            } else if pearl.ticks > 40 {
                say(host, "Path Maker: couldn't get an ender pearl into the hand".to_owned());
                done(host, &mut pearl);
                return;
            }
        }
        // Auf die Landung warten.
        _ => {
            let moved = dist(v.pos, pearl.from) > 4.0;
            if moved || pearl.ticks > 100 {
                done(host, &mut pearl);
                state.miner.search = None;
                state.miner.path_from = None;
                state.miner.mode = Mode::Path { path: Vec::new() };
                job.target = None;
                job.goal = None;
                say(host, if moved { format!("Path Maker: landed at {} {} {}, back to work", v.feet[0], v.feet[1], v.feet[2]) } else { "Path Maker: the pearl didn't take me anywhere".to_owned() });
                return;
            }
        }
    }
    job.pearl = Some(pearl);
}

thread_local! {
    /// Schwimmen: nächstes Feld, beste Entfernung bisher, Tick dazu.
    static SWIM_BEST: std::cell::RefCell<Option<([i32; 3], f64, u32)>> = const { std::cell::RefCell::new(None) };
}
/// So lange (Ticks) ohne Annäherung ans nächste Feld beim Schwimmen.
const SWIM_STALL: u32 = 40;

/// Ein Zug beim Schwimmen auf dem geplanten Weg: zum nächsten Feld schauen, vorwärts und springen
/// (hält den Kopf über Wasser und klettert am Ufer hinaus). Angekommen: Feld vom Weg nehmen.
pub(super) fn swim_step(host: &mut dyn ClientHost, state: &mut State, v: &View, path: &mut Vec<[i32; 3]>) {
    state.miner.crossing = state.miner.ticks.max(1);
    let next = path[0];
    let c = center(next);
    let flat = ((c[0] - v.pos[0]).powi(2) + (c[2] - v.pos[2]).powi(2)).sqrt();
    // Ein Feld im Wasser zählt mit etwas Spielraum (er treibt), eines an Land erst, wenn er dort steht.
    let reached = if wet(&*host, v.level, next) { flat < 0.7 } else { v.feet == next || (flat < 0.45 && v.pos[1] >= f64::from(next[1]) - 0.2) };
    if reached {
        state.miner.path_from = Some(path.remove(0));
        if path.is_empty() {
            keys(host, &mut state.miner, false, false, false);
            return;
        }
    }
    // Kommt er dem nächsten Feld nicht näher (z. B. aus flachem Wasser zwei Blöcke hoch): diesen
    // Schritt als schlecht merken und neu planen, statt ewig gegen die Kante zu schwimmen.
    let target = path[0];
    let tc = center(target);
    let gap = ((tc[0] - v.pos[0]).powi(2) + (tc[2] - v.pos[2]).powi(2)).sqrt() + (f64::from(target[1]) - v.pos[1]).max(0.0);
    let now = state.miner.ticks;
    let stalled = SWIM_BEST.with(|b| {
        let mut b = b.borrow_mut();
        match *b {
            Some((t, best, at)) if t == target => {
                if gap < best - 0.15 {
                    *b = Some((t, gap, now));
                    false
                } else {
                    now.wrapping_sub(at) > SWIM_STALL
                }
            }
            _ => {
                *b = Some((target, gap, now));
                false
            }
        }
    });
    if stalled {
        SWIM_BEST.with(|b| *b.borrow_mut() = None);
        let from = state.miner.path_from.unwrap_or(v.feet);
        note_bad_step(from, target);
        note_bad_step(v.feet, target);
        keys(host, &mut state.miner, false, false, false);
        path.clear();
        return;
    }
    let to = center(path[0]);
    let mut a = aim_angles(v.eye, [to[0], v.eye[1], to[2]]);
    a[1] = 0.0;
    look_at_speed(host, state, v.rot, a, 25.0);
    // Erst losschwimmen, wenn er ungefähr in die Richtung schaut (sonst Kreise).
    let yaw_off = ((a[0] - v.rot[0] + 540.0) % 360.0 - 180.0).abs();
    keys(host, &mut state.miner, false, yaw_off < 50.0, true);
    let _ = host.set_mapping_down("key.sprint", false);
}

// ------------------------------------------------------------------ Verteidigen

/// Wer angreift und zurückgeschlagen werden darf (Monster und reizbare Tiere). Nie: Spieler,
/// Dorfbewohner, Golems, Haustiere ohne Grund, und nichts mit Namensschild.
const ATTACKERS: [&str; 7] = [
    "minecraft:phantom",
    "minecraft:bee",
    "minecraft:wolf",
    "minecraft:polar_bear",
    "minecraft:llama",
    "minecraft:trader_llama",
    "minecraft:goat",
];

pub struct Foe {
    entity: EntityRef,
    ticks: u32,
    since_hit: u32,
}

/// Der Standardname eines Typs auf Englisch („minecraft:cave_spider“ → „Cave Spider“).
pub fn default_name(id: &str) -> String {
    id.rsplit(':')
        .next()
        .unwrap_or(id)
        .split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Trägt das Wesen einen eigenen Namen (Namensschild)? Im Zweifel ja (dann wird es verschont).
fn named(h: &dyn Host, e: EntityRef, id: &str) -> bool {
    e.name(h).is_none_or(|n| n != default_name(id))
}

/// Getroffen worden: der Angreifer, den er zurückschlagen darf (nah, kein Name, Monster oder
/// reizbares Tier). Der nächste zählt.
fn attacker(h: &dyn Host, v: &View) -> Option<EntityRef> {
    let r = 6.0;
    // Phantome stoßen von oben herab: dort höher suchen.
    let min = [v.pos[0] - r, v.pos[1] - 3.0, v.pos[2] - r];
    let max = [v.pos[0] + r, v.pos[1] + 8.0, v.pos[2] + r];
    let mut best: Option<(EntityRef, f64)> = None;
    for e in v.level.entities_in(h, min, max)? {
        let Some(id) = crate::compat::entity_id(h, e) else {
            continue;
        };
        if !(HOSTILE.contains(&id.as_str()) || ATTACKERS.contains(&id.as_str())) || named(h, e, &id) {
            continue;
        }
        let Some(p) = e.position(h) else {
            continue;
        };
        let d = dist(p, v.pos);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((e, d));
        }
    }
    best.map(|(e, _)| e)
}

/// Zurückschlagen, wenn ihn etwas ohne Namen getroffen hat; sonst nie angreifen. `true`: kümmert
/// sich gerade darum.
pub(super) fn defend(host: &mut dyn ClientHost, state: &mut State, v: &View, hurt: bool) -> bool {
    if !state.cfg.get_bool(PATH_DEFEND, true) {
        return false;
    }
    let Some(mut job) = state.miner.paths.take() else {
        return false;
    };
    let busy = defend_job(host, state, v, &mut job, hurt);
    state.miner.paths = Some(job);
    busy
}

fn defend_job(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob, hurt: bool) -> bool {
    if hurt && job.foe.is_none()
        && let Some(e) = attacker(&*host, v)
    {
        let name = crate::compat::entity_id(&*host, e).unwrap_or_default();
        say(host, format!("Path Maker: a {} attacked you, fighting back", name.trim_start_matches("minecraft:").replace('_', " ")));
        job.foe = Some(Foe { entity: e, ticks: 0, since_hit: 20 });
        job.target = None;
        state.miner.search = None;
    }
    // Weglaufen läuft schon: weiter, bis er weit genug weg ist.
    if job.flee.is_some() && flee_step(host, state, v, job) {
        return true;
    }
    let Some(foe) = job.foe.as_mut() else {
        return false;
    };
    // Im Wasser (Ertrunkene, Wächter …) kommt er nicht heran, sie aber an ihn (Dreizack): nicht
    // kämpfen, sondern vom Wasser weg, und die Gegend dort auslassen.
    {
        let h: &dyn Host = &*host;
        let e = foe.entity;
        let in_water = e.is_in_water(h).unwrap_or(false);
        let drowned = crate::compat::entity_id(h, e).is_some_and(|id| id == "minecraft:drowned");
        if (in_water || drowned) && let Some(p) = e.position(h) {
            job.foe = None;
            let near: Vec<[i32; 3]> = job
                .todo
                .iter()
                .filter(|t| (f64::from(t[0]) + 0.5 - p[0]).abs() <= 10.0 && (f64::from(t[2]) + 0.5 - p[2]).abs() <= 10.0)
                .copied()
                .collect();
            for t in &near {
                job.remove(*t);
                job.skipped.insert(*t);
                remember_skip(*t);
            }
            say(host, format!("Path Maker: can't fight it in the water, moving away (skipping {} blocks there)", near.len()));
            job.flee = Some((200, p));
            job.target = None;
            state.miner.search = None;
            state.miner.mode = Mode::Path { path: Vec::new() };
            return flee_step(host, state, v, job);
        }
    }
    let Some(foe) = job.foe.as_mut() else {
        return false;
    };
    foe.ticks += 1;
    foe.since_hit += 1;
    let h: &dyn Host = &*host;
    let alive = LivingRef::new(foe.entity).health(h).is_some_and(|hp| hp > 0.0);
    let pos = foe.entity.position(h);
    let gone = !alive || pos.is_none_or(|p| dist(p, v.pos) > 8.0) || foe.ticks > 400;
    if gone {
        job.foe = None;
        keys(host, &mut state.miner, false, false, false);
        let _ = hold_shovel(host, state);
        return false;
    }
    let p = pos.unwrap_or(v.pos);
    let body = [p[0], p[1] + 0.9, p[2]];
    let d = dist(p, v.pos);
    let since_hit = foe.since_hit;
    if let Some(slot) = weapon_slot(&*host) {
        let _ = host.select_hotbar_slot(slot);
    }
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, body), 40.0);
    // Nah heran, aber nicht hinein (auf 2,5 Blöcke).
    let toward = [p[0] - v.pos[0], p[2] - v.pos[2]];
    let walk = if d > 2.8 { walk_keys(v.rot[0], toward) } else { [false; 4] };
    move_keys(host, &mut state.miner, false, walk, false);
    // Schwert: etwa alle 0,6 s mit voller Kraft.
    if aimed && since_hit >= 12 && d <= 3.2 {
        let _ = host.click_mapping("key.attack");
        if let Some(f) = job.foe.as_mut() {
            f.since_hit = 0;
        }
    }
    true
}

/// Ein Schritt weg von der Gefahr: auf ein trockenes Feld zielen, 10–16 Blöcke von ihr weg und
/// ohne Wasser daneben, das er in gerader Linie erreicht. `false`: fertig (weit genug oder kein Ziel).
fn flee_step(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob) -> bool {
    let Some((left, from)) = job.flee else {
        return false;
    };
    let far = dist(from, v.pos);
    if left == 0 || far >= 14.0 {
        job.flee = None;
        keys(host, &mut state.miner, false, false, false);
        let _ = host.set_mapping_down("key.sprint", false);
        let _ = hold_shovel(host, state);
        return false;
    }
    job.flee = Some((left - 1, from));
    // Alle 10 Ticks ein neues Ziel suchen (das alte kann versperrt sein).
    let target = if left % 10 == 0 || state.miner.flee_to.is_none() {
        let h: &dyn Host = &*host;
        let t = flee_target(h, v, from);
        state.miner.flee_to = t;
        t
    } else {
        state.miner.flee_to
    };
    let dir = match target {
        Some(t) => [f64::from(t[0]) + 0.5 - v.pos[0], f64::from(t[2]) + 0.5 - v.pos[2]],
        // Kein freies Ziel: einfach weg von der Gefahr.
        None => [v.pos[0] - from[0], v.pos[2] - from[2]],
    };
    let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(0.001);
    let ahead = [v.pos[0] + dir[0] / len * 4.0, v.eye[1], v.pos[2] + dir[1] / len * 4.0];
    let _ = look_at_speed(host, state, v.rot, aim_angles(v.eye, ahead), 30.0);
    let walk = walk_keys(v.rot[0], [dir[0] / len, dir[1] / len]);
    let moved = ((v.pos[0] - job.last_pos[0]).powi(2) + (v.pos[2] - job.last_pos[2]).powi(2)).sqrt();
    job.last_pos = v.pos;
    job.still_ticks = if moved < 0.05 { job.still_ticks + 1 } else { 0 };
    move_keys(host, &mut state.miner, false, walk, job.still_ticks > 4);
    let _ = host.set_mapping_down("key.sprint", true);
    true
}

/// Ein trockenes Feld auf Fußhöhe (±1) 10–16 Blöcke von `from` weg, ohne Wasser und Lava daneben,
/// das in gerader Linie erreichbar ist; das nächste zum Spieler.
fn flee_target(h: &dyn Host, v: &View, from: [f64; 3]) -> Option<[i32; 3]> {
    let mut best: Option<([i32; 3], f64)> = None;
    for dx in -16..=16 {
        for dz in -16..=16 {
            for dy in [0, 1, -1] {
                let p = [v.feet[0] + dx, v.feet[1] + dy, v.feet[2] + dz];
                let c = [f64::from(p[0]) + 0.5, f64::from(p[1]), f64::from(p[2]) + 0.5];
                let d_from = ((c[0] - from[0]).powi(2) + (c[2] - from[2]).powi(2)).sqrt();
                if !(10.0..=16.0).contains(&d_from) {
                    continue;
                }
                let d_me = ((c[0] - v.pos[0]).powi(2) + (c[2] - v.pos[2]).powi(2)).sqrt();
                if best.is_some_and(|(_, b)| d_me >= b) {
                    continue;
                }
                // Weg vom Feind, nicht an ihm vorbei.
                let away = (c[0] - v.pos[0]) * (v.pos[0] - from[0]) + (c[2] - v.pos[2]) * (v.pos[2] - from[2]);
                if away < 0.0 {
                    continue;
                }
                if cell(h, v.level, add(p, [0, -1, 0])) != Cell::Solid
                    || cell(h, v.level, p) != Cell::Open
                    || cell(h, v.level, add(p, [0, 1, 0])) != Cell::Open
                    || FLAT.iter().chain([[0, 0, 0]].iter()).any(|d| wet(h, v.level, add(p, *d)) || wet(h, v.level, add(add(p, *d), [0, -1, 0])))
                    || lava_zone(h, v.level, p)
                {
                    continue;
                }
                if dy == 0 && !line_walkable(h, v.level, v.pos, p) {
                    continue;
                }
                best = Some((p, d_me));
            }
        }
    }
    best.map(|(p, _)| p)
}

// ------------------------------------------------------------------ Schlafen (Phantome)

/// Nach so vielen Tagen ohne Schlaf geht er ins Bett (ab drei kommen Phantome).
const REST_DAYS: i64 = 3;
/// So lange (Ticks) nahe am Bett darauf zielen, ohne es zu sehen, bevor er direkt danebengeht.
const BED_HIDDEN_TICKS: u32 = 20;
/// So lange (Ticks) liegt er im Bett; der Zähler ist schon beim Hinlegen zurückgesetzt.
const LIE_TICKS: u32 = 40;
/// So lange (Ticks) darf der Weg zum Bett dauern (3 Minuten).
const BED_TRIP_TICKS: u32 = 3_600;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sleep {
    /// Auf dem Weg zum Bett.
    Going([i32; 3]),
    /// Rechtsklick aufs Bett ist raus: liegt (oder es hat nicht geklappt).
    Lying { ticks: u32, bed: [i32; 3] },
}

/// Ist es Nacht (Betten gehen ab Tick 12542 bis 23459)?
pub fn night(day_time: i64) -> bool {
    (12_542..23_460).contains(&day_time.rem_euclid(24_000))
}

/// Ab der Dämmerung losgehen (schlafen geht erst ab 12542), damit er vor den Phantomen im Bett ist.
pub fn bed_time(day_time: i64) -> bool {
    (11_800..23_460).contains(&day_time.rem_euclid(24_000))
}

/// Braucht er Schlaf? Ohne gemerkten letzten Schlaf: ja (lieber einmal zu oft).
pub fn needs_rest(last_rest_day: Option<i64>, day: i64) -> bool {
    last_rest_day.is_none_or(|r| day - r >= REST_DAYS || day < r)
}

fn day_time(h: &dyn Host, level: LevelRef) -> Option<i64> {
    level.day_time(h)
}

fn last_rest(state: &State) -> Option<i64> {
    state.cfg.get_str(PATH_REST_DAY).and_then(|s| s.parse().ok())
}

/// Im Bett (ein Bildschirm ist offen, darum vor der Menü-Pause): liegen lassen, dann aufstehen.
/// `true`: kümmert sich gerade darum.
pub(super) fn bed_tick(host: &mut dyn ClientHost, state: &mut State) -> bool {
    let Some(job) = state.miner.paths.as_mut() else {
        return false;
    };
    let Some(Sleep::Lying { ticks, bed }) = job.sleep else {
        return false;
    };
    let ticks = ticks + 1;
    job.sleep = Some(Sleep::Lying { ticks, bed });
    let in_bed = !host.playing() && host.mod_screen().is_none();
    if ticks >= 30 && !in_bed && ticks < LIE_TICKS {
        // Kein Bett-Bildschirm: hat nicht geklappt (Monster in der Nähe, Bett belegt …).
        job.sleep = None;
        job.sleep_retry = state.miner.ticks.wrapping_add(1200);
        say(host, "Path Maker: couldn't lie down (monsters nearby or bed taken), trying again later".to_owned());
        return false;
    }
    if ticks >= LIE_TICKS {
        if in_bed {
            let _ = host.close_screen();
        }
        job.sleep = None;
        let client: &dyn ClientHost = &*host;
        let day = client
            .local_player()
            .and_then(|p| p.level(client))
            .and_then(|l| day_time(client, l))
            .map(|t| t.div_euclid(24_000));
        if let Some(day) = day {
            state.cfg.set(&*host, PATH_REST_DAY, day.to_string());
        }
        say(host, "Path Maker: slept, phantom counter reset, back to work".to_owned());
        return true;
    }
    in_bed
}

/// Der Inventarplatz eines Betts (Hotbar zuerst).
fn carried_bed_slot(client: &dyn ClientHost) -> Option<u32> {
    let h: &dyn Host = client;
    let slots = client.local_player()?.inventory_slots(h)?;
    slots.iter().filter(|(s, st)| *s <= 35 && st.item().id(h).unwrap_or("").ends_with("_bed")).map(|(s, _)| *s).min()
}

/// Das Bett aus dem Inventar vor sich hinstellen (Fußteil auf `spot`, Kopfteil in Blickrichtung
/// dahinter). Steht es, geht es mit dem normalen Schlafen weiter (`Sleep::Going`).
fn place_bed_step(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob) {
    let Some(mut bp) = job.bed_place.take() else {
        return;
    };
    let ticks = state.miner.ticks;
    let swap_back = |host: &mut dyn ClientHost, bp: &mut BedPlace| {
        if let Some(swap) = bp.swap.take() {
            let menu = host.local_player().and_then(|p| p.container_menu(&*host));
            let _ = menu.is_some_and(|m| m.click(host, std::slice::from_ref(&swap)));
        }
    };
    keys(host, &mut state.miner, false, false, false);
    let _ = host.set_mapping_down("key.sneak", false);
    if day_time(&*host, v.level).is_some_and(|t| !bed_time(t)) {
        swap_back(host, &mut bp);
        return;
    }
    // Steht es schon? (Fuß- oder Kopfteil am Stellplatz.)
    if let Some(spot) = bp.spot {
        let h: &dyn Host = &*host;
        let placed = std::iter::once(spot).chain(FLAT.iter().map(|d| add(spot, *d))).find(|p| block_id(h, v.level, *p).ends_with("_bed"));
        if let Some(bed) = placed.filter(|_| bp.ticks > 0) {
            swap_back(host, &mut bp);
            job.own_bed = Some(bed);
            job.own_bed_ticks = 0;
            job.sleep = Some(Sleep::Going(bed));
            job.sleep_since = ticks;
            return;
        }
    }
    bp.ticks += 1;
    if bp.ticks > 80 {
        if let Some(s) = bp.spot.take() {
            bp.tried.push(s);
        }
        bp.ticks = 0;
        if bp.tried.len() >= 8 {
            swap_back(host, &mut bp);
            job.sleep_retry = ticks.wrapping_add(2400);
            say(host, "Path Maker: no room to put my bed down here, trying again later".to_owned());
            return;
        }
    }
    // Stellplatz: daneben, Fuß- und Kopfteil frei (nicht im Wasser), fester Boden darunter.
    if bp.spot.is_none() {
        let h: &dyn Host = &*host;
        let free = |p: [i32; 3]| {
            cell(h, v.level, p) == Cell::Open
                && cell(h, v.level, add(p, [0, -1, 0])) == Cell::Solid
                && !wet(h, v.level, p)
                && !avoided(p)
                && !near_lava(h, v.level, p)
        };
        // Fußteil 1 bis 3 Felder geradeaus (dann zeigt der Blick genau in Bettrichtung), Kopfteil dahinter.
        // Zwischen ihm und dem Fußteil muss frei sein, sonst sieht er den Boden nicht.
        bp.spot = (1..=3)
            .flat_map(|k| FLAT.iter().map(move |d| (k, *d)))
            .map(|(k, d)| (k, d, add(v.feet, [d[0] * k, 0, d[2] * k])))
            .filter(|(k, d, _)| (1..*k).all(|i| cell(h, v.level, add(v.feet, [d[0] * i, 0, d[2] * i])) == Cell::Open))
            .map(|(_, d, foot)| (foot, add(foot, d)))
            .find(|(foot, head)| !bp.tried.contains(foot) && free(*foot) && cell(h, v.level, add(*foot, [0, 1, 0])) == Cell::Open && free(*head))
            .map(|(foot, _)| foot);
        if bp.spot.is_none() {
            bp.ticks = 81;
            bp.tried.push(v.feet);
            job.bed_place = Some(bp);
            return;
        }
    }
    let Some(spot) = bp.spot else {
        job.bed_place = Some(bp);
        return;
    };
    // Das Bett in die Hand (aus dem Inventar in einen Hotbar-Platz ohne Schaufel tauschen).
    let held_bed = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        crate::held_stack(client).is_some_and(|st| st.item().id(h).unwrap_or("").ends_with("_bed"))
    };
    if !held_bed {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        let Some(at) = carried_bed_slot(client) else {
            say(host, "Path Maker: my bed is gone from the inventory".to_owned());
            return;
        };
        let hot = if at <= 8 {
            at as u8
        } else {
            let slots = client.local_player().and_then(|p| p.inventory_slots(h)).unwrap_or_default();
            let shovel = |s: u32| slots.iter().any(|(i, st)| *i == s && st.item().id(h).unwrap_or("").ends_with("_shovel"));
            let free = (0..9u32).rev().find(|s| !shovel(*s)).unwrap_or(8) as u8;
            let swap = MenuClick::Swap { slot: at as usize, with: SwapWith::Hotbar(free) };
            let menu = client.local_player().and_then(|p| p.container_menu(h));
            if bp.swap.is_none() && menu.is_some_and(|m| m.click(host, std::slice::from_ref(&swap))) {
                bp.swap = Some(swap);
            }
            free
        };
        let _ = host.select_hotbar_slot(hot);
        job.bed_place = Some(bp);
        return;
    }
    // Auf die Oberseite des Bodens im Stellplatz schauen (Blick zeigt dann zum Kopfteil), Rechtsklick.
    let floor = add(spot, [0, -1, 0]);
    let aim = [f64::from(spot[0]) + 0.5, f64::from(spot[1]) + 0.02, f64::from(spot[2]) + 0.5];
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, aim), 30.0);
    if aimed
        && bp.ticks % 10 == 5
        && let Some(CrosshairTarget::Block { pos, hit, .. }) = host.crosshair_target()
        && [pos.x, pos.y, pos.z] == floor
        && hit.face == [0, 1, 0]
    {
        let _ = host.click_mapping("key.use");
    }
    job.bed_place = Some(bp);
}

/// Das eigene Bett abbauen (Linksklick halten) und dann kurz hinlaufen, um es aufzuheben.
fn pick_up_bed(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob) {
    let Some(bed) = job.own_bed else {
        return;
    };
    job.own_bed_ticks += 1;
    let _ = host.set_mapping_down("key.sneak", false);
    let h: &dyn Host = &*host;
    let standing = block_id(h, v.level, bed).ends_with("_bed");
    // Abbauen höchstens 10 s, danach 3 s zum Aufsammeln.
    if (standing && job.own_bed_ticks > 200) || job.own_bed_ticks > 260 {
        keys(host, &mut state.miner, false, false, false);
        job.own_bed = None;
        say(host, format!("Path Maker: couldn't pick my bed up again (at {} {} {})", bed[0], bed[1], bed[2]));
        return;
    }
    if standing {
        let point = [f64::from(bed[0]) + 0.5, f64::from(bed[1]) + 0.3, f64::from(bed[2]) + 0.5];
        let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 30.0);
        let on_bed = matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos, .. })
            if pos.y == bed[1] && (pos.x - bed[0]).abs() + (pos.z - bed[2]).abs() <= 1
                && block_id(&*host, v.level, [pos.x, pos.y, pos.z]).ends_with("_bed"));
        keys(host, &mut state.miner, aimed && on_bed, false, false);
        if !on_bed && dist(center(bed), v.eye) > 4.0 {
            // Zu weit weg: hinlaufen.
            let walk = walk_keys(v.rot[0], [f64::from(bed[0]) + 0.5 - v.pos[0], f64::from(bed[2]) + 0.5 - v.pos[2]]);
            move_keys(host, &mut state.miner, false, walk, false);
        }
        return;
    }
    if job.own_bed_ticks <= 200 {
        job.own_bed_ticks = 201;
    }
    // Abgebaut: auf den Platz laufen, damit er es aufsammelt, dann weiter.
    let to = [f64::from(bed[0]) + 0.5 - v.pos[0], f64::from(bed[2]) + 0.5 - v.pos[2]];
    if (to[0].abs() > 0.4 || to[1].abs() > 0.4) || job.own_bed_ticks < 220 {
        let walk = walk_keys(v.rot[0], to);
        move_keys(host, &mut state.miner, false, walk, false);
        return;
    }
    keys(host, &mut state.miner, false, false, false);
    job.own_bed = None;
    say(host, "Path Maker: packed my bed up again, back to work".to_owned());
}

/// Nachts nach drei Tagen ohne Schlaf: zum nächsten Bett und hinlegen. `true`: kümmert sich darum.
/// Ein Punkt auf dem Bett (Kopf- oder Fußteil), den ein Strahl von den Augen aus zuerst trifft,
/// in Reichweite; der dem Blick am nächsten.
fn bed_spot(host: &dyn ClientHost, v: &View, bed: [i32; 3]) -> Option<[f64; 3]> {
    let h: &dyn Host = host;
    let mut parts = vec![bed];
    for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
        let p = [bed[0] + dx, bed[1], bed[2] + dz];
        if block_id(h, v.level, p).ends_with("_bed") {
            parts.push(p);
        }
    }
    parts.iter().find_map(|p| visible_point(host, v, *p))
}

fn sleep_step(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut PathJob, path: &[[i32; 3]]) -> bool {
    let ticks = state.miner.ticks;
    if job.bed_place.is_some() {
        place_bed_step(host, state, v, job);
        return true;
    }
    // Ausgeschlafen (oder es ging nicht): das eigene Bett wieder abbauen und aufheben.
    if job.sleep.is_none() && job.own_bed.is_some() {
        pick_up_bed(host, state, v, job);
        return true;
    }
    if job.sleep.is_none() {
        if !state.cfg.get_bool(PATH_SLEEP, true) || ticks % 100 != 0 || ticks.wrapping_sub(job.sleep_retry) > u32::MAX / 2 {
            return false;
        }
        let Some(t) = day_time(&*host, v.level) else {
            return false;
        };
        if !bed_time(t) || !needs_rest(last_rest(state), (t + 1_000).div_euclid(24_000)) {
            return false;
        }
        // Ein Bett im Inventar: gleich hier hinstellen, darin schlafen und wieder mitnehmen.
        if carried_bed_slot(&*host).is_some() {
            say(host, format!("Path Maker: {REST_DAYS} days without sleep, putting my own bed down here"));
            job.bed_place = Some(BedPlace { spot: None, ticks: 0, tried: Vec::new(), swap: None });
            job.target = None;
            state.miner.search = None;
            state.miner.mode = Mode::Path { path: Vec::new() };
            return true;
        }
        // Ein gewähltes Bett: nur dieses (ein anderes setzt den Spawnpunkt um, und es gehört vielleicht
        // jemand anderem). Ist es zu weit weg zum Sehen (nicht geladen), trotzdem dorthin.
        let chosen = chosen_bed(state.cfg.get_str(PATH_BED)).filter(|b| {
            let id = block_id(&*host, v.level, *b);
            id.is_empty() || id.ends_with("_bed")
        });
        let picked = chosen_bed(state.cfg.get_str(PATH_BED));
        if picked.is_some() && chosen.is_none() {
            if !job.no_bed_said {
                job.no_bed_said = true;
                say(host, "Path Maker: the bed you picked (.path bed) is gone - not sleeping in another one".to_owned());
            }
            return false;
        }
        let Some(bed) = chosen.or_else(|| job.beds.iter().copied().min_by(|a, b| dist(center(*a), v.pos).total_cmp(&dist(center(*b), v.pos)))) else {
            if !job.no_bed_said {
                job.no_bed_said = true;
                say(host, "Path Maker: time to sleep (phantoms), but there's no bed in the area".to_owned());
            }
            return false;
        };
        say(host, format!("Path Maker: {REST_DAYS} days without sleep, going to bed at {} {} {}", bed[0], bed[1], bed[2]));
        job.sleep = Some(Sleep::Going(bed));
        job.sleep_since = ticks;
        job.target = None;
        state.miner.search = None;
        state.miner.mode = Mode::Path { path: Vec::new() };
        return true;
    }
    let Some(Sleep::Going(bed)) = job.sleep else {
        return true; // liegt (bed_tick)
    };
    // Nicht mehr Nacht (oder das Bett ist weg): lassen. Noch nicht geladen (weit weg) zählt als da.
    let bed_id = block_id(&*host, v.level, bed);
    let still_bed = bed_id.is_empty() || bed_id.ends_with("_bed");
    if !still_bed || day_time(&*host, v.level).is_some_and(|t| !bed_time(t)) {
        job.sleep = None;
        job.sleep_retry = ticks.wrapping_add(1200);
        return false;
    }
    // Kommt nicht hin (zu weit, versperrt): diese Nacht nicht mehr, weiterarbeiten.
    if ticks.wrapping_sub(job.sleep_since) > BED_TRIP_TICKS {
        job.sleep = None;
        job.sleep_retry = ticks.wrapping_add(12_000);
        state.miner.search = None;
        state.miner.mode = Mode::Path { path: Vec::new() };
        say(host, "Path Maker: couldn't get into bed in time, skipping sleep tonight".to_owned());
        return false;
    }
    // Ein fester Standplatz fürs gewählte Bett (`.path bed spot`): genau dorthin, dann klicken.
    let stand = chosen_bed(state.cfg.get_str(PATH_BED_SPOT))
        .filter(|_| chosen_bed(state.cfg.get_str(PATH_BED)) == Some(bed))
        .filter(|s| dist(center(*s), center(bed)) < 4.0);
    // Verdeckt (Wand, Tür davor): erst direkt neben das Bett, dann von dort klicken.
    let go_close = job.bed_hidden >= BED_HIDDEN_TICKS && stand.is_none();
    let beside = stand.map_or_else(|| Want::Side(bed).reached(v.feet), |s| v.feet == s);
    let close_enough = match stand {
        Some(s) => v.feet == s,
        None => dist(center(bed), v.eye) <= 3.5 && (!go_close || beside),
    };
    if close_enough {
        keys(host, &mut state.miner, false, false, false);
        // Noch Dämmerung: am Bett warten, bis man schlafen darf.
        if day_time(&*host, v.level).is_some_and(|t| !night(t)) {
            return true;
        }
        // Er steht in einer Türöffnung und die Tür ist zu: erst aufmachen (das Blatt steht sonst zwischen
        // ihm und dem Bett).
        if open_door(host, state, v, &[v.feet, add(v.feet, [0, 1, 0])]) {
            return true;
        }
        // Eine Stelle auf dem Bett, die man von hier wirklich trifft (Schild, Tür, Wand davor?).
        let spot = bed_spot(&*host, v, bed);
        if spot.is_none() {
            // Eine geschlossene Tür im Weg: aufmachen.
            let center_ray = [f64::from(bed[0]) + 0.5, f64::from(bed[1]) + 0.3, f64::from(bed[2]) + 0.5];
            let blocker = v.level.clip_old(&*host, v.eye, center_ray, ClipBlock::Outline, ClipFluid::None)
                .filter(|hit| !hit.miss)
                .map(|hit| hit.block)
                .filter(|b| closed_door(&*host, v.level, *b) && hand_door(&block_id(&*host, v.level, *b)));
            if let Some(door) = blocker
                && open_door(host, state, v, &[door])
            {
                return true;
            }
        }
        let point = spot.unwrap_or([f64::from(bed[0]) + 0.5, f64::from(bed[1]) + 0.4, f64::from(bed[2]) + 0.5]);
        let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 30.0);
        // Genau dieses Bett (Kopf- oder Fußteil), nicht etwa das untere eines Stockbetts.
        let on_bed = matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos, .. })
            if pos.y == bed[1] && (pos.x - bed[0]).abs() + (pos.z - bed[2]).abs() <= 1
                && block_id(&*host, v.level, [pos.x, pos.y, pos.z]).ends_with("_bed"));
        if aimed && on_bed {
            let _ = host.click_mapping("key.use");
            job.sleep = Some(Sleep::Lying { ticks: 0, bed });
            job.bed_hidden = 0;
        } else if aimed {
            job.bed_hidden += 1;
            if job.bed_hidden == BED_HIDDEN_TICKS {
                state.miner.search = None;
                state.miner.mode = Mode::Path { path: Vec::new() };
            } else if beside && job.bed_hidden > BED_HIDDEN_TICKS * 4 {
                say(host, "Path Maker: can't reach the bed from here, going on".to_owned());
                job.sleep = None;
                job.bed_hidden = 0;
                job.sleep_retry = ticks.wrapping_add(2400);
            }
        }
        return true;
    }
    // Hinlaufen (Wegsuche ohne Graben).
    if !path.is_empty() {
        let mut path = path.to_vec();
        if let Some(i) = path.iter().position(|c| *c == v.feet)
            && i > 0
        {
            path.drain(..i);
        }
        if glide(host, state, v, &mut path) || path.is_empty() {
            state.miner.mode = Mode::Path { path };
            return true;
        }
        state.miner.travel = true;
        let step = step_then(host, state, v, path[0], path.get(1).copied());
        state.miner.travel = false;
        match step {
            Step::Arrived => {
                path.remove(0);
                state.miner.mode = Mode::Path { path };
            }
            Step::Blocked(_) => {
                note_bad_step(v.feet, path[0]);
                state.miner.mode = Mode::Path { path: Vec::new() };
            }
            Step::Working => state.miner.mode = Mode::Path { path },
        }
        return true;
    }
    keys(host, &mut state.miner, false, false, false);
    match state.miner.search.take() {
        Some(mut s) => match s.step(&*host, v.level, SEARCH_PER_TICK * 4) {
            None => state.miner.search = Some(s),
            Some(Some(p)) if p.iter().any(|c| *c != v.feet) => state.miner.mode = Mode::Path { path: p },
            Some(_) => {
                say(host, "Path Maker: can't find a way to the bed, going on".to_owned());
                job.sleep = None;
                job.bed_hidden = 0;
                job.sleep_retry = ticks.wrapping_add(2400);
            }
        },
        None => {
            let radius = (bed[0] - v.feet[0]).abs().max((bed[2] - v.feet[2]).abs()) + 8;
            let want = match stand {
                Some(s) => Want::Home(s),
                None if go_close => Want::Side(bed),
                None => Want::Near { p: bed, r: 2 },
            };
            let mut s = Search::new(want, Goal::None, v.feet, v.feet, radius, false, false);
            // Weit weg: so nah heran wie die Suche kommt, dort weitersuchen.
            s.partial = dist(center(bed), v.pos) > 40.0;
            s.vband = (bed[1] - v.feet[1]).abs() + 4;
            s.limit = 20_000;
            s.min_y = job.min_y;
            state.miner.search = Some(s);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pearl_flies_further_when_thrown_higher_and_lands_on_top() {
        // Ebener Boden: Oberkante y = 64. Nach Süden (+z) geworfen.
        let ground = |p: [i32; 3]| p[1] <= 63;
        let eye = [0.5, 65.62, 0.5];
        let flat = pearl_flight(eye, 0.0, 0.0, &ground).expect("lands");
        let up = pearl_flight(eye, 0.0, -30.0, &ground).expect("lands");
        assert!(flat.1 && up.1, "from above");
        assert!(up.0[2] > flat.0[2] + 10.0, "{:?} vs {:?}", up.0, flat.0);
        assert!(flat.0[0].abs() < 0.6, "straight south");
        assert!((up.0[1] - 64.0).abs() < 0.3);
        // Eine Wand im Weg hält sie auf (seitlich, nicht von oben).
        let wall = |p: [i32; 3]| p[1] <= 63 || (p[2] == 5 && p[1] <= 80);
        let hit = pearl_flight(eye, 0.0, -10.0, &wall).expect("hits the wall");
        assert!(!hit.1 && hit.0[2] < 5.0);
    }

    #[test]
    fn digging_out_only_takes_natural_blocks_with_the_right_tool() {
        for id in ["minecraft:dirt", "minecraft:mycelium", "minecraft:stone", "minecraft:mushroom_stem", "minecraft:gravel"] {
            assert!(natural(id), "{id}");
        }
 for id in ["minecraft:diamond_ore", "minecraft:iron_ore", "minecraft:deepslate_gold_ore", "minecraft:oak_planks", "minecraft:glass", "minecraft:stone_bricks", "minecraft:cobblestone", "minecraft:spruce_door", "minecraft:beehive", "minecraft:chest", "minecraft:ancient_debris"] {
            assert!(!natural(id), "{id}");
        }
        assert_eq!(tool_kind("minecraft:stone"), "_pickaxe");
        assert_eq!(tool_kind("minecraft:deepslate_iron_ore"), "_pickaxe");
        assert_eq!(tool_kind("minecraft:red_mushroom_block"), "_axe");
        assert_eq!(tool_kind("minecraft:dirt"), "_shovel");
    }

    #[test]
    fn default_names_and_nights() {
        assert_eq!(default_name("minecraft:zombie"), "Zombie");
        assert_eq!(default_name("minecraft:cave_spider"), "Cave Spider");
        assert!(night(13_000) && night(23_000) && !night(12_000) && !night(1_000) && night(24_000 * 5 + 18_000));
        assert!(needs_rest(None, 10));
        assert_eq!(chosen_bed(Some("100 64 -20")), Some([100, 64, -20]));
        assert_eq!(chosen_bed(Some("")), None);
        assert!(avoid_zones(None).is_empty());
        assert_eq!(avoid_zones(Some("5 9 1 2; 0 0 3 3")), vec![[1, 2, 5, 9], [0, 0, 3, 3]]);
        assert!(avoid_zones(Some("")).is_empty());
        assert_eq!(chosen_bed(Some("1 2")), None);
        assert!(!needs_rest(Some(8), 10));
        assert!(needs_rest(Some(7), 10));
        assert!(needs_rest(Some(50), 10)); // anderer Server / Welt neu
    }

    #[test]
    fn lanes_snake_through_the_area_from_the_near_side() {
        let lanes = make_lanes([0, 0, 0], [10, 0, 9], [10, 0, 9], LANE);
        // Start an der nahen Ecke (x groß, z groß), dann hin und her.
        assert_eq!(lanes[0], [10, 6]);
        let first_row: Vec<_> = lanes.iter().take_while(|w| w[1] == 6).collect();
        assert!(first_row.windows(2).all(|w| w[0][0] > w[1][0]));
        let second: Vec<_> = lanes.iter().filter(|w| w[1] == 2).collect();
        assert!(second.windows(2).all(|w| w[0][0] < w[1][0]));
        assert!(lanes.iter().all(|w| (0..=10).contains(&w[0]) && (0..=9).contains(&w[1])));
    }

    #[test]
    fn work_near_follows_the_columns() {
        let mut job = PathJob::new([0, 0, 0], [20, 5, 20]);
        job.set_todo([[5, 1, 5], [5, 2, 5], [15, 1, 15]].into_iter().collect());
        assert!(job.work_near([7, 7], 3));
        assert!(!job.work_near([10, 10], 3));
        job.remove([5, 1, 5]);
        assert!(job.work_near([5, 5], 0));
        job.remove([5, 2, 5]);
        assert!(!job.work_near([5, 5], 0));
        job.fail([15, 1, 15]);
        job.fail([15, 1, 15]);
        assert!(job.skipped.contains(&[15, 1, 15]) && !job.work_near([15, 15], 0));
    }
}
