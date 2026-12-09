//! Inventory Tweaks: Knöpfe in Inventar- und Kistenfenstern, und Auto Refill.
//!
//! - **Sort** (Kistenfenster): sortiert die Kiste (Truhe, Doppeltruhe, Fass, Shulker-Kiste,
//!   Endertruhe, Spender, Trichter): erst gleiche angebrochene Stapel zusammenlegen, dann nach Art
//!   ordnen (Werkzeuge und Waffen, Rüstung, Essen, Shulker-Kisten, der Rest nach Namen).
//! - **Sort inv:** dasselbe für das eigene Inventar (ohne Hotbar, Rüstung und Zweithand). Im
//!   Inventarfenster heißt der Knopf einfach „Sort“.
//! - **Deposit:** alles aus dem Inventar (ohne Hotbar) in die Kiste, wovon dort schon etwas liegt.
//! - **Take all:** alles aus der Kiste ins Inventar.
//! - **Auto Refill:** wird ein Hotbar-Platz leer (letzter Block gesetzt, Essen aufgegessen, Werkzeug
//!   kaputt), kommt derselbe Gegenstand aus dem Inventar nach (bei Werkzeugen auch ein anderes
//!   Exemplar derselben Art).
//!
//! Alles mit normalen Inventarklicks (Aufheben, Ablegen, Shift-Klick, Tauschen mit der Hotbar),
//! höchstens ein paar pro Tick: der Server sieht einen Spieler, der schnell klickt.

use std::sync::atomic::{AtomicU8, Ordering};

use mod_api::*;

use crate::State;
use crate::miner::kit;

pub const INV_BUTTONS: &str = "inventory.buttons";
pub const INV_REFILL: &str = "inventory.refill";
pub const INV_SPEED: &str = "inventory.speed";

const SORT_BOX: u8 = 1;
const SORT_INV: u8 = 2;
const DEPOSIT: u8 = 3;
const TAKE_ALL: u8 = 4;

/// Ein Knopf wurde gedrückt (die Knöpfe kennen nur den Host, nicht den Zustand der Mod): der
/// nächste Tick führt es aus.
static REQUEST: AtomicU8 = AtomicU8::new(0);

/// Was gerade läuft.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Task {
    Sort { first: usize, len: usize },
    Deposit,
    TakeAll,
}

#[derive(Default)]
pub struct Inv {
    task: Option<Task>,
    /// Die Hotbar im letzten Tick (für Auto Refill), und ob da gespielt wurde (kein Fenster offen).
    hotbar: Option<Vec<Option<ItemStack>>>,
    was_playing: bool,
}

/// Wo im offenen Menü die Kiste und das eigene Inventar liegen: (erster Platz, Anzahl).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Layout {
    container: Option<(usize, usize)>,
    main: (usize, usize),
}

/// Das Layout zu einem Menü-Typ. `None` (kein eigenes Menü): das Inventarfenster (Platz 9–35).
fn layout(kind: Option<&str>) -> Option<Layout> {
    let boxed = |n: usize| Some(Layout { container: Some((0, n)), main: (n, 27) });
    match kind {
        None => Some(Layout { container: None, main: (9, 27) }),
        Some("minecraft:shulker_box") => boxed(27),
        Some("minecraft:generic_3x3") => boxed(9),
        Some("minecraft:hopper") => boxed(5),
        Some(k) => {
            let rows = k.strip_prefix("minecraft:generic_9x")?.parse::<usize>().ok()?;
            (1..=6).contains(&rows).then(|| boxed(9 * rows)).flatten()
        }
    }
}

// ------------------------------------------------------------------ Knöpfe

/// Ein Fenster wurde aufgebaut: in Inventar- und Kistenfenstern rechts neben dem Fenster die Knöpfe.
pub fn screen_init(state: &State, screen: &ScreenView<'_>, widgets: &mut dyn ScreenWidgets) {
    if !state.cfg.get_bool(INV_BUTTONS, true) || screen.id != "inventory" {
        return;
    }
    let Some(l) = layout(screen.menu) else {
        return;
    };
    let [x, y, w, _] = screen.rect;
    let buttons: &[(&str, u8)] = if l.container.is_some() {
        &[("Sort", SORT_BOX), ("Sort inv", SORT_INV), ("Deposit", DEPOSIT), ("Take all", TAKE_ALL)]
    } else {
        &[("Sort", SORT_INV)]
    };
    for (i, (label, req)) in buttons.iter().enumerate() {
        let req = *req;
        let rect = [x + w + 3.0, y + 2.0 + 16.0 * i as f32, 58.0, 14.0];
        widgets.add_button(Button::new(rect, Text::literal(*label), move |_, _| REQUEST.store(req, Ordering::Relaxed)));
    }
}

// ------------------------------------------------------------------ Sortieren

/// Ein belegter Platz für das Sortieren: Art (Nummer), Anzahl, höchste Stapelgröße.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    kind: usize,
    count: u32,
    max: u32,
}

/// Ein Schritt beim Sortieren.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    /// Den angebrochenen Stapel `from` auf `to` (gleiche Art) legen.
    Merge { from: usize, to: usize },
    /// Die Plätze `a` und `b` tauschen.
    Swap { a: usize, b: usize },
}

/// Der nächste Schritt, oder `None`, wenn alles sortiert ist. Erst werden angebrochene Stapel
/// gleicher Art zusammengelegt, dann die Arten nach `order[art]` geordnet (leere Plätze am Ende).
fn next_op(cells: &[Option<Cell>], order: &[u32]) -> Option<Op> {
    for i in 0..cells.len() {
        let Some(a) = cells[i] else {
            continue;
        };
        if a.count >= a.max {
            continue;
        }
        if let Some(j) = (i + 1..cells.len()).find(|&j| cells[j].is_some_and(|b| b.kind == a.kind && b.count < b.max)) {
            return Some(Op::Merge { from: j, to: i });
        }
    }
    let mut want: Vec<usize> = cells.iter().flatten().map(|c| c.kind).collect();
    want.sort_by_key(|k| (order.get(*k).copied().unwrap_or(u32::MAX), *k));
    for (p, k) in want.iter().enumerate() {
        if cells[p].is_some_and(|c| c.kind == *k) {
            continue;
        }
        let q = (p + 1..cells.len()).find(|&q| cells[q].is_some_and(|c| c.kind == *k))?;
        return Some(Op::Swap { a: p, b: q });
    }
    None
}

/// Die Sortiergruppe eines Gegenstands: Werkzeuge und Waffen, Rüstung, Essen, Shulker-Kisten, Rest.
fn group(id: &str, food: bool) -> u32 {
    let n = id.rsplit(':').next().unwrap_or(id);
    let tool = ["_sword", "_axe", "_pickaxe", "_shovel", "_hoe", "bow", "trident", "mace", "shears", "fishing_rod", "flint_and_steel"];
    let armor = ["_helmet", "_chestplate", "_leggings", "_boots", "elytra", "shield"];
    if tool.iter().any(|t| n.ends_with(t)) {
        0
    } else if armor.iter().any(|t| n.ends_with(t)) {
        1
    } else if food {
        2
    } else if n.ends_with("shulker_box") {
        3
    } else {
        4
    }
}

/// Die Plätze `first..first+len` des offenen Menüs als Zellen, dazu die Reihenfolge der Arten.
fn read_cells(host: &dyn ClientHost, menu: MenuRef, first: usize, len: usize) -> (Vec<Option<Cell>>, Vec<u32>) {
    let h: &dyn Host = host;
    let mut kinds: Vec<ItemStack> = Vec::new();
    let mut cells = Vec::with_capacity(len);
    for i in first..first + len {
        let Some(Some(st)) = menu.slot(h, i) else {
            cells.push(None);
            continue;
        };
        let kind = match kinds.iter().position(|k| k.same_item(&st) && k.same_components(&st)) {
            Some(k) => k,
            None => {
                kinds.push(st.clone());
                kinds.len() - 1
            }
        };
        let max = h.max_stack_size(st.item()).unwrap_or(64).max(1);
        cells.push(Some(Cell { kind, count: st.count(), max }));
    }
    // Reihenfolge: Gruppe, dann Name, dann wie zuerst gesehen.
    let mut keys: Vec<(u32, String, usize)> = kinds
        .iter()
        .enumerate()
        .map(|(i, st)| {
            let id = st.item().id(h).unwrap_or("").to_owned();
            let food = crate::component(h, st, "minecraft:food").is_some();
            (group(&id, food), id, i)
        })
        .collect();
    keys.sort();
    let mut order = vec![0u32; kinds.len()];
    for (rank, (_, _, i)) in keys.iter().enumerate() {
        order[*i] = rank as u32;
    }
    (cells, order)
}

/// Die Klicks für einen Schritt (Menüplätze ab `first`).
fn clicks_for(op: Op, cells: &[Option<Cell>], first: usize) -> Vec<MenuClick> {
    let pick = |i: usize| MenuClick::Pickup { slot: Some(first + i), button: MouseButton::Left };
    match op {
        Op::Merge { from, to } => {
            let (a, b) = (cells[to], cells[from]);
            let over = a.zip(b).is_some_and(|(a, b)| a.count + b.count > a.max);
            let mut c = vec![pick(from), pick(to)];
            if over {
                c.push(pick(from));
            }
            c
        }
        Op::Swap { a, b } => {
            let mut c = vec![pick(b), pick(a)];
            if cells[a].is_some() {
                c.push(pick(b));
            }
            c
        }
    }
}

fn open_menu(host: &dyn ClientHost) -> Option<MenuRef> {
    let h: &dyn Host = host;
    host.local_player().and_then(|p| p.container_menu(h))
}

fn menu_layout(host: &dyn ClientHost, menu: MenuRef) -> Option<Layout> {
    let h: &dyn Host = host;
    let kind = menu.kind(h).flatten();
    layout(kind.as_deref())
}

/// Jeden Tick: einen gedrückten Knopf annehmen, die laufende Aufgabe ein Stück weiter, Auto Refill.
pub fn tick(host: &mut dyn ClientHost, state: &mut State) {
    let req = REQUEST.swap(0, Ordering::Relaxed);
    if req != 0
        && let Some(menu) = open_menu(&*host)
        && let Some(l) = menu_layout(&*host, menu)
    {
        state.inv.task = match (req, l.container) {
            (SORT_BOX, Some((first, len))) => Some(Task::Sort { first, len }),
            (SORT_INV, _) => Some(Task::Sort { first: l.main.0, len: l.main.1 }),
            (DEPOSIT, Some(_)) => Some(Task::Deposit),
            (TAKE_ALL, Some(_)) => Some(Task::TakeAll),
            _ => None,
        };
    }
    if let Some(task) = state.inv.task {
        let budget = state.cfg.get_f64(INV_SPEED, 4.0).clamp(1.0, 8.0) as usize;
        if !run(host, task, budget) {
            state.inv.task = None;
        }
    }
    refill(host, state);
}

/// Ein Stück der Aufgabe (höchstens `budget` Klicks). `false`: fertig (oder geht nicht mehr).
fn run(host: &mut dyn ClientHost, task: Task, budget: usize) -> bool {
    let Some(menu) = open_menu(&*host) else {
        return false;
    };
    let Some(l) = menu_layout(&*host, menu) else {
        return false;
    };
    // Etwas am Mauszeiger: nicht dazwischenklicken (der Spieler hält gerade etwas).
    if menu.carried(&*host).flatten().is_some() {
        return false;
    }
    let mut used = 0;
    match task {
        Task::Sort { first, len } => {
            while used < budget {
                let (cells, order) = read_cells(&*host, menu, first, len);
                let Some(op) = next_op(&cells, &order) else {
                    return false;
                };
                let clicks = clicks_for(op, &cells, first);
                used += clicks.len();
                if !menu.click(host, &clicks) {
                    return false;
                }
            }
            true
        }
        Task::Deposit | Task::TakeAll => {
            let Some((cfirst, clen)) = l.container else {
                return false;
            };
            let h: &dyn Host = &*host;
            let stack = |i: usize| menu.slot(h, i).flatten();
            let todo: Vec<usize> = if task == Task::TakeAll {
                (cfirst..cfirst + clen).filter(|i| stack(*i).is_some()).collect()
            } else {
                let inside: Vec<ItemStack> = (cfirst..cfirst + clen).filter_map(stack).collect();
                (l.main.0..l.main.0 + l.main.1)
                    .filter(|i| stack(*i).is_some_and(|s| inside.iter().any(|k| k.same_item(&s) && k.same_components(&s))))
                    .collect()
            };
            // Nur so viele, wie diesen Tick gehen; was nicht mehr passt, bleibt liegen (dann ist
            // die Liste beim nächsten Tick dieselbe: aufhören, wenn sich nichts bewegt hat).
            let before = todo.len();
            for i in todo.into_iter().take(budget) {
                let _ = menu.click(host, &[MenuClick::QuickMove { slot: i }]);
                used += 1;
            }
            let h: &dyn Host = &*host;
            let left = if task == Task::TakeAll {
                (cfirst..cfirst + clen).filter(|i| menu.slot(h, *i).flatten().is_some()).count()
            } else {
                before.saturating_sub(used)
            };
            used > 0 && left > 0 && left < before
        }
    }
}

// ------------------------------------------------------------------ Auto Refill

/// Ein Hotbar-Platz ist seit dem letzten Tick leer geworden: dasselbe aus dem Inventar nachlegen.
fn refill(host: &mut dyn ClientHost, state: &mut State) {
    let playing = host.playing() && host.mod_screen().is_none();
    let slots = kit::slots(&*host);
    let now: Vec<Option<ItemStack>> = (0..9u32).map(|i| slots.iter().find(|s| s.slot == i).map(|s| s.stack.clone())).collect();
    let prev = state.inv.hotbar.replace(now.clone());
    let was_playing = std::mem::replace(&mut state.inv.was_playing, playing);
    // Nur mitten im Spiel (ein Fenster dazwischen: dort hat der Spieler selbst umgeräumt), nie
    // während ein Bot läuft (die räumen selbst).
    if !state.cfg.get_bool(INV_REFILL, true) || !playing || !was_playing || state.miner.active {
        return;
    }
    let Some(prev) = prev else {
        return;
    };
    for i in 0..9 {
        let (Some(Some(old)), Some(None)) = (prev.get(i), now.get(i)) else {
            continue;
        };
        let stock = || slots.iter().filter(|s| (9..=35).contains(&s.slot));
        let src = stock()
            .find(|s| s.stack.same_item(old) && s.stack.same_components(old))
            .or_else(|| stock().find(|s| s.stack.same_item(old)));
        if let Some(src) = src {
            kit::inv_click(host, MenuClick::Swap { slot: kit::menu_slot(src.slot), with: SwapWith::Hotbar(i as u8) });
            // Neu aufnehmen, sobald der Tausch da ist (nicht doppelt nachlegen).
            state.inv.hotbar = None;
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spielt die Schritte durch, wie die Klicks sie im Spiel bewirken.
    fn sort(mut cells: Vec<Option<Cell>>, order: &[u32]) -> (Vec<Option<Cell>>, usize) {
        let mut steps = 0;
        while let Some(op) = next_op(&cells, order) {
            steps += 1;
            assert!(steps < 500, "sorting never ends");
            match op {
                Op::Merge { from, to } => {
                    let (a, b) = (cells[to].unwrap(), cells[from].unwrap());
                    let moved = (a.max - a.count).min(b.count);
                    cells[to] = Some(Cell { count: a.count + moved, ..a });
                    cells[from] = (b.count > moved).then_some(Cell { count: b.count - moved, ..b });
                }
                Op::Swap { a, b } => cells.swap(a, b),
            }
        }
        (cells, steps)
    }

    fn c(kind: usize, count: u32) -> Option<Cell> {
        Some(Cell { kind, count, max: 64 })
    }

    #[test]
    fn sorting_merges_stacks_and_orders_kinds() {
        // Art 0 = Stein, 1 = Schwert (max 1), 2 = Brot; gewünschte Reihenfolge: Schwert, Brot, Stein.
        let order = [2, 0, 1];
        let sword = Some(Cell { kind: 1, count: 1, max: 1 });
        let start = vec![c(0, 10), None, c(2, 5), c(0, 60), sword, None, c(2, 3), c(0, 64)];
        let (end, steps) = sort(start, &order);
        assert!(steps > 0);
        let kinds: Vec<Option<usize>> = end.iter().map(|x| x.map(|c| c.kind)).collect();
        assert_eq!(kinds, vec![Some(1), Some(2), Some(0), Some(0), Some(0), None, None, None]);
        // Alles noch da: 134 Stein, 8 Brot, 1 Schwert.
        let total = |k: usize| end.iter().flatten().filter(|c| c.kind == k).map(|c| c.count).sum::<u32>();
        assert_eq!((total(0), total(1), total(2)), (134, 1, 8));
        // Höchstens ein angebrochener Stapel je Art.
        assert_eq!(end.iter().flatten().filter(|c| c.kind == 0 && c.count < 64).count(), 1);
    }

    #[test]
    fn a_sorted_box_needs_no_clicks() {
        let order = [0, 1];
        assert_eq!(next_op(&[c(0, 64), c(1, 5), None], &order), None);
        assert_eq!(next_op(&[None, None], &order), None);
    }

    #[test]
    fn swap_clicks_put_the_cursor_back_empty() {
        let cells = vec![c(1, 4), c(0, 7)];
        // Platz 1 nach vorn: aufheben, auf Platz 0 ablegen (tauscht), Rest zurück auf Platz 1.
        let clicks = clicks_for(Op::Swap { a: 0, b: 1 }, &cells, 10);
        assert_eq!(clicks.len(), 3);
        assert_eq!(clicks[0], MenuClick::Pickup { slot: Some(11), button: MouseButton::Left });
        // In einen leeren Platz: zwei Klicks.
        let cells = vec![None, c(0, 7)];
        assert_eq!(clicks_for(Op::Swap { a: 0, b: 1 }, &cells, 0).len(), 2);
    }

    #[test]
    fn layouts_of_the_usual_boxes() {
        assert_eq!(layout(None).map(|l| l.main), Some((9, 27)));
        assert_eq!(layout(Some("minecraft:generic_9x6")).and_then(|l| l.container), Some((0, 54)));
        assert_eq!(layout(Some("minecraft:generic_9x3")).map(|l| l.main), Some((27, 27)));
        assert_eq!(layout(Some("minecraft:shulker_box")).and_then(|l| l.container), Some((0, 27)));
        assert_eq!(layout(Some("minecraft:furnace")), None);
        assert_eq!(group("minecraft:diamond_pickaxe", false), 0);
        assert_eq!(group("minecraft:crossbow", false), 0);
        assert_eq!(group("minecraft:iron_boots", false), 1);
        assert_eq!(group("minecraft:bread", true), 2);
        assert_eq!(group("minecraft:stone", false), 4);
    }
}
