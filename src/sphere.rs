//! Spheres: Kugeln aus Linien, die nur du siehst, um dich herum oder um gesetzte Blöcke.
//!
//! - **Um dich:** wandert mit (z. B. der Bereich, in dem Monster spawnen: 24 bis 128 Blöcke).
//! - **Um Blöcke:** so viele du willst, gespeichert je Dimension (`spheres.list`). Setzen auf den
//!   Block, auf den du schaust (bis 64 Blöcke weit): Knopf im Menü oder `.sphere add`.
//! - Fertige Größen (Spawner, Monster, Conduit …) oder eine eigene.
//!
//! Chat: `.sphere add [r]`, `.sphere here [r]`, `.sphere remove`, `.sphere clear`, `.sphere list`.

use mod_api::*;

use crate::State;

pub const SPHERE_ON: &str = "spheres.enabled";
pub const SPHERE_ME: &str = "spheres.around_me";
pub const SPHERE_PRESET: &str = "spheres.preset";
pub const SPHERE_RADIUS: &str = "spheres.radius";
pub const SPHERE_COLOR: &str = "spheres.color";
pub const SPHERE_DETAIL: &str = "spheres.detail";
pub const SPHERE_WALLS: &str = "spheres.through_walls";
pub const SPHERE_LABELS: &str = "spheres.labels";
const SPHERE_LIST: &str = "spheres.list";

/// Fertige Größen: Name und Radien (Blöcke). „Custom“ nimmt den Schieberegler.
pub const PRESET_NAMES: [&str; 10] = [
    "Custom",
    "Mob spawning 24-128",
    "No mob spawns 24",
    "Mob despawn 128",
    "Random despawn 32",
    "Spawner active 16",
    "Spawner spawns 4",
    "Conduit max 96",
    "Beacon max 50",
    "Raid 96",
];
const PRESET_RADII: [&[f64]; 10] = [&[], &[24.0, 128.0], &[24.0], &[128.0], &[32.0], &[16.0], &[4.0], &[96.0], &[50.0], &[96.0]];

pub const COLOR_NAMES: [&str; 8] = ["Cyan", "Green", "Yellow", "Orange", "Red", "Pink", "Purple", "White"];
const COLORS: [u32; 8] = [0x55E8FF, 0x55FF77, 0xFFE050, 0xFFA040, 0xFF5555, 0xFF77CC, 0xC080FF, 0xFFFFFF];

/// Eine Kugel um einen Block.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub dim: String,
    pub pos: [i32; 3],
    pub radii: Vec<f64>,
    pub color: usize,
}

/// `spheres.list`: Einträge mit `;`, Felder mit `,`: `dim,x,y,z,farbe,r1 r2 …`.
pub fn parse_list(text: &str) -> Vec<Placed> {
    text.split(';')
        .filter_map(|e| {
            let f: Vec<&str> = e.split(',').collect();
            let [dim, x, y, z, c, radii] = f.as_slice() else {
                return None;
            };
            let radii: Vec<f64> = radii.split_whitespace().filter_map(|r| r.parse().ok()).filter(|r: &f64| *r > 0.0).collect();
            (!radii.is_empty()).then_some(())?;
            Some(Placed { dim: (*dim).to_owned(), pos: [x.parse().ok()?, y.parse().ok()?, z.parse().ok()?], radii, color: c.parse().unwrap_or(0) })
        })
        .collect()
}

pub fn list_text(list: &[Placed]) -> String {
    list.iter()
        .map(|p| {
            let r: Vec<String> = p.radii.iter().map(|r| format!("{r}")).collect();
            format!("{},{},{},{},{},{}", p.dim, p.pos[0], p.pos[1], p.pos[2], p.color, r.join(" "))
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn list(state: &State) -> Vec<Placed> {
    parse_list(state.cfg.get_str(SPHERE_LIST).unwrap_or(""))
}

fn save(host: &dyn Host, state: &mut State, list: &[Placed]) {
    state.cfg.set(host, SPHERE_LIST, list_text(list));
}

/// Die Radien, die gerade eingestellt sind.
pub fn radii(state: &State) -> Vec<f64> {
    let p = state.cfg.get_usize(SPHERE_PRESET, 0).min(PRESET_NAMES.len() - 1);
    if p == 0 {
        vec![state.cfg.get_f64(SPHERE_RADIUS, 24.0).clamp(1.0, 256.0)]
    } else {
        PRESET_RADII[p].to_vec()
    }
}

fn color(state: &State) -> usize {
    state.cfg.get_usize(SPHERE_COLOR, 0).min(COLORS.len() - 1)
}

fn dim(client: &dyn ClientHost) -> String {
    crate::miner::clear::current_dim(client).unwrap_or_default()
}

fn feet(client: &dyn ClientHost) -> Option<[i32; 3]> {
    client.local_player().and_then(|p| p.entity().block_position(client))
}

/// Eine Kugel setzen: um den Block, auf den du schaust (`here`: um deine Füße). Gibt die Meldung zurück.
pub fn add(host: &dyn ClientHost, state: &mut State, here: bool, radius: Option<f64>) -> String {
    let at = if here { feet(host) } else { crate::miner::clear::looked_at(host) };
    let Some(pos) = at else {
        return "Spheres: look at a block (up to 64 blocks away)".to_owned();
    };
    let radii = radius.map_or_else(|| radii(state), |r| vec![r.clamp(1.0, 256.0)]);
    let mut all = list(state);
    let text: Vec<String> = radii.iter().map(|r| format!("{r}")).collect();
    all.push(Placed { dim: dim(host), pos, radii, color: color(state) });
    save(host, state, &all);
    if !state.cfg.get_bool(SPHERE_ON, false) {
        state.cfg.set(host, SPHERE_ON, "true".to_owned());
    }
    format!("Spheres: radius {} at {} {} {}", text.join(" + "), pos[0], pos[1], pos[2])
}

/// Die Kugel, deren Mitte dir am nächsten ist (in dieser Dimension), entfernen.
pub fn remove_nearest(host: &dyn ClientHost, state: &mut State) -> String {
    let (Some(f), d) = (feet(host), dim(host)) else {
        return "Spheres: nothing to remove".to_owned();
    };
    let mut all = list(state);
    let near = all
        .iter()
        .enumerate()
        .filter(|(_, p)| p.dim == d)
        .min_by_key(|(_, p)| (0..3).map(|i| i64::from(p.pos[i] - f[i]).pow(2)).sum::<i64>())
        .map(|(i, _)| i);
    match near {
        Some(i) => {
            let p = all.remove(i);
            save(host, state, &all);
            format!("Spheres: removed the one at {} {} {}", p.pos[0], p.pos[1], p.pos[2])
        }
        None => "Spheres: no sphere in this dimension".to_owned(),
    }
}

pub fn clear(host: &dyn ClientHost, state: &mut State) -> String {
    let n = list(state).len();
    save(host, state, &[]);
    format!("Spheres: removed {n}")
}

/// Was neben den Knöpfen im Menü steht.
pub fn count_text(state: &State) -> String {
    format!("{} placed", list(state).len())
}

pub fn chat(host: &mut dyn ClientHost, state: &mut State, text: &str) -> bool {
    let Some(rest) = text.strip_prefix(".sphere").filter(|r| r.is_empty() || r.starts_with(' ')) else {
        return false;
    };
    let args: Vec<&str> = rest.split_whitespace().collect();
    let r = args.get(1).and_then(|a| a.parse::<f64>().ok());
    let line = match args.first().copied() {
        Some("add") => add(&*host, state, false, r),
        Some("here") => add(&*host, state, true, r),
        Some("remove") => remove_nearest(&*host, state),
        Some("clear") => clear(&*host, state),
        Some("list") => {
            let all = list(state);
            if all.is_empty() {
                "Spheres: none placed".to_owned()
            } else {
                let parts: Vec<String> = all
                    .iter()
                    .map(|p| format!("{} {} {} r{}", p.pos[0], p.pos[1], p.pos[2], p.radii.iter().map(|r| format!("{r}")).collect::<Vec<_>>().join("+")))
                    .collect();
                format!("Spheres: {}", parts.join(", "))
            }
        }
        _ => "Use: .sphere add [r] | .sphere here [r] | .sphere remove | .sphere clear | .sphere list".to_owned(),
    };
    let _ = host.chat_line(Text::literal(line));
    true
}

/// Die Linien einer Kugel: Breitenkreise und Längenkreise.
pub fn sphere_lines(c: [f64; 3], r: f64, detail: usize, argb: u32, depth: WorldDepth, out: &mut Vec<WorldLine>) {
    let (lats, lons) = [(6, 8), (10, 12), (16, 20)][detail.min(2)];
    // Feinere Kreise für große Kugeln (Kante höchstens ~2 Blöcke, 24 bis 128 Stücke).
    let seg = ((std::f64::consts::TAU * r / 2.0).ceil() as usize).clamp(24, 128);
    let point = |theta: f64, phi: f64| [c[0] + r * phi.sin() * theta.cos(), c[1] + r * phi.cos(), c[2] + r * phi.sin() * theta.sin()];
    for i in 1..lats {
        let phi = std::f64::consts::PI * i as f64 / lats as f64;
        for s in 0..seg {
            let a = std::f64::consts::TAU * s as f64 / seg as f64;
            let b = std::f64::consts::TAU * (s + 1) as f64 / seg as f64;
            out.push(WorldLine::new(point(a, phi), point(b, phi), argb, 1.5, depth));
        }
    }
    for j in 0..lons {
        let theta = std::f64::consts::PI * j as f64 / lons as f64 * 2.0;
        let half = seg / 2;
        for s in 0..half {
            let a = std::f64::consts::PI * s as f64 / half as f64;
            let b = std::f64::consts::PI * (s + 1) as f64 / half as f64;
            out.push(WorldLine::new(point(theta, a), point(theta, b), argb, 1.5, depth));
        }
    }
}

/// Alles, was diesen Frame gezeichnet wird: Linien und Beschriftungen (Punkt, Text).
pub fn frame(host: &dyn ClientHost, state: &State) -> (Vec<WorldLine>, Vec<([f64; 3], String)>) {
    let mut lines = Vec::new();
    let mut labels = Vec::new();
    if !state.cfg.get_bool(SPHERE_ON, false) {
        return (lines, labels);
    }
    let detail = state.cfg.get_usize(SPHERE_DETAIL, 1);
    let walls = state.cfg.get_bool(SPHERE_WALLS, true);
    let show_labels = state.cfg.get_bool(SPHERE_LABELS, true);
    let depth = if walls { WorldDepth::ThroughWalls } else { WorldDepth::Tested };
    let alpha = if walls { 0x90 } else { 0xD0 };
    let mut draw = |c: [f64; 3], radii: &[f64], color: usize| {
        for r in radii {
            let argb = (alpha << 24) | COLORS[color.min(COLORS.len() - 1)];
            sphere_lines(c, *r, detail, argb, depth, &mut lines);
            if show_labels {
                labels.push(([c[0], c[1] + r + 0.5, c[2]], format!("{r}")));
            }
        }
    };
    if state.cfg.get_bool(SPHERE_ME, true)
        && let Some(p) = host.local_player().and_then(|p| p.entity().position(host))
    {
        draw(p, &radii(state), color(state));
    }
    let here = dim(host);
    for s in list(state).iter().filter(|s| s.dim == here) {
        let c = [f64::from(s.pos[0]) + 0.5, f64::from(s.pos[1]) + 0.5, f64::from(s.pos[2]) + 0.5];
        draw(c, &s.radii, s.color);
    }
    (lines, labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_round_trips() {
        let all = vec![
            Placed { dim: "minecraft:overworld".into(), pos: [1, 64, -3], radii: vec![16.0], color: 2 },
            Placed { dim: "minecraft:the_nether".into(), pos: [0, 0, 0], radii: vec![24.0, 128.0], color: 0 },
        ];
        assert_eq!(parse_list(&list_text(&all)), all);
        assert!(parse_list("").is_empty());
        assert!(parse_list("broken").is_empty());
    }

    #[test]
    fn sphere_points_lie_on_the_radius() {
        let mut out = Vec::new();
        sphere_lines([0.5, 64.0, 0.5], 16.0, 1, 0xFFFF_FFFF, WorldDepth::Tested, &mut out);
        assert!(!out.is_empty());
        for l in out.iter().take(200) {
            let d = ((l.from[0] - 0.5).powi(2) + (l.from[1] - 64.0).powi(2) + (l.from[2] - 0.5).powi(2)).sqrt();
            assert!((d - 16.0).abs() < 1e-9);
        }
    }

    #[test]
    fn presets_and_names_line_up() {
        assert_eq!(PRESET_NAMES.len(), PRESET_RADII.len());
        assert_eq!(COLOR_NAMES.len(), COLORS.len());
    }
}
