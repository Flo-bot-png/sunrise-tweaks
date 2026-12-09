//! Villager Trader, im Handelsfenster:
//!
//! - **Trade all** (Knopf): den gewählten Handel so oft wie möglich. Den Handel in der Liste
//!   drücken (das Spiel legt die Bezahlung aus dem Inventar ein und sagt dem Server, welcher Handel
//!   gemeint ist), das Ergebnis mit Shift-Klick nehmen (das Spiel handelt dabei, solange die
//!   Bezahlung reicht), wiederholen, bis der Handel ausverkauft ist, die Bezahlung fehlt oder kein
//!   Platz mehr ist.
//! - **Remember** (Knopf): den gewählten Handel merken (`.trade forget` vergisst ihn).
//! - **One-click:** geht das Handelsfenster eines Dorfbewohners auf, der den gemerkten Handel hat,
//!   handelt er ihn gleich so oft wie möglich und schließt das Fenster wieder (abschaltbar).
//!
//! Alles über die normalen Knöpfe und Klicks des Handelsfensters. Der Bot, der von selbst von
//! Dorfbewohner zu Dorfbewohner geht, steht in `miner/trader.rs`.

use std::sync::atomic::{AtomicU8, Ordering};

use mod_api::*;

use crate::State;

pub const TRADER_BUTTONS: &str = "trader.buttons";
pub const TRADER_ONE_CLICK: &str = "trader.one_click";
pub const TRADER_CLOSE: &str = "trader.close_after";

const TRADE_ALL: u8 = 1;
const REMEMBER: u8 = 2;

/// Ein Knopf wurde gedrückt: der nächste Tick führt es aus.
static REQUEST: AtomicU8 = AtomicU8::new(0);

/// Plätze im Handelsmenü: Bezahlung 1 und 2, Ergebnis.
const PAY_A: usize = 0;
const PAY_B: usize = 1;
const RESULT: usize = 2;
/// So viele Handel zeigt die Liste ohne Blättern.
const VISIBLE_TRADES: usize = 7;

/// Ein gemerkter Handel: die Gegenstände der Bezahlung und das Ergebnis (mit Komponenten, z. B.
/// welches verzauberte Buch).
#[derive(Clone, Debug)]
pub struct Trade {
    pub cost_a: String,
    pub cost_b: Option<String>,
    pub result: ItemStack,
}

#[derive(Default)]
pub struct Trader {
    pub trade: Option<Trade>,
    job: Option<Job>,
    /// War im letzten Tick ein Handelsfenster offen (zum Erkennen, dass eins aufgeht)?
    was_open: bool,
    /// Was der letzte Handel brachte (für den Bot).
    pub last: Option<Outcome>,
    /// Der Bot öffnet gleich ein Handelsfenster: dann den gemerkten Handel handeln (auch ohne
    /// One-click) und das Fenster schließen.
    pub bot_request: bool,
}

/// Ergebnis eines Handels im Fenster: wie oft, ob danach ausverkauft, und was ein Handel kostet.
#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub traded: u32,
    pub sold_out: bool,
    pub need_a: u32,
    pub need_b: u32,
}

struct Job {
    index: usize,
    /// Bezahlung liegt ein: jetzt das Ergebnis nehmen.
    take: bool,
    ticks: u32,
    traded: u32,
    uses_before: i32,
    close: bool,
    /// Zuletzt gesehene Handelszahl, und wie oft seither genommen wurde, ohne dass sie stieg
    /// (der Server bestätigt erst einen Tick später: erst nach mehreren Versuchen aufhören).
    last_uses: i32,
    stalls: u32,
    /// Wie oft nach dem Drücken nichts im Ergebnisplatz lag.
    empty: u32,
}

pub fn busy(state: &State) -> bool {
    state.trader.job.is_some()
}

fn id_of(h: &dyn Host, st: &ItemStack) -> String {
    st.item().id(h).unwrap_or("").to_owned()
}

fn short(id: &str) -> String {
    id.trim_start_matches("minecraft:").replace('_', " ")
}

/// Passt ein Angebot zum gemerkten Handel?
pub fn matches(h: &dyn Host, offer: &MerchantOffer, t: &Trade) -> bool {
    offer.cost_a(h).is_some_and(|a| id_of(h, &a) == t.cost_a)
        && offer.cost_b().map(|b| id_of(h, &b)) == t.cost_b
        && offer.result.same_item(&t.result)
        && offer.result.same_components(&t.result)
}

/// Das offene Handelsmenü und seine Angebote.
pub fn merchant(host: &dyn ClientHost) -> Option<(MenuRef, Vec<MerchantOffer>)> {
    let h: &dyn Host = host;
    let menu = host.local_player().and_then(|p| p.container_menu(h))?;
    let offers = menu.merchant_offers(host).ok().flatten()?;
    Some((menu, offers))
}

/// Der gewählte Handel: der, dessen Bezahlung gerade in den beiden Plätzen liegt.
fn selected(h: &dyn Host, menu: MenuRef, offers: &[MerchantOffer]) -> Option<usize> {
    let a = menu.slot(h, PAY_A).flatten()?;
    let b = menu.slot(h, PAY_B).flatten();
    offers.iter().position(|o| {
        o.cost_a(h).is_some_and(|c| c.same_item(&a))
            && match (o.cost_b(), &b) {
                (Some(c), Some(b)) => c.same_item(b),
                (None, None) => true,
                _ => false,
            }
    })
}

// ------------------------------------------------------------------ Knöpfe

/// Im Handelsfenster rechts daneben: „Trade all“ und „Remember“.
pub fn screen_init(screen: &ScreenView<'_>, widgets: &mut dyn ScreenWidgets) {
    if screen.menu != Some("minecraft:merchant") {
        return;
    }
    let [x, y, w, _] = screen.rect;
    for (i, (label, req)) in [("Trade all", TRADE_ALL), ("Remember", REMEMBER)].into_iter().enumerate() {
        let rect = [x + w + 3.0, y + 2.0 + 16.0 * i as f32, 62.0, 14.0];
        widgets.add_button(Button::new(rect, Text::literal(label), move |_, _| REQUEST.store(req, Ordering::Relaxed)));
    }
}

/// Die Handelsknöpfe der Liste (die ersten sieben), von oben nach unten.
fn trade_buttons(host: &mut dyn ClientHost) -> Vec<ScreenWidgetId> {
    let Some(w) = host.screen_widgets() else {
        return Vec::new();
    };
    let mut b: Vec<([f32; 4], ScreenWidgetId)> = w
        .children()
        .iter()
        .filter(|c| c.visible && (c.rect[2] - 88.0).abs() < 1.0 && (c.rect[3] - 20.0).abs() < 1.0)
        .map(|c| (c.rect, c.id))
        .collect();
    b.sort_by(|p, q| p.0[1].total_cmp(&q.0[1]));
    b.into_iter().map(|(_, id)| id).collect()
}

/// Einen Handel in der Liste drücken (wie ein Mausklick). `false`: nicht in den ersten sieben.
fn press_trade(host: &mut dyn ClientHost, index: usize) -> bool {
    if index >= VISIBLE_TRADES {
        return false;
    }
    let Some(id) = trade_buttons(host).get(index).copied() else {
        return false;
    };
    host.screen_widgets().is_some_and(|w| w.press(id))
}

/// Ohne Knopf (Handel weiter unten in der Liste): die Bezahlung von Hand in die beiden Plätze legen.
fn fill_by_hand(host: &mut dyn ClientHost, menu: MenuRef, offer: &MerchantOffer) -> bool {
    let h: &dyn Host = &*host;
    let mut clicks = Vec::new();
    for (pay, want) in [(PAY_A, offer.cost_a(h)), (PAY_B, offer.cost_b())] {
        let Some(want) = want else {
            continue;
        };
        if menu.slot(h, pay).flatten().is_some() {
            continue;
        }
        let Some(src) = (3..39).find(|i| menu.slot(h, *i).flatten().is_some_and(|s| s.same_item(&want))) else {
            return false;
        };
        let pick = |i: usize| MenuClick::Pickup { slot: Some(i), button: MouseButton::Left };
        clicks.extend([pick(src), pick(pay), pick(src)]);
    }
    !clicks.is_empty() && menu.click(host, &clicks)
}

fn start(state: &mut State, index: usize, uses: i32, close: bool) {
    state.trader.job = Some(Job { index, take: false, ticks: 0, traded: 0, uses_before: uses, close, last_uses: uses, stalls: 0, empty: 0 });
}

/// Jeden Tick: Knöpfe annehmen, One-click beim Öffnen, den laufenden Handel ein Stück weiter.
pub fn tick(host: &mut dyn ClientHost, state: &mut State) {
    let req = REQUEST.swap(0, Ordering::Relaxed);
    let found = merchant(&*host);
    let open = found.is_some();
    let opened = open && !state.trader.was_open;
    state.trader.was_open = open;
    let Some((menu, offers)) = found else {
        state.trader.job = None;
        return;
    };
    let h: &dyn Host = &*host;
    match req {
        TRADE_ALL | REMEMBER => match selected(h, menu, &offers) {
            Some(i) if req == TRADE_ALL => start(state, i, offers[i].uses, false),
            Some(i) => {
                let o = &offers[i];
                let t = Trade {
                    cost_a: o.cost_a(h).map(|a| id_of(h, &a)).unwrap_or_default(),
                    cost_b: o.cost_b().map(|b| id_of(h, &b)),
                    result: o.result.clone(),
                };
                let line = format!("Trader: remembered {} -> {}", short(&t.cost_a), short(&id_of(h, &t.result)));
                state.trader.trade = Some(t);
                let _ = host.chat_line(Text::literal(line));
            }
            None => {
                let _ = host.chat_line(Text::literal("Trader: click a trade in the list first"));
            }
        },
        _ => {}
    }
    // One-click (oder der Bot): das Fenster ging eben auf und hat den gemerkten Handel.
    let bot = opened && std::mem::take(&mut state.trader.bot_request);
    if opened && state.trader.job.is_none() && (bot || state.cfg.get_bool(TRADER_ONE_CLICK, true)) {
        let h: &dyn Host = &*host;
        if let Some(i) = state.trader.trade.as_ref().and_then(|t| offers.iter().position(|o| matches(h, o, t))) {
            let close = bot || state.cfg.get_bool(TRADER_CLOSE, true);
            start(state, i, offers[i].uses, close);
        }
    }
    if let Some(mut job) = state.trader.job.take() {
        if job_step(host, menu, &offers, &mut job) {
            state.trader.job = Some(job);
        } else {
            let h: &dyn Host = &*host;
            let o = offers.get(job.index);
            let out = o.is_some_and(|o| o.out_of_stock());
            let need_a = o.and_then(|o| o.cost_a_count(h)).unwrap_or(1);
            let need_b = o.and_then(|o| o.cost_b()).map_or(0, |b| b.count());
            state.trader.last = Some(Outcome { traded: job.traded, sold_out: out, need_a, need_b });
            if job.close {
                let _ = menu.close(host);
            }
            if job.traded > 0 || job.close {
                let why = if out { "sold out" } else { "no more payment or no room" };
                let _ = host.chat_line(Text::literal(format!("Trader: traded {} times ({why})", job.traded)));
            }
        }
    }
}

/// Ein Schritt: Bezahlung einlegen lassen, dann das Ergebnis nehmen. `false`: fertig.
fn job_step(host: &mut dyn ClientHost, menu: MenuRef, offers: &[MerchantOffer], job: &mut Job) -> bool {
    job.ticks += 1;
    let Some(offer) = offers.get(job.index) else {
        return false;
    };
    // Wie oft gehandelt wurde, zählt das Angebot selbst mit.
    job.traded = (offer.uses - job.uses_before).max(0) as u32;
    if offer.uses > job.last_uses {
        job.last_uses = offer.uses;
        job.stalls = 0;
    }
    // Mehrmals genommen, ohne dass gehandelt wurde: kein Platz mehr im Inventar.
    if offer.out_of_stock() || job.ticks > 20 * 60 || job.stalls > 4 {
        return false;
    }
    let h: &dyn Host = &*host;
    if menu.carried(h).flatten().is_some() {
        return false;
    }
    if !job.take {
        if !press_trade(host, job.index) {
            let _ = fill_by_hand(host, menu, offer);
        }
        job.take = true;
        return true;
    }
    job.take = false;
    let h: &dyn Host = &*host;
    match menu.slot(h, RESULT).flatten() {
        Some(r) if r.same_item(&offer.result) => {
            job.empty = 0;
            job.stalls += 1;
            let _ = menu.click(host, &[MenuClick::QuickMove { slot: RESULT }]);
            true
        }
        // Nach dem Drücken nichts im Ergebnis: keine Bezahlung mehr (zweimal nachsehen, falls die
        // Bezahlung einen Tick später kommt).
        _ => {
            job.empty += 1;
            job.empty < 3
        }
    }
}

/// `.trade forget`: den gemerkten Handel vergessen.
pub fn chat(host: &mut dyn ClientHost, state: &mut State, text: &str) -> bool {
    match text {
        ".trade forget" => {
            state.trader.trade = None;
            let _ = host.chat_line(Text::literal("Trader: forgot the trade"));
            true
        }
        ".trade" => {
            let line = match &state.trader.trade {
                Some(t) => {
                    let h: &dyn Host = &*host;
                    let b = t.cost_b.as_deref().map(|b| format!(" + {}", short(b))).unwrap_or_default();
                    format!("Trader: remembered {}{b} -> {}", short(&t.cost_a), short(&id_of(h, &t.result)))
                }
                None => "Trader: no trade remembered (open a villager, click a trade, press Remember)".to_owned(),
            };
            let _ = host.chat_line(Text::literal(line));
            true
        }
        _ => false,
    }
}
