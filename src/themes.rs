//! The looks to choose from. The first one is Zinad's own, coloured by the game.
//! The others bring a scene, a palette, and repaint the game's art to match.

use adw::prelude::*;
use gtk::{cairo, gdk, glib};
use std::cell::{Cell, RefCell};
use std::f64::consts::{PI, TAU};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Zinad,
    Neon,
    Aurora,
    Desert,
    Sakura,
    Black,
}

type Rgb8 = [u8; 3];

/// What a theme with its own colours looks like.
pub struct Paint {
    /// The colour of "on", from one side of a tile to the other.
    pub accent: [&'static str; 2],
    /// Text on that colour.
    pub ink: &'static str,
    /// Dark, middle and bright parts of the game's art.
    pub tones: [Rgb8; 3],
    /// How strongly the art shows.
    pub shown: f64,
}

const DARK: &str = "
  --window-bg-color: #0b0c0e; --view-bg-color: #0b0c0e; --headerbar-bg-color: #0b0c0e; --window-fg-color: #f5f5f7;
  --sidebar-bg-color: rgba(11,12,14,.55); --sidebar-backdrop-color: rgba(11,12,14,.55); --sidebar-border-color: transparent;
  --glass: rgba(255,255,255,.07); --glass-up: rgba(255,255,255,.13); --veil: rgba(11,12,14,.5);
  --card-bg-color: #1c1d21; --dialog-bg-color: #131417; --popover-bg-color: #1f2025;";
const LIGHT: &str = "
  --window-bg-color: #f7f7f9; --view-bg-color: #f7f7f9; --headerbar-bg-color: #f7f7f9; --window-fg-color: #141518;
  --sidebar-bg-color: rgba(255,255,255,.5); --sidebar-backdrop-color: rgba(255,255,255,.5); --sidebar-border-color: transparent;
  --glass: rgba(255,255,255,.55); --glass-up: rgba(255,255,255,.85); --veil: rgba(255,255,255,.7);
  --card-bg-color: #ffffff; --dialog-bg-color: #f1f1f4;";
const NEON: &str = "
  --window-bg-color: #12061f; --view-bg-color: #12061f; --headerbar-bg-color: #12061f; --window-fg-color: #fbf0ff;
  --sidebar-bg-color: rgba(16,4,30,.62); --sidebar-backdrop-color: rgba(16,4,30,.62); --sidebar-border-color: transparent;
  --glass: rgba(38,12,66,.66); --glass-up: rgba(66,22,108,.74); --veil: rgba(18,6,31,.7);
  --card-bg-color: #2a1145; --dialog-bg-color: #1b0a2e; --popover-bg-color: #261040;";
const AURORA: &str = "
  --window-bg-color: #050d18; --view-bg-color: #050d18; --headerbar-bg-color: #050d18; --window-fg-color: #ecfdf8;
  --sidebar-bg-color: rgba(4,12,22,.58); --sidebar-backdrop-color: rgba(4,12,22,.58); --sidebar-border-color: transparent;
  --glass: rgba(10,34,48,.62); --glass-up: rgba(18,56,72,.72); --veil: rgba(5,16,26,.64);
  --card-bg-color: #12283a; --dialog-bg-color: #0b1a28; --popover-bg-color: #11263a;";
const DESERT: &str = "
  --window-bg-color: #170c26; --view-bg-color: #170c26; --headerbar-bg-color: #170c26; --window-fg-color: #fff4e6;
  --sidebar-bg-color: rgba(23,10,34,.6); --sidebar-backdrop-color: rgba(23,10,34,.6); --sidebar-border-color: transparent;
  --glass: rgba(48,20,44,.64); --glass-up: rgba(82,36,56,.72); --veil: rgba(28,12,34,.66);
  --card-bg-color: #38193a; --dialog-bg-color: #241030; --popover-bg-color: #341738;";
const SAKURA: &str = "
  --window-bg-color: #fff1f5; --view-bg-color: #fff1f5; --headerbar-bg-color: #fff1f5; --window-fg-color: #3a1023;
  --sidebar-bg-color: rgba(255,246,249,.6); --sidebar-backdrop-color: rgba(255,246,249,.6); --sidebar-border-color: transparent;
  --glass: rgba(255,255,255,.68); --glass-up: rgba(255,255,255,.92); --veil: rgba(255,255,255,.76);
  --card-bg-color: #ffffff; --dialog-bg-color: #ffeaf1; --popover-bg-color: #fff7fa;";
const BLACK: &str = "
  --window-bg-color: #000000; --view-bg-color: #000000; --headerbar-bg-color: #000000; --window-fg-color: #ffffff;
  --sidebar-bg-color: rgba(0,0,0,.72); --sidebar-backdrop-color: rgba(0,0,0,.72); --sidebar-border-color: transparent;
  --glass: rgba(22,22,24,.86); --glass-up: rgba(40,40,44,.9); --veil: rgba(0,0,0,.72);
  --card-bg-color: #161618; --dialog-bg-color: #0a0a0b; --popover-bg-color: #131315;";

impl Theme {
    pub const ALL: [Theme; 6] =
        [Theme::Zinad, Theme::Neon, Theme::Aurora, Theme::Desert, Theme::Sakura, Theme::Black];

    pub fn name(self) -> (&'static str, &'static str) {
        match self {
            Theme::Zinad => ("Zinad", "زناد"),
            Theme::Neon => ("Neon", "نيون"),
            Theme::Aurora => ("Aurora", "الشفق"),
            Theme::Desert => ("Desert", "الصحراء"),
            Theme::Sakura => ("Sakura", "ساكورا"),
            Theme::Black => ("Black", "أسود"),
        }
    }

    pub fn about(self) -> (&'static str, &'static str) {
        match self {
            Theme::Zinad => ("Coloured by the game you pick", "لونه من اللعبة التي تختارها"),
            Theme::Neon => ("Pink light on a purple night", "ضوء وردي في ليل بنفسجي"),
            Theme::Aurora => ("Green lights over the mountains", "أضواء خضراء فوق الجبال"),
            Theme::Desert => ("Dunes after sunset", "كثبان بعد الغروب"),
            Theme::Sakura => ("Bright, with falling petals", "فاتح مع بتلات متساقطة"),
            Theme::Black => ("Pure black, coloured by the game", "أسود تام ولونه من اللعبة"),
        }
    }

    /// How it is written in the settings file.
    fn key(self) -> &'static str {
        match self {
            Theme::Zinad => "zinad",
            Theme::Neon => "neon",
            Theme::Aurora => "aurora",
            Theme::Desert => "desert",
            Theme::Sakura => "sakura",
            Theme::Black => "black",
        }
    }

    fn scheme(self) -> adw::ColorScheme {
        match self {
            Theme::Zinad => adw::ColorScheme::Default,
            Theme::Sakura => adw::ColorScheme::ForceLight,
            _ => adw::ColorScheme::ForceDark,
        }
    }

    /// None where the game gives the colour.
    pub fn paint(self) -> Option<Paint> {
        Some(match self {
            Theme::Zinad | Theme::Black => return None,
            Theme::Neon => Paint {
                accent: ["#ff5cb8", "#b07cff"], ink: "#1c0430",
                tones: [[18, 6, 31], [150, 28, 140], [255, 190, 225]], shown: 0.85,
            },
            Theme::Aurora => Paint {
                accent: ["#3df5b0", "#45c8f5"], ink: "#02201c",
                tones: [[5, 13, 24], [14, 104, 112], [190, 255, 226]], shown: 0.8,
            },
            Theme::Desert => Paint {
                accent: ["#ffc65c", "#ff8a50"], ink: "#2b0d12",
                tones: [[23, 12, 38], [156, 58, 62], [255, 222, 160]], shown: 0.85,
            },
            Theme::Sakura => Paint {
                accent: ["#cf2168", "#b02a8f"], ink: "#ffffff",
                tones: [[120, 34, 78], [240, 140, 178], [255, 244, 248]], shown: 0.55,
            },
        })
    }

    fn colors(self, dark: bool) -> &'static str {
        match self {
            Theme::Zinad if dark => DARK,
            Theme::Zinad => LIGHT,
            Theme::Neon => NEON,
            Theme::Aurora => AURORA,
            Theme::Desert => DESERT,
            Theme::Sakura => SAKURA,
            Theme::Black => BLACK,
        }
    }

    /// The window's own colour, behind everything.
    pub fn ground(self, dark: bool) -> gdk::RGBA {
        let css = self.colors(dark);
        let at = css.find('#').expect("starts with a colour");
        css[at..at + 7].parse().expect("a colour")
    }

    fn css(self, dark: bool) -> String {
        let mut css = format!(":root {{{}\n}}\n{}", self.colors(dark), include_str!("../data/style.css"));
        if let Some(p) = self.paint() {
            let [a, b] = p.accent;
            css += &format!(
                ".opts > .tile.on, .opts > .tile.on:hover, .play {{ background-image: linear-gradient(115deg, {a}, {b}); }}\n"
            );
        }
        css + match self {
            Theme::Neon => "
                .opts > .tile { box-shadow: inset 0 0 0 1px rgba(255,92,184,.24); }
                .opts > .tile:hover { box-shadow: inset 0 0 0 1px rgba(255,92,184,.6); }
                .opts > .tile.on, .opts > .tile.on:hover { box-shadow: 0 0 26px rgba(255,92,184,.5); }
                .section, .game-title { text-shadow: 0 0 18px rgba(255,92,184,.75); }",
            Theme::Aurora => ".opts > .tile { box-shadow: inset 0 1px 0 rgba(140,255,220,.16); }",
            Theme::Desert => ".opts > .tile { box-shadow: inset 0 1px 0 rgba(255,198,92,.18); }",
            Theme::Sakura => "
                .opts > .tile { box-shadow: 0 2px 10px rgba(207,33,104,.09); }
                .rating .gem { box-shadow: none; }",
            Theme::Black => ".opts > .tile { box-shadow: inset 0 0 0 1px rgba(255,255,255,.09); }",
            Theme::Zinad => "",
        }
    }
}

thread_local! {
    static NOW: Cell<Theme> = const { Cell::new(Theme::Zinad) };
    static CSS: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
}

fn file() -> PathBuf {
    glib::user_config_dir().join("zinad/theme")
}

pub fn current() -> Theme {
    NOW.get()
}

fn apply() {
    let css = NOW.get().css(adw::StyleManager::default().is_dark());
    CSS.with_borrow(|p| p.as_ref().expect("made in start()").load_from_string(&css));
}

/// Load the style with the theme picked last time.
pub fn start() {
    let provider = gtk::CssProvider::new();
    let display = gdk::Display::default().expect("a display");
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    CSS.replace(Some(provider));
    let saved = std::fs::read_to_string(file()).unwrap_or_default();
    NOW.set(Theme::ALL.into_iter().find(|t| t.key() == saved.trim()).unwrap_or(Theme::Zinad));
    let style = adw::StyleManager::default();
    style.set_color_scheme(NOW.get().scheme());
    apply();
    style.connect_dark_notify(|_| apply());
}

/// Change the look now, and for the next start.
pub fn pick(theme: Theme) {
    NOW.set(theme);
    adw::StyleManager::default().set_color_scheme(theme.scheme());
    apply();
    let file = file();
    let done = std::fs::create_dir_all(file.parent().unwrap()).and_then(|()| std::fs::write(file, theme.key()));
    if let Err(e) = done {
        eprintln!("zinad: the theme was not saved: {e}");
    }
}

// ── Scenes ───────────────────────────────────────────────────────────────

type Draw = Result<(), cairo::Error>;

fn rgb(hex: &str) -> (f64, f64, f64) {
    let part = |i: usize| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0)) / 255.0;
    (part(1), part(3), part(5))
}

/// The same "random" numbers every time, so a scene never changes by itself.
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX)
    }
}

fn sky(c: &cairo::Context, w: f64, h: f64, stops: &[(f64, &str)]) -> Draw {
    let g = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
    for (at, hex) in stops {
        let (r, gr, b) = rgb(hex);
        g.add_color_stop_rgb(*at, r, gr, b);
    }
    c.set_source(&g)?;
    c.rectangle(0.0, 0.0, w, h);
    c.fill()
}

fn glow(c: &cairo::Context, x: f64, y: f64, radius: f64, hex: &str, strength: f64) -> Draw {
    let (r, gr, b) = rgb(hex);
    let g = cairo::RadialGradient::new(x, y, 0.0, x, y, radius);
    for i in 0..=8 {
        let t = f64::from(i) / 8.0;
        g.add_color_stop_rgba(t, r, gr, b, strength * (1.0 - t) * (1.0 - t));
    }
    c.set_source(&g)?;
    c.arc(x, y, radius, 0.0, TAU);
    c.fill()
}

fn stars(c: &cairo::Context, w: f64, h: f64, n: u32, down_to: f64) -> Draw {
    let mut dice = Dice(0x5EED);
    for _ in 0..n {
        let (x, y) = (dice.roll() * w, dice.roll() * h * down_to);
        let size = (0.4 + dice.roll() * dice.roll() * 1.5) * h / 1000.0;
        c.set_source_rgba(1.0, 0.97, 0.92, 0.2 + dice.roll() * 0.6);
        c.arc(x, y, size, 0.0, TAU);
        c.fill()?;
    }
    Ok(())
}

/// Hills across the whole width: a colour, and the height of the ridge from 0 to 1.
fn hills(c: &cairo::Context, w: f64, h: f64, hex: &str, ridge: impl Fn(f64) -> f64) -> Draw {
    let (r, g, b) = rgb(hex);
    c.set_source_rgb(r, g, b);
    c.move_to(0.0, h);
    for i in 0..=200 {
        let t = f64::from(i) / 200.0;
        c.line_to(t * w, ridge(t) * h);
    }
    c.line_to(w, h);
    c.close_path();
    c.fill()
}

fn neon(c: &cairo::Context, w: f64, h: f64) -> Draw {
    let (hz, x) = (0.68 * h, 0.64 * w);
    sky(c, w, h, &[(0.0, "#12061f"), (0.4, "#260a45"), (0.68, "#5a1668"), (0.681, "#0d0418"), (1.0, "#1a0730")])?;
    stars(c, w, h, 130, 0.5)?;
    glow(c, x, hz, 0.62 * h, "#ff3ea5", 0.42)?;
    // The sun, cut into stripes and half behind the horizon
    let r = 0.27 * h;
    c.save()?;
    c.rectangle(0.0, 0.0, w, hz);
    c.clip();
    let mut y = hz - r * 1.0;
    let mut gap = 0.0;
    c.new_path();
    while y < hz {
        let band = 0.085 * r;
        c.rectangle(x - r, y, 2.0 * r, band - gap + 0.5);
        gap = (gap + 0.0062 * r).min(band * 0.75);
        y += band;
    }
    c.clip();
    let g = cairo::LinearGradient::new(0.0, hz - r, 0.0, hz);
    for (at, hex) in [(0.0, "#ffb35c"), (0.55, "#ff4f9a"), (1.0, "#b02ad0")] {
        let (r, gr, b) = rgb(hex);
        g.add_color_stop_rgba(at, r, gr, b, 0.8);
    }
    c.set_source(&g)?;
    c.arc(x, hz, r, PI, TAU);
    c.fill()?;
    c.restore()?;
    // The floor
    c.save()?;
    c.rectangle(0.0, hz, w, h - hz);
    c.clip();
    for (width, alpha) in [(5.0, 0.1), (1.3, 0.55)] {
        c.set_line_width(width * h / 1000.0);
        c.set_source_rgba(1.0, 0.36, 0.78, alpha);
        for i in -26..=26 {
            c.move_to(x + f64::from(i) * 0.022 * w, hz);
            c.line_to(x + f64::from(i) * 0.19 * w, h);
        }
        for i in 0..12 {
            let y = hz + (h - hz) * (f64::from(i) / 11.0).powf(2.1);
            c.move_to(0.0, y);
            c.line_to(w, y);
        }
        c.stroke()?;
    }
    c.restore()
}

fn aurora(c: &cairo::Context, w: f64, h: f64) -> Draw {
    sky(c, w, h, &[(0.0, "#050b18"), (0.6, "#08222f"), (1.0, "#0b3038")])?;
    stars(c, w, h, 220, 0.75)?;
    // Curtains of light: thin upright strips along a wavy line
    let step = (w / 640.0).max(1.0);
    for (base, tall, hex, top, strength, phase) in [
        (0.60, 0.46, "#2bf5a4", "#1f8fe0", 0.34, 0.0),
        (0.70, 0.40, "#38e0d0", "#7a5cff", 0.30, 2.1),
        (0.80, 0.34, "#5dffa0", "#22b8c8", 0.26, 4.4),
    ] {
        let (r, g, b) = rgb(hex);
        let (r2, g2, b2) = rgb(top);
        let mut x = 0.0;
        while x < w {
            let t = x / w * TAU;
            let foot = h * (base + 0.05 * (t * 0.9 + phase).sin() + 0.022 * (t * 2.7 + phase * 1.7).sin());
            let up = h * tall * (0.72 + 0.28 * (t * 1.6 + phase).sin());
            // Folds in the curtain
            let fold = 0.62 + 0.24 * (t * 9.0 + phase * 3.0 + 2.0 * (t * 2.0).sin()).sin() + 0.14 * (t * 23.0 + phase).sin();
            let a = strength * fold * (0.6 + 0.4 * (t * 1.1 + phase * 2.0).cos());
            let light = cairo::LinearGradient::new(0.0, foot - up, 0.0, foot + 0.03 * h);
            light.add_color_stop_rgba(0.0, r2, g2, b2, 0.0);
            light.add_color_stop_rgba(0.45, r2, g2, b2, a * 0.45);
            light.add_color_stop_rgba(0.9, r, g, b, a);
            light.add_color_stop_rgba(1.0, r, g, b, 0.0);
            c.set_source(&light)?;
            c.rectangle(x, foot - up, step, up + 0.03 * h);
            c.set_antialias(cairo::Antialias::None);
            c.fill()?;
            x += step;
        }
    }
    c.set_antialias(cairo::Antialias::Default);
    // Sharp peaks: a zigzag with a smaller one on it
    let peak = |t: f64, n: f64| ((t * n).fract() - 0.5).abs() * 2.0;
    hills(c, w, h, "#07202b", |t| 0.86 - 0.085 * peak(t + 0.13, 3.0) - 0.03 * peak(t, 11.0))?;
    hills(c, w, h, "#04121b", |t| 0.94 - 0.07 * peak(t + 0.31, 4.0) - 0.022 * peak(t, 17.0))
}

fn desert(c: &cairo::Context, w: f64, h: f64) -> Draw {
    sky(c, w, h, &[(0.0, "#130b2a"), (0.42, "#3a1747"), (0.66, "#7c2f48"), (0.8, "#a84c38"), (1.0, "#a84c38")])?;
    stars(c, w, h, 200, 0.55)?;
    glow(c, 0.3 * w, 0.8 * h, 0.55 * h, "#ffa04d", 0.45)?;
    // A thin moon: one circle with another taken out of it
    let (x, y, r) = (0.88 * w, 0.615 * h, 0.042 * h);
    glow(c, x, y, r * 4.0, "#ffe2a8", 0.22)?;
    c.set_fill_rule(cairo::FillRule::Winding);
    c.set_source_rgba(1.0, 0.92, 0.74, 0.95);
    let (dx, r2) = (0.42 * r, 0.82 * r);
    let cos = (dx * dx + r * r - r2 * r2) / (2.0 * dx * r);
    let a = cos.clamp(-1.0, 1.0).acos();
    let a2 = ((r * a.cos() - dx) / r2).clamp(-1.0, 1.0).acos();
    c.new_path();
    c.arc(x, y, r, a, TAU - a);
    c.arc_negative(x + dx, y, r2, TAU - a2, a2);
    c.close_path();
    c.fill()?;
    let wave = |t: f64, n: f64, p: f64| (t * n * TAU + p).sin();
    hills(c, w, h, "#6b2a3e", |t| 0.8 + 0.028 * wave(t, 0.9, 0.6) + 0.012 * wave(t, 2.2, 1.0))?;
    hills(c, w, h, "#46193a", |t| 0.87 + 0.04 * wave(t, 0.7, 3.4) + 0.01 * wave(t, 2.6, 0.0))?;
    hills(c, w, h, "#240e2c", |t| 0.95 + 0.04 * wave(t, 0.8, 5.2) + 0.008 * wave(t, 2.0, 2.0))
}

fn sakura(c: &cairo::Context, w: f64, h: f64) -> Draw {
    sky(c, w, h, &[(0.0, "#fff4f7"), (0.55, "#ffe3ec"), (1.0, "#ffcfdf")])?;
    glow(c, 0.82 * w, 0.62 * h, 0.5 * h, "#ffffff", 0.9)?;
    glow(c, 0.12 * w, 0.95 * h, 0.55 * h, "#ff9dc0", 0.4)?;
    let mut dice = Dice(0xB10550);
    for _ in 0..70 {
        let (x, y) = (dice.roll() * w, dice.roll() * h);
        let size = (9.0 + dice.roll() * dice.roll() * 26.0) * h / 1000.0;
        let (turn, squeeze) = (dice.roll() * TAU, 0.45 + dice.roll() * 0.55);
        let (r, g, b) = rgb(["#ff9dbf", "#ffb7d0", "#f77fa9", "#ffc9dc"][(dice.roll() * 3.99) as usize]);
        c.save()?;
        c.translate(x, y);
        c.rotate(turn);
        c.scale(size * squeeze, size);
        // A petal: round, pointed at one end and with a notch at the other
        c.move_to(0.0, 1.0);
        c.curve_to(-0.95, 0.35, -0.75, -0.85, -0.2, -1.0);
        c.line_to(0.0, -0.76);
        c.line_to(0.2, -1.0);
        c.curve_to(0.75, -0.85, 0.95, 0.35, 0.0, 1.0);
        c.close_path();
        c.set_source_rgba(r, g, b, 0.35 + dice.roll() * 0.4);
        c.fill()?;
        c.restore()?;
    }
    Ok(())
}

fn draw(theme: Theme, c: &cairo::Context, w: f64, h: f64) -> Draw {
    match theme {
        Theme::Neon => neon(c, w, h),
        Theme::Aurora => aurora(c, w, h),
        Theme::Desert => desert(c, w, h),
        Theme::Sakura => sakura(c, w, h),
        Theme::Black => sky(c, w, h, &[(0.0, "#000000")]),
        // Only for its picture in the list; the window shows the game instead.
        Theme::Zinad => {
            sky(c, w, h, &[(0.0, "#1a0d0b"), (1.0, "#0b0c0e")])?;
            glow(c, 0.75 * w, 0.0, 0.9 * w, "#ff5a35", 0.95)?;
            glow(c, 0.1 * w, 0.1 * h, 0.7 * w, "#ffa045", 0.6)
        }
    }
}

fn texture(w: i32, h: i32, paint: impl FnOnce(&cairo::Context) -> Draw) -> Option<gdk::Texture> {
    let mut s = cairo::ImageSurface::create(cairo::Format::Rgb24, w, h).ok()?;
    {
        let c = cairo::Context::new(&s).ok()?;
        paint(&c).ok()?;
    }
    s.flush();
    let stride = s.stride() as usize;
    let mut data = s.data().ok()?.to_vec();
    // A little noise hides the steps in dark gradients.
    let mut dice = Dice(0xD17E);
    for px in data.chunks_exact_mut(4) {
        let n = (dice.roll() * 3.0) as u8;
        for v in &mut px[..3] {
            *v = v.saturating_add(n).saturating_sub(1);
        }
    }
    let bytes = glib::Bytes::from_owned(data);
    Some(gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::B8g8r8x8, &bytes, stride).upcast())
}

/// The picture behind the window. Slow enough for a background thread.
pub fn scene(theme: Theme) -> Option<gdk::Texture> {
    if theme == Theme::Black {
        // One black pixel is enough, and noise would make it grey.
        let px = glib::Bytes::from_static(&[0, 0, 0, 255]);
        return Some(gdk::MemoryTexture::new(1, 1, gdk::MemoryFormat::B8g8r8x8, &px, 4).upcast());
    }
    texture(1600, 1000, |c| draw(theme, c, 1600.0, 1000.0))
}

/// A small window in this theme, for the list.
pub fn preview(theme: Theme) -> Option<gdk::Texture> {
    let (w, h) = (300.0, 176.0);
    texture(w as i32, h as i32, |c| {
        draw(theme, c, w, h)?;
        let round = |x: f64, y: f64, w: f64, h: f64, r: f64| {
            c.new_path();
            c.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
            c.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
            c.arc(x + r, y + h - r, r, PI / 2.0, PI);
            c.arc(x + r, y + r, r, PI, PI * 1.5);
            c.close_path();
        };
        let [a, b] = theme.paint().map_or(["#ff9a45", "#ff3a2d"], |p| p.accent);
        let g = cairo::LinearGradient::new(18.0, 0.0, 144.0, 60.0);
        for (at, hex) in [(0.0, a), (1.0, b)] {
            let (r, gr, b) = rgb(hex);
            g.add_color_stop_rgb(at, r, gr, b);
        }
        c.set_source(&g)?;
        round(18.0, 98.0, 126.0, 56.0, 15.0);
        c.fill()?;
        if theme == Theme::Sakura { c.set_source_rgba(1.0, 1.0, 1.0, 0.85) } else { c.set_source_rgba(1.0, 1.0, 1.0, 0.17) }
        round(156.0, 98.0, 126.0, 56.0, 15.0);
        c.fill()
    })
}

/// Repaint art in the colours of a theme, keeping a little of its own.
pub fn tint(img: &mut image::RgbaImage, tones: [Rgb8; 3]) {
    let table: Vec<[f32; 3]> = (0..256)
        .map(|i| {
            let t = i as f32 / 255.0 * 2.0;
            let (from, to, t) = if t < 1.0 { (tones[0], tones[1], t) } else { (tones[1], tones[2], t - 1.0) };
            [0, 1, 2].map(|k| f32::from(from[k]) * (1.0 - t) + f32::from(to[k]) * t)
        })
        .collect();
    for p in img.pixels_mut() {
        let light = (u32::from(p[0]) * 77 + u32::from(p[1]) * 151 + u32::from(p[2]) * 28) >> 8;
        let to = table[light as usize];
        for k in 0..3 {
            p[k] = (f32::from(p[k]) * 0.2 + to[k] * 0.8) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(hex: &str) -> f64 {
        let (r, g, b) = rgb(hex);
        let f = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
    }

    fn contrast(a: &str, b: &str) -> f64 {
        let (a, b) = (light(a) + 0.05, light(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn colours_are_readable() {
        for t in Theme::ALL {
            let css = t.colors(true);
            let var = |name: &str| {
                let at = css.find(name).unwrap() + name.len() + 2;
                &css[at..at + 7]
            };
            let (ground, text) = (var("--window-bg-color"), var("--window-fg-color"));
            assert!(contrast(ground, text) > 12.0, "{t:?}");
            let Some(p) = t.paint() else { continue };
            for a in p.accent {
                assert!(contrast(a, p.ink) > 5.0, "{t:?}: {a} under {}", p.ink);
            }
            assert!(contrast(p.accent[0], ground) > 4.5, "{t:?}: {} on {ground}", p.accent[0]);
        }
    }

    #[test]
    fn every_scene_draws() {
        for t in Theme::ALL {
            assert!(preview(t).is_some() && scene(t).is_some(), "{t:?}");
        }
    }
}
