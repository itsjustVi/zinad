//! The selected game's art behind the whole window, and the colour the app takes from it.
use crate::themes::{self, Theme};
use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use image::{DynamicImage, RgbaImage, imageops};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

type Rgb = [f32; 3];

/// Used when a game has no art, or only grey art.
const EMBER: f32 = 0.82;

/// Everything read from a game's art files, ready to draw.
pub struct Art {
    layer: Option<Layer>,
    pub logo: Option<gdk::Texture>,
    /// Hue in radians, in the OKLab colour space.
    pub hue: f32,
}

#[derive(Clone)]
struct Layer {
    /// A theme's scene is there even for a game without art.
    art: Option<gdk::Texture>,
    glow: gdk::Texture,
    /// How strongly the art shows.
    shown: f64,
    /// Shades the top, under the search box.
    ground: gdk::RGBA,
}

fn open(path: &Path) -> Option<DynamicImage> {
    image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()
}

fn texture(img: RgbaImage, format: gdk::MemoryFormat) -> gdk::Texture {
    let (w, h) = img.dimensions();
    let bytes = glib::Bytes::from_owned(img.into_raw());
    gdk::MemoryTexture::new(w as i32, h as i32, format, &bytes, w as usize * 4).upcast()
}

pub fn load_image(path: PathBuf, w: u32, h: u32) -> Option<gdk::Texture> {
    let img = open(&path)?;
    let img = if img.width() > w { img.thumbnail(w, h) } else { img };
    Some(texture(img.into_rgba8(), gdk::MemoryFormat::R8g8b8a8))
}

impl Art {
    /// Slow enough to belong on a background thread.
    pub fn load(hero: Option<PathBuf>, logo: Option<PathBuf>, dark: bool, theme: Theme) -> Art {
        let mut art = Art { layer: None, logo: logo.filter(|_| dark).and_then(|p| read_logo(&p)), hue: EMBER };
        let paint = theme.paint();
        let scene = if theme == Theme::Zinad { None } else { themes::scene(theme) };
        let shown = paint.as_ref().map_or(if dark { 0.95 } else { 0.4 }, |p| p.shown);
        let ground = match theme {
            Theme::Zinad if dark => gdk::RGBA::new(0.04, 0.05, 0.06, 1.0),
            Theme::Zinad => gdk::RGBA::new(0.97, 0.97, 0.98, 1.0),
            t => t.ground(dark),
        };
        let Some(img) = hero.and_then(|p| open(&p)) else {
            art.layer = scene.map(|glow| Layer { art: None, glow, shown, ground });
            return art;
        };
        let mut img = if img.width() > 1600 { img.thumbnail(1600, 1000) } else { img }.into_rgba8();
        let small = imageops::thumbnail(&img, 96, 32);
        art.hue = main_hue(&small).unwrap_or(EMBER);
        if let Some(p) = paint {
            themes::tint(&mut img, p.tones);
        }
        let glow = scene.unwrap_or_else(|| glow(&small, dark));
        art.layer = Some(Layer { glow, art: Some(fade(img)), shown, ground });
        art
    }
}

/// Logos come with wide empty edges, and a few are too dark for a dark page.
fn read_logo(path: &Path) -> Option<gdk::Texture> {
    let img = open(path)?.into_rgba8();
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    let (mut light, mut solid) = (0.0, 0.0);
    for (x, y, p) in img.enumerate_pixels().filter(|(.., p)| p[3] > 24) {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        let a = f32::from(p[3]) / 255.0;
        light += a * (0.3 * f32::from(p[0]) + 0.6 * f32::from(p[1]) + 0.1 * f32::from(p[2])) / 255.0;
        solid += a;
    }
    if solid < 1.0 || light / solid < 0.3 {
        return None;
    }
    let cut = imageops::crop_imm(&img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    Some(texture(cut, gdk::MemoryFormat::R8g8b8a8))
}

/// Let the lower part of the art run out into nothing.
fn fade(mut img: RgbaImage) -> gdk::Texture {
    let h = img.height() as f32;
    let row = img.width() as usize * 4;
    for (y, line) in img.chunks_exact_mut(row).enumerate() {
        let t = ((y as f32 / h - 0.08) / 0.7).clamp(0.0, 1.0);
        let a = ((1.0 - t * t * (3.0 - 2.0 * t)) * 256.0) as u32;
        for v in line {
            *v = ((u32::from(*v) * a) >> 8) as u8;
        }
    }
    texture(img, gdk::MemoryFormat::R8g8b8a8Premultiplied)
}

/// A soft copy of the art's colours, held to one brightness so text on it stays readable.
fn glow(small: &RgbaImage, dark: bool) -> gdk::Texture {
    let mut img = imageops::fast_blur(&imageops::thumbnail(small, 32, 20), 5.0);
    let n = (img.width() * img.height()) as f32;
    let mean = img.pixels().map(|p| f32::from(p[0]) * 0.3 + f32::from(p[1]) * 0.6 + f32::from(p[2]) * 0.1).sum::<f32>() / n;
    let scale = if dark { (34.0 / mean.max(1.0)).min(1.6) } else { 1.0 };
    for p in img.pixels_mut() {
        for v in &mut p.0[..3] {
            let c = f32::from(*v) * scale;
            *v = if dark { c.min(70.0) } else { 255.0 - (255.0 - c) * 0.16 } as u8;
        }
    }
    // Enlarged smoothly here, so the graphics card has little left to guess.
    texture(imageops::resize(&img, 160, 100, imageops::FilterType::CatmullRom), gdk::MemoryFormat::R8g8b8a8)
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn to_lab([r, g, b]: Rgb) -> Rgb {
    let (r, g, b) = (linear(r), linear(g), linear(b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_lab([l, a, b]: Rgb) -> Rgb {
    let x = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let y = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let z = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z,
        -1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z,
        -0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z,
    ]
    .map(|v| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
}

/// The hue that stands out most, or None for grey art.
fn main_hue(img: &RgbaImage) -> Option<f32> {
    const N: usize = 24;
    let mut bins = [[0.0f32; 3]; N];
    let turn = std::f32::consts::TAU;
    for p in img.pixels() {
        let [_, a, b] = to_lab([p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0));
        let chroma = a.hypot(b);
        if chroma > 0.04 {
            let bin = &mut bins[(b.atan2(a).rem_euclid(turn) / turn * N as f32) as usize % N];
            // Vivid spots count for more than large dull areas.
            let w = chroma * chroma;
            *bin = [bin[0] + w, bin[1] + a * w, bin[2] + b * w];
        }
    }
    let near = |i: usize| [N - 1, 0, 1].map(|d| bins[(i + d) % N]);
    let weight = |i: usize| near(i).iter().map(|b| b[0]).sum::<f32>();
    let best = (0..N).max_by(|a, b| weight(*a).total_cmp(&weight(*b)))?;
    let sum = near(best).iter().fold([0.0; 2], |s, b| [s[0] + b[1], s[1] + b[2]]);
    (weight(best) > 0.4).then(|| sum[1].atan2(sum[0]))
}

/// The richest colour of this hue, within a brightness that keeps text on it readable.
pub fn accent(hue: f32, dark: bool) -> String {
    let start = if dark { 72 } else { 44 };
    let mut best = (0.0, [0.0; 3]);
    for l in (start..start + 15).step_by(2) {
        for c in (1..=42).rev().map(|c| c as f32 * 0.005) {
            let rgb = from_lab([l as f32 / 100.0, c * hue.cos(), c * hue.sin()]);
            if rgb.iter().all(|v| (0.0..=1.0).contains(v)) {
                if c > best.0 {
                    best = (c, rgb);
                }
                break;
            }
        }
    }
    let [r, g, b] = best.1.map(|v| (v * 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Backdrop {
        pub(super) now: RefCell<Option<Layer>>,
        pub(super) old: RefCell<Option<Layer>>,
        /// 0 shows the old game, 1 the new one.
        pub(super) mix: Cell<f64>,
        /// How far the page is scrolled: 1 hides most of the art.
        pub(super) dim: Cell<f64>,
        pub(super) moving: RefCell<Option<adw::TimedAnimation>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Backdrop {
        const NAME: &'static str = "ZinadBackdrop";
        type Type = super::Backdrop;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Backdrop {}

    impl WidgetImpl for Backdrop {
        fn snapshot(&self, s: &gtk::Snapshot) {
            let (w, h) = (self.obj().width() as f32, self.obj().height() as f32);
            let mix = self.mix.get();
            for (layer, part) in [(&self.old, 1.0 - mix), (&self.now, mix)] {
                let layer = layer.borrow();
                let Some(l) = layer.as_ref().filter(|_| part > 0.0) else { continue };
                s.push_opacity(part);
                // Scenes keep their shape and fill the window; the plain glow has none to keep.
                let (sw, sh) = (l.glow.width() as f32, l.glow.height() as f32);
                let zoom = (w / sw).max(h / sh);
                let area = if sw > 200.0 {
                    graphene::Rect::new((w - sw * zoom) / 2.0, h - sh * zoom, sw * zoom, sh * zoom)
                } else {
                    graphene::Rect::new(0.0, 0.0, w, h)
                };
                s.append_scaled_texture(&l.glow, gsk::ScalingFilter::Linear, &area);
                s.pop();
                let Some(art) = &l.art else { continue };
                // As wide as the window, and never so flat that the title covers it.
                let ratio = art.width() as f32 / art.height() as f32;
                let tall = (w / ratio).max(440.0);
                let area = graphene::Rect::new((w - tall * ratio) / 2.0, 0.0, tall * ratio, tall);
                s.push_opacity(part * l.shown * (1.0 - 0.85 * self.dim.get()));
                s.append_scaled_texture(art, gsk::ScalingFilter::Linear, &area);
                s.pop();
            }
            // Keeps the search box and window buttons readable on bright art.
            let ground = self.now.borrow().as_ref().map_or_else(
                || themes::current().ground(adw::StyleManager::default().is_dark()),
                |l| l.ground,
            );
            let shade = |a| gdk::RGBA::new(ground.red(), ground.green(), ground.blue(), a);
            s.append_linear_gradient(
                &graphene::Rect::new(0.0, 0.0, w, 120.0),
                &graphene::Point::new(0.0, 0.0),
                &graphene::Point::new(0.0, 120.0),
                &[gsk::ColorStop::new(0.0, shade(0.6)), gsk::ColorStop::new(1.0, shade(0.0))],
            );
        }
    }
}

glib::wrapper! {
    pub struct Backdrop(ObjectSubclass<imp::Backdrop>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Backdrop {
    pub fn new() -> Self {
        glib::Object::builder()
            .property("overflow", gtk::Overflow::Hidden)
            .property("accessible-role", gtk::AccessibleRole::Presentation)
            .build()
    }

    pub fn show(&self, art: &Art) {
        let me = self.imp();
        if let Some(running) = me.moving.take() {
            running.skip();
        }
        me.old.replace(me.now.replace(art.layer.clone()));
        me.mix.set(0.0);
        let step = {
            let weak = self.downgrade();
            adw::CallbackAnimationTarget::new(move |v| {
                if let Some(b) = weak.upgrade() {
                    b.imp().mix.set(v);
                    b.queue_draw();
                }
            })
        };
        let moving = adw::TimedAnimation::builder()
            .widget(self).value_from(0.0).value_to(1.0).duration(450)
            .easing(adw::Easing::EaseOutCubic).target(&step).build();
        moving.connect_done({
            let weak = self.downgrade();
            // Free the last game's art.
            move |_| {
                if let Some(b) = weak.upgrade() {
                    b.imp().old.take();
                }
            }
        });
        moving.play();
        me.moving.replace(Some(moving));
    }

    pub fn set_dim(&self, dim: f64) {
        if self.imp().dim.replace(dim) != dim {
            self.queue_draw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hue_follows_the_vivid_part() {
        // Mostly grey-blue, with a small bright red spot.
        let img = RgbaImage::from_fn(96, 32, |x, _| image::Rgba(if x < 12 { [240, 30, 30, 255] } else { [70, 74, 80, 255] }));
        let red = to_lab([0.94, 0.12, 0.12]);
        let hue = main_hue(&img).unwrap();
        assert!((hue - red[2].atan2(red[1])).abs() < 0.1, "{hue}");
        assert!(main_hue(&RgbaImage::from_pixel(96, 32, image::Rgba([90, 90, 90, 255]))).is_none());
    }

    #[test]
    fn accents_are_readable() {
        for step in 0..36 {
            for (dark, want) in [(true, 0.71..0.88), (false, 0.43..0.60)] {
                let hex = accent(step as f32 / 36.0 * std::f32::consts::TAU, dark);
                let rgb = [1, 3, 5].map(|i| f32::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.0);
                assert!(want.contains(&to_lab(rgb)[0]), "{hex}");
            }
        }
    }
}
