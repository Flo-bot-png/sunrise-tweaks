//! Gemeinsame Teile von Raid Farmer, Pillar Farmer und Highway Builder: Inventar, Blöcke setzen,
//! Endermen nicht ansehen, Shulker-Kisten auf- und wieder abbauen.
//!
//! Alles über die normalen Tasten und das Inventar-Menü, wie ein Spieler es auch tut.

use super::*;

/// Ein Platz im eigenen Inventar (0–8 Hotbar, 9–35 Inventar, 36–39 Rüstung, 40 Zweithand).
pub struct Slot {
    pub slot: u32,
    pub id: String,
    pub count: u32,
    pub stack: ItemStack,
}

pub fn slots(client: &dyn ClientHost) -> Vec<Slot> {
    let h: &dyn Host = client;
    client
        .local_player()
        .and_then(|p| p.inventory_slots(h))
        .unwrap_or_default()
        .into_iter()
        .map(|(slot, stack)| Slot { slot, id: stack.item().id(h).unwrap_or("").to_owned(), count: stack.count(), stack })
        .filter(|s| !s.id.is_empty() && s.id != "minecraft:air" && s.count > 0)
        .collect()
}

/// Wie viele Stück im Inventar (Hotbar und Inventar, ohne Rüstung und Zweithand).
pub fn count(client: &dyn ClientHost, want: &dyn Fn(&str) -> bool) -> u32 {
    slots(client).iter().filter(|s| s.slot <= 35 && want(&s.id)).map(|s| s.count).sum()
}

/// Freie Plätze in Hotbar und Inventar.
pub fn free(client: &dyn ClientHost) -> usize {
    let used = slots(client).iter().filter(|s| s.slot <= 35).count();
    36usize.saturating_sub(used)
}

pub fn selected(client: &dyn ClientHost) -> Option<u8> {
    client.local_player().and_then(|p| p.selected_slot(client)).and_then(|s| u8::try_from(s).ok())
}

/// Ein Klick im eigenen Inventar-Menü (nur, wenn kein anderes Menü offen ist).
pub fn inv_click(host: &mut dyn ClientHost, c: MenuClick) -> bool {
    let menu = host.local_player().and_then(|p| p.container_menu(&*host));
    menu.is_some_and(|menu| menu.click(host, std::slice::from_ref(&c)))
}

/// Inventarplatz → Platz im Inventar-Menü (Hotbar 36–44, Rüstung 5–8, Zweithand 45).
pub fn menu_slot(slot: u32) -> usize {
    (match slot {
        0..=8 => 36 + slot,
        36..=39 => 44 - slot,
        40 => 45,
        s => s,
    }) as usize
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Hold {
    /// Liegt in der Hand.
    Held,
    /// Gerade in die Hotbar getauscht oder gewählt: kurz warten.
    Wait,
    /// Nicht da.
    Missing,
}

/// Wohin ein Stapel aus dem Inventar in die Hotbar kommt: ein freier Platz, sonst einer ohne
/// Werkzeug, Waffe, Essen, Totem oder Flaschen.
fn spare_hotbar(client: &dyn ClientHost, keep: &dyn Fn(&str) -> bool) -> u8 {
    let all = slots(client);
    if let Some(free) = (0..9u32).find(|s| !all.iter().any(|x| x.slot == *s)) {
        return free as u8;
    }
    let important = |id: &str| {
        keep(id)
            || ["_pickaxe", "_sword", "_axe", "_shovel"].iter().any(|e| id.ends_with(e))
            || id == "minecraft:totem_of_undying"
            || id == "minecraft:experience_bottle"
            || id == "minecraft:ominous_bottle"
            || id.ends_with("shulker_box")
    };
    (0..9u32)
        .rev()
        .find(|s| all.iter().find(|x| x.slot == *s).is_none_or(|x| !important(&x.id)))
        .unwrap_or(8) as u8
}

/// Etwas Passendes in die Hand nehmen (aus der Hotbar, sonst aus dem Inventar herübertauschen).
pub fn hold(host: &mut dyn ClientHost, want: &dyn Fn(&str) -> bool) -> Hold {
    let all = slots(&*host);
    let current = selected(&*host);
    if let Some(cur) = current
        && all.iter().any(|s| s.slot == u32::from(cur) && want(&s.id))
    {
        return Hold::Held;
    }
    if let Some(s) = all.iter().find(|s| s.slot <= 8 && want(&s.id)) {
        let _ = host.select_hotbar_slot(s.slot as u8);
        return Hold::Wait;
    }
    let Some(from) = all.iter().filter(|s| (9..=35).contains(&s.slot) && want(&s.id)).max_by_key(|s| s.count).map(|s| s.slot) else {
        return Hold::Missing;
    };
    let to = spare_hotbar(&*host, want);
    inv_click(host, MenuClick::Swap { slot: from as usize, with: SwapWith::Hotbar(to) });
    let _ = host.select_hotbar_slot(to);
    Hold::Wait
}

/// Genau diesen Inventarplatz in die Hand nehmen.
pub fn hold_slot(host: &mut dyn ClientHost, slot: u32) -> Hold {
    if slot <= 8 {
        if selected(&*host) == Some(slot as u8) {
            return Hold::Held;
        }
        let _ = host.select_hotbar_slot(slot as u8);
        return Hold::Wait;
    }
    let to = spare_hotbar(&*host, &|_| false);
    inv_click(host, MenuClick::Swap { slot: slot as usize, with: SwapWith::Hotbar(to) });
    let _ = host.select_hotbar_slot(to);
    Hold::Wait
}

/// Irgendwo im Tag ein Text oder Schlüssel `key` (Verzauberungen haben öfter ihre Form geändert).
pub fn tag_mentions(tag: &Tag, key: &str) -> bool {
    match tag {
        Tag::Compound(c) => c.iter().any(|(k, v)| k.to_string_lossy() == key || tag_mentions(v, key)),
        Tag::List(items) => items.iter().any(|v| tag_mentions(v, key)),
        Tag::String(s) => s.to_string_lossy() == key,
        _ => false,
    }
}

pub fn has_enchant(host: &dyn Host, stack: &ItemStack, ench: &str) -> bool {
    crate::component(host, stack, "minecraft:enchantments").is_some_and(|t| tag_mentions(&t, ench))
}

/// Was in einer Shulker-Kiste liegt (Item, Anzahl je Stapel), aus ihrem `minecraft:container`.
pub fn shulker_items(host: &dyn Host, stack: &ItemStack) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    if let Some(tag) = crate::component(host, stack, "minecraft:container") {
        collect_items(&tag, &mut out);
    }
    out
}

fn collect_items(tag: &Tag, out: &mut Vec<(String, u32)>) {
    match tag {
        Tag::Compound(c) => {
            let id = c.iter().find(|(k, _)| k.to_string_lossy() == "id").and_then(|(_, v)| match v {
                Tag::String(s) => Some(s.to_string_lossy().to_string()),
                _ => None,
            });
            if let Some(id) = id {
                let count = c
                    .iter()
                    .find(|(k, _)| k.to_string_lossy() == "count")
                    .and_then(|(_, v)| match v {
                        Tag::Int(n) => Some((*n).max(0) as u32),
                        Tag::Byte(n) => Some((*n).max(0) as u32),
                        Tag::Short(n) => Some((*n).max(0) as u32),
                        _ => None,
                    })
                    .unwrap_or(1);
                out.push((id, count));
                return;
            }
            for (_, v) in c.iter() {
                collect_items(v, out);
            }
        }
        Tag::List(items) => items.iter().for_each(|v| collect_items(v, out)),
        _ => {}
    }
}

pub fn is_shulker(id: &str) -> bool {
    id.ends_with("shulker_box")
}

// ------------------------------------------------------------------ Blöcke setzen

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Place {
    /// Steht schon.
    Done,
    /// Zielt oder hat gerade geklickt.
    Busy,
    /// Von hier nicht zu setzen (kein Nachbar in Reichweite, man steht selbst drin).
    Unreachable,
}

/// Steht der eigene Körper in Feld `c`?
pub fn body_in(v: &View, c: [i32; 3]) -> bool {
    let (x0, x1) = (v.pos[0] - 0.3, v.pos[0] + 0.3);
    let (y0, y1) = (v.pos[1], v.pos[1] + 1.8);
    let (z0, z1) = (v.pos[2] - 0.3, v.pos[2] + 0.3);
    let (cx, cy, cz) = (f64::from(c[0]), f64::from(c[1]), f64::from(c[2]));
    x1 > cx && x0 < cx + 1.0 && y1 > cy && y0 < cy + 1.0 && z1 > cz && z0 < cz + 1.0
}

/// Die Seiten, an die man einen Block für `t` setzen kann: ein fester Nachbar und seine Seite,
/// die zu `t` zeigt, mit dem Punkt in der Mitte dieser Seite. Ohne Kisten und andere Blöcke, die
/// selbst etwas tun, wenn man sie anklickt.
fn faces_for(h: &dyn Host, v: &View, t: [i32; 3]) -> Vec<([i32; 3], [i32; 3], [f64; 3])> {
    let mut out = Vec::new();
    for d in SIDES {
        let n = [t[0] - d[0], t[1] - d[1], t[2] - d[2]];
        if cell(h, v.level, n) != Cell::Solid || crate::usable_block(&block_id(h, v.level, n)) {
            continue;
        }
        let c = center(n);
        let mid = [c[0] + f64::from(d[0]) * 0.5, c[1] + f64::from(d[1]) * 0.5, c[2] + f64::from(d[2]) * 0.5];
        if dist(mid, v.eye) > 4.4 {
            continue;
        }
        // Ein Punkt der Seite, den man von hier wirklich sieht (der Strahl trifft genau dort auf).
        let offs = [0.0, 0.3, -0.3];
        let visible = offs.iter().flat_map(|a| offs.iter().map(move |b| (*a, *b))).find_map(|(a, b)| {
            let mut q = mid;
            let (u, w) = match d {
                [_, 0, 0] => (1, 2),
                [0, _, 0] => (0, 2),
                _ => (0, 1),
            };
            q[u] += a;
            q[w] += b;
            let far = [v.eye[0] + (q[0] - v.eye[0]) * 1.2, v.eye[1] + (q[1] - v.eye[1]) * 1.2, v.eye[2] + (q[2] - v.eye[2]) * 1.2];
            let hit = v.level.clip_old(h, v.eye, far, ClipBlock::Outline, ClipFluid::None)?;
            (!hit.miss && hit.block == n && dist(hit.location, q) < 0.05).then_some(q)
        });
        let Some(point) = visible else {
            continue;
        };
        out.push((n, d, point));
    }
    out
}

/// Einen Block (der gerade in der Hand liegt) nach `t` setzen: auf die passende Seite eines
/// Nachbarn schauen und mit gedrückter Schleichtaste rechtsklicken. `wait` zählt die Ticks bis
/// zum nächsten Versuch herunter.
pub fn place(host: &mut dyn ClientHost, state: &mut State, v: &View, t: [i32; 3], wait: &mut u32) -> Place {
    let h: &dyn Host = &*host;
    if cell(h, v.level, t) == Cell::Solid {
        let _ = host.set_mapping_down("key.sneak", false);
        return Place::Done;
    }
    if body_in(v, t) {
        return Place::Unreachable;
    }
    let mut faces = faces_for(h, v, t);
    if faces.is_empty() {
        return Place::Unreachable;
    }
    // Die Seite, auf die man am wenigsten den Kopf drehen muss.
    let look = crate::look_dir(v.rot[0], v.rot[1]);
    faces.sort_by(|a, b| {
        let off = |p: [f64; 3]| {
            let d = dist(p, v.eye).max(0.01);
            1.0 - ((p[0] - v.eye[0]) * look[0] + (p[1] - v.eye[1]) * look[1] + (p[2] - v.eye[2]) * look[2]) / d
        };
        off(a.2).total_cmp(&off(b.2))
    });
    let (n, d, point) = faces[0];
    keys(host, &mut state.miner, false, false, false);
    let _ = host.set_mapping_down("key.sneak", true);
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 30.0);
    if *wait > 0 {
        *wait -= 1;
        return Place::Busy;
    }
    let on_face = matches!(
        host.crosshair_target(),
        Some(CrosshairTarget::Block { pos, hit, .. }) if [pos.x, pos.y, pos.z] == n && hit.face == d
    );
    if aimed && on_face {
        let _ = host.click_mapping("key.use");
        *wait = 4;
    } else if aimed {
        // Schaut hin, trifft aber etwas anderes (ein Wesen, eine andere Kante): ein anderer Punkt der Seite.
        let any = faces.iter().skip(1).find(|f| {
            matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos, hit, .. }) if [pos.x, pos.y, pos.z] == f.0 && hit.face == f.1)
        });
        if any.is_some() {
            let _ = host.click_mapping("key.use");
            *wait = 4;
        }
    }
    Place::Busy
}

/// Einen Block nach `t` setzen, der auf der Oberseite des Bodens darunter stehen soll (Shulker,
/// Endertruhe): auf die Oberseite von `t - 1` schauen und rechtsklicken.
pub fn place_on_floor(host: &mut dyn ClientHost, state: &mut State, v: &View, t: [i32; 3], wait: &mut u32) -> Place {
    let h: &dyn Host = &*host;
    if cell(h, v.level, t) == Cell::Solid {
        let _ = host.set_mapping_down("key.sneak", false);
        return Place::Done;
    }
    let floor = add(t, [0, -1, 0]);
    if cell(h, v.level, floor) != Cell::Solid || body_in(v, t) {
        return Place::Unreachable;
    }
    let point = [f64::from(t[0]) + 0.5, f64::from(t[1]) + 0.02, f64::from(t[2]) + 0.5];
    if dist(point, v.eye) > 4.4 {
        return Place::Unreachable;
    }
    keys(host, &mut state.miner, false, false, false);
    let _ = host.set_mapping_down("key.sneak", true);
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 30.0);
    if *wait > 0 {
        *wait -= 1;
        return Place::Busy;
    }
    let on_top = matches!(
        host.crosshair_target(),
        Some(CrosshairTarget::Block { pos, hit, .. }) if [pos.x, pos.y, pos.z] == floor && hit.face == [0, 1, 0]
    );
    if aimed && on_top {
        let _ = host.click_mapping("key.use");
        *wait = 6;
    }
    Place::Busy
}

/// Einen Block abbauen, auf den man sieht (Ziel muss in Reichweite sein). `false`: kein Punkt
/// des Blocks ist von hier zu treffen.
pub fn mine(host: &mut dyn ClientHost, state: &mut State, v: &View, b: [i32; 3]) -> bool {
    let _ = host.set_mapping_down("key.sneak", false);
    let point = {
        let h: &dyn Host = &*host;
        visible_point(&*host, v, b).or_else(|| face_point(h, v.level, b, v.eye))
    };
    let Some(point) = point else {
        return false;
    };
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 30.0);
    let on_it = matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos, .. }) if [pos.x, pos.y, pos.z] == b);
    keys(host, &mut state.miner, aimed && on_it, false, false);
    true
}

/// Säule: springen und im Sprung einen Block (aus der Hand) unter sich setzen, bis man in `to`
/// steht. `true`: steht oben.
pub fn tower(host: &mut dyn ClientHost, state: &mut State, v: &View, to: [i32; 3]) -> bool {
    let below = add(to, [0, -1, 0]);
    let placed = {
        let h: &dyn Host = &*host;
        cell(h, v.level, below) == Cell::Solid
    };
    if v.feet == to && placed {
        keys(host, &mut state.miner, false, false, false);
        return true;
    }
    let _ = host.set_mapping_down("key.sneak", false);
    let aimed = look_at_speed(host, state, v.rot, [v.rot[0], 90.0], 30.0);
    let high = v.pos[1] - f64::from(below[1]) > 0.95;
    if aimed && high && !placed {
        let _ = host.click_mapping("key.use");
    }
    // Mittig bleiben, sonst landet er neben der Säule.
    let off = [f64::from(to[0]) + 0.5 - v.pos[0], f64::from(to[2]) + 0.5 - v.pos[2]];
    let walk = if off[0].abs() + off[1].abs() > 0.25 { walk_keys(v.rot[0], off) } else { [false; 4] };
    move_keys(host, &mut state.miner, false, walk, aimed && !placed);
    false
}

// ------------------------------------------------------------------ Endermen

/// Die Augen aller Endermen in 64 Blöcken.
pub fn endermen(h: &dyn Host, v: &View, tick: u32) -> Vec<[f64; 3]> {
    // Einmal pro Tick rechnen (Pillar Farmer fragt mehrmals).
    if let Some(men) = SEEN.with(|c| c.borrow().as_ref().filter(|(t, eye, _)| *t == tick && *eye == v.eye).map(|(_, _, m)| m.clone())) {
        return men;
    }
    let r = 64.0;
    let min = [v.pos[0] - r, v.pos[1] - r, v.pos[2] - r];
    let max = [v.pos[0] + r, v.pos[1] + r, v.pos[2] + r];
    let men: Vec<[f64; 3]> = v
        .level
        .entities_in(h, min, max)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| crate::compat::entity_id(h, *e).as_deref() == Some("minecraft:enderman"))
        .filter_map(|e| e.position(h).map(|p| [p[0], p[1] + 2.55, p[2]]))
        // Nur, wer ihn sehen kann: das Spiel macht einen Enderman nur bei freier Sicht wütend.
        // Wer hinter der Säule oder dem Gelände steht, zählt nicht (vorher wartete Pillar Farmer
        // deswegen oft minutenlang).
        .filter(|m| !hidden(h, v.level, v.eye, *m))
        .collect();
    SEEN.with(|c| *c.borrow_mut() = Some((tick, v.eye, men.clone())));
    men
}

thread_local! {
    /// Die sichtbaren Endermen dieses Ticks (Tick, Augen, Liste).
    static SEEN: std::cell::RefCell<Option<(u32, [f64; 3], Vec<[f64; 3]>)>> = const { std::cell::RefCell::new(None) };
}

/// Sicher verdeckt: drei leicht versetzte Strahlen zu seinen Augen enden alle an einem festen
/// Block. (Lieber einmal zu viel als sichtbar zählen als einmal zu wenig.)
fn hidden(h: &dyn Host, level: LevelRef, eye: [f64; 3], m: [f64; 3]) -> bool {
    [0.0, 0.35, -0.35].iter().all(|dy| ray_blocked(h, level, eye, [m[0], m[1] + dy, m[2]]))
}

/// Liegt zwischen `a` und `b` ein fester Block? Nicht geladene Felder halten nichts auf.
pub fn ray_blocked(h: &dyn Host, level: LevelRef, a: [f64; 3], b: [f64; 3]) -> bool {
    ray_hits(a, b, |c| cell(h, level, c) == Cell::Solid)
}

/// Geht den Strahl von `a` nach `b` Feld für Feld ab (jedes Feld, das er berührt, ohne das Start-
/// und das Zielfeld) und meldet, ob `solid` für eines davon zutrifft.
fn ray_hits(a: [f64; 3], b: [f64; 3], mut solid: impl FnMut([i32; 3]) -> bool) -> bool {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let mut c = [a[0].floor() as i32, a[1].floor() as i32, a[2].floor() as i32];
    let end = [b[0].floor() as i32, b[1].floor() as i32, b[2].floor() as i32];
    let mut step = [0i32; 3];
    let mut t_max = [f64::INFINITY; 3];
    let mut t_delta = [f64::INFINITY; 3];
    for i in 0..3 {
        if d[i] > 0.0 {
            step[i] = 1;
            t_max[i] = (f64::from(c[i]) + 1.0 - a[i]) / d[i];
            t_delta[i] = 1.0 / d[i];
        } else if d[i] < 0.0 {
            step[i] = -1;
            t_max[i] = (a[i] - f64::from(c[i])) / -d[i];
            t_delta[i] = 1.0 / -d[i];
        }
    }
    for _ in 0..512 {
        if c == end {
            return false;
        }
        let axis = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            0
        } else if t_max[1] <= t_max[2] {
            1
        } else {
            2
        };
        if t_max[axis] > 1.0 {
            return false;
        }
        c[axis] += step[axis];
        t_max[axis] += t_delta[axis];
        if c != end && solid(c) {
            return true;
        }
    }
    false
}

/// Würde ein Blick in Richtung `dir` (Länge 1) einen Enderman „anstarren“? Das Spiel prüft
/// `dot > 1 - 0.025 / Abstand`; hier mit gut fünffachem Rand.
pub fn stares(eye: [f64; 3], dir: [f64; 3], men: &[[f64; 3]]) -> bool {
    men.iter().any(|m| {
        let d = [m[0] - eye[0], m[1] - eye[1], m[2] - eye[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.5);
        let dot = (d[0] * dir[0] + d[1] * dir[1] + d[2] * dir[2]) / len;
        dot > 1.0 - 0.14 / len
    })
}

/// Schaut man gerade einen Enderman an: den Blick nach unten (sonst zur Seite) drehen, bis
/// keiner mehr im Blick ist. Ändert nur die Neigung, das Laufen (nach Gier) bleibt gleich.
pub fn look_away(host: &mut dyn ClientHost, eye: [f64; 3], men: &[[f64; 3]]) {
    if men.is_empty() {
        return;
    }
    let Some([yaw, pitch]) = host.local_player().and_then(|p| p.entity().rotation(&*host)) else {
        return;
    };
    if !stares(eye, crate::look_dir(yaw, pitch), men) {
        return;
    }
    for dp in [12.0f32, 24.0, 36.0, 50.0, 70.0, -15.0, -30.0] {
        let p = (pitch + dp).clamp(-90.0, 90.0);
        if !stares(eye, crate::look_dir(yaw, p), men) {
            let _ = host.set_local_rotation(yaw, p);
            return;
        }
    }
    let _ = host.set_local_rotation(yaw + 40.0, 60.0);
}

// ------------------------------------------------------------------ Shulker-Kisten

/// Was mit der Shulker-Kiste geschehen soll.
#[derive(Clone, Copy)]
pub enum Goal {
    /// Alles Passende aus dem Inventar hinein.
    Deposit(fn(&str) -> bool),
    /// Passendes heraus, bis nur noch `keep_free` Plätze im Inventar frei sind.
    Withdraw(fn(&str) -> bool, usize),
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Phase {
    Hold,
    Place,
    Open,
    Menu,
    Break,
    PickUp,
}

pub struct Stash {
    pub goal: Goal,
    pub phase: Phase,
    /// Der Inventarplatz der gewählten Kiste (beim Start).
    pub slot: u32,
    /// Wo sie steht (oder stehen soll).
    pub spot: [i32; 3],
    pub moved: u32,
    ticks: u32,
    wait: u32,
    boxes_before: u32,
    clicks: u32,
    /// Wie viele der gesuchten Items beim Öffnen in der Kiste lagen (daraus `moved`).
    start_inside: Option<u32>,
}

pub enum Flow {
    Busy,
    /// Fertig: so viele Stück umgeräumt.
    Done(u32),
    Fail(String),
}

/// Eine Kiste, die für das Ziel taugt: zum Einlagern eine mit freien Plätzen, zum Herausholen
/// eine mit Passendem darin. Der Inventarplatz.
pub fn pick_box(client: &dyn ClientHost, goal: Goal) -> Option<u32> {
    let h: &dyn Host = client;
    let all = slots(client);
    let boxes = all.iter().filter(|s| s.slot <= 35 && is_shulker(&s.id) && s.count == 1);
    match goal {
        Goal::Deposit(want) => boxes
            .filter(|s| {
                let items = shulker_items(h, &s.stack);
                items.len() < 27 || items.iter().any(|(id, n)| want(id) && *n < 64)
            })
            .min_by_key(|s| shulker_items(h, &s.stack).len())
            .map(|s| s.slot),
        Goal::Withdraw(want, _) => boxes
            .filter(|s| shulker_items(h, &s.stack).iter().any(|(id, _)| want(id)))
            .max_by_key(|s| shulker_items(h, &s.stack).iter().filter(|(id, _)| want(id)).map(|(_, n)| n).sum::<u32>())
            .map(|s| s.slot),
    }
}

/// Ein freier Platz neben den Füßen für die Kiste: frei, Boden darunter, Platz darüber zum Öffnen,
/// keine Lava daneben. `avoid`: Felder, die frei bleiben sollen (der eigene Weg).
pub fn box_spot(h: &dyn Host, v: &View, avoid: &dyn Fn([i32; 3]) -> bool) -> Option<[i32; 3]> {
    let mut dirs: Vec<[i32; 3]> = FLAT.to_vec();
    dirs.extend([[1, 0, 1], [1, 0, -1], [-1, 0, 1], [-1, 0, -1]]);
    dirs.into_iter().map(|d| add(v.feet, d)).find(|c| {
        !avoid(*c)
            && cell(h, v.level, *c) == Cell::Open
            && cell(h, v.level, add(*c, [0, 1, 0])) == Cell::Open
            && cell(h, v.level, add(*c, [0, -1, 0])) == Cell::Solid
            && !near_lava(h, v.level, *c)
    })
}

impl Stash {
    pub fn new(goal: Goal, slot: u32, spot: [i32; 3]) -> Self {
        Stash { goal, phase: Phase::Hold, slot, spot, moved: 0, ticks: 0, wait: 0, boxes_before: 0, clicks: 0, start_inside: None }
    }

    /// Steht die Kiste offen (das Menü ist da)? Dann läuft der Rest über `menu`.
    pub fn in_menu(&self) -> bool {
        matches!(self.phase, Phase::Open | Phase::Menu)
    }

    /// Ein Schritt in der Welt (nicht im Menü).
    pub fn tick(&mut self, host: &mut dyn ClientHost, state: &mut State, v: &View) -> Flow {
        self.ticks += 1;
        if self.ticks > 1200 {
            return Flow::Fail("the shulker box took too long".to_owned());
        }
        let h: &dyn Host = &*host;
        let here = block_id(h, v.level, self.spot);
        match self.phase {
            Phase::Hold => {
                self.boxes_before = count(&*host, &is_shulker);
                match hold_slot(host, self.slot) {
                    Hold::Held => {
                        self.phase = Phase::Place;
                        self.wait = 3;
                    }
                    Hold::Wait => {
                        // Getauscht: jetzt liegt sie in der Hand (der gewählte Platz).
                        if let Some(s) = selected(&*host) {
                            self.slot = u32::from(s);
                        }
                        self.wait = 4;
                    }
                    Hold::Missing => return Flow::Fail("the shulker box is gone".to_owned()),
                }
                Flow::Busy
            }
            Phase::Place => {
                if is_shulker(&here) {
                    let _ = host.set_mapping_down("key.sneak", false);
                    self.phase = Phase::Open;
                    self.ticks = self.ticks.min(600);
                    self.wait = 6;
                    return Flow::Busy;
                }
                let held_box = crate::held_stack(&*host).is_some_and(|s| is_shulker(s.item().id(&*host).unwrap_or("")));
                if !held_box {
                    self.phase = Phase::Hold;
                    return Flow::Busy;
                }
                match place_on_floor(host, state, v, self.spot, &mut self.wait) {
                    Place::Unreachable => Flow::Fail("no room for the shulker box".to_owned()),
                    _ => Flow::Busy,
                }
            }
            Phase::Open => {
                if !is_shulker(&here) {
                    return Flow::Fail("the shulker box is gone".to_owned());
                }
                let _ = host.set_mapping_down("key.sneak", false);
                keys(host, &mut state.miner, false, false, false);
                let point = [f64::from(self.spot[0]) + 0.5, f64::from(self.spot[1]) + 0.6, f64::from(self.spot[2]) + 0.5];
                let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 30.0);
                if self.wait > 0 {
                    self.wait -= 1;
                    return Flow::Busy;
                }
                let on_it = matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos, .. }) if [pos.x, pos.y, pos.z] == self.spot);
                if aimed && on_it {
                    let _ = host.click_mapping("key.use");
                    self.wait = 20;
                }
                Flow::Busy
            }
            Phase::Menu => {
                // Das Menü ist zu (wir sind wieder in der Welt): abbauen.
                self.phase = Phase::Break;
                self.wait = 4;
                Flow::Busy
            }
            Phase::Break => {
                if self.wait > 0 {
                    self.wait -= 1;
                    return Flow::Busy;
                }
                if !is_shulker(&here) {
                    // Sofort loslassen, sonst trifft der nächste Schlag den Boden darunter.
                    keys(host, &mut state.miner, false, false, false);
                    self.phase = Phase::PickUp;
                    self.ticks = self.ticks.min(1000);
                    self.wait = 0;
                    return Flow::Busy;
                }
                // Mit der Spitzhacke geht es schneller (Auto Tool wählt sie sonst ohnehin).
                let _ = hold(host, &|id| id.ends_with("_pickaxe"));
                if !mine(host, state, v, self.spot) {
                    return Flow::Fail("can't reach the shulker box to break it".to_owned());
                }
                Flow::Busy
            }
            Phase::PickUp => {
                self.wait += 1;
                keys(host, &mut state.miner, false, false, false);
                if count(&*host, &is_shulker) >= self.boxes_before {
                    return Flow::Done(self.moved);
                }
                if self.wait > 30 {
                    // Liegt neben uns: einmal hinlaufen.
                    match step(host, state, v, self.spot) {
                        Step::Arrived | Step::Blocked(_) if self.wait > 120 => {
                            return Flow::Fail("couldn't pick the shulker box up again".to_owned());
                        }
                        _ => {}
                    }
                }
                Flow::Busy
            }
        }
    }

    /// Im offenen Kisten-Menü: ein Klick alle paar Ticks, dann zu.
    pub fn menu(&mut self, host: &mut dyn ClientHost) {
        self.ticks += 1;
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        let Some(menu) = client.local_player().and_then(|p| p.container_menu(h)) else {
            return;
        };
        let kinds = menu.slot_kinds(client).unwrap_or_default();
        let storage: Vec<usize> = (0..kinds.len()).filter(|i| kinds[*i] == MenuSlotKind::Storage).collect();
        if storage.len() != 27 {
            // Noch nicht die Kiste.
            if self.ticks > 1100 {
                let _ = host.close_screen();
                self.phase = Phase::Menu;
            }
            return;
        }
        if self.phase == Phase::Open {
            self.phase = Phase::Menu;
            self.wait = 6;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        let read = |i: usize| menu.slot(h, i).flatten().map(|s| (s.item().id(h).unwrap_or("").to_owned(), s.count()));
        let player: Vec<(usize, Option<(String, u32)>)> = kinds
            .iter()
            .enumerate()
            .filter(|(_, k)| matches!(k, MenuSlotKind::Player(p) if *p <= 35))
            .map(|(i, _)| (i, read(i)))
            .collect();
        let inside: Vec<(usize, Option<(String, u32)>)> = storage.iter().map(|i| (*i, read(*i))).collect();
        // Umgeräumt: was sich in der Kiste wirklich geändert hat. (Vorher zählte jeder Klick den
        // ganzen Stapel, auch wenn nur ein Teil hineinpasste: „1752 stored“ bei 1728 Platz.)
        let wanted = match self.goal {
            Goal::Deposit(want) | Goal::Withdraw(want, _) => want,
        };
        let now: u32 = inside.iter().filter_map(|(_, s)| s.as_ref()).filter(|(id, _)| wanted(id)).map(|(_, n)| *n).sum();
        self.moved = now.abs_diff(*self.start_inside.get_or_insert(now));
        let click = match self.goal {
            Goal::Deposit(want) => {
                let room = |id: &str| inside.iter().any(|(_, s)| s.as_ref().is_none_or(|(sid, n)| sid == id && *n < 64));
                player.iter().find(|(_, s)| s.as_ref().is_some_and(|(id, _)| want(id) && room(id))).map(|(i, s)| (*i, s.as_ref().map_or(0, |x| x.1)))
            }
            Goal::Withdraw(want, keep_free) => {
                let free_now = player.iter().filter(|(_, s)| s.is_none()).count();
                if free_now <= keep_free {
                    None
                } else {
                    inside.iter().find(|(_, s)| s.as_ref().is_some_and(|(id, _)| want(id))).map(|(i, s)| (*i, s.as_ref().map_or(0, |x| x.1)))
                }
            }
        };
        match click {
            Some((slot, _)) if self.clicks < 80 => {
                let _ = menu.click(host, &[MenuClick::QuickMove { slot }]);
                self.clicks += 1;
                self.wait = 3;
            }
            _ => {
                let _ = host.close_screen();
                self.phase = Phase::Menu;
                self.wait = 6;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_see_past_open_cells_and_stop_at_walls() {
        let eye = [0.5, 65.62, 0.5];
        let man = [20.5, 67.05, 3.5];
        // Freies Feld: nichts dazwischen.
        assert!(!ray_hits(eye, man, |_| false));
        // Eine Wand bei x = 10 (alle Höhen): verdeckt.
        assert!(ray_hits(eye, man, |c| c[0] == 10));
        // Die Wand steht hinter ihm: nicht im Weg.
        assert!(!ray_hits(eye, man, |c| c[0] == 25));
        // Start- und Zielfeld zählen nicht (er selbst, der Enderman selbst).
        assert!(!ray_hits(eye, man, |c| c == [0, 65, 0] || c == [20, 67, 3]));
        // Jedes berührte Feld kommt dran, auch schräg und rückwärts.
        let mut seen = Vec::new();
        ray_hits([3.5, 64.5, 3.5], [0.5, 64.5, 0.5], |c| {
            seen.push(c);
            false
        });
        assert!(seen.contains(&[2, 64, 2]) && seen.contains(&[1, 64, 1]));
        assert!(!seen.contains(&[3, 64, 3]) && !seen.contains(&[0, 64, 0]));
    }

    #[test]
    fn staring_needs_the_enderman_almost_dead_ahead() {
        let eye = [0.0, 64.0, 0.0];
        let men = [[0.0, 64.0, 20.0]];
        assert!(stares(eye, [0.0, 0.0, 1.0], &men));
        // 10 Grad daneben: sicher.
        let a = 10f64.to_radians();
        assert!(!stares(eye, [a.sin(), 0.0, a.cos()], &men));
        assert!(!stares(eye, [0.0, -1.0, 0.0], &men));
    }

    #[test]
    fn shulker_contents_are_read_from_the_container_component() {
        let mut item = Compound::new();
        item.insert("id".into(), Tag::String("minecraft:obsidian".into()));
        item.insert("count".into(), Tag::Int(64));
        let mut entry = Compound::new();
        entry.insert("slot".into(), Tag::Int(0));
        entry.insert("item".into(), Tag::Compound(item));
        let tag = Tag::List(vec![Tag::Compound(entry)]);
        let mut out = Vec::new();
        collect_items(&tag, &mut out);
        assert_eq!(out, vec![("minecraft:obsidian".to_owned(), 64)]);
    }

    #[test]
    fn menu_slots_match_the_inventory_menu() {
        assert_eq!(menu_slot(0), 36);
        assert_eq!(menu_slot(20), 20);
        assert_eq!(menu_slot(40), 45);
    }
}
