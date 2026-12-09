//! Villager Trader (Bot): geht im Umkreis von Dorfbewohner zu Dorfbewohner und handelt dort den
//! gemerkten Handel (im Handelsfenster „Remember“, siehe `villager.rs`) so oft wie möglich.
//!
//! - **Bezahlung:** aus den Eingangskisten (`.trader in`, dabei auf die Kiste schauen), sonst aus
//!   Shulker-Kisten im Inventar (hinstellen, herausnehmen, wieder abbauen).
//! - **Ergebnisse:** in die Ausgangskisten (`.trader out`), sonst in Shulker-Kisten im Inventar.
//! - **Ausverkauft:** diesen Dorfbewohner 10 Minuten in Ruhe lassen (sie füllen zweimal am Tag an
//!   ihrem Arbeitsplatz auf), einen ohne den Handel 30 Minuten. Sind alle dran gewesen, wartet er.
//!
//! Alles mit normalen Tasten und Klicks: hinlaufen, anschauen, rechtsklicken, im Fenster klicken.

use std::sync::Mutex;

use super::kit;
use super::*;

pub const TRADER_RADIUS: &str = "trader.radius";
pub const TRADER_INPUTS: &str = "trader.inputs";
pub const TRADER_OUTPUTS: &str = "trader.outputs";

/// Wie lange ein Dorfbewohner in Ruhe bleibt: ausverkauft, ohne den Handel, nicht zu erreichen.
const REST_SOLD_OUT: u32 = 20 * 60 * 10;
const REST_NO_TRADE: u32 = 20 * 60 * 30;
const REST_UNREACHABLE: u32 = 20 * 60 * 2;
/// So nah (Auge bis Körpermitte) muss er für den Rechtsklick sein.
const TALK: f64 = 2.6;
/// So viele Plätze bleiben beim Auffüllen frei (für die Ergebnisse).
const KEEP_FREE: usize = 3;
/// Eine leere oder volle Kiste lässt er so lange aus.
const SPENT_TICKS: u32 = 20 * 60 * 2;

/// Was die Shulker-Kisten-Hilfe (`kit::Stash`, nimmt nur Funktionen) gerade sucht.
static WANT: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RESULT: Mutex<String> = Mutex::new(String::new());

fn wanted(id: &str) -> bool {
    WANT.lock().is_ok_and(|w| w.iter().any(|x| x == id))
}
fn is_result(id: &str) -> bool {
    RESULT.lock().is_ok_and(|r| *r == id)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Choose,
    Walk,
    Open,
    Trade,
    Restock,
    Store,
    Wait,
}

pub struct TraderJob {
    pub trades: u32,
    center: [i32; 3],
    phase: Phase,
    path: Vec<[i32; 3]>,
    villager: Option<EntityRef>,
    /// Dorfbewohner, die er gerade in Ruhe lässt, und bis wann.
    rest: Vec<(EntityRef, u32)>,
    /// Die Kiste, zu der er gerade will.
    chest: Option<[i32; 3]>,
    /// Kisten, die gerade nichts hergeben (leer / voll), und bis wann.
    spent: Vec<([i32; 3], u32)>,
    pub stash: Option<kit::Stash>,
    stash_retry: u32,
    ticks: u32,
    phase_ticks: u32,
    fails: u32,
    wait: u32,
    /// Was ein Handel kostet (aus dem letzten Handelsfenster).
    need_a: u32,
    need_b: u32,
    /// Im Kistenfenster: diesen Tick etwas bewegt?
    moved: u32,
    said_wait: bool,
}

pub fn active(state: &State) -> bool {
    state.miner.active && matches!(state.miner.mode, Mode::Trader)
}

pub fn toggle(host: &mut dyn ClientHost, state: &mut State) {
    if active(state) {
        stop(host, state, "Villager Trader stopped");
        state.miner.guard = false;
    } else {
        start(host, state);
    }
}

fn radius(state: &State) -> f64 {
    state.cfg.get_f64(TRADER_RADIUS, 16.0).clamp(4.0, 48.0)
}

/// Kisten aus der Einstellung (`x,y,z;x,y,z`).
fn chests(state: &State, key: &str) -> Vec<[i32; 3]> {
    state
        .cfg
        .get_str(key)
        .unwrap_or("")
        .split(';')
        .filter_map(|p| {
            let n: Vec<i32> = p.split(',').filter_map(|c| c.trim().parse().ok()).collect();
            (n.len() == 3).then(|| [n[0], n[1], n[2]])
        })
        .collect()
}

fn set_chests(host: &dyn ClientHost, state: &mut State, key: &str, list: &[[i32; 3]]) {
    let s: Vec<String> = list.iter().map(|p| format!("{},{},{}", p[0], p[1], p[2])).collect();
    state.cfg.set(host, key, s.join(";"));
}

fn start(host: &mut dyn ClientHost, state: &mut State) {
    let Some(trade) = state.trader.trade.clone() else {
        say(host, "Villager Trader: remember a trade first (open a villager, click the trade, press Remember)".to_owned());
        return;
    };
    if crate::miner::too_hurt_to_start(host, state, "Villager Trader") {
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
    if let Ok(mut w) = WANT.lock() {
        *w = [Some(trade.cost_a.clone()), trade.cost_b.clone()].into_iter().flatten().collect();
    }
    let result_id = {
        let h: &dyn Host = &*host;
        trade.result.item().id(h).unwrap_or("").to_owned()
    };
    if let Ok(mut r) = RESULT.lock() {
        *r = result_id;
    }
    state.miner = Miner { active: true, jitter_seed: state.miner.jitter_seed, mode: Mode::Trader, ..Miner::default() };
    state.miner.trader = Some(TraderJob {
        trades: 0,
        center,
        phase: Phase::Choose,
        path: Vec::new(),
        villager: None,
        rest: Vec::new(),
        chest: None,
        spent: Vec::new(),
        stash: None,
        stash_retry: 0,
        ticks: 0,
        phase_ticks: 0,
        fails: 0,
        wait: 0,
        need_a: 1,
        need_b: u32::from(trade.cost_b.is_some()),
        moved: 0,
        said_wait: false,
    });
    let on = turn_on_farm_helpers(&*host, state, false);
    let (ins, outs) = (chests(state, TRADER_INPUTS).len(), chests(state, TRADER_OUTPUTS).len());
    let mut line = format!("Villager Trader started (radius {:.0}, {ins} input and {outs} output chests)", radius(state));
    if !on.is_empty() {
        line.push_str(&format!(", {} turned on", on.join(" and ")));
    }
    say(host, line);
}

pub fn work(host: &mut dyn ClientHost, state: &mut State, v: &View) {
    let Some(mut job) = state.miner.trader.take() else {
        stop(host, state, "Villager Trader stopped");
        return;
    };
    state.miner.farm_note = Some(format!("{} trades", job.trades));
    trader_tick(host, state, v, &mut job);
    if state.miner.active && state.miner.trader.is_none() {
        state.miner.trader = Some(job);
    }
}

fn set_phase(job: &mut TraderJob, p: Phase) {
    job.phase = p;
    job.phase_ticks = 0;
    job.path.clear();
    job.fails = 0;
    job.wait = 0;
    job.moved = 0;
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

fn count(host: &dyn ClientHost, id: &str) -> u32 {
    kit::count(host, &|i| i == id)
}

/// Reicht die Bezahlung für einen Handel?
fn can_pay(host: &dyn ClientHost, state: &State, job: &TraderJob) -> bool {
    let Some(t) = state.trader.trade.as_ref() else {
        return false;
    };
    count(host, &t.cost_a) >= job.need_a.max(1) && t.cost_b.as_ref().is_none_or(|b| count(host, b) >= job.need_b.max(1))
}

fn trader_tick(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TraderJob) {
    job.ticks = job.ticks.wrapping_add(1);
    job.phase_ticks += 1;
    let now = job.ticks;
    job.rest.retain(|(_, until)| *until > now);
    job.spent.retain(|(_, until)| *until > now);
    if state.trader.trade.is_none() {
        stop(host, state, "Villager Trader stopped: the remembered trade was forgotten");
        return;
    }
    // Shulker-Kiste in Arbeit (Bezahlung heraus oder Ergebnisse hinein).
    if let Some(mut stash) = job.stash.take() {
        match stash.tick(host, state, v) {
            kit::Flow::Busy => job.stash = Some(stash),
            kit::Flow::Done(n) => say(host, format!("Villager Trader: moved {n} items with a shulker box")),
            kit::Flow::Fail(why) => {
                job.stash_retry = job.ticks.wrapping_add(2400);
                say(host, format!("Villager Trader: {why}"));
            }
        }
        return;
    }
    match job.phase {
        Phase::Choose => choose(host, state, v, job),
        Phase::Walk => walk(host, state, v, job),
        Phase::Open => open(host, state, v, job),
        Phase::Trade => after_trade(host, state, job),
        Phase::Restock | Phase::Store => to_chest(host, state, v, job),
        Phase::Wait => {
            keys(host, &mut state.miner, false, false, false);
            if job.phase_ticks > 200 {
                set_phase(job, Phase::Choose);
            }
        }
    }
}

fn choose(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TraderJob) {
    keys(host, &mut state.miner, false, false, false);
    let results = kit::count(&*host, &is_result) > 0;
    let outputs = chests(state, TRADER_OUTPUTS).into_iter().any(|c| !job.spent.iter().any(|(s, _)| *s == c));
    let pay = can_pay(&*host, state, job);
    // Ergebnisse wegbringen: wenn das Inventar fast voll ist, und (mit Ausgangskiste) vor jedem
    // Auffüllen, damit sie nicht im Inventar bleiben.
    if results && (kit::free(&*host) <= 1 || outputs && !pay) {
        begin_store(host, state, v, job);
        return;
    }
    // Keine Bezahlung mehr: auffüllen.
    if !pay {
        begin_restock(host, state, v, job);
        return;
    }
    let r = radius(state);
    let pick = {
        let h: &dyn Host = &*host;
        let c = center(job.center);
        v.level
            .entities_in(h, [c[0] - r, c[1] - 6.0, c[2] - r], [c[0] + r, c[1] + 6.0, c[2] + r])
            .unwrap_or_default()
            .into_iter()
            .filter(|e| crate::compat::entity_id(h, *e).as_deref() == Some("minecraft:villager"))
            .filter(|e| !job.rest.iter().any(|(x, _)| x == e))
            .filter_map(|e| e.position(h).map(|p| (e, dist(p, v.pos))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(e, _)| e)
    };
    match pick {
        Some(e) => {
            job.said_wait = false;
            job.villager = Some(e);
            set_phase(job, Phase::Walk);
        }
        None if results && outputs => begin_store(host, state, v, job),
        None => {
            if !job.said_wait {
                say(host, "Villager Trader: every villager here is done for now, waiting for them to restock".to_owned());
                job.said_wait = true;
            }
            set_phase(job, Phase::Wait);
        }
    }
}

fn rest(job: &mut TraderJob, ticks: u32) {
    if let Some(e) = job.villager.take() {
        job.rest.push((e, job.ticks.wrapping_add(ticks)));
    }
}

/// Wo man einen Dorfbewohner anspricht: die Mitte seines Körpers.
fn body(h: &dyn Host, e: EntityRef) -> Option<[f64; 3]> {
    e.position(h).map(|p| [p[0], p[1] + 1.0, p[2]])
}

fn walk(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TraderJob) {
    let Some(e) = job.villager else {
        set_phase(job, Phase::Choose);
        return;
    };
    let target = {
        let h: &dyn Host = &*host;
        body(h, e)
    };
    let Some(target) = target else {
        set_phase(job, Phase::Choose);
        return;
    };
    if dist(target, v.eye) <= TALK {
        keys(host, &mut state.miner, false, false, false);
        set_phase(job, Phase::Open);
        return;
    }
    if job.fails > 5 || job.phase_ticks > 20 * 60 {
        rest(job, REST_UNREACHABLE);
        set_phase(job, Phase::Choose);
        return;
    }
    // Dorfbewohner laufen herum: alle 2 s neu planen.
    if job.path.is_empty() || job.phase_ticks % 40 == 0 {
        let h: &dyn Host = &*host;
        let at = [target[0].floor() as i32, (target[1] - 1.0).floor() as i32, target[2].floor() as i32];
        job.path = find_path(h, v.level, v.feet, v.feet, 24, Want::Near { p: at, r: 1 }, false)
            .or_else(|| find_path(h, v.level, v.feet, v.feet, 24, Want::Near { p: at, r: 2 }, false))
            .unwrap_or_default();
        if job.path.is_empty() {
            job.fails += 1;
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

/// Hinschauen und rechtsklicken; das Fenster übernimmt dann `menu` (und `villager::tick` handelt).
fn open(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TraderJob) {
    let Some(e) = job.villager else {
        set_phase(job, Phase::Choose);
        return;
    };
    let target = {
        let h: &dyn Host = &*host;
        body(h, e)
    };
    let Some(target) = target else {
        set_phase(job, Phase::Choose);
        return;
    };
    if dist(target, v.eye) > TALK + 0.8 {
        set_phase(job, Phase::Walk);
        return;
    }
    if job.phase_ticks > 120 {
        // Geht nicht auf (handelt schon mit jemandem, ein Kind, kein Beruf …): später wieder.
        rest(job, REST_UNREACHABLE);
        set_phase(job, Phase::Choose);
        return;
    }
    keys(host, &mut state.miner, false, false, false);
    let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, target), 25.0);
    let on = matches!(host.crosshair_target(), Some(CrosshairTarget::Entity { entity, .. }) if entity == e);
    if job.wait > 0 {
        job.wait -= 1;
    } else if aimed && on {
        state.trader.bot_request = true;
        state.trader.last = None;
        let _ = host.click_mapping("key.use");
        job.wait = 30;
    }
}

/// Das Handelsfenster ist zu: auswerten, was der Handel brachte.
fn after_trade(host: &mut dyn ClientHost, state: &mut State, job: &mut TraderJob) {
    match state.trader.last.take() {
        Some(o) => {
            job.trades += o.traded;
            job.need_a = o.need_a.max(1);
            job.need_b = o.need_b;
            if o.sold_out {
                rest(job, REST_SOLD_OUT);
            } else if o.traded == 0 {
                // Nichts gegangen: wohl keine Bezahlung (oder kein Platz). Er bleibt dran.
                job.villager = None;
            } else {
                job.villager = None;
            }
        }
        None => {
            say(host, "Villager Trader: this villager doesn't offer the remembered trade, skipping it".to_owned());
            rest(job, REST_NO_TRADE);
        }
    }
    set_phase(job, Phase::Choose);
}

fn begin_restock(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TraderJob) {
    let now = job.ticks;
    let list: Vec<[i32; 3]> = chests(state, TRADER_INPUTS).into_iter().filter(|c| !job.spent.iter().any(|(s, _)| s == c)).collect();
    if let Some(c) = list.into_iter().min_by_key(|c| (c[0] - v.feet[0]).abs() + (c[2] - v.feet[2]).abs() + (c[1] - v.feet[1]).abs()) {
        job.chest = Some(c);
        set_phase(job, Phase::Restock);
        return;
    }
    // Keine Eingangskiste (mehr): Shulker-Kiste mit Bezahlung im Inventar.
    if now >= job.stash_retry && start_stash(host, v, job, kit::Goal::Withdraw(wanted, KEEP_FREE)) {
        return;
    }
    // Nichts mehr da: warten (eine Farm füllt die Eingangskiste vielleicht nach); leere Kisten
    // schaut er nach 2 Minuten wieder an. Ohne Eingangskisten gibt es nichts zu warten.
    if chests(state, TRADER_INPUTS).is_empty() {
        stop(host, state, "Villager Trader stopped: out of payment (no input chest or shulker box with it)");
        return;
    }
    if !job.said_wait {
        say(host, "Villager Trader: no payment left in the input chests, waiting for more".to_owned());
        job.said_wait = true;
    }
    set_phase(job, Phase::Wait);
}

fn begin_store(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TraderJob) {
    let now = job.ticks;
    let list: Vec<[i32; 3]> = chests(state, TRADER_OUTPUTS).into_iter().filter(|c| !job.spent.iter().any(|(s, _)| s == c)).collect();
    if let Some(c) = list.into_iter().min_by_key(|c| (c[0] - v.feet[0]).abs() + (c[2] - v.feet[2]).abs() + (c[1] - v.feet[1]).abs()) {
        job.chest = Some(c);
        set_phase(job, Phase::Store);
        return;
    }
    if now >= job.stash_retry && start_stash(host, v, job, kit::Goal::Deposit(is_result)) {
        return;
    }
    stop(host, state, "Villager Trader stopped: inventory full (no output chest or shulker box with room)");
}

fn start_stash(host: &mut dyn ClientHost, v: &View, job: &mut TraderJob, goal: kit::Goal) -> bool {
    let h: &dyn Host = &*host;
    let spot = kit::box_spot(h, v, &|_| false);
    if let (Some(slot), Some(spot)) = (kit::pick_box(&*host, goal), spot) {
        job.stash = Some(kit::Stash::new(goal, slot, spot));
        return true;
    }
    false
}

/// Zur Kiste laufen, hinschauen, rechtsklicken; das Fenster übernimmt `menu`.
fn to_chest(host: &mut dyn ClientHost, state: &mut State, v: &View, job: &mut TraderJob) {
    let Some(c) = job.chest else {
        set_phase(job, Phase::Choose);
        return;
    };
    if job.fails > 5 || job.phase_ticks > 20 * 90 {
        say(host, format!("Villager Trader: can't get to the chest at {} {} {}", c[0], c[1], c[2]));
        job.spent.push((c, job.ticks.wrapping_add(SPENT_TICKS)));
        set_phase(job, Phase::Choose);
        return;
    }
    let point = {
        let h: &dyn Host = &*host;
        visible_point(&*host, v, c).filter(|p| dist(*p, v.eye) <= 4.2).or_else(|| face_point(h, v.level, c, v.eye).filter(|p| dist(*p, v.eye) <= 4.2))
    };
    if let Some(point) = point {
        keys(host, &mut state.miner, false, false, false);
        let aimed = look_at_speed(host, state, v.rot, aim_angles(v.eye, point), 25.0);
        let on = matches!(host.crosshair_target(), Some(CrosshairTarget::Block { pos, .. }) if [pos.x, pos.y, pos.z] == c);
        if job.wait > 0 {
            job.wait -= 1;
        } else if aimed && on {
            let _ = host.click_mapping("key.use");
            job.wait = 30;
        }
        return;
    }
    if job.path.is_empty() {
        let h: &dyn Host = &*host;
        job.path = find_path(h, v.level, v.feet, v.feet, 24, Want::Side(c), false)
            .or_else(|| find_path(h, v.level, v.feet, v.feet, 24, Want::Near { p: c, r: 2 }, false))
            .unwrap_or_default();
        if job.path.is_empty() {
            job.fails += 1;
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

/// Wie viele Plätze die Kiste des offenen Menüs hat (vor dem Inventar), `None` bei anderen Fenstern.
fn box_len(kind: Option<&str>) -> Option<usize> {
    match kind? {
        "minecraft:shulker_box" => Some(27),
        k => k.strip_prefix("minecraft:generic_9x")?.parse::<usize>().ok().filter(|r| (1..=6).contains(r)).map(|r| r * 9),
    }
}

/// Ein Fenster ist offen, während der Bot läuft: Handelsfenster (dort handelt `villager::tick`),
/// eine Kiste (auffüllen oder wegbringen) oder seine Shulker-Kiste. `true`: das Fenster gehört ihm.
pub fn menu(host: &mut dyn ClientHost, state: &mut State) -> bool {
    if !active(state) {
        return false;
    }
    let Some(mut job) = state.miner.trader.take() else {
        return false;
    };
    let mine = menu_tick(host, state, &mut job);
    state.miner.trader = Some(job);
    mine
}

fn menu_tick(host: &mut dyn ClientHost, state: &mut State, job: &mut TraderJob) -> bool {
    if let Some(stash) = job.stash.as_mut().filter(|s| s.in_menu()) {
        stash.menu(host);
        return true;
    }
    job.phase_ticks += 1;
    let menu = {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        client.local_player().and_then(|p| p.container_menu(h))
    };
    let Some(menu) = menu else {
        return false;
    };
    match job.phase {
        Phase::Open | Phase::Trade => {
            if job.phase == Phase::Open {
                set_phase(job, Phase::Trade);
            }
            // Handelt `villager::tick` (es schließt das Fenster am Ende)? Sonst: kein passender Handel.
            if !crate::villager::busy(state) && job.phase_ticks > 40 {
                let _ = menu.close(host);
            }
            true
        }
        Phase::Restock | Phase::Store => {
            let kind = {
                let h: &dyn Host = &*host;
                menu.kind(h).flatten()
            };
            let Some(len) = box_len(kind.as_deref()) else {
                return false;
            };
            let restock = job.phase == Phase::Restock;
            let h: &dyn Host = &*host;
            let id_at = |i: usize| menu.slot(h, i).flatten().map(|s| s.item().id(h).unwrap_or("").to_owned());
            let todo: Vec<usize> = if restock {
                (0..len).filter(|i| id_at(*i).is_some_and(|id| wanted(&id))).collect()
            } else {
                (len..len + 36).filter(|i| id_at(*i).is_some_and(|id| is_result(&id))).collect()
            };
            let room = !restock || kit::free(&*host) > KEEP_FREE;
            if let Some(&i) = todo.first().filter(|_| room && job.phase_ticks < 20 * 30) {
                if job.phase_ticks % 2 == 0 {
                    let before = todo.len();
                    let _ = menu.click(host, &[MenuClick::QuickMove { slot: i }]);
                    job.moved += 1;
                    // Nichts bewegt (Kiste oder Inventar voll): zu.
                    let h: &dyn Host = &*host;
                    let after = if restock {
                        (0..len).filter(|i| menu.slot(h, *i).flatten().is_some_and(|s| wanted(s.item().id(h).unwrap_or("")))).count()
                    } else {
                        (len..len + 36).filter(|i| menu.slot(h, *i).flatten().is_some_and(|s| is_result(s.item().id(h).unwrap_or("")))).count()
                    };
                    if after >= before {
                        finish_chest(host, menu, job);
                    }
                }
                return true;
            }
            finish_chest(host, menu, job);
            true
        }
        _ => false,
    }
}

/// Kistenfenster zu; hat er nichts bewegt, die Kiste eine Weile auslassen.
fn finish_chest(host: &mut dyn ClientHost, menu: MenuRef, job: &mut TraderJob) {
    let _ = menu.close(host);
    if job.moved == 0
        && let Some(c) = job.chest
    {
        job.spent.push((c, job.ticks.wrapping_add(SPENT_TICKS)));
    }
    job.chest = None;
    set_phase(job, Phase::Choose);
}

/// `.trader` (an/aus), `.trader in` / `.trader out` (die Kiste, auf die man schaut), `.trader clear`.
pub fn chat(host: &mut dyn ClientHost, state: &mut State, text: &str) -> bool {
    let key = match text {
        ".trader" => {
            toggle(host, state);
            return true;
        }
        ".trader in" => TRADER_INPUTS,
        ".trader out" => TRADER_OUTPUTS,
        ".trader clear" => {
            set_chests(&*host, state, TRADER_INPUTS, &[]);
            set_chests(&*host, state, TRADER_OUTPUTS, &[]);
            say(host, "Villager Trader: no input or output chests now".to_owned());
            return true;
        }
        _ => return false,
    };
    let looked = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, .. }) => Some([pos.x, pos.y, pos.z]),
        _ => None,
    };
    let id = looked.map(|p| {
        let client: &dyn ClientHost = &*host;
        let h: &dyn Host = client;
        client.local_player().and_then(|pl| pl.level(h)).map(|l| block_id(h, l, p).to_string()).unwrap_or_default()
    });
    let container = id.as_deref().is_some_and(|id| id.ends_with("chest") || id.ends_with("barrel") || id.ends_with("shulker_box"));
    let Some(p) = looked.filter(|_| container) else {
        say(host, "Villager Trader: look at a chest or barrel first".to_owned());
        return true;
    };
    let mut list = chests(state, key);
    if !list.contains(&p) {
        list.push(p);
    }
    set_chests(&*host, state, key, &list);
    let what = if key == TRADER_INPUTS { "input" } else { "output" };
    say(host, format!("Villager Trader: {what} chest at {} {} {} ({} {what} chests)", p[0], p[1], p[2], list.len()));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_sizes() {
        assert_eq!(box_len(Some("minecraft:generic_9x3")), Some(27));
        assert_eq!(box_len(Some("minecraft:generic_9x6")), Some(54));
        assert_eq!(box_len(Some("minecraft:shulker_box")), Some(27));
        assert_eq!(box_len(Some("minecraft:merchant")), None);
        assert_eq!(box_len(None), None);
    }
}
