//! Das Klick-Menü: eine Taste (Standard: rechte Shift-Taste) öffnet über dem Spiel ein Menü
//! mit einem Fenster pro Kategorie.
//!
//! - **Linksklick** auf ein Modul schaltet es an/aus.
//! - **Rechtsklick** auf ein Modul klappt seine Einstellungen auf/zu.
//! - Einstellungen: Klick schaltet/wechselt; Zahlen: links = weniger, rechts = mehr (oder Mausrad).
//! - **Taste:** anklicken, dann die neue Taste drücken (Esc = abbrechen, Entf/Rücktaste = keine).
//! - Fenster lassen sich an der Titelleiste verschieben. Escape schließt das Menü.

use mod_api::*;
#[allow(unused_imports)]
use crate::compat::{InputCompat, InventoryCompat, LevelCompat};

use crate::{MOD_ID, State, UNBOUND};

pub const KEY_GUI: &str = "open_gui";

const HEADER_H: f32 = 16.0;
const ROW_H: f32 = 13.0;
const OPT_H: f32 = 12.0;
const SLIDER_H: f32 = 6.0;
const GAP: f32 = 4.0;
const MARGIN: f32 = 4.0;

// Aussehen: Themen, Akzentfarbe, Deckkraft (Menü-Fenster „Menu“ → „Look“).
const LISTEN: u32 = 0xFFFF_D24A;
const MARK: u32 = 0xFFFF_C83C;

pub const THEME: &str = "gui.theme";
pub const ACCENT: &str = "gui.accent";
pub const HEADER_STYLE: &str = "gui.header_style";
pub const OPACITY: &str = "gui.opacity";
pub const WIDTH: &str = "gui.width";
pub const OUTLINE: &str = "gui.outline";
pub const DIM_BG: &str = "gui.dim";
pub const ACCENT_BAR: &str = "gui.on_bar";
pub const SHOW_DESC: &str = "gui.hints";
pub const EDIT: &str = "gui.edit";

/// Ein Thema: Fenster, Titel (oben, unten), Einstellungen, Texte, Akzent, Schiene.
pub struct Theme {
    pub bg: u32,
    pub head: (u32, u32),
    pub opt_bg: u32,
    pub text: u32,
    pub dim: u32,
    pub on: u32,
    pub track: u32,
    pub hover: u32,
    /// Titel und Akzent laufen durch alle Farben.
    pub rainbow: bool,
}

pub const THEME_NAMES: [&str; 10] =
    ["Violet", "Midnight", "Crimson", "Emerald", "Sunset", "Ocean", "Mono", "Glass", "Rainbow", "Terminal"];

pub static THEMES: [Theme; 10] = [
    Theme { bg: 0xFF12_1218, head: (0xFF7C_4DE0, 0xFF4B_2A9A), opt_bg: 0xFF0B_0B10, text: 0xFFE6_E6E6, dim: 0xFF8A_8A93, on: 0xFFB0_8CFF, track: 0xFF3A_3A44, hover: 0x40FF_FFFF, rainbow: false },
    Theme { bg: 0xFF0D_1220, head: (0xFF25_63EB, 0xFF17_2554), opt_bg: 0xFF08_0C16, text: 0xFFE2_E8F0, dim: 0xFF7D_8BA3, on: 0xFF60_A5FA, track: 0xFF26_3248, hover: 0x3060_A5FA, rainbow: false },
    Theme { bg: 0xFF18_0C0E, head: (0xFFDC_2626, 0xFF7F_1D1D), opt_bg: 0xFF10_0708, text: 0xFFF5_E6E6, dim: 0xFF9A_7F82, on: 0xFFF8_7171, track: 0xFF44_2A2E, hover: 0x30F8_7171, rainbow: false },
    Theme { bg: 0xFF0C_1612, head: (0xFF10_B981, 0xFF06_5F46), opt_bg: 0xFF07_0F0B, text: 0xFFE6_F5EE, dim: 0xFF7F_9A8C, on: 0xFF34_D399, track: 0xFF24_3E33, hover: 0x3034_D399, rainbow: false },
    Theme { bg: 0xFF1A_1012, head: (0xFFF9_7316, 0xFFDB_2777), opt_bg: 0xFF12_0A0C, text: 0xFFFF_EDE0, dim: 0xFFA8_8A86, on: 0xFFFD_BA74, track: 0xFF4A_2F33, hover: 0x30FD_BA74, rainbow: false },
    Theme { bg: 0xFF08_1A1F, head: (0xFF06_B6D4, 0xFF0E_5A72), opt_bg: 0xFF05_1114, text: 0xFFE0_FAFF, dim: 0xFF7A_9AA3, on: 0xFF67_E8F9, track: 0xFF1E_3D45, hover: 0x3067_E8F9, rainbow: false },
    Theme { bg: 0xFF10_1010, head: (0xFF4A_4A4A, 0xFF1C_1C1C), opt_bg: 0xFF08_0808, text: 0xFFF0_F0F0, dim: 0xFF88_8888, on: 0xFFFF_FFFF, track: 0xFF38_3838, hover: 0x30FF_FFFF, rainbow: false },
    Theme { bg: 0x9020_2430, head: (0x90FF_FFFF, 0x40FF_FFFF), opt_bg: 0x7010_1218, text: 0xFFFF_FFFF, dim: 0xFFC8_CCD8, on: 0xFFB8_E0FF, track: 0x80FF_FFFF, hover: 0x40FF_FFFF, rainbow: false },
    Theme { bg: 0xFF10_1014, head: (0xFFFF_0000, 0xFF80_0000), opt_bg: 0xFF09_090C, text: 0xFFEE_EEEE, dim: 0xFF8A_8A93, on: 0xFFFF_FFFF, track: 0xFF34_343C, hover: 0x30FF_FFFF, rainbow: true },
    Theme { bg: 0xFF00_0A02, head: (0xFF00_C832, 0xFF00_5014), opt_bg: 0xFF00_0601, text: 0xFF33_FF66, dim: 0xFF1F_9A3F, on: 0xFFA6_FFB8, track: 0xFF0B_3A18, hover: 0x3033_FF66, rainbow: false },
];

pub const ACCENT_NAMES: [&str; 11] =
    ["Theme", "Purple", "Blue", "Cyan", "Green", "Yellow", "Orange", "Red", "Pink", "White", "Rainbow"];
const ACCENTS: [u32; 11] =
    [0, 0xFFB0_8CFF, 0xFF60_A5FA, 0xFF67_E8F9, 0xFF4A_DE80, 0xFFFA_CC15, 0xFFFB_923C, 0xFFF8_7171, 0xFFF4_72B6, 0xFFFF_FFFF, 0];

/// Farben, die man einem Modul geben kann (Bearbeiten-Modus, „#“).
pub const MODULE_COLORS: [u32; 10] =
    [0, 0xFFFF_5555, 0xFFFF_A040, 0xFFFF_E050, 0xFF55_FF77, 0xFF55_E8FF, 0xFF66_99FF, 0xFFC0_80FF, 0xFFFF_77CC, 0xFFFF_FFFF];

/// Die Farben dieses Bildes.
pub struct Pal {
    pub bg: u32,
    pub opt_bg: u32,
    pub text: u32,
    pub dim: u32,
    pub on: u32,
    pub track: u32,
    pub hover: u32,
    pub rainbow: bool,
    pub head: (u32, u32),
    pub style: usize,
    pub outline: bool,
    pub bar: bool,
    pub time: f32,
}

fn with_alpha(argb: u32, f: f32) -> u32 {
    let a = ((argb >> 24) as f32 * f).round().clamp(0.0, 255.0) as u32;
    (a << 24) | (argb & 0xFF_FFFF)
}

/// Farbe aus dem Farbkreis (0..1), voll gesättigt.
pub fn hue(h: f32) -> u32 {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let c = |v: f32| ((v * 0.75 + 0.25) * 255.0) as u32;
    0xFF00_0000 | (c(r) << 16) | (c(g) << 8) | c(b)
}

fn darker(argb: u32, f: f32) -> u32 {
    let ch = |s: u32| ((((argb >> s) & 0xFF) as f32) * f) as u32;
    (argb & 0xFF00_0000) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

thread_local! {
    static START: std::time::Instant = std::time::Instant::now();
}

pub fn palette(state: &State) -> Pal {
    let t = &THEMES[state.cfg.get_usize(THEME, 0).min(THEMES.len() - 1)];
    let opacity = (state.cfg.get_f64(OPACITY, 88.0) / 100.0).clamp(0.3, 1.0) as f32;
    let accent = state.cfg.get_usize(ACCENT, 0).min(ACCENTS.len() - 1);
    let time = START.with(|s| s.elapsed().as_secs_f32());
    let rainbow = t.rainbow || accent == ACCENTS.len() - 1;
    let on = if rainbow { hue(time * 0.15) } else if accent == 0 { t.on } else { ACCENTS[accent] };
    let head = if accent == 0 || rainbow { t.head } else { (on, darker(on, 0.5)) };
    Pal {
        bg: with_alpha(t.bg, opacity),
        opt_bg: with_alpha(t.opt_bg, opacity),
        text: t.text,
        dim: t.dim,
        on,
        track: t.track,
        hover: t.hover,
        rainbow,
        head,
        style: state.cfg.get_usize(HEADER_STYLE, 0),
        outline: state.cfg.get_bool(OUTLINE, false),
        bar: state.cfg.get_bool(ACCENT_BAR, true),
        time,
    }
}

impl Pal {
    /// Titelfarben des Fensters `c` (beim Regenbogen je Fenster etwas versetzt).
    fn head_of(&self, c: usize) -> (u32, u32) {
        if self.rainbow {
            let h = hue(self.time * 0.15 + c as f32 * 0.09);
            (h, darker(h, 0.45))
        } else {
            self.head
        }
    }
}

/// Wie ein Modul an- und ausgeht.
pub enum Enable {
    /// Ein An/Aus-Wert aus der Konfiguration, mit Standardwert.
    Setting(&'static str, bool),
    /// Der Autoclicker (läuft nur, solange das Spiel offen ist).
    Clicker,
    /// Legit Mine (startet beim Anschalten in Blickrichtung).
    Miner,
    /// Return Home (läuft zum Wegpunkt).
    Home,
    /// Clear Area (baut den gewählten Bereich ab).
    Clear,
    /// Path Maker (Myzel zu Trampelpfad).
    Paths,
    /// Raid Farmer, Pillar Farmer, Highway Builder.
    Raid,
    Pillar,
    Highway,
    /// Nur ein Fenster mit Einstellungen (Klick klappt es auf).
    Panel,
    /// Freecam (läuft nur, solange das Spiel offen ist).
    Freecam,
    /// Tree Farm.
    Trees,
    /// Villager Trader (Bot).
    TraderBot,
}

/// Eine Einstellung unter einem Modul.
pub enum Opt {
    Toggle { key: &'static str, label: &'static str, default: bool },
    Choice { key: &'static str, label: &'static str, options: &'static [&'static str] },
    Range { key: &'static str, label: &'static str, min: f64, max: f64, step: f64, default: f64 },
    /// Eine Taste aus Optionen → Steuerung (dieselbe, dort bleibt sie gleich).
    Bind { id: &'static str },
    /// Wie `Bind`, mit eigenem Namen (wenn ein Modul mehrere Tasten hat).
    BindAs { id: &'static str, label: &'static str },
    /// Eine Unterkategorie: klappt ihre Einstellungen auf (immer nur eine zur Zeit offen,
    /// damit das Fenster nicht zu lang wird).
    Group { label: &'static str, opts: &'static [Opt] },
    /// Zwei An/Aus-Werte nebeneinander in einer Zeile (Schlüssel, Name, Standard).
    Pair { left: (&'static str, &'static str, bool), right: Option<(&'static str, &'static str, bool)> },
    /// Ein Knopf (z. B. „Set home here“); rechts steht der aktuelle Wert (siehe `action_value`).
    Action { id: &'static str, label: &'static str },
    /// Nur ein Hinweis (nicht anklickbar).
    Info { label: &'static str },
    /// Ein Makro-Platz (1–10): links sein Text, rechts seine Taste; Klick wählt die Taste.
    Macro { slot: usize },
}

pub struct Module {
    pub name: &'static str,
    pub desc: &'static str,
    pub enable: Enable,
    pub opts: &'static [Opt],
}

pub struct Category {
    pub name: &'static str,
    pub modules: &'static [Module],
}

pub static CATEGORIES: [Category; 6] = [
    Category {
        name: "Visuals",
        modules: &[
            Module {
                name: "Light Overlay",
                desc: "Red: mobs can always spawn here. Yellow: only at night.",
                enable: Enable::Setting(crate::LIGHT_ON, false),
                opts: &[
                    Opt::Range {
                        key: crate::LIGHT_RANGE,
                        label: "Range",
                        min: 4.0,
                        max: 16.0,
                        step: 1.0,
                        default: 8.0,
                    },
                    Opt::Toggle { key: crate::LIGHT_NIGHT, label: "Show yellow", default: true },
                    Opt::Bind { id: crate::KEY_LIGHT },
                ],
            },
            Module {
                name: "Fullbright",
                desc: "See in the dark: everything is lit as with Night Vision, without its icon. Only on your screen; the server sees nothing.",
                enable: Enable::Setting(crate::FULLBRIGHT, false),
                opts: &[Opt::Bind { id: crate::KEY_FULLBRIGHT }],
            },
            Module {
                name: "No Darkness",
                desc: "No fog wall from the Darkness effect (Warden). The pulsing dimming stays on this Sunrise build.",
                enable: Enable::Setting(crate::NO_DARKNESS, false),
                opts: &[Opt::Bind { id: crate::KEY_DARKNESS }],
            },
            Module {
                name: "No Pumpkin",
                desc: "No blurry view while you wear a carved pumpkin (endermen still leave you alone). Only on your screen.",
                enable: Enable::Setting(crate::NO_PUMPKIN, false),
                opts: &[Opt::Bind { id: crate::KEY_PUMPKIN }],
            },
            Module {
                name: "Weather",
                desc: "Clear weather on your screen: no rain or snow falling, no splashes, no rain sound. The sky still turns grey while it really rains (this Sunrise build doesn't let mods change that). Switches Sunrise's own Weather setting off while on, and back on after.",
                enable: Enable::Setting(crate::WEATHER_ON, false),
                opts: &[
                    Opt::Info { label: "Rain and thunder can't be shown on this build" },
                    Opt::Bind { id: crate::KEY_WEATHER },
                ],
            },
            Module {
                name: "Spheres",
                desc: "Spheres only you see: around you, or around blocks you pick. Spawn radius, spawners and more.",
                enable: Enable::Setting(crate::sphere::SPHERE_ON, false),
                opts: &[
                    Opt::Choice { key: crate::sphere::SPHERE_PRESET, label: "Size", options: &crate::sphere::PRESET_NAMES },
                    Opt::Range { key: crate::sphere::SPHERE_RADIUS, label: "Custom radius", min: 1.0, max: 160.0, step: 1.0, default: 24.0 },
                    Opt::Choice { key: crate::sphere::SPHERE_COLOR, label: "Colour", options: &crate::sphere::COLOR_NAMES },
                    Opt::Choice { key: crate::sphere::SPHERE_DETAIL, label: "Lines", options: &["Few", "Normal", "Many"] },
                    Opt::Pair { left: (crate::sphere::SPHERE_ME, "Around me", true), right: Some((crate::sphere::SPHERE_WALLS, "See through", true)) },
                    Opt::Toggle { key: crate::sphere::SPHERE_LABELS, label: "Show radius", default: true },
                    Opt::Action { id: ACTION_SPHERE_ADD, label: "Add at block" },
                    Opt::Action { id: ACTION_SPHERE_HERE, label: "Add at my feet" },
                    Opt::Action { id: ACTION_SPHERE_REMOVE, label: "Remove nearest" },
                    Opt::Action { id: ACTION_SPHERE_CLEAR, label: "Remove all" },
                    Opt::Info { label: "Chat: .sphere add [r] / here / list" },
                ],
            },
            Module {
                name: "Free Look",
                desc: "Hold the key to look around freely while you keep walking straight; let go and the view snaps back. Key mode Toggle: one press on, the next off.",
                enable: Enable::Panel,
                opts: &[
                    Opt::Choice {
                        key: crate::FREELOOK_MODE,
                        label: "Key mode",
                        options: &["Hold", "Toggle"],
                    },
                    Opt::Range {
                        key: crate::FREELOOK_DIST,
                        label: "Distance",
                        min: 0.0,
                        max: 10.0,
                        step: 1.0,
                        default: 4.0,
                    },
                    Opt::Bind { id: crate::KEY_FREELOOK },
                ],
            },
            Module {
                name: "Zoom",
                desc: "Hold the key to zoom in like a spyglass; let go and it's off again. Mouse wheel while zooming: closer or wider. The mouse turns slower while zoomed.",
                enable: Enable::Panel,
                opts: &[
                    Opt::Range { key: crate::zoom::ZOOM_FACTOR, label: "Zoom", min: 2.0, max: 10.0, step: 0.5, default: 4.0 },
                    Opt::Toggle { key: crate::zoom::ZOOM_SMOOTH, label: "Smooth zoom", default: true },
                    Opt::Toggle { key: crate::zoom::ZOOM_CINEMATIC, label: "Smooth camera", default: false },
                    Opt::Bind { id: crate::zoom::KEY_ZOOM },
                ],
            },
            Module {
                name: "Freecam",
                desc: "Fly the camera around while your player stays put. WASD, Space up, Shift down, Sprint faster. The server sees you standing still.",
                enable: Enable::Freecam,
                opts: &[
                    Opt::Range { key: crate::freecam::FREECAM_SPEED, label: "Speed", min: 0.1, max: 5.0, step: 0.1, default: 1.0 },
                    Opt::Bind { id: crate::freecam::KEY_FREECAM },
                ],
            },
        ],
    },
    Category {
        name: "Combat",
        modules: &[
            Module {
                name: "Autoclicker",
                desc: "Clicks for you: left or right, by CPS or at full cooldown.",
                enable: Enable::Clicker,
                opts: &[
                    Opt::Choice {
                        key: crate::CLICKER_BUTTON,
                        label: "Button",
                        options: &["Left", "Right"],
                    },
                    Opt::Range {
                        key: crate::CLICKER_CPS,
                        label: "CPS",
                        min: 1.0,
                        max: 20.0,
                        step: 1.0,
                        default: 10.0,
                    },
                    Opt::Toggle { key: crate::CLICKER_COOLDOWN, label: "Cooldown", default: true },
                    Opt::Toggle { key: crate::OVERLAY_CLICKER, label: "HUD", default: true },
                    Opt::Bind { id: crate::KEY_CLICKER },
                ],
            },
            Module {
                name: "Inventory Tweaks",
                desc: "Buttons beside inventory and chest windows: Sort, Sort inv, Deposit (what the chest already has), Take all. Auto Refill puts the same item back into a hotbar slot that ran empty.",
                enable: Enable::Setting(crate::inventory::INV_BUTTONS, true),
                opts: &[
                    Opt::Toggle { key: crate::inventory::INV_REFILL, label: "Auto Refill hotbar", default: true },
                    Opt::Range { key: crate::inventory::INV_SPEED, label: "Clicks per tick", min: 1.0, max: 8.0, step: 1.0, default: 4.0 },
                ],
            },
            Module {
                name: "Totem Helper",
                desc: "Puts a totem from your inventory into your offhand whenever it has none.",
                enable: Enable::Setting(crate::TOTEM_ON, false),
                opts: &[
                    Opt::Range { key: crate::TOTEM_DELAY, label: "Delay (ticks)", min: 0.0, max: 20.0, step: 1.0, default: 0.0 },
                    Opt::Toggle { key: crate::TOTEM_KEEP, label: "Keep other offhand item", default: false },
                    Opt::Bind { id: crate::KEY_TOTEM },
                ],
            },
            Module {
                name: "Auto Log",
                desc: "Logs you out of the server when your health drops to the set number of hearts.",
                enable: Enable::Setting(crate::AUTOLOG_ON, false),
                opts: &[
                    Opt::Range {
                        key: crate::AUTOLOG_HEARTS,
                        label: "Log out at hearts",
                        min: 0.5,
                        max: 9.5,
                        step: 0.5,
                        default: 4.0,
                    },
                    Opt::Toggle { key: crate::AUTOLOG_OFF_AFTER, label: "Turn off after", default: true },
                    Opt::Bind { id: crate::KEY_AUTOLOG },
                ],
            },
        ],
    },
    Category {
        name: "Player",
        modules: &[
            Module {
                name: "Auto Tool",
                desc: "Switches to the fastest fitting tool while mining.",
                enable: Enable::Setting(crate::AUTOTOOL_ON, true),
                opts: &[
                    Opt::Toggle { key: crate::AUTOTOOL_BACK, label: "Switch back", default: true },
                    Opt::Toggle { key: crate::AUTOTOOL_SAVE, label: "Save tools", default: true },
                    Opt::Bind { id: crate::KEY_AUTOTOOL },
                ],
            },
            Module {
                name: "Auto Eat",
                desc: "Eats the best food when you get hungry (from the inventory it moves to a free hotbar slot). Never golden apples; rotten flesh only when starving.",
                enable: Enable::Setting(crate::AUTOEAT_ON, false),
                opts: &[
                    Opt::Range {
                        key: crate::AUTOEAT_HUNGER,
                        label: "Eat at",
                        min: 1.0,
                        max: 19.0,
                        step: 1.0,
                        default: 14.0,
                    },
                    Opt::Toggle { key: crate::AUTOEAT_SAFE, label: "Avoid bad food", default: true },
                    Opt::Bind { id: crate::KEY_AUTOEAT },
                ],
            },
            Module {
                name: "Auto Mend",
                desc: "Repairs Mending tools and armor with bottles o' enchanting when they run low.",
                enable: Enable::Setting(crate::mend::MEND_ON, true),
                opts: &[
                    Opt::Range { key: crate::mend::MEND_AT, label: "Mend at %", min: 5.0, max: 95.0, step: 5.0, default: 30.0 },
                    Opt::Info { label: "Chat: .mend (mend now)" },
                ],
            },
            Module {
                name: "Elytra Swap",
                desc: "On: double-tap Space (or press it once while falling) and you glide at once, ready for rockets. Wearing a chestplate? The elytra goes on in the same moment. Chestplate back on when you land. Key: swap chestplate and elytra.",
                enable: Enable::Setting(crate::elytra::ELYTRA_ON, false),
                opts: &[
                    Opt::Info { label: "Double-tap Space, or once while falling" },
                    Opt::Toggle { key: crate::elytra::ELYTRA_BACK, label: "Chestplate on landing", default: true },
                    Opt::BindAs { id: crate::KEY_ELYTRA, label: "Swap key" },
                ],
            },
            Module {
                name: "Easy Bridge",
                desc: "Look down and right-click: the block goes in front of you (like Bedrock).",
                enable: Enable::Setting(crate::BRIDGE_ON, false),
                opts: &[Opt::Bind { id: crate::KEY_BRIDGE }],
            },
            Module {
                name: "Macros",
                desc: "Keys that send your own chat messages or commands. Set a text in chat with .macro 1 Hello! (also /commands, or a .command of this mod), then click its row here and press the key. A held key sends once.",
                enable: Enable::Setting(crate::macros::MACROS_ON, true),
                opts: &[
                    Opt::Info { label: "Chat: .macro 1 Hello" },
                    Opt::Macro { slot: 1 },
                    Opt::Macro { slot: 2 },
                    Opt::Macro { slot: 3 },
                    Opt::Macro { slot: 4 },
                    Opt::Macro { slot: 5 },
                    Opt::Macro { slot: 6 },
                    Opt::Macro { slot: 7 },
                    Opt::Macro { slot: 8 },
                    Opt::Macro { slot: 9 },
                    Opt::Macro { slot: 10 },
                ],
            },
            Module {
                name: "Fast Use",
                desc: "Hold right-click and the item in your hand repeats every tick instead of every 4: bottles o' enchanting and blocks, and other items (snowballs, eggs, rockets ...) if you turn them on. Item cooldowns like ender pearls stay.",
                enable: Enable::Setting(crate::fastuse::FASTUSE_ON, false),
                opts: &[
                    Opt::Choice { key: crate::fastuse::FASTUSE_SPEED, label: "Speed", options: &["20/s", "10/s", "7/s"] },
                    Opt::Toggle { key: crate::fastuse::FASTUSE_XP, label: "XP bottles", default: true },
                    Opt::Toggle { key: crate::fastuse::FASTUSE_BLOCKS, label: "Blocks", default: true },
                    Opt::Toggle { key: crate::fastuse::FASTUSE_OTHER, label: "Other items", default: false },
                    Opt::Bind { id: crate::fastuse::KEY_FASTUSE },
                ],
            },
        ],
    },
    Category {
        name: "Mining",
        modules: &[
            Module {
                name: "Legit Mine",
                desc: "Digs a 1x2 tunnel the way you face and mines the chosen ores it passes.",
                enable: Enable::Miner,
                opts: &[
                    Opt::Group {
                        label: "Ores",
                        opts: &[
                            Opt::Pair { left: ("miner.ore.diamond", "Diamond", true), right: Some(("miner.ore.emerald", "Emerald", true)) },
                            Opt::Pair { left: ("miner.ore.gold", "Gold", true), right: Some(("miner.ore.iron", "Iron", true)) },
                            Opt::Pair { left: ("miner.ore.copper", "Copper", false), right: Some(("miner.ore.redstone", "Redstone", false)) },
                            Opt::Pair { left: ("miner.ore.lapis", "Lapis", false), right: Some(("miner.ore.coal", "Coal", false)) },
                            Opt::Pair { left: ("miner.ore.debris", "Debris", true), right: None },
                            Opt::Toggle { key: crate::miner::MINER_EXPOSED, label: "Only exposed ores", default: true },
                        ],
                    },
                    Opt::Group {
                        label: "Tunnel",
                        opts: &[
                            Opt::Toggle { key: crate::miner::MINER_HEIGHT_ON, label: "Go to height", default: false },
                            Opt::Toggle { key: crate::miner::MINER_PLUG, label: "Block lava", default: true },
                            Opt::Range {
                                key: crate::miner::MINER_HEIGHT,
                                label: "Y (diamonds: -58)",
                                min: -59.0,
                                max: 120.0,
                                step: 1.0,
                                default: -58.0,
                            },
                            Opt::Range {
                                key: crate::miner::MINER_DETOUR,
                                label: "Detour range",
                                min: 0.0,
                                max: 8.0,
                                step: 1.0,
                                default: 5.0,
                            },
                        ],
                    },
                    Opt::Group {
                        label: "Inventory",
                        opts: &[
                            Opt::Toggle { key: crate::miner::MINER_DUMP, label: "Drop junk when full", default: true },
                            Opt::Toggle { key: crate::miner::MINER_PACK, label: "Pack into blocks", default: true },
                            Opt::Toggle { key: crate::miner::MINER_CRAFT_PICK, label: "Craft pickaxe", default: true },
                            Opt::Toggle { key: crate::miner::MINER_SWAP_PICK, label: "Swap worn pickaxe", default: true },
                        ],
                    },
                    Opt::Group {
                        label: "Mobs",
                        opts: &[
                            Opt::Toggle { key: crate::miner::MINER_FLEE, label: "Run from creepers", default: true },
                            Opt::Toggle { key: crate::miner::MINER_FIGHT, label: "Fight back", default: true },
                            Opt::Range {
                                key: crate::miner::MINER_SAFE_DIST,
                                label: "Safe distance",
                                min: 6.0,
                                max: 16.0,
                                step: 1.0,
                                default: 10.0,
                            },
                        ],
                    },
                    Opt::Group {
                        label: "Aim",
                        opts: &[
                            Opt::Toggle { key: crate::miner::MINER_SMOOTH, label: "Smooth aim", default: true },
                            Opt::Range {
                                key: crate::miner::MINER_SPEED,
                                label: "Turn speed",
                                min: 5.0,
                                max: 40.0,
                                step: 1.0,
                                default: 18.0,
                            },
                        ],
                    },
                    Opt::Group {
                        label: "Safety",
                        opts: &[
                            Opt::Range {
                                key: crate::miner::MINER_MIN_HEALTH,
                                label: "Stop at health",
                                min: 0.0,
                                max: 19.0,
                                step: 1.0,
                                default: 10.0,
                            },
                            Opt::Range {
                                key: crate::miner::MINER_LOGOUT,
                                label: "Log out at (0=off)",
                                min: 0.0,
                                max: 19.0,
                                step: 1.0,
                                default: 8.0,
                            },
                        ],
                    },
                    Opt::Bind { id: crate::KEY_MINER },
                ],
            },
            Module {
                name: "Return Home",
                desc: "Walks (and digs) back to your home waypoint. Chat: .home x y z / .home set / .home",
                enable: Enable::Home,
                opts: &[
                    Opt::Action { id: ACTION_HOME, label: "Set home here" },
                    Opt::Toggle { key: crate::miner::HOME_SURFACE, label: "Surface first", default: false },
                    Opt::Info { label: "Chat: .home x y z" },
                    Opt::Bind { id: crate::KEY_HOME },
                ],
            },
            Module {
                name: "Clear Area",
                desc: "Mines out a selected box, top layer first. Corners: the block you look at (Corner 1/2, or chat .sel 1 / .sel 2)",
                enable: Enable::Clear,
                opts: &[
                    Opt::Action { id: ACTION_CORNER1, label: "Corner 1" },
                    Opt::Action { id: ACTION_CORNER2, label: "Corner 2" },
                    Opt::Action { id: ACTION_RESET, label: "Reset" },
                    Opt::Toggle { key: crate::miner::clear::CLEAR_SHOW, label: "Show frame", default: true },
                    Opt::Info { label: "Chat: .sel 1 / .sel 2 / .clear" },
                    Opt::BindAs { id: crate::KEY_SEL1, label: "Corner 1 key" },
                    Opt::BindAs { id: crate::KEY_SEL2, label: "Corner 2 key" },
                    Opt::Bind { id: crate::KEY_CLEAR },
                ],
            },
            Module {
                name: "Path Maker",
                desc: "Turns the mycelium around you into dirt paths with your shovel. Stops before the shovel gets low.",
                enable: Enable::Paths,
                opts: &[
                    Opt::Range { key: crate::miner::paths::PATH_RADIUS, label: "Radius", min: 4.0, max: 96.0, step: 4.0, default: 32.0 },
                    Opt::Range { key: crate::miner::paths::PATH_PACE, label: "Ticks per click", min: 1.0, max: 10.0, step: 1.0, default: 3.0 },
                    Opt::Range { key: crate::miner::paths::PATH_TURN, label: "Turn speed", min: 8.0, max: 60.0, step: 2.0, default: 30.0 },
                    Opt::Range { key: crate::miner::paths::PATH_MIN_DUR, label: "Keep shovel above", min: 10.0, max: 500.0, step: 10.0, default: 100.0 },
                    Opt::Toggle { key: crate::miner::paths::PATH_MUSH, label: "Clear small mushrooms", default: true },
                    Opt::Toggle { key: crate::miner::paths::PATH_DEFEND, label: "Fight back (not named)", default: true },
                    Opt::Toggle { key: crate::miner::paths::PATH_SLEEP, label: "Sleep after 3 days", default: true },
                    Opt::Info { label: "Chat: .path / .path 48 / .path stop" },
                    Opt::Bind { id: crate::KEY_PATHS },
                ],
            },
        ],
    },
    Category {
        name: "Farming",
        modules: &[
            Module {
                name: "Raid Farmer",
                desc: "Stands still in a raid farm and hits the raiders that fall in reach. Drinks an ominous bottle when no raid is on.",
                enable: Enable::Raid,
                opts: &[
                    Opt::Range { key: crate::miner::raid::RAID_REACH, label: "Reach", min: 2.0, max: 4.5, step: 0.25, default: 3.0 },
                    Opt::Toggle { key: crate::miner::raid::RAID_DRINK, label: "Drink ominous bottles", default: true },
                    Opt::Toggle { key: crate::miner::raid::RAID_ALL, label: "Hit other monsters too", default: false },
                    Opt::Info { label: "Chat: .raid" },
                    Opt::Bind { id: crate::KEY_RAID },
                ],
            },
            Module {
                name: "Pillar Farmer",
                desc: "Mines the End's obsidian pillars, one after another. Never looks at endermen, stops at ground level.",
                enable: Enable::Pillar,
                opts: &[
                    Opt::Toggle { key: crate::miner::pillar::PILLAR_STORE, label: "Store in shulker boxes", default: true },
                    Opt::Info { label: "Chat: .pillar" },
                    Opt::Bind { id: crate::KEY_PILLAR },
                ],
            },
            Module {
                name: "Highway Builder",
                desc: "Builds a highway the way you face (8 directions). Any block: hold it and press 'Use held block'. Restocks from shulker boxes and ender chests.",
                enable: Enable::Highway,
                opts: &[
                    Opt::Range { key: crate::miner::highway::HW_WIDTH, label: "Width", min: 1.0, max: 7.0, step: 1.0, default: 3.0 },
                    Opt::Range { key: crate::miner::highway::HW_HEIGHT, label: "Height", min: 2.0, max: 5.0, step: 1.0, default: 3.0 },
                    Opt::Range { key: crate::miner::highway::HW_LENGTH, label: "Length (0 = no end)", min: 0.0, max: 10000.0, step: 100.0, default: 0.0 },
                    Opt::Choice { key: crate::miner::highway::HW_MATERIAL, label: "Material", options: &crate::miner::highway::MATERIAL_NAMES },
                    Opt::Action { id: ACTION_HW_HELD, label: "Use held block" },
                    Opt::Toggle { key: crate::miner::highway::HW_RAILS, label: "Guard rails", default: true },
                    Opt::Toggle { key: crate::miner::highway::HW_CORNERS, label: "Fill hidden corners", default: false },
                    Opt::Toggle { key: crate::miner::highway::HW_REPLACE, label: "Replace other floor", default: true },
                    Opt::Toggle { key: crate::miner::highway::HW_SHULKERS, label: "Unpack shulker boxes", default: true },
                    Opt::Toggle { key: crate::miner::highway::HW_ECHEST, label: "Farm ender chests", default: true },
                    Opt::Info { label: "Chat: .highway" },
                    Opt::Bind { id: crate::KEY_HIGHWAY },
                ],
            },
            Module {
                name: "Tree Farm",
                desc: "Fells the chosen trees around where you start it, replants saplings and picks up the drops. Big 2x2 trees: a spiral staircase up the trunk, then the rest. Only grown trees (natural leaves), never wooden builds.",
                enable: Enable::Trees,
                opts: &[
                    Opt::Group {
                        label: "Trees",
                        opts: &[
                            Opt::Pair { left: ("trees.oak", "Oak", true), right: Some(("trees.spruce", "Spruce", true)) },
                            Opt::Pair { left: ("trees.birch", "Birch", true), right: Some(("trees.jungle", "Jungle", true)) },
                            Opt::Pair { left: ("trees.acacia", "Acacia", true), right: Some(("trees.dark_oak", "Dark oak", true)) },
                            Opt::Pair { left: ("trees.cherry", "Cherry", true), right: Some(("trees.pale_oak", "Pale oak", true)) },
                            Opt::Pair { left: ("trees.crimson", "Crimson", true), right: Some(("trees.warped", "Warped", true)) },
                        ],
                    },
                    Opt::Range { key: crate::miner::trees::TREES_RADIUS, label: "Radius", min: 4.0, max: 48.0, step: 2.0, default: 16.0 },
                    Opt::Toggle { key: crate::miner::trees::TREES_REPLANT, label: "Replant saplings", default: true },
                    Opt::Toggle { key: crate::miner::trees::TREES_STORE, label: "Store logs in shulker boxes", default: true },
                    Opt::Info { label: "Chat: .trees" },
                    Opt::Bind { id: crate::KEY_TREES },
                ],
            },
            Module {
                name: "Villager Trader",
                desc: "Trade window buttons: Trade all (the chosen trade as often as you can pay) and Remember. One-click: open a villager that has the remembered trade and it trades it all at once.",
                enable: Enable::Setting(crate::villager::TRADER_BUTTONS, true),
                opts: &[
                    Opt::Toggle { key: crate::villager::TRADER_ONE_CLICK, label: "One-click trading", default: true },
                    Opt::Toggle { key: crate::villager::TRADER_CLOSE, label: "Close window after", default: true },
                    Opt::Info { label: "Chat: .trade  .trade forget" },
                ],
            },
            Module {
                name: "Trader Bot",
                desc: "AFK: walks from villager to villager around where you start it and trades the remembered trade. Payment from input chests (or shulker boxes in your inventory), results into output chests (or shulker boxes). Sold-out villagers get 10 minutes to restock.",
                enable: Enable::TraderBot,
                opts: &[
                    Opt::Range { key: crate::miner::trader::TRADER_RADIUS, label: "Radius", min: 4.0, max: 48.0, step: 2.0, default: 16.0 },
                    Opt::Info { label: "Chat: .trader in / .trader out" },
                    Opt::Info { label: "(look at the chest)  .trader clear" },
                    Opt::Bind { id: crate::KEY_TRADER },
                ],
            },
        ],
    },
    Category {
        name: "Menu",
        modules: &[
            Module {
                name: "Look",
                desc: "How the menu looks: theme, accent colour (Theme colours: back to the theme's own), opacity, window width.",
                enable: Enable::Panel,
                opts: &[
                    Opt::Choice { key: THEME, label: "Theme", options: &THEME_NAMES },
                    Opt::Choice { key: ACCENT, label: "Accent", options: &ACCENT_NAMES },
                    Opt::Action { id: ACTION_THEME_COLORS, label: "Theme colours" },
                    Opt::Choice { key: HEADER_STYLE, label: "Titles", options: &["Gradient", "Flat", "Line"] },
                    Opt::Range { key: OPACITY, label: "Opacity %", min: 30.0, max: 100.0, step: 5.0, default: 88.0 },
                    Opt::Range { key: WIDTH, label: "Width (0 = auto)", min: 0.0, max: 160.0, step: 10.0, default: 0.0 },
                    Opt::Pair { left: (OUTLINE, "Outline", false), right: Some((DIM_BG, "Dim game", true)) },
                    Opt::Pair { left: (ACCENT_BAR, "On bar", true), right: Some((SHOW_DESC, "Hints", true)) },
                ],
            },
            Module {
                name: "Layout",
                desc: "Edit mode: move modules up/down, mark them, give them a colour or hide them.",
                enable: Enable::Panel,
                opts: &[
                    Opt::Toggle { key: EDIT, label: "Edit mode", default: false },
                    Opt::Info { label: "^ v move  * mark  # colour  x hide" },
                    Opt::Action { id: ACTION_RESET_LAYOUT, label: "Reset modules" },
                    Opt::Action { id: ACTION_RESET_POS, label: "Reset windows" },
                ],
            },
        ],
    },
];

/// Die Knöpfe (`Opt::Action`).
const ACTION_HOME: &str = "set_home";
const ACTION_CORNER1: &str = "clear_corner_1";
const ACTION_CORNER2: &str = "clear_corner_2";
const ACTION_RESET: &str = "clear_reset";
const ACTION_RESET_LAYOUT: &str = "gui_reset_layout";
const ACTION_RESET_POS: &str = "gui_reset_windows";
/// Akzentfarbe zurück auf die eigenen Farben des Themas.
const ACTION_THEME_COLORS: &str = "gui_theme_colours";
/// Highway Builder: den Block in der Hand als Material („Held block“).
const ACTION_HW_HELD: &str = "highway_held_block";
const ACTION_SPHERE_ADD: &str = "sphere_add";
const ACTION_SPHERE_HERE: &str = "sphere_here";
const ACTION_SPHERE_REMOVE: &str = "sphere_remove";
const ACTION_SPHERE_CLEAR: &str = "sphere_clear";

/// Die kleinen Knöpfe eines Moduls im Bearbeiten-Modus, von rechts: ausblenden, Farbe, markieren,
/// runter, hoch.
const EDIT_BUTTONS: [&str; 5] = ["x", "#", "*", "v", "^"];
const EDIT_W: f32 = 7.0;

/// Was das Menü sich merkt, solange das Spiel läuft.
#[derive(Default)]
pub struct Gui {
    /// Obere linke Ecke jedes Fensters; leer, bis das Menü zum ersten Mal gezeichnet wird.
    pub pos: Option<Vec<[f32; 2]>>,
    /// Breite der Fenster (passt sich beim ersten Öffnen an den Bildschirm an).
    pub width: f32,
    /// Aufgeklappte Module: (Kategorie, Modul).
    pub expanded: Vec<(usize, usize)>,
    /// Das Fenster, das gerade gezogen wird.
    pub dragging: Option<usize>,
    /// Die Taste, die gerade neu belegt wird.
    pub listening: Option<&'static str>,
    /// Der Schieberegler, der gerade gezogen wird: Einstellung, Schiene und Mausposition (x).
    pub sliding: Option<(&'static Opt, f32, f32, f32)>,
    /// Die aufgeklappte Unterkategorie: (Kategorie, Modul, Einstellung).
    pub open_group: Option<(usize, usize, usize)>,
    /// Bildschirmhöhe (GUI-Pixel) vom letzten Zeichnen: zu lange Fenster rutschen nach oben.
    pub screen_h: f32,
    /// Aus den Einstellungen (vor jedem Zeichnen und Klick gelesen): die Reihenfolge der Module
    /// jedes Fensters, die ausgeblendeten, und ob der Bearbeiten-Modus an ist.
    pub order: Vec<Vec<usize>>,
    pub hidden: Vec<(usize, usize)>,
    pub edit: bool,
}

impl Gui {
    /// Beim Öffnen: alles eingeklappt, nichts in Arbeit.
    pub fn reset(&mut self) {
        self.expanded.clear();
        self.open_group = None;
        self.dragging = None;
        self.listening = None;
        self.sliding = None;
    }
}

fn hide_key(name: &str) -> String {
    format!("gui.hide.{}", name.to_lowercase().replace(' ', "_"))
}
fn mark_key(name: &str) -> String {
    format!("gui.mark.{}", name.to_lowercase().replace(' ', "_"))
}
fn color_key(name: &str) -> String {
    format!("gui.color.{}", name.to_lowercase().replace(' ', "_"))
}
fn order_key(c: usize) -> String {
    format!("gui.order.{}", CATEGORIES[c].name.to_lowercase())
}
fn pos_key(c: usize) -> String {
    format!("gui.pos.{}", CATEGORIES[c].name.to_lowercase())
}

/// Die Reihenfolge der Module eines Fensters aus `gui.order.<fenster>` (Namen mit `|`); neue
/// Module kommen hinten dazu.
pub fn order_from(c: usize, saved: Option<&str>) -> Vec<usize> {
    let mods = CATEGORIES[c].modules;
    let mut out: Vec<usize> = saved
        .unwrap_or("")
        .split('|')
        .filter_map(|n| mods.iter().position(|m| m.name == n))
        .collect();
    out.dedup();
    for i in 0..mods.len() {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

/// Reihenfolge, Ausgeblendetes und den Bearbeiten-Modus aus den Einstellungen übernehmen.
pub fn sync(state: &mut State) {
    let order = (0..CATEGORIES.len()).map(|c| order_from(c, state.cfg.get_str(&order_key(c)))).collect();
    let mut hidden = Vec::new();
    for (c, cat) in CATEGORIES.iter().enumerate() {
        for (m, module) in cat.modules.iter().enumerate() {
            if state.cfg.get_bool(&hide_key(module.name), false) {
                hidden.push((c, m));
            }
        }
    }
    state.gui.order = order;
    state.gui.hidden = hidden;
    state.gui.edit = state.cfg.get_bool(EDIT, false);
}

/// Fensterbreite und -positionen, damit alle nebeneinander auf den Bildschirm passen.
pub fn fit(screen_width: f32) -> (f32, Vec<[f32; 2]>) {
    let n = CATEGORIES.len() as f32;
    let width = ((screen_width - 2.0 * MARGIN - (n - 1.0) * GAP) / n).clamp(62.0, 110.0);
    fit_width(screen_width, width)
}

fn fit_width(screen_width: f32, width: f32) -> (f32, Vec<[f32; 2]>) {
    let n = CATEGORIES.len();
    let total = n as f32 * width + (n as f32 - 1.0) * GAP;
    let left = ((screen_width - total) / 2.0).max(MARGIN);
    let pos = (0..n).map(|i| [left + i as f32 * (width + GAP), MARGIN + 6.0]).collect();
    (width, pos)
}

/// Was an einer Stelle des Menüs liegt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Header(usize),
    Module(usize, usize),
    Opt(usize, usize, usize),
    /// Eine Einstellung in einer Unterkategorie: (Kategorie, Modul, Gruppe, Eintrag).
    Sub(usize, usize, usize, usize),
    Empty(usize),
}

/// Eine Zeile im Menü mit ihrem Rechteck `[x, y, w, h]`.
pub struct Row {
    pub rect: [f32; 4],
    pub target: Target,
}

/// Alle Zeilen aller Fenster, von oben nach unten.
pub fn layout(gui: &Gui) -> Vec<Row> {
    let mut rows = Vec::new();
    let Some(pos) = gui.pos.as_ref() else {
        return rows;
    };
    let w = gui.width;
    for (c, cat) in CATEGORIES.iter().enumerate() {
        let Some(&[x, y0]) = pos.get(c) else {
            continue;
        };
        let mut y = y0;
        let first = rows.len();
        rows.push(Row { rect: [x, y, w, HEADER_H], target: Target::Header(c) });
        y += HEADER_H;
        let order = gui.order.get(c).cloned().unwrap_or_else(|| (0..cat.modules.len()).collect());
        let shown: Vec<usize> = order.into_iter().filter(|m| gui.edit || !gui.hidden.contains(&(c, *m))).collect();
        if shown.is_empty() {
            rows.push(Row { rect: [x, y, w, ROW_H], target: Target::Empty(c) });
            continue;
        }
        for m in shown {
            let module = &cat.modules[m];
            rows.push(Row { rect: [x, y, w, ROW_H], target: Target::Module(c, m) });
            y += ROW_H;
            if gui.expanded.contains(&(c, m)) {
                for (o, opt) in module.opts.iter().enumerate() {
                    let h = opt_height(opt);
                    rows.push(Row { rect: [x, y, w, h], target: Target::Opt(c, m, o) });
                    y += h;
                    if let Opt::Group { opts, .. } = opt
                        && gui.open_group == Some((c, m, o))
                    {
                        for (i, sub) in opts.iter().enumerate() {
                            let h = opt_height(sub);
                            rows.push(Row { rect: [x + SUB_INDENT, y, w - SUB_INDENT, h], target: Target::Sub(c, m, o, i) });
                            y += h;
                        }
                    }
                }
            }
        }
        // Ragt das Fenster unten aus dem Bild (über die Hilfezeile), rutscht es nach oben.
        let bottom = y;
        let room = gui.screen_h - 16.0;
        if gui.screen_h > 0.0 && bottom > room {
            let up = (bottom - room).min(y0);
            for row in &mut rows[first..] {
                row.rect[1] -= up;
            }
        }
    }
    rows
}

/// Unterkategorien sind etwas eingerückt.
const SUB_INDENT: f32 = 5.0;

/// Die Einstellung hinter einer Zeile (oben im Modul oder in einer Unterkategorie).
fn opt_at(target: Target) -> Option<&'static Opt> {
    match target {
        Target::Opt(c, m, o) => CATEGORIES[c].modules[m].opts.get(o),
        Target::Sub(c, m, o, i) => match CATEGORIES[c].modules[m].opts.get(o)? {
            Opt::Group { opts, .. } => opts.get(i),
            _ => None,
        },
        _ => None,
    }
}

/// Zahlen bekommen eine Zeile mehr für den Schieberegler.
fn opt_height(opt: &Opt) -> f32 {
    if matches!(opt, Opt::Range { .. }) { OPT_H + SLIDER_H } else { OPT_H }
}

/// Die Schiene eines Schiebereglers in einer Zeile `[x, y, w, h]`: von, bis, Höhe (y).
fn slider_track(rect: [f32; 4]) -> (f32, f32, f32) {
    let [x, y, w, h] = rect;
    (x + 8.0, x + w - 6.0, y + h - 5.0)
}

/// Der Wert an der Mausposition `mx` auf der Schiene, auf `step` gerundet.
pub fn slider_value(mx: f32, from: f32, to: f32, min: f64, max: f64, step: f64) -> f64 {
    let t = f64::from(((mx - from) / (to - from).max(1.0)).clamp(0.0, 1.0));
    let raw = min + t * (max - min);
    let stepped = if step > 0.0 { min + ((raw - min) / step).round() * step } else { raw };
    stepped.clamp(min, max)
}

pub fn hit(rows: &[Row], at: [f32; 2]) -> Option<&Row> {
    rows.iter().rev().find(|r| {
        let [x, y, w, h] = r.rect;
        at[0] >= x && at[0] < x + w && at[1] >= y && at[1] < y + h
    })
}

/// Welcher Bearbeiten-Knopf (Index in `EDIT_BUTTONS`) bei `mx` in einer Modulzeile liegt.
pub fn edit_button(rect: [f32; 4], mx: f32) -> Option<usize> {
    let right = rect[0] + rect[2] - 2.0;
    let i = ((right - mx) / EDIT_W).floor();
    (i >= 0.0 && (i as usize) < EDIT_BUTTONS.len()).then_some(i as usize)
}

// ------------------------------------------------------------ Werte

fn module_on(state: &State, module: &Module) -> bool {
    match module.enable {
        Enable::Setting(key, default) => state.cfg.get_bool(key, default),
        Enable::Clicker => state.clicker_on,
        Enable::Miner => {
            state.miner.active
                && !crate::miner::going_home(state)
                && !crate::miner::clear::active(state)
                && !crate::miner::paths::active(state)
                && !state.miner.mode.farm()
        }
        Enable::Home => crate::miner::going_home(state),
        Enable::Clear => crate::miner::clear::active(state),
        Enable::Paths => crate::miner::paths::active(state),
        Enable::Raid => crate::miner::raid::active(state),
        Enable::Pillar => crate::miner::pillar::active(state),
        Enable::Highway => crate::miner::highway::active(state),
        Enable::Panel => false,
        Enable::Freecam => crate::freecam::active(state),
        Enable::Trees => crate::miner::trees::active(state),
        Enable::TraderBot => crate::miner::trader::active(state),
    }
}

/// Was rechts neben einem Knopf steht.
fn action_value(state: &State, id: &str) -> String {
    match id {
        ACTION_HOME => crate::miner::home_text(state),
        ACTION_CORNER1 => crate::miner::clear::corner_text(state, 1),
        ACTION_CORNER2 => crate::miner::clear::corner_text(state, 2),
        ACTION_RESET => crate::miner::clear::size_text(state),
        ACTION_SPHERE_CLEAR => crate::sphere::count_text(state),
        ACTION_HW_HELD => crate::miner::highway::custom_text(state),
        _ => String::new(),
    }
}

/// Eine Taste aus Steuerung als kurzer Name: `key.keyboard.right.shift` → `RIGHT SHIFT`.
pub fn key_name(key: &str) -> String {
    if key == UNBOUND || key.is_empty() {
        return "-".to_owned();
    }
    if let Some(button) = key.strip_prefix("key.mouse.") {
        return format!("MOUSE {}", button.to_uppercase());
    }
    key.strip_prefix("key.keyboard.")
        .unwrap_or(key)
        .replace('.', " ")
        .to_uppercase()
}

fn opt_text(host: &dyn ClientHost, state: &State, opt: &Opt, pal: &Pal) -> (String, String, u32) {
    match opt {
        Opt::Toggle { key, label, default } => {
            let on = state.cfg.get_bool(key, *default);
            (label.to_string(), if on { "On" } else { "Off" }.into(), if on { pal.on } else { pal.dim })
        }
        Opt::Choice { key, label, options } => {
            let i = state.cfg.get_usize(key, 0);
            (label.to_string(), options.get(i).copied().unwrap_or("?").into(), pal.on)
        }
        Opt::Range { key, label, default, step, .. } => {
            let v = state.cfg.get_f64(key, *default);
            let text = if *step < 1.0 { format!("{v:.2}") } else { format!("{v:.0}") };
            (label.to_string(), text, pal.on)
        }
        Opt::Bind { id } | Opt::BindAs { id, .. } => {
            let label = match opt {
                Opt::BindAs { label, .. } => *label,
                _ => "Key",
            };
            if state.gui.listening == Some(*id) {
                return (label.into(), "...".into(), LISTEN);
            }
            let key = host.mod_key(MOD_ID, id).map(|(k, _)| k).unwrap_or_default();
            (label.into(), key_name(&key), pal.text)
        }
        Opt::Group { label, .. } => (label.to_string(), String::new(), pal.text),
        Opt::Pair { left, .. } => (left.1.to_string(), String::new(), pal.text),
        Opt::Action { id, label } => (label.to_string(), action_value(state, id), pal.on),
        Opt::Info { label } => (label.to_string(), String::new(), pal.dim),
        Opt::Macro { slot } => {
            let id = crate::macros::KEYS[slot - 1];
            let label = match crate::macros::text(state, *slot) {
                Some(t) => format!("{slot}: {}", crate::macros::short(&t, 13)),
                None => format!("{slot}: (empty)"),
            };
            if state.gui.listening == Some(id) {
                return (label, "...".into(), LISTEN);
            }
            let key = host.mod_key(MOD_ID, id).map(|(k, _)| k).unwrap_or_default();
            (label, key_name(&key), pal.text)
        }
    }
}

/// Ändert eine Einstellung: `up` = vorwärts/mehr, sonst rückwärts/weniger.
fn change_opt(host: &dyn ClientHost, state: &mut State, opt: &'static Opt, up: bool) {
    match opt {
        Opt::Toggle { key, default, .. } => {
            let on = state.cfg.get_bool(key, *default);
            state.cfg.set(host, key, (!on).to_string());
        }
        Opt::Choice { key, options, .. } => {
            let n = options.len().max(1);
            let i = state.cfg.get_usize(key, 0) % n;
            let next = if up { (i + 1) % n } else { (i + n - 1) % n };
            state.cfg.set(host, key, next.to_string());
        }
        Opt::Range { key, min, max, step, default, .. } => {
            let v = state.cfg.get_f64(key, *default);
            state.cfg.set(host, key, step_range(v, *min, *max, *step, up).to_string());
            if *key == WIDTH {
                state.gui.pos = None;
            }
        }
        Opt::Bind { id } | Opt::BindAs { id, .. } => {
            state.gui.listening = Some(*id);
        }
        Opt::Macro { slot } => {
            state.gui.listening = Some(crate::macros::KEYS[slot - 1]);
        }
        Opt::Group { .. } | Opt::Pair { .. } | Opt::Info { .. } => {}
        Opt::Action { id, .. } => match *id {
            ACTION_HOME => {
                let _ = crate::miner::set_home_here(host, state);
            }
            // Mit Chat-Meldung: das geht erst im nächsten Tick.
            ACTION_CORNER1 => state.clear_request = Some(crate::miner::clear::Request::Corner(1)),
            ACTION_CORNER2 => state.clear_request = Some(crate::miner::clear::Request::Corner(2)),
            ACTION_RESET => state.clear_request = Some(crate::miner::clear::Request::Reset),
            ACTION_RESET_LAYOUT => {
                for (c, cat) in CATEGORIES.iter().enumerate() {
                    state.cfg.set(host, &order_key(c), String::new());
                    for m in cat.modules {
                        for key in [hide_key(m.name), mark_key(m.name), color_key(m.name)] {
                            if state.cfg.get_str(&key).is_some() {
                                state.cfg.set(host, &key, String::new());
                            }
                        }
                    }
                }
            }
            ACTION_SPHERE_ADD => {
                let _ = crate::sphere::add(host, state, false, None);
            }
            ACTION_SPHERE_HERE => {
                let _ = crate::sphere::add(host, state, true, None);
            }
            ACTION_SPHERE_REMOVE => {
                let _ = crate::sphere::remove_nearest(host, state);
            }
            ACTION_SPHERE_CLEAR => {
                let _ = crate::sphere::clear(host, state);
            }
            ACTION_THEME_COLORS => state.cfg.set(host, ACCENT, "0".to_owned()),
            ACTION_HW_HELD => {
                let _ = crate::miner::highway::use_held_block(host, state);
            }
            ACTION_RESET_POS => {
                for c in 0..CATEGORIES.len() {
                    state.cfg.set(host, &pos_key(c), String::new());
                }
                state.gui.pos = None;
            }
            _ => {}
        },
    }
}

pub fn step_range(value: f64, min: f64, max: f64, step: f64, up: bool) -> f64 {
    let next = if up { value + step } else { value - step };
    next.clamp(min, max)
}

// ------------------------------------------------------------ Zeichnen

/// Text, der in `max` Pixel passt (sonst kleiner geschrieben).
fn fitted_text(draw: &mut dyn DrawContext, text: &str, at: [f32; 2], max: f32, argb: u32, shadow: bool) {
    let w = draw.text_width(text);
    if w <= max || w <= 0.0 {
        draw.text(text, at, argb, shadow);
    } else {
        draw.text_scaled(text, [at[0], at[1] + 1.0], (max / w).max(0.5), argb, shadow);
    }
}

/// Fensterpositionen beim ersten Zeichnen: gespeicherte, sonst nebeneinander.
fn place_windows(state: &mut State, sw: f32) {
    let custom = state.cfg.get_f64(WIDTH, 0.0) as f32;
    let (width, mut pos) = if custom >= 60.0 { fit_width(sw, custom) } else { fit(sw) };
    for (c, p) in pos.iter_mut().enumerate() {
        let saved = state.cfg.get_str(&pos_key(c)).and_then(|t| {
            let v: Vec<f32> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (v.len() == 2).then(|| [v[0], v[1]])
        });
        if let Some([x, y]) = saved {
            *p = [x.clamp(0.0, (sw - 20.0).max(0.0)), y.max(0.0)];
        }
    }
    state.gui.width = width;
    state.gui.pos = Some(pos);
}

/// Ein Rahmen aus vier Linien.
fn outline(draw: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], argb: u32) {
    draw.fill([x - 1.0, y - 1.0, w + 2.0, 1.0], argb);
    draw.fill([x - 1.0, y + h, w + 2.0, 1.0], argb);
    draw.fill([x - 1.0, y, 1.0, h], argb);
    draw.fill([x + w, y, 1.0, h], argb);
}

pub fn draw(host: &dyn ClientHost, state: &mut State, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
    let [sw, sh] = draw.size();
    state.gui.screen_h = sh;
    sync(state);
    if state.gui.pos.is_none() {
        place_windows(state, sw);
    }
    let pal = palette(state);
    if state.cfg.get_bool(DIM_BG, true) {
        draw.fill([0.0, 0.0, sw, sh], 0x6000_0000);
    }

    let rows = layout(&state.gui);
    let hovered = hit(&rows, mouse).map(|r| r.target);
    let mut hover_desc = None;
    let edit = state.gui.edit;

    // Rahmen um jedes Fenster (unter die Zeilen gezeichnet).
    if pal.outline {
        for c in 0..CATEGORIES.len() {
            let mine: Vec<&Row> = rows.iter().filter(|r| row_window(r.target) == c).collect();
            if let (Some(first), Some(last)) = (mine.first(), mine.last()) {
                let top = first.rect[1];
                let bottom = last.rect[1] + last.rect[3];
                outline(draw, [first.rect[0], top, state.gui.width, bottom - top], pal.head_of(c).0);
            }
        }
    }

    for row in &rows {
        let [x, y, w, h] = row.rect;
        let hover = hovered == Some(row.target);
        match row.target {
            Target::Header(c) => {
                let (top, bottom) = pal.head_of(c);
                match pal.style {
                    1 => draw.fill([x, y, w, h], top),
                    2 => {
                        draw.fill([x, y, w, h], pal.bg);
                        draw.fill([x, y + h - 2.0, w, 2.0], top);
                    }
                    _ => draw.fill_gradient([x, y, w, h], top, bottom),
                }
                let name = CATEGORIES[c].name;
                let tw = draw.text_width(name).min(w - 4.0);
                let color = if pal.style == 2 { top } else { 0xFFFF_FFFF };
                fitted_text(draw, name, [x + (w - tw) / 2.0, y + 4.0], w - 4.0, color, true);
            }
            Target::Empty(_) => {
                draw.fill([x, y, w, h], pal.bg);
                draw.text("all hidden", [x + 5.0, y + 3.0], pal.dim, false);
            }
            Target::Module(c, m) => {
                let module = &CATEGORIES[c].modules[m];
                let on = module_on(state, module);
                let hidden = state.gui.hidden.contains(&(c, m));
                let marked = state.cfg.get_bool(&mark_key(module.name), false);
                let custom = MODULE_COLORS[state.cfg.get_usize(&color_key(module.name), 0).min(MODULE_COLORS.len() - 1)];
                draw.fill([x, y, w, h], pal.bg);
                if marked {
                    draw.fill_gradient([x, y, w, h], 0x30FF_C83C, 0x08FF_C83C);
                }
                if hover {
                    draw.fill([x, y, w, h], pal.hover);
                    hover_desc = Some(module.desc);
                }
                if on && pal.bar {
                    draw.fill([x, y, 2.0, h], pal.on);
                }
                let base = if custom != 0 { custom } else if on { pal.on } else { pal.text };
                let color = if hidden { pal.dim } else { base };
                let mut tx = x + 5.0;
                if marked {
                    draw.text("*", [tx, y + 3.0], MARK, false);
                    tx += 6.0;
                }
                let right = if edit { EDIT_BUTTONS.len() as f32 * EDIT_W + 4.0 } else { 12.0 };
                fitted_text(draw, module.name, [tx, y + 3.0], (x + w - right - tx).max(10.0), color, false);
                if hidden && !edit {
                    continue;
                }
                if edit {
                    for (i, label) in EDIT_BUTTONS.iter().enumerate() {
                        let bx = x + w - 2.0 - (i as f32 + 1.0) * EDIT_W;
                        let over = hover && edit_button(row.rect, mouse[0]) == Some(i);
                        let col = match i {
                            0 if hidden => 0xFFFF_5555,
                            1 if custom != 0 => custom,
                            2 if marked => MARK,
                            _ if over => pal.text,
                            _ => pal.dim,
                        };
                        if over {
                            draw.fill([bx, y + 1.0, EDIT_W, h - 2.0], pal.hover);
                        }
                        draw.text(label, [bx + 1.5, y + 3.0], col, false);
                    }
                } else if !module.opts.is_empty() {
                    let open = state.gui.expanded.contains(&(c, m));
                    draw.text(if open { "-" } else { "+" }, [x + w - 8.0, y + 3.0], pal.dim, false);
                }
            }
            Target::Opt(..) | Target::Sub(..) => {
                let Some(opt) = opt_at(row.target) else {
                    continue;
                };
                if matches!(row.target, Target::Sub(..)) {
                    draw.fill([x - SUB_INDENT, y, SUB_INDENT, h], pal.opt_bg);
                    draw.fill([x - SUB_INDENT + 2.0, y, 1.0, h], pal.track);
                }
                if let Opt::Group { label, .. } = opt {
                    let Target::Opt(c, m, o) = row.target else {
                        continue;
                    };
                    let open = state.gui.open_group == Some((c, m, o));
                    draw.fill([x, y, w, h], pal.opt_bg);
                    if hover {
                        draw.fill([x, y, w, h], pal.hover);
                    }
                    fitted_text(draw, label, [x + 8.0, y + 2.0], w - 20.0, pal.text, false);
                    draw.text(if open { "v" } else { ">" }, [x + w - 9.0, y + 2.0], pal.dim, false);
                    continue;
                }
                if let Opt::Pair { left, right } = opt {
                    draw.fill([x, y, w, h], pal.opt_bg);
                    let half = w / 2.0;
                    let mouse_left = mouse[0] < x + half;
                    for (i, side) in [Some(*left), *right].into_iter().enumerate() {
                        let Some((key, label, default)) = side else {
                            continue;
                        };
                        let sx = x + i as f32 * half;
                        if hover && mouse_left == (i == 0) {
                            draw.fill([sx, y, half, h], pal.hover);
                        }
                        let on = state.cfg.get_bool(key, default);
                        draw.fill([sx + 4.0, y + 4.0, 4.0, 4.0], if on { pal.on } else { pal.track });
                        fitted_text(draw, label, [sx + 11.0, y + 2.0], half - 13.0, if on { pal.text } else { pal.dim }, false);
                    }
                    continue;
                }
                let (label, value, color) = opt_text(host, state, opt, &pal);
                draw.fill([x, y, w, h], pal.opt_bg);
                if hover {
                    draw.fill([x, y, w, h], pal.hover);
                }
                let vw = draw.text_width(&value).min(w / 2.0);
                fitted_text(draw, &label, [x + 8.0, y + 2.0], w - vw - 14.0, pal.dim, false);
                fitted_text(draw, &value, [x + w - vw - 4.0, y + 2.0], w / 2.0, color, false);
                if let Opt::Range { key, min, max, default, .. } = opt {
                    let v = state.cfg.get_f64(key, *default);
                    let (from, to, ty) = slider_track(row.rect);
                    let t = if max > min { ((v - min) / (max - min)).clamp(0.0, 1.0) as f32 } else { 0.0 };
                    let knob = from + t * (to - from);
                    draw.fill([from, ty, to - from, 2.0], pal.track);
                    draw.fill([from, ty, knob - from, 2.0], pal.on);
                    draw.fill([knob - 1.5, ty - 2.0, 3.0, 6.0], 0xFFFF_FFFF);
                }
            }
        }
    }

    let help = if state.gui.listening.is_some() {
        "Press a new key  ·  Esc: cancel  ·  Delete: no key"
    } else if edit {
        "Edit mode:  ^ v move  ·  * mark  ·  # colour  ·  x hide/show  ·  Menu > Layout to leave"
    } else if state.cfg.get_bool(SHOW_DESC, true) {
        hover_desc.unwrap_or("Left: on/off  ·  Right: settings  ·  Drag title to move  ·  Esc: close")
    } else {
        ""
    };
    if !help.is_empty() {
        draw.fill([0.0, sh - 14.0, sw, 14.0], 0xC000_0000);
        let tw = draw.text_width(help).min(sw - 4.0);
        fitted_text(draw, help, [(sw - tw) / 2.0, sh - 11.0], sw - 4.0, pal.text, false);
    }
}

/// Zu welchem Fenster eine Zeile gehört.
fn row_window(t: Target) -> usize {
    match t {
        Target::Header(c) | Target::Empty(c) | Target::Module(c, _) | Target::Opt(c, ..) | Target::Sub(c, ..) => c,
    }
}

// ------------------------------------------------------------ Eingaben

/// Bearbeiten-Modus: ein Knopf an einem Modul.
fn edit_click(host: &dyn ClientHost, state: &mut State, c: usize, m: usize, button: usize) {
    let name = CATEGORIES[c].modules[m].name;
    match button {
        0 => {
            let on = state.cfg.get_bool(&hide_key(name), false);
            state.cfg.set(host, &hide_key(name), (!on).to_string());
        }
        1 => {
            let i = state.cfg.get_usize(&color_key(name), 0);
            state.cfg.set(host, &color_key(name), ((i + 1) % MODULE_COLORS.len()).to_string());
        }
        2 => {
            let on = state.cfg.get_bool(&mark_key(name), false);
            state.cfg.set(host, &mark_key(name), (!on).to_string());
        }
        _ => {
            let mut order = order_from(c, state.cfg.get_str(&order_key(c)));
            let Some(i) = order.iter().position(|x| *x == m) else {
                return;
            };
            let j = if button == 4 { i.checked_sub(1) } else { (i + 1 < order.len()).then_some(i + 1) };
            if let Some(j) = j {
                order.swap(i, j);
                let text: Vec<&str> = order.iter().map(|x| CATEGORIES[c].modules[*x].name).collect();
                state.cfg.set(host, &order_key(c), text.join("|"));
            }
        }
    }
    sync(state);
}

/// Ein Mausklick im Menü. `button`: 0 links, 1 rechts.
pub fn click(host: &dyn ClientHost, state: &mut State, at: [f32; 2], button: i32) {
    // Beim Neubelegen ist ein Mausklick die neue Taste (Maustasten 3–8, z. B. Seitentasten).
    if let Some(id) = state.gui.listening.take() {
        if button >= 2 {
            state.pending_bind = Some((id, format!("key.mouse.{}", button + 1)));
            return;
        }
    }
    sync(state);
    let rows = layout(&state.gui);
    let Some(row) = hit(&rows, at) else {
        return;
    };
    let rect = row.rect;
    match row.target {
        Target::Header(c) => {
            if button == 0 {
                state.gui.dragging = Some(c);
            }
        }
        Target::Empty(_) => {}
        Target::Module(c, m) => {
            let module = &CATEGORIES[c].modules[m];
            if state.gui.edit
                && let Some(b) = edit_button(rect, at[0])
            {
                edit_click(host, state, c, m, b);
                return;
            }
            let panel = matches!(module.enable, Enable::Panel);
            if button == 1 || panel {
                if let Some(i) = state.gui.expanded.iter().position(|e| *e == (c, m)) {
                    state.gui.expanded.remove(i);
                } else if !module.opts.is_empty() {
                    state.gui.expanded.push((c, m));
                }
            } else if button == 0 {
                match module.enable {
                    Enable::Setting(key, default) => {
                        let on = state.cfg.get_bool(key, default);
                        state.cfg.set(host, key, (!on).to_string());
                    }
                    Enable::Clicker => {
                        state.clicker_on = !state.clicker_on;
                        state.pending_clicks = 0;
                        state.ticks_since_click = u32::MAX / 2;
                    }
                    Enable::Miner => {
                        // Erst beim Schließen des Menüs losgehen: hier nur vormerken.
                        state.miner_request = true;
                    }
                    Enable::Home => {
                        state.home_request = true;
                    }
                    Enable::Clear => {
                        state.clear_request = Some(crate::miner::clear::Request::Toggle);
                    }
                    Enable::Paths => {
                        state.paths_request = true;
                    }
                    Enable::Raid => state.bot_request = Some(1),
                    Enable::Pillar => state.bot_request = Some(2),
                    Enable::Highway => state.bot_request = Some(3),
                    Enable::Panel => {}
                    Enable::Freecam => state.freecam.request = true,
                    Enable::Trees => state.bot_request = Some(4),
                    Enable::TraderBot => state.bot_request = Some(5),
                }
            }
        }
        Target::Opt(..) | Target::Sub(..) => {
            let Some(opt) = opt_at(row.target) else {
                return;
            };
            if let Opt::Group { .. } = opt {
                if let Target::Opt(c, m, o) = row.target {
                    let me = Some((c, m, o));
                    state.gui.open_group = if state.gui.open_group == me { None } else { me };
                }
                return;
            }
            if let Opt::Pair { left, right } = opt {
                let side = if at[0] < rect[0] + rect[2] / 2.0 { Some(*left) } else { *right };
                if let Some((key, _, default)) = side {
                    let on = state.cfg.get_bool(key, default);
                    state.cfg.set(host, key, (!on).to_string());
                }
                return;
            }
            if let Opt::Range { key, min, max, step, .. } = opt {
                if button == 0 {
                    let (from, to, _) = slider_track(rect);
                    let v = slider_value(at[0], from, to, *min, *max, *step);
                    state.cfg.set(host, key, v.to_string());
                    state.gui.sliding = Some((opt, from, to, at[0]));
                }
                return;
            }
            change_opt(host, state, opt, button == 0);
        }
    }
}

/// Mausrad über einer Zahlen- oder Auswahl-Einstellung.
pub fn scroll(host: &dyn ClientHost, state: &mut State, at: [f32; 2], amount: f64) {
    sync(state);
    let rows = layout(&state.gui);
    let Some(opt) = hit(&rows, at).and_then(|r| opt_at(r.target)) else {
        return;
    };
    if matches!(opt, Opt::Range { .. } | Opt::Choice { .. }) && amount != 0.0 {
        change_opt(host, state, opt, amount > 0.0);
    }
}

/// Eine Taste, während das Menü offen ist. `true`, wenn das Menü sie genommen hat.
pub fn key_pressed(state: &mut State, key: &str) -> bool {
    let Some(id) = state.gui.listening else {
        return false;
    };
    state.gui.listening = None;
    match key {
        "key.keyboard.escape" => {}
        "key.keyboard.delete" | "key.keyboard.backspace" => {
            state.pending_bind = Some((id, UNBOUND.to_owned()));
        }
        _ => state.pending_bind = Some((id, key.to_owned())),
    }
    true
}

/// Fenster an der Titelleiste ziehen, oder einen Schieberegler.
pub fn drag(host: &dyn ClientHost, state: &mut State, delta: [f32; 2]) {
    if let Some((opt, from, to, mx)) = state.gui.sliding {
        let mx = mx + delta[0];
        state.gui.sliding = Some((opt, from, to, mx));
        if let Opt::Range { key, min, max, step, .. } = opt {
            let v = slider_value(mx, from, to, *min, *max, *step);
            if (v - state.cfg.get_f64(key, *min)).abs() > f64::EPSILON {
                state.cfg.set(host, key, v.to_string());
                if *key == WIDTH {
                    state.gui.pos = None;
                }
            }
        }
        return;
    }
    let (Some(c), Some(pos)) = (state.gui.dragging, state.gui.pos.as_mut()) else {
        return;
    };
    if let Some(p) = pos.get_mut(c) {
        p[0] += delta[0];
        p[1] = (p[1] + delta[1]).max(0.0);
    }
}

/// Maus los: ein gezogenes Fenster bleibt dort (auch beim nächsten Start).
pub fn release(host: &dyn ClientHost, state: &mut State) {
    if let (Some(c), Some(pos)) = (state.gui.dragging, state.gui.pos.as_ref())
        && let Some([x, y]) = pos.get(c).copied()
    {
        state.cfg.set(host, &pos_key(c), format!("{x:.0} {y:.0}"));
    }
    state.gui.dragging = None;
    state.gui.sliding = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened() -> Gui {
        let (width, pos) = fit(427.0);
        Gui { pos: Some(pos), width, ..Gui::default() }
    }

    #[test]
    fn all_panels_fit_on_a_small_gui_screen() {
        let n = CATEGORIES.len() as f32;
        for screen in [320.0f32, 427.0, 480.0, 640.0, 960.0] {
            let (width, pos) = fit(screen);
            let right = pos[pos.len() - 1][0] + width;
            assert!(pos[0][0] >= 0.0 && right <= screen.max(n * 62.0 + (n - 1.0) * GAP + 2.0 * MARGIN), "{screen}");
        }
    }

    fn find(name: &str) -> (usize, usize) {
        CATEGORIES
            .iter()
            .enumerate()
            .find_map(|(c, cat)| cat.modules.iter().position(|m| m.name == name).map(|m| (c, m)))
            .unwrap()
    }

    #[test]
    fn saved_order_wins_and_new_modules_come_last() {
        let (c, _) = find("Legit Mine");
        let names: Vec<&str> = CATEGORIES[c].modules.iter().map(|m| m.name).collect();
        let saved = format!("{}|{}|Gone", names[2], names[0]);
        let order = order_from(c, Some(&saved));
        assert_eq!(order[0], 2);
        assert_eq!(order[1], 0);
        assert_eq!(order.len(), names.len());
    }

    #[test]
    fn hidden_modules_disappear_unless_editing() {
        let mut gui = opened();
        let (c, m) = find("Autoclicker");
        let all = layout(&gui).len();
        gui.hidden.push((c, m));
        assert_eq!(layout(&gui).len(), all - 1);
        gui.edit = true;
        assert_eq!(layout(&gui).len(), all);
    }

    #[test]
    fn edit_buttons_sit_at_the_right_end() {
        let rect = [10.0, 0.0, 100.0, 13.0];
        assert_eq!(edit_button(rect, 107.0), Some(0));
        assert_eq!(edit_button(rect, 101.0), Some(1));
        assert_eq!(edit_button(rect, 30.0), None);
    }

    #[test]
    fn every_theme_has_readable_text() {
        for t in THEMES.iter() {
            assert!(t.text >> 24 == 0xFF && t.on >> 24 == 0xFF);
        }
        assert_eq!(THEMES.len(), THEME_NAMES.len());
        assert_eq!(hue(0.0), 0xFFFF_3F3F);
    }

    #[test]
    fn expanding_a_module_adds_its_options_below_it() {
        let mut gui = opened();
        let closed = layout(&gui).len();
        let (c, m) = find("Autoclicker");
        let n = CATEGORIES[c].modules[m].opts.len();
        gui.expanded.push((c, m));
        let rows = layout(&gui);
        assert_eq!(rows.len(), closed + n);
        let i = rows.iter().position(|r| r.target == Target::Module(c, m)).unwrap();
        assert_eq!(rows[i + 1].target, Target::Opt(c, m, 0));
    }

    #[test]
    fn clicks_find_the_row_under_the_mouse() {
        let gui = opened();
        let rows = layout(&gui);
        let [x, y] = gui.pos.as_ref().unwrap()[2];
        assert_eq!(hit(&rows, [x + 5.0, y + HEADER_H + 2.0]).map(|r| r.target), Some(Target::Module(2, 0)));
        assert_eq!(hit(&rows, [x + 5.0, y + 2.0]).map(|r| r.target), Some(Target::Header(2)));
    }

    #[test]
    fn key_names_are_short() {
        assert_eq!(key_name("key.keyboard.right.shift"), "RIGHT SHIFT");
        assert_eq!(key_name("key.keyboard.k"), "K");
        assert_eq!(key_name("key.mouse.4"), "MOUSE 4");
        assert_eq!(key_name(UNBOUND), "-");
    }

    #[test]
    fn slider_maps_mouse_to_steps() {
        assert_eq!(slider_value(0.0, 10.0, 110.0, 1.0, 20.0, 1.0), 1.0);
        assert_eq!(slider_value(200.0, 10.0, 110.0, 1.0, 20.0, 1.0), 20.0);
        assert_eq!(slider_value(60.0, 10.0, 110.0, 0.0, 10.0, 1.0), 5.0);
    }

    #[test]
    fn legit_mine_fits_with_any_group_open() {
        // Kleinster üblicher GUI-Bildschirm: 1080p mit GUI-Größe 4 → 270 Pixel hoch.
        let (c, m) = CATEGORIES
            .iter()
            .enumerate()
            .find_map(|(c, cat)| cat.modules.iter().position(|m| m.name == "Legit Mine").map(|m| (c, m)))
            .unwrap();
        let groups = CATEGORIES[c].modules[m].opts.iter().filter(|o| matches!(o, Opt::Group { .. })).count();
        assert!(groups >= 3);
        for o in 0..CATEGORIES[c].modules[m].opts.len() {
            let mut gui = opened();
            gui.screen_h = 270.0;
            gui.expanded.push((c, m));
            gui.open_group = Some((c, m, o));
            let rows = layout(&gui);
            let bottom = rows.iter().map(|r| r.rect[1] + r.rect[3]).fold(0.0f32, f32::max);
            let top = rows.iter().map(|r| r.rect[1]).fold(f32::MAX, f32::min);
            assert!(bottom <= 270.0 - 16.0 + 0.01 && top >= 0.0, "group {o}: {top}..{bottom}");
        }
    }

    #[test]
    fn path_maker_fits_when_open() {
        let (c, m) = CATEGORIES
            .iter()
            .enumerate()
            .find_map(|(c, cat)| cat.modules.iter().position(|m| m.name == "Path Maker").map(|m| (c, m)))
            .unwrap();
        let mut gui = opened();
        gui.screen_h = 270.0;
        gui.expanded.push((c, m));
        let rows = layout(&gui);
        let bottom = rows.iter().map(|r| r.rect[1] + r.rect[3]).fold(0.0f32, f32::max);
        let top = rows.iter().map(|r| r.rect[1]).fold(f32::MAX, f32::min);
        assert!(bottom <= 270.0 - 16.0 + 0.01 && top >= 0.0, "{top}..{bottom}");
    }

    #[test]
    fn clear_area_fits_when_open() {
        let (c, m) = CATEGORIES
            .iter()
            .enumerate()
            .find_map(|(c, cat)| cat.modules.iter().position(|m| m.name == "Clear Area").map(|m| (c, m)))
            .unwrap();
        let mut gui = opened();
        gui.screen_h = 270.0;
        gui.expanded.push((c, m));
        let rows = layout(&gui);
        let bottom = rows.iter().map(|r| r.rect[1] + r.rect[3]).fold(0.0f32, f32::max);
        let top = rows.iter().map(|r| r.rect[1]).fold(f32::MAX, f32::min);
        assert!(bottom <= 270.0 - 16.0 + 0.01 && top >= 0.0, "{top}..{bottom}");
        assert_eq!(rows.iter().filter(|r| matches!(r.target, Target::Opt(cc, mm, _) if cc == c && mm == m)).count(), CATEGORIES[c].modules[m].opts.len());
    }

    #[test]
    fn reopening_collapses_everything() {
        let mut gui = opened();
        gui.expanded.push((2, 1));
        gui.reset();
        assert!(gui.expanded.is_empty());
    }

    #[test]
    fn ranges_stay_inside_their_bounds() {
        assert_eq!(step_range(20.0, 1.0, 20.0, 1.0, true), 20.0);
        assert_eq!(step_range(1.0, 1.0, 20.0, 1.0, false), 1.0);
    }
}
