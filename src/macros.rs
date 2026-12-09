//! Macros: eine Taste schickt eine eigene Chat-Nachricht, einen /Befehl oder einen .Befehl dieser
//! Mod. Zehn Plätze; der Text kommt mit `.macro <1-10> <text>`, die Taste im Menü (oder unter
//! Optionen → Steuerung). Eine gehaltene Taste sendet nur einmal: die Tastenwiederholung zählt
//! sonst wie ein neuer Druck.

use mod_api::*;
#[allow(unused_imports)]
use crate::compat::InputCompat;

use crate::State;

pub const MACROS_ON: &str = "macros.enabled";
pub const COUNT: usize = 10;
pub const KEYS: [&str; COUNT] =
    ["macro_1", "macro_2", "macro_3", "macro_4", "macro_5", "macro_6", "macro_7", "macro_8", "macro_9", "macro_10"];
/// Länger nimmt der Server keine Chat-Nachricht.
const MAX_LEN: usize = 256;

#[derive(Default)]
pub struct Macros {
    /// Taste war im letzten Tick unten: weitere Klicks sind Tastenwiederholung, kein neuer Druck.
    held: [bool; COUNT],
}

fn text_key(slot: usize) -> String {
    format!("macros.{slot}")
}

/// Der Text von Platz `slot` (1–10), wenn einer gesetzt ist.
pub fn text(state: &State, slot: usize) -> Option<String> {
    state.cfg.get_str(&text_key(slot)).map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned)
}

/// Jeden Tick: neu gedrückte Makro-Tasten. `.`-Befehle laufen gleich hier; Chat und /Befehle
/// kommen zurück und werden erst gesendet, wenn der Zustand nicht mehr gesperrt ist (`send_chat`
/// ruft den eigenen Chat-Hook dieser Mod auf).
pub fn tick(host: &mut dyn ClientHost, state: &mut State) -> Vec<String> {
    let on = state.cfg.get_bool(MACROS_ON, true);
    let mut out = Vec::new();
    for (i, id) in KEYS.iter().enumerate() {
        let mut clicks = 0;
        while host.consume_click(crate::MOD_ID, id) {
            clicks += 1;
        }
        let fire = fresh_press(clicks, state.macros.held[i]);
        state.macros.held[i] = host.is_down(crate::MOD_ID, id);
        if !fire || !on || !host.playing() {
            continue;
        }
        let Some(text) = text(state, i + 1) else {
            continue;
        };
        if text.starts_with('.') {
            let _ = crate::dot_command(host, state, &text);
        } else {
            out.push(clip(&text));
        }
    }
    out
}

/// Ein neuer Druck: mindestens ein Klick, und die Taste war im letzten Tick nicht schon unten.
fn fresh_press(clicks: u32, was_down: bool) -> bool {
    clicks > 0 && !was_down
}

fn clip(text: &str) -> String {
    text.chars().take(MAX_LEN).collect()
}

/// Kurz für das Menü: höchstens `max` Zeichen, sonst mit „…“.
pub fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        text.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

#[derive(Debug, PartialEq)]
enum Cmd {
    List,
    Show(usize),
    Clear(usize),
    Set(usize, String),
    Usage,
}

/// Was nach `.macro` steht.
fn parse(rest: &str) -> Cmd {
    let rest = rest.trim();
    if rest.is_empty() || rest == "list" {
        return Cmd::List;
    }
    let (first, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let Some(slot) = first.parse::<usize>().ok().filter(|n| (1..=COUNT).contains(n)) else {
        return Cmd::Usage;
    };
    match tail.trim_start() {
        "" => Cmd::Show(slot),
        "clear" => Cmd::Clear(slot),
        text => Cmd::Set(slot, text.to_owned()),
    }
}

/// Chat: `.macro` / `.macro list`, `.macro <1-10> <text>`, `.macro <1-10> clear`, `.macro <1-10>`.
pub fn chat(host: &mut dyn ClientHost, state: &mut State, line: &str) -> bool {
    let Some(rest) = line.strip_prefix(".macros").or_else(|| line.strip_prefix(".macro")) else {
        return false;
    };
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return false;
    }
    let say = |host: &mut dyn ClientHost, line: String| {
        let _ = host.chat_line(Text::literal(line));
    };
    match parse(rest) {
        Cmd::List => {
            let mut any = false;
            for slot in 1..=COUNT {
                if let Some(t) = text(state, slot) {
                    any = true;
                    let key = host.mod_key(crate::MOD_ID, KEYS[slot - 1]).map(|(k, _)| k).unwrap_or_default();
                    say(host, format!("Macro {slot} [{}]: {t}", crate::gui::key_name(&key)));
                }
            }
            if !any {
                say(host, "No macros yet.".to_owned());
            }
            say(host, "Set one: .macro <1-10> <text or /command>, remove: .macro <1-10> clear. Keys: menu > Player > Macros.".to_owned());
        }
        Cmd::Show(slot) => match text(state, slot) {
            Some(t) => say(host, format!("Macro {slot}: {t}")),
            None => say(host, format!("Macro {slot} is empty: .macro {slot} <text>")),
        },
        Cmd::Clear(slot) => {
            state.cfg.set(&*host, &text_key(slot), String::new());
            say(host, format!("Macro {slot} cleared"));
        }
        Cmd::Set(slot, t) => {
            let t = clip(&t);
            state.cfg.set(&*host, &text_key(slot), t.clone());
            say(host, format!("Macro {slot}: {t}"));
        }
        Cmd::Usage => say(host, "Usage: .macro <1-10> <text or /command>, .macro <1-10> clear, .macro list".to_owned()),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_macro_commands() {
        assert_eq!(parse(""), Cmd::List);
        assert_eq!(parse(" list"), Cmd::List);
        assert_eq!(parse(" 3"), Cmd::Show(3));
        assert_eq!(parse(" 3 clear"), Cmd::Clear(3));
        assert_eq!(parse(" 1 Hello  world!"), Cmd::Set(1, "Hello  world!".to_owned()));
        assert_eq!(parse(" 10 /home"), Cmd::Set(10, "/home".to_owned()));
        assert_eq!(parse(" 2 .trees"), Cmd::Set(2, ".trees".to_owned()));
        assert_eq!(parse(" 11 hi"), Cmd::Usage);
        assert_eq!(parse(" 0 hi"), Cmd::Usage);
        assert_eq!(parse(" x hi"), Cmd::Usage);
    }

    #[test]
    fn a_held_key_sends_once() {
        assert!(fresh_press(1, false));
        assert!(!fresh_press(3, true));
        assert!(!fresh_press(0, false));
    }

    #[test]
    fn long_text_is_cut() {
        assert_eq!(clip(&"a".repeat(300)).chars().count(), MAX_LEN);
        assert_eq!(short("Hello world", 20), "Hello world");
        assert_eq!(short("Hello world", 6), "Hello…");
    }
}
