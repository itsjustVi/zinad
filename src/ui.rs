use crate::appid;
use crate::backdrop::{self, Art, Backdrop, load_image};
use crate::launch::Line;
use crate::onlinefix::{self, Fix};
use crate::options::{Cat, Gpu, Kind, OPTIONS, Opt, Plat, fold};
use crate::protondb::{self, Rating};
use crate::saves;
use crate::steam::{Changes, Game, Saved, Steam, StopError, is_native_tool, playing, tool_title};
use crate::themes::{self, Theme};
use crate::tiles::Tiles;
use adw::prelude::*;
use gtk::{Align, gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    En,
    Ar,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Filter {
    Popular,
    On,
    All,
    Cat(Cat),
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Live,
    Closed,
    Busy,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum OnlineStatus {
    Hidden,
    Loading,
    Available,
    Unavailable,
    Installed,
    Busy,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum OnlineBusy {
    Installing,
    Removing,
}

struct Row {
    opt: &'static Opt,
    hay: String,
    row: gtk::Box,
    switch: gtk::Switch,
    cmd: gtk::Label,
    note: gtk::Label,
    drop: Option<(gtk::DropDown, gtk::StringList)>,
    /// Values behind the drop-down entries.
    vals: RefCell<Vec<String>>,
}

/// The tile next to Fix.so. For Proton games it is not a launch option, see appid.rs.
struct AppIdTile {
    row: gtk::Box,
    switch: gtk::Switch,
    entry: gtk::Entry,
    about: gtk::Label,
    note: gtk::Label,
    hay: String,
}

struct Section {
    cat: Cat,
    root: gtk::Box,
}

/// One game's options before and after copying.
#[derive(Clone)]
struct Copied {
    id: u32,
    old: String,
    new: String,
}

/// The window that copies options to other games.
struct CopyDialog {
    dialog: adw::Dialog,
    /// Options that are on, with their value.
    picks: Vec<(&'static Opt, String, gtk::CheckButton)>,
    /// Index into the game list.
    games: Vec<(usize, adw::ActionRow, gtk::CheckButton)>,
    search: gtk::SearchEntry,
    all: gtk::Button,
    go: gtk::Button,
}

/// Widgets that are rebuilt when the language changes.
struct Ui {
    games: gtk::ListBox,
    game_info: Vec<gtk::Label>,
    game_names: Vec<String>,
    dot: gtk::Box,
    status: gtk::Label,
    banner: adw::Banner,
    toasts: adw::ToastOverlay,
    page: gtk::Box,
    list: gtk::Box,
    mark: gtk::DrawingArea,
    logo: gtk::Picture,
    logo_box: adw::Clamp,
    title: gtk::Label,
    badge: gtk::Label,
    play: gtk::Button,
    rating: gtk::Button,
    online: gtk::Button,
    online_label: gtk::Label,
    gem: gtk::Box,
    rating_text: gtk::Label,
    proton: gtk::Box,
    proton_drop: gtk::DropDown,
    proton_model: gtk::StringList,
    proton_about: gtk::Label,
    proton_restore: gtk::Button,
    proton_clear: gtk::Button,
    line: gtk::Label,
    entry: gtk::Entry,
    edit: gtk::Button,
    copy_to: gtk::Button,
    saved: gtk::Label,
    fix: gtk::Box,
    search: gtk::SearchEntry,
    chips: Vec<(Filter, gtk::ToggleButton)>,
    rows: Vec<Row>,
    app_id: AppIdTile,
    sections: Vec<Section>,
    empty: adw::StatusPage,
    scroll: gtk::ScrolledWindow,
}

pub struct App {
    window: adw::ApplicationWindow,
    split: adw::NavigationSplitView,
    backdrop: Backdrop,
    /// Holds the colour taken from the game's art.
    accent: gtk::CssProvider,
    steam: Steam,
    games: RefCell<Vec<Game>>,
    sel: Cell<usize>,
    lang: Cell<Lang>,
    filter: Cell<Filter>,
    status: Cell<Status>,
    covers: RefCell<HashMap<u32, gdk::Texture>>,
    missing: Vec<&'static str>,
    gpu: Option<Gpu>,
    scripts: RefCell<HashMap<String, Option<String>>>,
    /// Internal names of the installed Proton builds.
    tools: Vec<String>,
    /// The selected game, if it loads a fix.so that isn't there.
    no_fix: Cell<Option<u32>>,
    /// Games that use another App ID than their own.
    app_ids: RefCell<HashMap<u32, u32>>,
    /// The same games, as set in SLSsteam's FakeAppIds map.
    fake_ids: RefCell<HashMap<u32, u32>>,
    /// The last copy to other games, until it is saved.
    copied: RefCell<Vec<Copied>>,
    /// Ratings seen since the app opened.
    ratings: RefCell<HashMap<u32, Rating>>,
    /// Online Fix lookups seen since the app opened.
    online_fixes: RefCell<HashMap<u32, Option<Fix>>>,
    online_pending: RefCell<HashSet<u32>>,
    online_busy: Cell<Option<(u32, OnlineBusy)>>,
    /// The game to start once its options are stored.
    play_next: Cell<Option<u32>>,
    #[cfg(test)]
    started: RefCell<Vec<u32>>,
    /// Edits not yet stored by Steam.
    pending: RefCell<Changes>,
    timer: RefCell<Option<glib::SourceId>>,
    saving: Cell<bool>,
    /// Set while widgets are updated from code, so their signals are ignored.
    quiet: Cell<bool>,
    leaving: Cell<bool>,
    ui: RefCell<Option<Rc<Ui>>>,
}

fn background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    glib::spawn_future_local(async move {
        if let Ok(v) = gio::spawn_blocking(work).await {
            done(v);
        }
    });
}

fn installed(bin: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
}

fn detect_gpu() -> Option<Gpu> {
    let ids: Vec<String> = std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("device/vendor")).ok())
        .collect();
    let has = |v: &str| ids.iter().any(|i| i.trim() == v);
    if has("0x10de") {
        Some(Gpu::Nvidia)
    } else if has("0x1002") {
        Some(Gpu::Amd)
    } else {
        None
    }
}

fn lang_file() -> PathBuf {
    glib::user_config_dir().join("zinad/language")
}

pub fn saved_lang() -> Lang {
    let saved = std::fs::read_to_string(lang_file()).unwrap_or_default();
    match saved.trim() {
        "ar" => Lang::Ar,
        "en" => Lang::En,
        _ if glib::language_names().first().is_some_and(|l| l.starts_with("ar")) => Lang::Ar,
        _ => Lang::En,
    }
}

/// Short drop-down text for values that are unreadable as typed.
fn value_label(kind: &Kind, v: &str) -> String {
    match kind {
        Kind::Env("WINE_CPU_TOPOLOGY", _) => v.split(':').next().unwrap_or(v).to_owned(),
        Kind::Env("__GL_SHADER_DISK_CACHE_SIZE", _) => match v.parse::<u64>() {
            Ok(n) => format!("{} GB", n / 1_000_000_000),
            Err(_) => v.to_owned(),
        },
        _ => v.to_owned(),
    }
}

/// The value to offer first: the most sensible one, not simply the smallest.
fn default_value(vals: &[String]) -> usize {
    vals.iter().position(|v| v == "60" || v == "1920x1080").unwrap_or(0)
}

/// What a Proton build is good for, in plain words.
fn tool_about(tool: &str) -> (&'static str, &'static str) {
    let t = tool.to_lowercase();
    if t.contains("ge-proton") || t.contains("proton-ge") {
        ("Made by the community. Adds video fixes, Wayland, and newer DLSS and FSR.",
         "من صنع المجتمع. يضيف إصلاحات للفيديو ودعم Wayland وإصدارات أحدث من DLSS و FSR.")
    } else if t.contains("cachyos") {
        ("Like GE, tuned for speed by the CachyOS team.",
         "يشبه GE، مع تحسينات للسرعة من فريق CachyOS.")
    } else if t.contains("wineland") {
        ("A community build focused on Wayland.", "إصدار من المجتمع يركز على Wayland.")
    } else if t == "proton_experimental" {
        ("Valve's newest fixes. A good first choice.", "أحدث إصلاحات Valve. خيار أول جيد.")
    } else if t == "proton_hotfix" {
        ("Valve's quick fixes for newly broken games.", "إصلاحات سريعة من Valve للألعاب التي تعطلت حديثًا.")
    } else if t.starts_with("proton_") {
        ("Valve's stable version.", "إصدار ثابت من Valve.")
    } else {
        ("A custom version installed on this PC.", "إصدار مخصص مثبت على جهازك.")
    }
}

fn no_hyphens() -> gtk::pango::AttrList {
    let list = gtk::pango::AttrList::new();
    list.insert(gtk::pango::AttrInt::new_insert_hyphens(false));
    list
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).css_classes(classes.to_vec()).build()
}

/// The Z of the app icon, in the colour of the game.
fn mark() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(20).content_height(20).valign(Align::Center).css_classes(["mark"]).build();
    area.set_draw_func(|area, cr, _, _| {
        let c = area.color();
        cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into());
        // The path of data/io.github.zinad.Zinad.svg, moved to the corner.
        cr.scale(0.31, 0.31);
        cr.translate(-32.0, -32.0);
        cr.set_line_width(15.0);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.move_to(40.0, 40.0);
        cr.line_to(88.0, 40.0);
        cr.curve_to(83.0, 64.0, 61.0, 62.0, 40.0, 88.0);
        cr.line_to(88.0, 88.0);
        let _ = cr.stroke();
    });
    area
}

/// Play the entrance of a widget again.
fn enter(w: &impl IsA<gtk::Widget>) {
    let (old, new) = if w.has_css_class("enter-a") { ("enter-a", "enter-b") } else { ("enter-b", "enter-a") };
    w.remove_css_class(old);
    w.add_css_class(new);
}

/// A click anywhere on the tile flips its switch.
fn flip_on_click(tile: &gtk::Box, switch: &gtk::Switch) {
    let click = gtk::GestureClick::new();
    click.connect_released({
        let switch = switch.clone();
        move |g, _, x, y| {
            let hit = g.widget().and_then(|w| w.pick(x, y, gtk::PickFlags::DEFAULT));
            let own = hit.is_none_or(|w| {
                w == switch || w.is_ancestor(&switch)
                    || w.ancestor(gtk::DropDown::static_type()).is_some()
                    || w.ancestor(gtk::Entry::static_type()).is_some()
            });
            if !own && switch.is_sensitive() {
                switch.set_active(!switch.is_active());
            }
        }
    });
    tile.add_controller(click);
}

/// Kick the tile back, like a trigger.
fn fire(tile: &gtk::Box) {
    tile.add_css_class("fired");
    let tile = tile.clone();
    glib::timeout_add_local_once(Duration::from_millis(450), move || tile.remove_css_class("fired"));
}

/// Quiet the part of the command that is always the same.
fn command_look(text: &str) -> gtk::pango::AttrList {
    let list = no_hyphens();
    if let Some(at) = text.find(crate::launch::COMMAND) {
        let mut dim = gtk::pango::AttrInt::new_foreground_alpha(u16::MAX / 2);
        dim.set_start_index(at as u32);
        dim.set_end_index((at + crate::launch::COMMAND.len()) as u32);
        list.insert(dim);
    }
    list
}

impl App {
    pub fn start(gtk_app: &adw::Application, steam: Steam, lang: Lang) -> Rc<App> {
        let split = adw::NavigationSplitView::builder()
            .min_sidebar_width(250.0)
            .max_sidebar_width(320.0)
            .sidebar_width_fraction(0.3)
            .build();
        let window = adw::ApplicationWindow::builder()
            .application(gtk_app)
            .title("Zinad")
            .default_width(1120)
            .default_height(780)
            .width_request(360)
            .height_request(400)
            .build();
        let backdrop = Backdrop::new();
        let layers = gtk::Overlay::builder().child(&backdrop).build();
        layers.add_overlay(&split);
        layers.set_measure_overlay(&split, true);
        window.set_content(Some(&layers));
        let accent = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &WidgetExt::display(&window), &accent, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            720.0,
            adw::LengthUnit::Sp,
        ));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        narrow.connect_apply({
            let split = split.clone();
            move |_| split.add_css_class("narrow")
        });
        narrow.connect_unapply({
            let split = split.clone();
            move |_| split.remove_css_class("narrow")
        });
        window.add_breakpoint(narrow);

        let mut missing: Vec<&str> = OPTIONS.iter().filter_map(|o| o.needs).collect();
        missing.sort();
        missing.dedup();
        missing.retain(|b| !installed(b));

        let app = Rc::new(App {
            window,
            split,
            backdrop,
            accent,
            games: RefCell::new(steam.games()),
            tools: steam.tools(),
            steam,
            sel: Cell::new(0),
            lang: Cell::new(lang),
            filter: Cell::new(Filter::Popular),
            status: Cell::new(Status::Closed),
            covers: Default::default(),
            missing,
            gpu: detect_gpu(),
            scripts: Default::default(),
            no_fix: Default::default(),
            app_ids: Default::default(),
            fake_ids: Default::default(),
            copied: Default::default(),
            ratings: Default::default(),
            online_fixes: Default::default(),
            online_pending: Default::default(),
            online_busy: Cell::new(None),
            play_next: Default::default(),
            #[cfg(test)]
            started: Default::default(),
            pending: Default::default(),
            timer: Default::default(),
            saving: Cell::new(false),
            quiet: Cell::new(false),
            leaving: Cell::new(false),
            ui: RefCell::new(None),
        });
        app.build();
        adw::StyleManager::default().connect_dark_notify({
            let app = Rc::downgrade(&app);
            move |_| {
                if let Some(app) = app.upgrade() {
                    app.show_art();
                }
            }
        });

        app.window.connect_close_request({
            let app = app.clone();
            move |_| app.closing()
        });
        // Pick up edits made in Steam while we were in the background.
        app.window.connect_is_active_notify({
            let app = app.clone();
            move |w| {
                if w.is_active() {
                    app.sync();
                }
            }
        });
        let find = gio::SimpleAction::new("find", None);
        find.connect_activate({
            let app = app.clone();
            move |_, _| {
                app.ui().search.grab_focus();
            }
        });
        app.window.add_action(&find);
        gtk_app.set_accels_for_action("win.find", &["<Control>f"]);
        gtk_app.set_accels_for_action("window.close", &["<Control>q", "<Control>w"]);
        app.window.present();
        background(
            {
                let steam = app.steam.clone();
                move || steam.refresh_fixes()
            },
            // The older copies still work, so this is not worth a message.
            |r| r.unwrap_or_else(|e| eprintln!("zinad: fix.so was not updated: {e}")),
        );
        app.sync();
        app.load_covers();
        app
    }

    fn ui(&self) -> Rc<Ui> {
        self.ui.borrow().clone().expect("built in start()")
    }

    fn t<'a>(&self, en: &'a str, ar: &'a str) -> &'a str {
        if self.lang.get() == Lang::Ar { ar } else { en }
    }

    // ── Building ─────────────────────────────────────────────────────────

    fn build(self: &Rc<Self>) {
        let rtl = self.lang.get() == Lang::Ar;
        gtk::Widget::set_default_direction(if rtl { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr });

        // Sidebar
        let head = adw::HeaderBar::builder().show_title(false).build();
        let name = self.t("Zinad", "زناد");
        self.window.set_title(Some(name));
        let brand = gtk::Box::builder().spacing(8).build();
        let mark = mark();
        brand.append(&mark);
        brand.append(&label(name, &["brand"]));
        head.pack_start(&brand);
        let lang = gtk::Button::builder()
            .css_classes(["flat", "quiet"]).valign(Align::Center)
            .label(self.t("العربية", "English"))
            .tooltip_text(self.t("Switch to Arabic", "التبديل إلى الإنجليزية"))
            .build();
        lang.connect_clicked({
            let app = self.clone();
            move |_| app.switch_language()
        });
        head.pack_end(&lang);

        let game_search = gtk::SearchEntry::builder()
            .placeholder_text(self.t("Search games", "ابحث عن لعبة"))
            .margin_start(12).margin_end(12).margin_top(4).margin_bottom(8)
            .build();
        let games = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
        games.set_placeholder(Some(&label(self.t("No games found", "لا توجد ألعاب"), &["dim-label"])));
        let mut game_info = Vec::new();
        let mut game_names = Vec::new();
        for g in self.games.borrow().iter() {
            let cover = gtk::Picture::builder()
                .content_fit(gtk::ContentFit::Cover)
                .width_request(34).height_request(50)
                .overflow(gtk::Overflow::Hidden)
                .halign(Align::Start).valign(Align::Center)
                .css_classes(["cover"])
                .build();
            cover.set_paintable(self.covers.borrow().get(&g.id));
            let name = label(&g.name, &["name"]);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let info = label("", &["dim-label", "caption"]);
            let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
            texts.set_valign(Align::Center);
            texts.append(&name);
            texts.append(&info);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            line.append(&cover);
            line.append(&texts);
            let row = gtk::ListBoxRow::builder().child(&line).css_classes(["game"]).build();
            games.append(&row);
            game_info.push(info);
            game_names.push(fold(&g.name));
        }
        let game_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&games).build();

        let dot = gtk::Box::builder().css_classes(["dot"]).valign(Align::Center).build();
        let status = label("", &[]);
        status.set_wrap(true);
        let status_bar = gtk::Box::builder().spacing(10).build();
        status_bar.append(&dot);
        status_bar.append(&status);
        let foot = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical).spacing(6).css_classes(["foot"]).build();
        foot.append(&status_bar);
        let credit = label(self.t("Made By Vi", "من صنع Vi"), &["credit"]);
        credit.set_hexpand(true);
        let last = gtk::Box::builder().spacing(8).build();
        last.append(&credit);
        last.append(&self.build_themes());
        foot.append(&last);

        let side = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side.append(&game_search);
        side.append(&game_scroll);
        let side_view = adw::ToolbarView::builder().content(&side).build();
        side_view.add_top_bar(&head);
        side_view.add_bottom_bar(&foot);

        // Game header
        let logo = gtk::Picture::new();
        let logo_box = adw::Clamp::builder().halign(Align::Start).child(&logo).visible(false).build();
        let title = label("", &["game-title"]);
        title.set_wrap(true);
        let badge = label("", &["badge"]);

        // Proton version
        let proton_model = gtk::StringList::new(&[]);
        let proton_drop = gtk::DropDown::builder()
            .model(&proton_model).valign(Align::Center).css_classes(["glass"]).build();
        proton_drop.set_direction(gtk::TextDirection::Ltr);
        proton_drop.update_property(&[gtk::accessible::Property::Label(self.t("Proton version", "إصدار Proton"))]);
        proton_drop.connect_selected_notify({
            let app = self.clone();
            move |_| {
                if !app.quiet.get() {
                    // The list is rebuilt below; let the drop-down finish first.
                    let app = app.clone();
                    glib::idle_add_local_once(move || app.proton_picked());
                }
            }
        });
        let proton_about = label("", &["about"]);
        proton_about.set_wrap(true);
        let proton_restore = gtk::Button::builder()
            .label(self.t("Restore saves…", "استرجاع الحفظ…")).css_classes(["flat", "quiet"])
            .build();
        proton_restore.connect_clicked({
            let app = self.clone();
            move |_| app.ask_restore()
        });
        let proton_clear = gtk::Button::builder().label(self.t("Clear old saves", "حذف الحفظ القديم"))
            .css_classes(["flat", "quiet"]).build();
        proton_clear.connect_clicked({
            let app = self.clone();
            move |_| app.ask_clear()
        });
        let proton_buttons = adw::WrapBox::builder().child_spacing(4).line_spacing(4).build();
        proton_buttons.append(&proton_restore);
        proton_buttons.append(&proton_clear);
        // Clearing is offered whenever restoring is. Without either, leave no gap.
        proton_clear.bind_property("visible", &proton_buttons, "visible").sync_create().build();
        let proton = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        proton.append(&proton_about);
        proton.bind_property("visible", &proton_drop, "visible").sync_create().build();

        // Play
        let play_face = gtk::Box::builder().spacing(8).build();
        play_face.append(&gtk::Image::from_icon_name("media-playback-start-symbolic"));
        play_face.append(&gtk::Label::new(Some(self.t("Play", "العب"))));
        let play = gtk::Button::builder()
            .child(&play_face).css_classes(["play"]).valign(Align::Center)
            .tooltip_text(self.t("Save the options and start the game", "حفظ الخيارات وتشغيل اللعبة")).build();
        play.connect_clicked({
            let app = self.clone();
            move |_| app.play()
        });

        // ProtonDB rating
        let gem = gtk::Box::builder().css_classes(["gem"]).valign(Align::Center).build();
        let rating_text = gtk::Label::new(None);
        let rating_face = gtk::Box::builder().spacing(9).build();
        rating_face.append(&gem);
        rating_face.append(&rating_text);
        rating_face.append(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        let rating = gtk::Button::builder().child(&rating_face).css_classes(["rating"]).valign(Align::Center).build();
        rating.connect_clicked({
            let app = self.clone();
            move |_| app.open_protondb()
        });

        // Online Fix
        let online_label = gtk::Label::new(None);
        let online_face = gtk::Box::builder().spacing(7).build();
        if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_static(
            include_bytes!("../data/online-fix.png"),
        )) {
            let icon = gtk::Image::from_paintable(Some(&texture));
            icon.set_pixel_size(17);
            online_face.append(&icon);
        }
        online_face.append(&online_label);
        let online = gtk::Button::builder()
            .child(&online_face).css_classes(["online"]).valign(Align::Center).visible(false).build();
        online.connect_clicked({
            let app = self.clone();
            move |_| app.online_fix_clicked()
        });

        let actions = adw::WrapBox::builder().child_spacing(8).line_spacing(8).build();
        actions.append(&play);
        actions.append(&rating);
        actions.append(&online);
        actions.append(&proton_drop);
        actions.append(&proton_buttons);

        // Command line
        let command = label("", &["cmdline"]);
        command.set_direction(gtk::TextDirection::Ltr);
        command.set_wrap(true);
        command.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        command.set_attributes(Some(&no_hyphens()));
        command.set_hexpand(true);
        let entry = gtk::Entry::builder().hexpand(true).visible(false).css_classes(["cmd"]).build();
        entry.set_direction(gtk::TextDirection::Ltr);
        entry.update_property(&[gtk::accessible::Property::Label(self.t("Launch options", "خيارات التشغيل"))]);
        entry.connect_activate({
            let app = self.clone();
            move |_| app.finish_edit(true)
        });
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed({
            let app = self.clone();
            move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    app.finish_edit(false);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        });
        entry.add_controller(keys);
        let edit = gtk::Button::builder().css_classes(["flat"]).valign(Align::Center).build();
        edit.connect_clicked({
            let app = self.clone();
            move |_| {
                if app.ui().entry.get_visible() { app.finish_edit(true) } else { app.begin_edit() }
            }
        });
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic").css_classes(["flat"]).valign(Align::Center)
            .tooltip_text(self.t("Copy", "نسخ")).build();
        copy.connect_clicked({
            let app = self.clone();
            move |b| {
                b.clipboard().set_text(&app.current());
                app.toast(app.t("Copied", "تم النسخ"));
            }
        });
        let clear = gtk::Button::builder()
            .icon_name("user-trash-symbolic").css_classes(["flat"]).valign(Align::Center)
            .tooltip_text(self.t("Remove all options", "حذف كل الخيارات")).build();
        clear.connect_clicked({
            let app = self.clone();
            move |_| app.clear()
        });
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.append(&command);
        line.append(&entry);
        line.append(&edit);
        line.append(&copy);
        line.append(&clear);
        let copy_to = gtk::Button::builder()
            .label(self.t("Copy to other games…", "نسخ إلى ألعاب أخرى…")).halign(Align::Start)
            .css_classes(["flat", "quiet", "pull"]).build();
        copy_to.connect_clicked({
            let app = self.clone();
            move |_| {
                app.ask_copy();
            }
        });
        let caption = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let cap = label(self.t("Launch options", "خيارات التشغيل"), &["heading"]);
        cap.set_hexpand(true);
        let saved = label("", &["dim-label", "caption"]);
        caption.append(&cap);
        caption.append(&saved);
        let fix = gtk::Box::builder().spacing(12).css_classes(["fix"]).build();
        let fix_text = label(
            self.t("%command% is missing, so these options do nothing.", "كلمة %command% ناقصة، لذلك هذه الخيارات لا تعمل."),
            &[],
        );
        fix_text.set_wrap(true);
        fix_text.set_hexpand(true);
        let fix_button = gtk::Button::builder().label(self.t("Fix it", "إصلاح")).valign(Align::Center).build();
        fix_button.connect_clicked({
            let app = self.clone();
            move |_| app.edited(Line::parse(&app.current()).to_string(), 0)
        });
        fix.append(&fix_text);
        fix.append(&fix_button);
        let panel = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["panel"]).build();
        panel.append(&caption);
        panel.append(&line);
        panel.append(&fix);
        panel.append(&copy_to);

        // Filters
        let wrap = adw::WrapBox::builder().child_spacing(5).line_spacing(6).build();
        let mut chips: Vec<(Filter, gtk::ToggleButton)> = Vec::new();
        let filters = [Filter::Popular, Filter::On, Filter::All].into_iter().chain(Cat::ALL.map(Filter::Cat));
        for f in filters {
            let chip = gtk::ToggleButton::builder()
                .css_classes(["chip", "flat"]).active(f == self.filter.get()).build();
            chip.set_group(chips.first().map(|c| &c.1));
            chip.connect_toggled({
                let app = self.clone();
                move |b| {
                    if b.is_active() && !app.quiet.get() {
                        app.filter.set(f);
                        app.quietly(|| app.ui().search.set_text(""));
                        app.show_rows();
                        enter(&app.ui().list);
                    }
                }
            });
            wrap.append(&chip);
            chips.push((f, chip));
        }

        // Options
        let list = gtk::Box::new(gtk::Orientation::Vertical, 26);
        let mut rows = Vec::new();
        let mut sections = Vec::new();
        let app_id = self.build_app_id();
        for cat in Cat::ALL {
            let (en, ar) = cat.name();
            let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
            root.append(&label(self.t(en, ar), &["section"]));
            let group = gtk::Box::builder().css_classes(["opts"]).layout_manager(&Tiles::new()).build();
            for opt in OPTIONS.iter().filter(|o| o.cat == cat) {
                let row = self.build_row(opt, rows.len());
                group.append(&row.row);
                rows.push(row);
            }
            if cat == Cat::FixSo {
                group.append(&app_id.row);
            }
            root.append(&group);
            list.append(&root);
            sections.push(Section { cat, root });
        }
        let empty = adw::StatusPage::builder().vexpand(true).visible(false).build();

        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical).spacing(20)
            // Room for the art above the name.
            .margin_start(20).margin_end(20).margin_top(86).margin_bottom(32)
            .build();
        let about_game = gtk::Box::new(gtk::Orientation::Vertical, 14);
        for w in [logo_box.upcast_ref::<gtk::Widget>(), title.upcast_ref(), badge.upcast_ref(), actions.upcast_ref(), proton.upcast_ref()] {
            about_game.append(w);
        }
        page.append(&about_game);
        page.append(&panel);
        page.append(&wrap);
        page.append(&list);
        page.append(&empty);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never).vexpand(true)
            .child(&adw::Clamp::builder().maximum_size(980).tightening_threshold(980).child(&page).build())
            .build();
        // Scrolled-up options pass over the art, so it steps back for them.
        scroll.vadjustment().connect_value_changed({
            let backdrop = self.backdrop.clone();
            move |v| backdrop.set_dim((v.value() / 260.0).clamp(0.0, 1.0))
        });

        let search = gtk::SearchEntry::builder()
            .placeholder_text(self.t("Search all options: fps, hdr, stutter…", "ابحث في كل الخيارات: فريمات، تقطيع، hdr…"))
            .hexpand(true).build();
        search.set_search_delay(60);
        search.connect_search_changed({
            let app = self.clone();
            move |_| {
                if !app.quiet.get() {
                    app.show_rows();
                }
            }
        });
        let content_head = adw::HeaderBar::builder()
            .title_widget(&adw::Clamp::builder().maximum_size(520).child(&search).hexpand(true).build())
            .build();
        let banner = adw::Banner::builder()
            .title(self.t(
                "Steam is open, so changes can't be saved yet.",
                "برنامج Steam مفتوح، لذلك لا يمكن حفظ التغييرات الآن.",
            ))
            .button_label(self.t("Restart Steam and save", "إعادة تشغيل Steam والحفظ"))
            .build();
        banner.connect_button_clicked({
            let app = self.clone();
            move |_| app.ask_restart(false)
        });
        let content_view = adw::ToolbarView::builder().content(&scroll).build();
        content_view.add_top_bar(&content_head);
        content_view.add_top_bar(&banner);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&content_view));

        *self.ui.borrow_mut() = Some(Rc::new(Ui {
            games: games.clone(), game_info, game_names, dot, status, banner, toasts: toasts.clone(),
            mark, page, list, logo, logo_box, title, badge, play, rating, online, online_label, gem, rating_text, proton, proton_drop, proton_model, proton_about,
            proton_restore, proton_clear, line: command, entry, edit, copy_to, saved, fix, search, chips, rows, app_id,
            sections, empty, scroll,
        }));

        let list_page = adw::NavigationPage::new(&side_view, name);
        list_page.add_css_class("list-page");
        self.split.set_sidebar(Some(&list_page));
        let game_page = adw::NavigationPage::new(&toasts, self.t("Options", "الخيارات"));
        game_page.add_css_class("game-page");
        self.split.set_content(Some(&game_page));

        games.select_row(games.row_at_index(self.sel.get() as i32).as_ref());
        games.connect_row_selected({
            let app = self.clone();
            move |_, r| {
                if let Some(r) = r {
                    app.select(r.index() as usize);
                }
            }
        });
        games.connect_row_activated({
            let app = self.clone();
            move |_, _| app.split.set_show_content(true)
        });
        game_search.connect_search_changed({
            let app = self.clone();
            move |e| {
                let q = fold(e.text().trim());
                let ui = app.ui();
                for (i, name) in ui.game_names.iter().enumerate() {
                    if let Some(r) = ui.games.row_at_index(i as i32) {
                        r.set_visible(name.contains(&q));
                    }
                }
            }
        });
        self.show_status(self.status.get());
        self.select(self.sel.get());
    }

    fn build_row(self: &Rc<Self>, opt: &'static Opt, index: usize) -> Row {
        let vals: Vec<String> = opt.kind.choices().iter().map(|v| v.to_string()).collect();
        let cmd = label(&opt.kind.show(&vals[0]), &["cmd"]);
        cmd.set_wrap(true);
        cmd.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        // A hyphen added at a line break would look like part of the command.
        cmd.set_attributes(Some(&no_hyphens()));
        cmd.set_hexpand(true);
        let about = label(self.t(opt.en, opt.ar), &["about"]);
        about.set_wrap(true);
        let note = label("", &["note"]);
        note.set_wrap(true);

        let switch = gtk::Switch::builder().valign(Align::Center).build();
        switch.update_relation(&[
            gtk::accessible::Relation::LabelledBy(&[cmd.upcast_ref()]),
            gtk::accessible::Relation::DescribedBy(&[about.upcast_ref()]),
        ]);
        switch.connect_active_notify({
            let app = self.clone();
            move |s| {
                if !app.quiet.get() {
                    app.toggle(index, s.is_active());
                }
            }
        });
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        top.append(&cmd);
        if let Some(gpu) = opt.gpu {
            let tag = label(if gpu == Gpu::Nvidia { "NVIDIA" } else { "AMD / Mesa" }, &["tag"]);
            tag.set_valign(Align::Center);
            top.append(&tag);
        }
        top.append(&switch);
        let tile = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["tile"]).build();
        tile.append(&top);
        tile.append(&about);
        tile.append(&note);
        let drop = (vals.len() > 1).then(|| {
            let names: Vec<String> = vals.iter().map(|v| value_label(&opt.kind, v)).collect();
            let model = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
            let d = gtk::DropDown::builder().model(&model).halign(Align::Start).build();
            d.set_direction(gtk::TextDirection::Ltr);
            d.connect_selected_notify({
                let app = self.clone();
                move |_| {
                    if !app.quiet.get() {
                        app.value_picked(index);
                    }
                }
            });
            tile.append(&d);
            (d, model)
        });
        flip_on_click(&tile, &switch);
        Row { opt, hay: opt.haystack(), row: tile, switch, cmd, note, drop, vals: RefCell::new(vals) }
    }

    /// The button that opens the list of themes.
    fn build_themes(self: &Rc<Self>) -> gtk::MenuButton {
        let face = gtk::Box::builder().spacing(8).build();
        face.append(&gtk::Box::builder().css_classes(["swatch"]).valign(Align::Center).build());
        face.append(&gtk::Label::new(Some(self.t("Theme", "المظهر"))));
        let grid = gtk::Grid::builder().row_spacing(4).column_spacing(4).build();
        let pop = gtk::Popover::builder().child(&grid).css_classes(["themes"]).build();
        let open = gtk::MenuButton::builder()
            .child(&face).popover(&pop).direction(gtk::ArrowType::Up).css_classes(["flat", "theme-button"]).build();
        let mut first: Option<gtk::ToggleButton> = None;
        for (i, theme) in Theme::ALL.into_iter().enumerate() {
            let (en, ar) = theme.name();
            let picture = gtk::Picture::builder()
                .width_request(150).height_request(88).overflow(gtk::Overflow::Hidden)
                .css_classes(["preview"]).build();
            let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
            body.append(&picture);
            body.append(&gtk::Label::builder().label(self.t(en, ar)).css_classes(["name"]).build());
            let (en, ar) = theme.about();
            let card = gtk::ToggleButton::builder()
                .child(&body).tooltip_text(self.t(en, ar)).active(theme == themes::current())
                .css_classes(["flat", "theme-card"]).build();
            card.set_group(first.as_ref());
            first.get_or_insert_with(|| card.clone());
            card.connect_toggled({
                let app = self.clone();
                move |b| {
                    if b.is_active() && theme != themes::current() {
                        themes::pick(theme);
                        app.show_art();
                    }
                }
            });
            grid.attach(&card, i as i32 % 2, i as i32 / 2, 1, 1);
            // Drawn when the list is first opened, so the app starts as fast as before.
            pop.connect_show(move |_| {
                if picture.paintable().is_none() {
                    let picture = picture.clone();
                    background(move || themes::preview(theme), move |t| picture.set_paintable(t.as_ref()));
                }
            });
        }
        open
    }

    fn build_app_id(self: &Rc<Self>) -> AppIdTile {
        let name = label("App ID", &["cmd"]);
        name.set_hexpand(true);
        let about = label("", &["about"]);
        about.set_wrap(true);
        let note = label("", &["note"]);
        note.set_wrap(true);
        let switch = gtk::Switch::builder().valign(Align::Center).build();
        switch.update_relation(&[
            gtk::accessible::Relation::LabelledBy(&[name.upcast_ref()]),
            gtk::accessible::Relation::DescribedBy(&[about.upcast_ref()]),
        ]);
        switch.connect_active_notify({
            let app = self.clone();
            move |s| {
                if !app.quiet.get() {
                    app.toggle_app_id(s.is_active());
                }
            }
        });
        let entry = gtk::Entry::builder()
            .text(appid::DEFAULT.to_string()).input_purpose(gtk::InputPurpose::Digits)
            .max_length(10).width_chars(10).max_width_chars(10)
            .halign(Align::Start).css_classes(["number"]).build();
        entry.set_direction(gtk::TextDirection::Ltr);
        entry.update_property(&[gtk::accessible::Property::Label(self.t("App ID to use", "رقم App ID المستخدم"))]);
        entry.connect_changed({
            let app = self.clone();
            move |_| {
                if !app.quiet.get() {
                    app.app_id_typed(700);
                }
            }
        });
        entry.connect_activate({
            let app = self.clone();
            move |_| app.app_id_typed(0)
        });
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        top.append(&name);
        top.append(&switch);
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["tile"]).build();
        row.append(&top);
        row.append(&about);
        row.append(&note);
        row.append(&entry);
        flip_on_click(&row, &switch);
        let hay = fold("App ID appid gameid game id SteamAppId steam_appid 480 spacewar test Fix.so رقم اللعبة ايدي معرف تجربة اختبار");
        AppIdTile { row, switch, entry, about, note, hay }
    }

    fn load_covers(self: &Rc<Self>) {
        for (i, g) in self.games.borrow().iter().enumerate() {
            let Some(path) = g.cover.clone() else { continue };
            let (app, id) = (self.clone(), g.id);
            background(move || load_image(path, 102, 153), move |t| {
                let Some(t) = t else { return };
                if let Some(pic) = app.ui().games.row_at_index(i as i32)
                    .and_then(|r| r.child()?.first_child()?.downcast::<gtk::Picture>().ok())
                {
                    pic.set_paintable(Some(&t));
                }
                app.covers.borrow_mut().insert(id, t);
            });
        }
    }

    fn switch_language(self: &Rc<Self>) {
        let (lang, code) = if self.lang.get() == Lang::En { (Lang::Ar, "ar") } else { (Lang::En, "en") };
        self.lang.set(lang);
        let file = lang_file();
        let _ = std::fs::create_dir_all(file.parent().unwrap()).and_then(|()| std::fs::write(file, code));
        // Rebuild after the click has finished with the button we replace.
        let app = self.clone();
        glib::idle_add_local_once(move || app.build());
    }

    // ── Showing state ────────────────────────────────────────────────────

    fn quietly(&self, f: impl FnOnce()) {
        let was = self.quiet.replace(true);
        f();
        self.quiet.set(was);
    }

    fn current(&self) -> String {
        self.games.borrow().get(self.sel.get()).map(|g| g.options.clone()).unwrap_or_default()
    }

    fn select(self: &Rc<Self>, index: usize) {
        self.sel.set(index);
        let ui = self.ui();
        let Some(g) = self.games.borrow().get(index).cloned() else {
            return;
        };
        ui.title.set_text(&g.name);
        ui.saved.set_text("");
        self.finish_edit(false);
        self.show_art();
        self.find_rating();
        // Start from the defaults instead of values picked for another game.
        self.quietly(|| {
            for r in &ui.rows {
                if let Some((d, _)) = &r.drop {
                    d.set_selected(default_value(&r.vals.borrow()) as u32);
                }
            }
        });
        self.quietly(|| ui.app_id.entry.set_text(&appid::DEFAULT.to_string()));
        self.refresh();
        if ui.chips.iter().any(|(_, c)| c.is_active() && !c.get_visible()) {
            ui.chips[0].1.set_active(true);
        }
        self.show_rows();
        ui.scroll.vadjustment().set_value(0.0);
        enter(&ui.page);
        self.check_fix();
        self.update_online_display();
    }

    fn show_rating(&self, r: Option<Rating>) {
        let ui = self.ui();
        let (class, en, ar) = r.map_or(("", "ProtonDB", "ProtonDB"), |r| r.tier.look());
        ui.gem.set_css_classes(&["gem", class]);
        ui.rating_text.set_text(&if r.is_some() {
            format!("{} · ProtonDB", self.t(en, ar))
        } else {
            en.to_owned()
        });
        let link = self.t("See the best settings other players found", "شاهد أفضل الإعدادات من لاعبين آخرين");
        ui.rating.set_tooltip_text(Some(&match (r.map_or(0, |r| r.reports), self.lang.get()) {
            (0, _) => link.to_owned(),
            (n, Lang::En) => format!("{link}\nReports: {n}"),
            (n, Lang::Ar) => format!("{link}\nعدد التقارير: {n}"),
        }));
    }

    /// Show what players on ProtonDB say about the selected game.
    fn find_rating(self: &Rc<Self>) {
        let Some(id) = self.games.borrow().get(self.sel.get()).map(|g| g.id) else { return };
        let known = self.ratings.borrow().get(&id).copied().or_else(|| protondb::remembered(id));
        self.show_rating(known);
        if let Some(r) = known {
            self.ratings.borrow_mut().insert(id, r);
            return;
        }
        let here = move |app: &App| app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id);
        let app = self.clone();
        // Only ask about a game someone stops at, not each one passed on the way.
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if !here(&app) {
                return;
            }
            background(move || protondb::ask(id), move |r| {
                let Some(r) = r else { return };
                app.ratings.borrow_mut().insert(id, r);
                if here(&app) {
                    app.show_rating(Some(r));
                }
            });
        });
    }

    fn open_protondb(self: &Rc<Self>) {
        let Some(id) = self.games.borrow().get(self.sel.get()).map(|g| g.id) else { return };
        let app = self.clone();
        gtk::UriLauncher::new(&protondb::page(id)).launch(Some(&self.window), gio::Cancellable::NONE, move |r| {
            if r.is_err() {
                app.toast(app.t("Couldn't open your browser.", "تعذّر فتح المتصفح."));
            }
        });
    }

    /// Show the Online Fix button for the selected game.
    fn show_online(&self, status: OnlineStatus) {
        let ui = self.ui();
        let label = match status {
            OnlineStatus::Hidden => "",
            OnlineStatus::Loading => self.t("Checking Online Fix…", "جارٍ البحث عن إصلاح الأونلاين…"),
            OnlineStatus::Available => self.t("Install Online Fix", "تثبيت إصلاح الأونلاين"),
            OnlineStatus::Unavailable => self.t("Online Fix unavailable", "إصلاح الأونلاين غير متوفر"),
            OnlineStatus::Installed => self.t("Remove Online Fix", "إزالة إصلاح الأونلاين"),
            OnlineStatus::Busy => match self.online_busy.get().map(|(_, b)| b) {
                Some(OnlineBusy::Installing) => self.t("Installing Online Fix…", "جارٍ تثبيت إصلاح الأونلاين…"),
                Some(OnlineBusy::Removing) => self.t("Removing Online Fix…", "جارٍ إزالة إصلاح الأونلاين…"),
                None => self.t("Please wait…", "يرجى الانتظار…"),
            },
        };
        ui.online_label.set_label(label);
        ui.online.update_property(&[gtk::accessible::Property::Label(label)]);
        ui.online.set_visible(status != OnlineStatus::Hidden);
        ui.online.set_sensitive(matches!(status, OnlineStatus::Available | OnlineStatus::Installed));
        if status == OnlineStatus::Installed {
            ui.online.add_css_class("installed");
        } else {
            ui.online.remove_css_class("installed");
        }
        let tip = match status {
            OnlineStatus::Hidden => "",
            OnlineStatus::Loading => self.t("Checking online-fix.me…", "جارٍ البحث في online-fix.me…"),
            OnlineStatus::Available => self.t(
                "Download the multiplayer fix from online-fix.me. Adds WINEDLLOVERRIDES=\"winmm=n,b\" to the launch options.",
                "تنزيل إصلاح اللعب الجماعي من online-fix.me. يضيف WINEDLLOVERRIDES=\"winmm=n,b\" إلى خيارات التشغيل.",
            ),
            OnlineStatus::Unavailable => self.t(
                "online-fix.me has no fix for this game.",
                "لا يوجد إصلاح لهذه اللعبة على online-fix.me.",
            ),
            OnlineStatus::Installed => self.t(
                "Remove the Online Fix and its launch option, putting the game's files back.",
                "إزالة إصلاح الأونلاين وخيار التشغيل الخاص به، وإعادة ملفات اللعبة.",
            ),
            OnlineStatus::Busy => self.t("Please wait…", "يرجى الانتظار…"),
        };
        ui.online.set_tooltip_text((status != OnlineStatus::Hidden).then_some(tip));
    }

    /// Bring the Online Fix button in line with the selected game.
    fn update_online_display(self: &Rc<Self>) {
        let Some(g) = self.games.borrow().get(self.sel.get()).cloned() else { return };
        if g.tool.is_none() {
            return self.show_online(OnlineStatus::Hidden);
        }
        if self.online_busy.get().is_some_and(|(id, _)| id == g.id) {
            return self.show_online(OnlineStatus::Busy);
        }
        if onlinefix::installed(g.id) {
            return self.show_online(OnlineStatus::Installed);
        }
        let known = self.online_fixes.borrow().get(&g.id).cloned();
        match known {
            Some(Some(_)) => self.show_online(OnlineStatus::Available),
            Some(None) => self.show_online(OnlineStatus::Unavailable),
            None => {
                self.show_online(OnlineStatus::Loading);
                self.start_online_lookup(g.id, g.name);
            }
        }
    }

    fn start_online_lookup(self: &Rc<Self>, id: u32, name: String) {
        if !self.online_pending.borrow_mut().insert(id) {
            return;
        }
        let app = self.clone();
        // Only ask about a game someone stops at, not each one passed on the way.
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            let here = app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id && g.tool.is_some());
            if !here {
                app.online_pending.borrow_mut().remove(&id);
                return;
            }
            background(move || onlinefix::lookup(&name), move |result| {
                app.online_pending.borrow_mut().remove(&id);
                let fix = match result {
                    Ok(fix) => fix,
                    Err(e) => {
                        eprintln!("zinad: Online Fix lookup failed: {e}");
                        None
                    }
                };
                app.online_fixes.borrow_mut().insert(id, fix);
                if app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id) {
                    app.update_online_display();
                }
            });
        });
    }

    fn online_fix_clicked(self: &Rc<Self>) {
        let Some((id, proton, options)) = self.games.borrow().get(self.sel.get())
            .map(|g| (g.id, g.tool.is_some(), g.options.clone()))
        else {
            return;
        };
        if !proton || self.online_busy.get().is_some() {
            return;
        }
        if onlinefix::installed(id) {
            return self.remove_online_fix(id);
        }
        let Some(fix) = self.online_fixes.borrow().get(&id).cloned().flatten() else { return };
        if playing(id) {
            return self.toast(self.t("Close the game first.", "أغلق اللعبة أولًا."));
        }
        let (_, winmm_added) = onlinefix::add_winmm(&options);
        self.online_busy.set(Some((id, OnlineBusy::Installing)));
        self.update_online_display();
        let (app, steam) = (self.clone(), self.steam.clone());
        background(move || steam.install_online_fix(id, &fix, winmm_added), move |result| {
            app.online_busy.set(None);
            match result {
                Ok(()) => {
                    let index = app.games.borrow().iter().position(|g| g.id == id);
                    if let Some(index) = index {
                        let current = app.games.borrow()[index].options.clone();
                        let wanted = onlinefix::add_winmm(&current).0;
                        if current != wanted {
                            app.change(index, wanted, 0);
                        }
                    }
                    if app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id) {
                        app.update_online_display();
                    }
                    app.toast(app.t("Online Fix installed.", "تم تثبيت إصلاح الأونلاين."));
                }
                Err(e) => {
                    if app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id) {
                        app.update_online_display();
                    }
                    app.toast(&format!("{} {e}", app.t("Couldn't install Online Fix:", "تعذّر تثبيت إصلاح الأونلاين:")));
                }
            }
        });
    }

    fn remove_online_fix(self: &Rc<Self>, id: u32) {
        if playing(id) {
            return self.toast(self.t("Close the game first.", "أغلق اللعبة أولًا."));
        }
        self.online_busy.set(Some((id, OnlineBusy::Removing)));
        self.update_online_display();
        let (app, steam) = (self.clone(), self.steam.clone());
        background(move || steam.remove_online_fix(id), move |result| {
            app.online_busy.set(None);
            match result {
                Ok(winmm_added) => {
                    if winmm_added {
                        let index = app.games.borrow().iter().position(|g| g.id == id);
                        if let Some(index) = index {
                            let current = app.games.borrow()[index].options.clone();
                            let wanted = onlinefix::remove_winmm(&current);
                            if current != wanted {
                                app.change(index, wanted, 0);
                            }
                        }
                    }
                    if app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id) {
                        app.update_online_display();
                    }
                    app.toast(app.t("Online Fix removed.", "تمت إزالة إصلاح الأونلاين."));
                }
                Err(e) => {
                    if app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id) {
                        app.update_online_display();
                    }
                    app.toast(&format!("{} {e}", app.t("Couldn't remove Online Fix:", "تعذّر إزالة إصلاح الأونلاين:")));
                }
            }
        });
    }

    /// Put the selected game's art, logo and colour on the window.
    fn show_art(self: &Rc<Self>) {
        let Some((id, hero, logo)) = self.games.borrow().get(self.sel.get())
            .map(|g| (g.id, g.hero.clone(), g.logo.clone()))
        else {
            return;
        };
        let dark = adw::StyleManager::default().is_dark();
        let app = self.clone();
        let theme = themes::current();
        background(move || Art::load(hero, logo, dark, theme), move |art| {
            if theme != themes::current() || dark != adw::StyleManager::default().is_dark() {
                return;
            }
            if app.games.borrow().get(app.sel.get()).is_none_or(|g| g.id != id) {
                return;
            }
            app.backdrop.show(&art);
            let (color, on) = match theme.paint() {
                Some(p) => (p.accent[0].to_owned(), p.ink),
                None => (backdrop::accent(art.hue, dark), if dark { "#0b0c0e" } else { "#ffffff" }),
            };
            app.accent.load_from_string(&format!(
                ":root {{ --accent-bg-color: {color}; --accent-color: {color}; --accent-fg-color: {on}; }}"
            ));
            let ui = app.ui();
            ui.mark.queue_draw();
            if let Some(t) = &art.logo {
                // Wide and tall logos get about the same room.
                let ratio = f64::from(t.width()) / f64::from(t.height());
                let width = (ratio * 26_000.0).sqrt().min(320.0).min(ratio * 150.0) as i32;
                ui.logo.set_height_request((f64::from(width) / ratio) as i32);
                ui.logo_box.set_maximum_size(width);
                ui.logo_box.set_tightening_threshold(width);
                ui.logo.set_alternative_text(Some(&ui.title.text()));
            }
            ui.logo.set_paintable(art.logo.as_ref());
            ui.logo_box.set_visible(art.logo.is_some());
            ui.title.set_visible(art.logo.is_none());
        });
    }

    /// See if a game with Fix.so on really has the file, and say so if not.
    fn check_fix(self: &Rc<Self>) {
        let Some((id, on)) = self.games.borrow().get(self.sel.get()).map(|g| (g.id, crate::fix::is_on(&g.options)))
        else {
            return;
        };
        if !on {
            return self.no_fix.set(None);
        }
        let (app, steam) = (self.clone(), self.steam.clone());
        background(move || steam.has_fix(id), move |found| {
            let now = (!found).then_some(id);
            if app.games.borrow().get(app.sel.get()).is_some_and(|g| g.id == id) && app.no_fix.replace(now) != now {
                app.refresh();
            }
        });
    }

    /// Whether the game's Proton build reads this variable, if we can tell.
    fn supported(&self, tool: &str, opt: &Opt) -> bool {
        let Kind::Env(key, _) = opt.kind else { return true };
        // NTSYNC is switched inside Wine itself, not in the script.
        if !key.starts_with("PROTON_") || key == "PROTON_NO_NTSYNC" {
            return true;
        }
        self.script(tool, |s| s.is_none_or(|s| s.contains(&format!("\"{key}\""))))
    }

    fn script<T>(&self, tool: &str, read: impl FnOnce(Option<&str>) -> T) -> T {
        let mut cache = self.scripts.borrow_mut();
        let script = cache.entry(tool.to_owned()).or_insert_with(|| self.steam.proton_script(tool));
        read(script.as_deref())
    }

    /// Whether this Proton build is older than the one that last ran the game.
    fn is_older(&self, id: u32, tool: &str) -> bool {
        self.script(tool, |s| s.is_some_and(|s| self.steam.is_older(id, s)))
    }

    fn show_proton(&self, g: &Game) {
        let ui = self.ui();
        ui.proton.set_visible(g.tool.is_some());
        let Some(tool) = &g.tool else {
            ui.proton_restore.set_visible(false);
            return ui.proton_clear.set_visible(false);
        };
        let mut names = self.tools.clone();
        // Steam may use one we did not find; never show a wrong name instead.
        if !names.contains(tool) {
            names.insert(0, tool.clone());
        }
        let shown: Vec<String> = names
            .iter()
            .map(|n| {
                let old = if self.is_older(g.id, n) { self.t(" (older)", " (أقدم)") } else { "" };
                format!("{}{old}", tool_title(n))
            })
            .collect();
        let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
        ui.proton_model.splice(0, ui.proton_model.n_items(), &shown);
        ui.proton_drop.set_selected(names.iter().position(|n| n == tool).unwrap_or(0) as u32);
        let (en, ar) = tool_about(tool);
        ui.proton_about.set_text(&format!(
            "{} {}",
            self.t(en, ar),
            self.t("Saves are backed up before every change.", "يتم نسخ ملفات الحفظ احتياطيًا قبل كل تغيير."),
        ));
        ui.proton_drop.set_tooltip_text(Some(self.t(
            "Proton version. The first start after a change can be slower.",
            "إصدار Proton. أول تشغيل بعد التغيير قد يكون أبطأ.",
        )));
        let backups = saves::list_all();
        ui.proton_restore.set_visible(backups.iter().any(|b| b.id == g.id));
        ui.proton_clear.set_visible(!backups.is_empty());
    }

    /// Bring every widget in line with the selected game's options.
    fn refresh(&self) {
        let ui = self.ui();
        let games = self.games.borrow();
        let Some(g) = games.get(self.sel.get()) else { return };
        let line = Line::parse(&g.options);
        self.quietly(|| {
            let hint = self.t("No launch options yet. Turn one on below.", "لا توجد خيارات بعد. شغّل أي خيار من الأسفل.");
            ui.line.set_text(if g.options.is_empty() { hint } else { &g.options });
            ui.line.set_attributes(Some(&command_look(&g.options)));
            ui.line.set_direction(if g.options.is_empty() {
                gtk::Widget::default_direction()
            } else {
                gtk::TextDirection::Ltr
            });
            ui.line.set_css_classes(&[if g.options.is_empty() { "dim-label" } else { "cmdline" }]);
            ui.fix.set_visible(line.is_broken());
            ui.copy_to.set_visible(OPTIONS.iter().any(|o| line.get(&o.kind).is_some()));
            for r in &ui.rows {
                let val = line.get(&r.opt.kind);
                r.switch.set_active(val.is_some());
                if let (Some(v), Some((d, model))) = (&val, &r.drop) {
                    let mut vals = r.vals.borrow_mut();
                    // Keep a value we don't offer selectable instead of losing it.
                    let i = vals.iter().position(|x| x == v).unwrap_or_else(|| {
                        vals.push(v.clone());
                        model.append(&value_label(&r.opt.kind, v));
                        vals.len() - 1
                    });
                    d.set_selected(i as u32);
                }
                self.show_command(r);
                if val.is_some() { r.row.add_css_class("on") } else { r.row.remove_css_class("on") }

                let missing = r.opt.needs.filter(|b| self.missing.contains(b));
                r.switch.set_sensitive(missing.is_none() || val.is_some());
                let note = match (missing, &g.tool) {
                    (Some(b), _) => match self.lang.get() {
                        Lang::En => format!("Install {b} first, or the game won't start."),
                        Lang::Ar => format!("ثبّت {b} أولًا، وإلا لن تفتح اللعبة."),
                    },
                    (None, Some(t)) if !self.supported(t, r.opt) => match self.lang.get() {
                        Lang::En => format!("{} doesn't use this, so it will do nothing.", tool_title(t)),
                        Lang::Ar => format!("هذا الخيار غير موجود في {}، فلن يغيّر شيئًا.", tool_title(t)),
                    },
                    _ if r.opt.kind == crate::fix::KIND && val.is_some() && self.no_fix.get() == Some(g.id) => self.t(
                        "fix.so isn't in this game's folder. Turn this off and on again.",
                        "ملف fix.so غير موجود في مجلد اللعبة. أوقف الخيار ثم شغّله من جديد.",
                    ).to_owned(),
                    _ => String::new(),
                };
                r.note.set_visible(!note.is_empty());
                r.note.set_text(&note);
            }
            self.show_app_id(g);
            let native = self.t("Linux native", "نسخة لينكس");
            ui.badge.set_text(native);
            ui.badge.set_visible(g.tool.is_none());
            self.show_proton(g);
        });
        for (g, info) in games.iter().zip(&ui.game_info) {
            let kind = if g.tool.is_some() { "Proton" } else { self.t("Linux", "لينكس") };
            let n = self.count_on(g);
            info.set_text(&match (n, self.lang.get()) {
                (0, _) => kind.to_owned(),
                (n, Lang::En) => format!("{kind} · {n} on"),
                (n, Lang::Ar) => format!("\u{200f}{kind}\u{200f} · {n} مفعّل"),
            });
        }
        self.name_chips(g);
    }

    fn show_app_id(&self, g: &Game) {
        let ui = self.ui();
        let tile = &ui.app_id;
        let set = self.app_id_of(g);
        tile.switch.set_active(set.is_some());
        if set.is_some() { tile.row.add_css_class("on") } else { tile.row.remove_css_class("on") }
        // Leave the text alone while it is being typed.
        if let Some(id) = set.filter(|id| appid::parse(&tile.entry.text()) != Some(*id)) {
            tile.entry.set_text(&id.to_string());
        }
        tile.entry.remove_css_class("wrong");
        tile.about.set_text(&match self.lang.get() {
            Lang::En => format!(
                "Steam sees this game under another number, for testing. 480 is Spacewar, Valve's test game. Achievements don't count meanwhile. Turning it off brings back the game's own ID, {}.",
                g.id
            ),
            Lang::Ar => format!(
                "يظهر Steam اللعبة برقم آخر، للتجربة. الرقم 480 هو Spacewar، لعبة Valve التجريبية. الإنجازات لا تُحسب أثناء ذلك. عند إيقافه يرجع رقم اللعبة الأصلي {}.",
                g.id
            ),
        });
        // A Linux game gets it as a launch option, which always works.
        let note = if g.tool.is_some() && !self.steam.can_set_app_id(g.id) {
            self.t("Start the game once first, so Proton makes its folder.",
                "شغّل اللعبة مرة واحدة أولًا حتى ينشئ Proton مجلدها.")
        } else {
            ""
        };
        tile.note.set_text(note);
        tile.note.set_visible(!note.is_empty());
        tile.switch.set_sensitive(note.is_empty() || set.is_some());
        tile.entry.set_visible(note.is_empty() || set.is_some());
    }

    fn show_command(&self, r: &Row) {
        let vals = r.vals.borrow();
        let i = r.drop.as_ref().map_or(0, |(d, _)| d.selected() as usize);
        r.cmd.set_text(&r.opt.kind.show(vals.get(i).map_or("", String::as_str)));
    }

    /// Options that make sense for this kind of game.
    fn applies(g: &Game, o: &Opt) -> bool {
        if o.kind == crate::fix::KIND && !crate::fix::is_on(&g.options) && !crate::fix::available() {
            return false;
        }
        match o.plat {
            Plat::Any => true,
            Plat::Proton => g.tool.is_some(),
            Plat::Native => g.tool.is_none(),
        }
    }

    fn count_on(&self, g: &Game) -> usize {
        let line = Line::parse(&g.options);
        OPTIONS.iter().filter(|o| line.get(&o.kind).is_some()).count()
            + usize::from(self.app_id_of(g).is_some())
    }

    fn name_chips(&self, g: &Game) {
        let ui = self.ui();
        for (f, chip) in &ui.chips {
            let with = |name: &str, n: usize| format!("{name} {n}");
            if let Filter::Cat(c) = f {
                // Fix.so always has the App ID tile.
                chip.set_visible(*c == Cat::FixSo || OPTIONS.iter().any(|o| o.cat == *c && Self::applies(g, o)));
            }
            chip.set_label(&match f {
                Filter::Popular => self.t("Popular", "الأشهر").to_owned(),
                Filter::On => with(self.t("On", "المفعّلة"), self.count_on(g)),
                Filter::All => with(self.t("All", "الكل"), 1 + OPTIONS.iter().filter(|o| Self::applies(g, o)).count()),
                Filter::Cat(c) => self.t(c.name().0, c.name().1).to_owned(),
            });
        }
    }

    /// Apply the search text or the selected filter.
    fn show_rows(&self) {
        let ui = self.ui();
        let games = self.games.borrow();
        let Some(g) = games.get(self.sel.get()) else { return };
        let query = fold(ui.search.text().trim());
        let words: Vec<&str> = query.split_whitespace().collect();
        let line = Line::parse(&g.options);
        let filter = self.filter.get();
        let mut shown = Vec::new();
        for r in &ui.rows {
            let on = || line.get(&r.opt.kind).is_some();
            let fits = Self::applies(g, r.opt);
            let show = if !words.is_empty() {
                fits && words.iter().all(|w| r.hay.contains(w))
            } else {
                match filter {
                    Filter::Popular => {
                        fits && r.opt.popular && (r.opt.gpu.is_none() || r.opt.gpu == self.gpu)
                    }
                    Filter::On => on(),
                    Filter::All => fits,
                    Filter::Cat(c) => fits && r.opt.cat == c,
                }
            };
            r.row.set_visible(show);
            if show && !shown.contains(&r.opt.cat) {
                shown.push(r.opt.cat);
            }
        }
        let show = if !words.is_empty() {
            words.iter().all(|w| ui.app_id.hay.contains(w))
        } else {
            match filter {
                Filter::Popular | Filter::All | Filter::Cat(Cat::FixSo) => true,
                Filter::On => self.app_id_of(g).is_some(),
                Filter::Cat(_) => false,
            }
        };
        ui.app_id.row.set_visible(show);
        if show && !shown.contains(&Cat::FixSo) {
            shown.push(Cat::FixSo);
        }
        for s in &ui.sections {
            s.root.set_visible(shown.contains(&s.cat));
        }
        ui.empty.set_visible(shown.is_empty());
        let (icon, title, about) = if words.is_empty() {
            ("preferences-system-symbolic", self.t("Nothing here", "لا يوجد شيء هنا"),
             self.t("No option of this kind is on for this game.", "لا يوجد خيار من هذا النوع لهذه اللعبة."))
        } else {
            ("system-search-symbolic", self.t("No matching option", "لا يوجد خيار مطابق"),
             self.t("Try a simpler word, like fps, crash or sound.", "جرّب كلمة أبسط مثل فريمات أو كراش أو صوت."))
        };
        ui.empty.set_icon_name(Some(icon));
        ui.empty.set_title(title);
        ui.empty.set_description(Some(about));
    }

    fn show_status(&self, s: Status) {
        self.status.set(s);
        let ui = self.ui();
        ui.dot.set_css_classes(match s {
            Status::Live => &["dot", "live"],
            Status::Busy => &["dot", "busy"],
            Status::Closed => &["dot"],
        });
        ui.status.set_text(match s {
            Status::Live => self.t("Connected to Steam. Changes save instantly.", "متصل بـ Steam. التغييرات تُحفظ فورًا."),
            Status::Closed => self.t("Steam is closed. Changes save instantly.", "برنامج Steam مغلق. التغييرات تُحفظ فورًا."),
            Status::Busy => self.t("Steam is open. Saving needs a Steam restart.", "برنامج Steam مفتوح. الحفظ يحتاج إعادة تشغيله."),
        });
        ui.banner.set_revealed(s == Status::Busy && !self.pending.borrow().is_empty());
    }

    fn toast(&self, text: &str) {
        self.ui().toasts.add_toast(adw::Toast::builder().title(text).timeout(3).use_markup(false).build());
    }

    // ── Editing ──────────────────────────────────────────────────────────

    fn toggle(self: &Rc<Self>, index: usize, on: bool) {
        let ui = self.ui();
        let r = &ui.rows[index];
        let mut line = Line::parse(&self.current());
        if on {
            for o in OPTIONS.iter().filter(|o| o.group.is_some() && o.group == r.opt.group) {
                line.set(&o.kind, None);
            }
        }
        let i = r.drop.as_ref().map_or(0, |(d, _)| d.selected() as usize);
        let val = r.vals.borrow()[i].clone();
        line.set(&r.opt.kind, on.then_some(val.as_str()));
        self.edited(line.to_string(), 150);
        if on {
            fire(&r.row);
        }
    }

    fn toggle_app_id(self: &Rc<Self>, on: bool) {
        let ui = self.ui();
        let id = on.then(|| appid::parse(&ui.app_id.entry.text()).unwrap_or(appid::DEFAULT));
        if self.set_app_id(id, 150) && on {
            fire(&ui.app_id.row);
        }
    }

    /// The number was changed. It only counts once it is a real one.
    fn app_id_typed(self: &Rc<Self>, delay: u64) {
        let ui = self.ui();
        let tile = &ui.app_id;
        let typed = appid::parse(&tile.entry.text());
        if typed.is_none() { tile.entry.add_css_class("wrong") } else { tile.entry.remove_css_class("wrong") }
        if tile.switch.is_active() && typed.is_some() {
            self.set_app_id(typed, delay);
        }
    }

    /// Use another App ID for the selected game, or its own again.
    fn set_app_id(self: &Rc<Self>, id: Option<u32>, delay: u64) -> bool {
        let Some(g) = self.games.borrow().get(self.sel.get()).cloned() else { return false };
        let registry = g.tool.is_some() && self.steam.can_set_app_id(g.id);
        // Only one place may hold it, or turning it off would leave the other.
        let options = appid::with_options(&g.options, id.filter(|_| !registry));
        if registry && self.app_ids.borrow().get(&g.id).copied() != id {
            if playing(g.id) {
                // Wine would put its own copy back when the game closes.
                self.toast(self.t("Close the game first.", "أغلق اللعبة أولًا."));
                self.refresh();
                return false;
            }
            match id {
                Some(id) => self.app_ids.borrow_mut().insert(g.id, id),
                None => self.app_ids.borrow_mut().remove(&g.id),
            };
            self.pending.borrow_mut().app_ids.insert(g.id, id);
        }
        // SLSsteam makes Steam itself use the other ID (Spacewar simulation).
        // Without its config the game-side ID above still works as before.
        if crate::slsteam::available() {
            let current = self.fake_ids.borrow().get(&g.id).copied();
            if current != id {
                match id {
                    Some(id) => self.fake_ids.borrow_mut().insert(g.id, id),
                    None => self.fake_ids.borrow_mut().remove(&g.id),
                };
                self.pending.borrow_mut().fake_app_ids.insert(g.id, id);
            }
        }
        if appid::in_options(&g.options) != appid::in_options(&options) {
            self.edited(options, delay);
        } else {
            self.refresh();
            self.save_in(delay);
        }
        true
    }

    /// The App ID this game uses instead of its own.
    fn app_id_of(&self, g: &Game) -> Option<u32> {
        let kept = self.app_ids.borrow().get(&g.id).copied().filter(|_| g.tool.is_some());
        kept.or_else(|| appid::in_options(&g.options))
            .or_else(|| self.fake_ids.borrow().get(&g.id).copied())
    }

    fn value_picked(self: &Rc<Self>, index: usize) {
        let ui = self.ui();
        let r = &ui.rows[index];
        if r.switch.is_active() {
            self.toggle(index, true);
        } else {
            self.show_command(r);
        }
    }

    fn clear(self: &Rc<Self>) {
        let old = self.current();
        if old.is_empty() {
            return;
        }
        let index = self.sel.get();
        self.edited(String::new(), 0);
        let toast = adw::Toast::builder()
            .title(self.t("All options removed", "تم حذف كل الخيارات"))
            .button_label(self.t("Undo", "تراجع"))
            .build();
        toast.connect_button_clicked({
            let app = self.clone();
            move |_| app.change(index, old.clone(), 0)
        });
        self.ui().toasts.add_toast(toast);
    }

    /// Pick options of this game and the games that should get them too.
    fn ask_copy(self: &Rc<Self>) -> Rc<CopyDialog> {
        let from = self.sel.get();
        let line = Line::parse(&self.current());
        let list = || gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let wrapped = |text: &str| {
            let l = label(text, &["dim-label"]);
            l.set_wrap(true);
            l
        };
        let check_row = |title: &str, about: &str, on: bool| {
            let check = gtk::CheckButton::builder().active(on).valign(Align::Center).build();
            // Names can contain "&", so markup has to be off before they are set.
            let row = adw::ActionRow::builder().use_markup(false).build();
            row.set_title(title);
            row.set_subtitle(about);
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            (row, check)
        };

        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical).spacing(10)
            .margin_start(16).margin_end(16).margin_top(4).margin_bottom(16).build();
        body.append(&wrapped(self.t(
            "Adds the ticked options to the games you pick. Everything else those games have stays.",
            "يضيف الخيارات المحددة إلى الألعاب التي تختارها. باقي خيارات تلك الألعاب لا تتغيّر.",
        )));

        body.append(&label(self.t("Options", "الخيارات"), &["heading"]));
        let options = list();
        let mut picks = Vec::new();
        let mut rest = Line::parse(&line.to_string());
        for opt in OPTIONS {
            let Some(val) = line.get(&opt.kind) else { continue };
            // Mods and arguments rarely fit another game.
            let own = matches!(opt.cat, Cat::Mods | Cat::Args);
            let about = match (own, opt.cat) {
                (true, _) => self.t("Often only right for this game", "غالبًا يناسب هذه اللعبة فقط"),
                (_, cat) => self.t(cat.name().0, cat.name().1),
            };
            let (row, check) = check_row(&opt.kind.show(&val), about, !own);
            options.append(&row);
            picks.push((opt, val, check));
        }
        for (opt, ..) in &picks {
            rest.set(&opt.kind, None);
        }
        body.append(&options);
        let rest = rest.to_string().replace(crate::launch::COMMAND, "").trim().to_owned();
        if !rest.is_empty() {
            body.append(&wrapped(&format!("{} \u{2066}{rest}\u{2069}", self.t("Not copied:", "لن يُنسخ:"))));
        }

        let head = gtk::Box::builder().spacing(8).margin_top(8).build();
        let title = label(self.t("Games", "الألعاب"), &["heading"]);
        title.set_hexpand(true);
        let all = gtk::Button::with_label(self.t("Select all", "تحديد الكل"));
        head.append(&title);
        head.append(&all);
        body.append(&head);
        let search = gtk::SearchEntry::builder().placeholder_text(self.t("Search games", "ابحث عن لعبة")).build();
        body.append(&search);
        let list = list();
        let mut games = Vec::new();
        for (i, g) in self.games.borrow().iter().enumerate().filter(|(i, _)| *i != from) {
            let (row, check) = check_row(&g.name, "", false);
            let art = gtk::Picture::builder()
                .width_request(26).height_request(39).content_fit(gtk::ContentFit::Cover)
                .valign(Align::Center).css_classes(["cover"]).overflow(gtk::Overflow::Hidden).build();
            art.set_paintable(self.covers.borrow().get(&g.id));
            // Prefixes are added at the front, so this puts the tick first again.
            row.remove(&check);
            row.add_prefix(&art);
            row.add_prefix(&check);
            list.append(&row);
            games.push((i, row, check));
        }
        body.append(&list);

        let go = gtk::Button::builder().css_classes(["suggested-action", "pill"]).halign(Align::Center)
            .margin_top(10).margin_bottom(12).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&body).build()));
        view.add_bottom_bar(&go);
        let dialog = adw::Dialog::builder()
            .title(self.t("Copy to other games", "نسخ إلى ألعاب أخرى"))
            .content_width(480).content_height(700).child(&view).build();
        let d = Rc::new(CopyDialog { dialog, picks, games, search, all, go });

        for (_, _, check) in &d.picks {
            let (app, d) = (self.clone(), Rc::downgrade(&d));
            check.connect_toggled(move |_| {
                if let Some(d) = d.upgrade() {
                    app.show_copy(&d);
                }
            });
        }
        for (_, _, check) in &d.games {
            let (app, d) = (self.clone(), Rc::downgrade(&d));
            check.connect_toggled(move |_| {
                if let Some(d) = d.upgrade() {
                    app.name_copy(&d);
                }
            });
        }
        d.search.connect_search_changed({
            let d = Rc::downgrade(&d);
            move |s| {
                let Some(d) = d.upgrade() else { return };
                let q = fold(s.text().trim());
                for (_, row, _) in &d.games {
                    row.set_visible(fold(&row.title()).contains(&q));
                }
            }
        });
        d.all.connect_clicked({
            let d = Rc::downgrade(&d);
            move |_| {
                let Some(d) = d.upgrade() else { return };
                let shown: Vec<_> = d.games.iter().filter(|(_, r, _)| r.get_visible() && r.is_sensitive()).collect();
                // A second click takes them all out again.
                let on = !shown.iter().all(|(.., c)| c.is_active());
                shown.iter().for_each(|(.., c)| c.set_active(on));
            }
        });
        // The button keeps the dialog's data alive for as long as it exists.
        d.go.connect_clicked({
            let (app, weak) = (self.clone(), Rc::downgrade(&d));
            move |_| {
                if let Some(d) = weak.upgrade() {
                    app.copy_options(&d);
                    d.dialog.close();
                }
            }
        });
        d.dialog.connect_closed({
            let keep = RefCell::new(Some(d.clone()));
            move |_| {
                keep.take();
            }
        });
        self.show_copy(&d);
        d.dialog.present(Some(&self.window));
        d
    }

    /// What a game's options become with the ticked ones added.
    fn with_copied(d: &CopyDialog, g: &Game) -> String {
        let mut line = Line::parse(&g.options);
        for (opt, val, _) in d.picks.iter().filter(|(o, _, c)| c.is_active() && Self::applies(g, o)) {
            // Leave the option itself in place, so copying twice changes nothing.
            for o in OPTIONS.iter().filter(|o| o.group.is_some() && o.group == opt.group && o.kind != opt.kind) {
                line.set(&o.kind, None);
            }
            line.set(&opt.kind, Some(val));
        }
        line.to_string()
    }

    /// Mark the games that would not change.
    fn show_copy(&self, d: &CopyDialog) {
        let games = self.games.borrow();
        for (i, row, check) in &d.games {
            let g = &games[*i];
            let fits = d.picks.iter().any(|(o, _, c)| c.is_active() && Self::applies(g, o));
            let new = Self::with_copied(d, g) != Line::parse(&g.options).to_string();
            row.set_sensitive(new);
            if !new {
                check.set_active(false);
            }
            row.set_subtitle(match (new, fits, g.tool.is_some()) {
                (false, true, _) => self.t("Already has these", "موجودة فيها من قبل"),
                (false, false, false) if d.picks.iter().any(|(.., c)| c.is_active()) => {
                    self.t("Linux · these are only for Proton", "لينكس · هذه الخيارات لألعاب Proton فقط")
                }
                (.., true) => "Proton",
                (.., false) => self.t("Linux", "لينكس"),
            });
        }
        drop(games);
        self.name_copy(d);
    }

    fn name_copy(&self, d: &CopyDialog) {
        let n = d.games.iter().filter(|(.., c)| c.is_active()).count();
        d.go.set_sensitive(n > 0);
        d.go.set_label(&match (n, self.lang.get()) {
            (0, _) => self.t("Pick games to copy to", "اختر الألعاب").to_owned(),
            (1, Lang::En) => "Copy to 1 game".into(),
            (n, Lang::En) => format!("Copy to {n} games"),
            (n, Lang::Ar) => format!("نسخ ({n})"),
        });
    }

    fn copy_options(self: &Rc<Self>, d: &CopyDialog) {
        let mut edits = Vec::new();
        let mut copied = Vec::new();
        for (i, ..) in d.games.iter().filter(|(.., c)| c.is_active()) {
            let g = &self.games.borrow()[*i];
            let new = Self::with_copied(d, g);
            copied.push(Copied { id: g.id, old: g.options.clone(), new: new.clone() });
            edits.push((*i, new));
        }
        self.copied.replace(copied);
        self.change_all(edits, 0);
    }

    /// Once a copy is really stored, say so and offer to take it back.
    fn show_copied(self: &Rc<Self>, stored: &Changes) {
        if !self.copied.borrow().first().is_some_and(|c| stored.options.get(&c.id) == Some(&c.new)) {
            return;
        }
        let copied = self.copied.take();
        let toast = adw::Toast::builder()
            .title(match (copied.len(), self.lang.get()) {
                (1, Lang::En) => "Copied to 1 game".to_owned(),
                (n, Lang::En) => format!("Copied to {n} games"),
                (n, Lang::Ar) => format!("تم النسخ. عدد الألعاب: {n}"),
            })
            .button_label(self.t("Undo", "تراجع")).timeout(8).build();
        toast.connect_button_clicked({
            let app = self.clone();
            move |_| app.undo_copy(&copied)
        });
        self.ui().toasts.add_toast(toast);
    }

    /// Put back the options from before, except where they changed again since.
    fn undo_copy(self: &Rc<Self>, copied: &[Copied]) {
        let edits = copied.iter().filter_map(|c| {
            let i = self.games.borrow().iter().position(|g| g.id == c.id && g.options == c.new)?;
            Some((i, c.old.clone()))
        }).collect();
        self.change_all(edits, 0);
    }

    fn proton_picked(self: &Rc<Self>) {
        let index = self.sel.get();
        let (id, current) = {
            let games = self.games.borrow();
            let Some(g) = games.get(index) else { return };
            let Some(tool) = g.tool.clone() else { return };
            (g.id, tool)
        };
        // Same list as show_proton, where an unknown current build comes first.
        let extra = usize::from(!self.tools.contains(&current));
        let picked = self.ui().proton_drop.selected() as usize;
        let Some(tool) = picked.checked_sub(extra).and_then(|i| self.tools.get(i)).cloned() else { return };
        if tool == current {
            return;
        }
        if playing(id) {
            self.toast(self.t("Close the game first.", "أغلق اللعبة أولًا."));
            return self.refresh();
        }
        if !self.is_older(id, &tool) {
            return self.change_proton(index, tool);
        }
        let d = adw::AlertDialog::new(
            Some(self.t("Switch to an older Proton?", "التبديل إلى Proton أقدم؟")),
            Some(self.t(
                "Save files stay, but an older Proton resets the game's Windows registry. Some games, mostly Unity ones, keep settings or progress there.\n\nA backup is made first. If something is missing after you start the game, close it and press “Restore saves”.",
                "ملفات الحفظ تبقى، لكن الإصدار الأقدم يعيد ضبط سجل ويندوز (الريجستري) الخاص باللعبة. بعض الألعاب، خصوصًا ألعاب Unity، تحفظ فيه الإعدادات أو التقدم.\n\nسيتم عمل نسخة احتياطية أولًا. إذا نقص شيء بعد تشغيل اللعبة، أغلقها واضغط «استرجاع الحفظ».",
            )),
        );
        d.add_response("stay", self.t("Keep current", "إبقاء الحالي"));
        d.add_response("go", self.t("Back up and switch", "نسخ احتياطي وتبديل"));
        d.set_response_appearance("go", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("stay"));
        d.set_close_response("stay");
        let app = self.clone();
        d.connect_response(None, move |_, r| {
            if r == "go" { app.change_proton(index, tool.clone()) } else { app.refresh() }
        });
        d.present(Some(&self.window));
    }

    fn change_proton(self: &Rc<Self>, index: usize, tool: String) {
        let id = {
            let mut games = self.games.borrow_mut();
            games[index].tool = Some(tool.clone());
            games[index].id
        };
        self.pending.borrow_mut().tools.insert(id, tool);
        self.refresh();
        self.save();
    }

    fn ask_restore(self: &Rc<Self>) {
        let Some((id, name)) = self.games.borrow().get(self.sel.get()).map(|g| (g.id, g.name.clone())) else {
            return;
        };
        let backups = saves::list(id);
        let dates: Vec<String> = backups
            .iter()
            .map(|b| {
                let when = glib::DateTime::from_unix_local(b.when).and_then(|d| d.format("%Y-%m-%d  %H:%M"));
                format!("{}  ·  Proton {}", when.unwrap_or_default(), b.tool)
            })
            .collect();
        let pick = gtk::DropDown::from_strings(&dates.iter().map(String::as_str).collect::<Vec<_>>());
        pick.set_direction(gtk::TextDirection::Ltr);
        let d = adw::AlertDialog::new(
            Some(self.t("Restore saves?", "استرجاع ملفات الحفظ؟")),
            Some(&match self.lang.get() {
                Lang::En => format!("{name} goes back to its saves and settings from the backup you choose. Your saves as they are now are backed up first."),
                Lang::Ar => format!("ستعود ملفات الحفظ والإعدادات في {name} إلى النسخة التي تختارها. سيتم أولًا نسخ ملفات الحفظ الحالية احتياطيًا."),
            }),
        );
        d.set_extra_child(Some(&pick));
        d.add_response("stay", self.t("Cancel", "إلغاء"));
        d.add_response("go", self.t("Restore", "استرجاع"));
        d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        d.set_close_response("stay");
        let app = self.clone();
        d.connect_response(Some("go"), move |_, _| {
            if playing(id) {
                return app.toast(app.t("Close the game first.", "أغلق اللعبة أولًا."));
            }
            let Some(b) = backups.get(pick.selected() as usize).cloned() else { return };
            let (steam, app) = (app.steam.clone(), app.clone());
            background(move || steam.restore(id, &b), move |r| match r {
                Ok(()) => {
                    app.refresh();
                    // The backup has the App ID of its own time.
                    app.sync();
                    app.toast(app.t("Saves restored", "تم استرجاع ملفات الحفظ"));
                }
                Err(e) => app.toast(&format!("{} {e}", app.t("Couldn't restore:", "تعذّر الاسترجاع:"))),
            });
        });
        d.present(Some(&self.window));
    }

    fn ask_clear(self: &Rc<Self>) {
        let backups = saves::list_all();
        let mut names: Vec<String> = Vec::new();
        for b in &backups {
            let games = self.games.borrow();
            let name = games.iter().find(|g| g.id == b.id).map_or_else(|| b.id.to_string(), |g| g.name.clone());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let size = glib::format_size(backups.iter().map(saves::size).sum());
        let d = adw::AlertDialog::new(
            Some(self.t("Clear old saves?", "حذف الحفظ القديم؟")),
            Some(&match self.lang.get() {
                Lang::En => format!(
                    "This deletes the backup copies ({size}) of:\n{}\n\nThe saves inside your games stay as they are.",
                    names.join("\n")
                ),
                Lang::Ar => format!(
                    "سيتم حذف النسخ الاحتياطية ({size}) لهذه الألعاب:\n{}\n\nملفات الحفظ داخل ألعابك تبقى كما هي.",
                    names.join("\n")
                ),
            }),
        );
        d.add_response("stay", self.t("Cancel", "إلغاء"));
        d.add_response("go", self.t("Clear", "حذف"));
        d.set_response_appearance("go", adw::ResponseAppearance::Destructive);
        d.set_close_response("stay");
        let app = self.clone();
        d.connect_response(Some("go"), move |_, _| {
            let (steam, app, backups) = (app.steam.clone(), app.clone(), backups.clone());
            background(move || steam.clear_backups(&backups), move |r| {
                app.refresh();
                match r {
                    Ok(()) => app.toast(app.t("Old saves cleared", "تم حذف الحفظ القديم")),
                    Err(e) => app.toast(&format!("{} {e}", app.t("Couldn't clear:", "تعذّر الحذف:"))),
                }
            });
        });
        d.present(Some(&self.window));
    }

    fn begin_edit(&self) {
        let ui = self.ui();
        ui.entry.set_text(&self.current());
        self.show_editor(true);
        ui.entry.grab_focus();
        ui.entry.set_position(-1);
    }

    fn finish_edit(self: &Rc<Self>, apply: bool) {
        let ui = self.ui();
        let typed = ui.entry.text().trim().to_owned();
        let was_open = ui.entry.get_visible();
        self.show_editor(false);
        if was_open && apply && typed != self.current() {
            self.edited(typed, 0);
        }
    }

    fn show_editor(&self, open: bool) {
        let ui = self.ui();
        ui.entry.set_visible(open);
        ui.line.set_visible(!open);
        ui.edit.set_icon_name(if open { "adw-entry-apply-symbolic" } else { "adw-entry-edit-symbolic" });
        ui.edit.set_tooltip_text(Some(if open { self.t("Done", "تم") } else { self.t("Edit by hand", "تعديل يدوي") }));
    }

    fn edited(self: &Rc<Self>, options: String, delay: u64) {
        self.change(self.sel.get(), options, delay);
    }

    fn change(self: &Rc<Self>, index: usize, options: String, delay: u64) {
        self.change_all(vec![(index, options)], delay);
    }

    fn change_all(self: &Rc<Self>, edits: Vec<(usize, String)>, delay: u64) {
        for (index, options) in edits {
            let game = &mut self.games.borrow_mut()[index];
            game.options = options.clone();
            self.pending.borrow_mut().options.insert(game.id, options);
        }
        self.refresh();
        self.save_in(delay);
    }

    fn save_in(self: &Rc<Self>, delay: u64) {
        if let Some(t) = self.timer.take() {
            t.remove();
        }
        let app = self.clone();
        *self.timer.borrow_mut() = Some(glib::timeout_add_local_once(Duration::from_millis(delay), move || {
            app.timer.take();
            app.save();
        }));
    }

    // ── Playing ──────────────────────────────────────────────────────────

    /// Start the selected game, but never before its options are stored.
    fn play(self: &Rc<Self>) {
        let Some(id) = self.games.borrow().get(self.sel.get()).map(|g| g.id) else { return };
        if playing(id) {
            return self.toast(self.t("The game is already open.", "اللعبة مفتوحة من قبل."));
        }
        if self.pending.borrow().is_empty() {
            return self.start_game(id);
        }
        self.play_next.set(Some(id));
        if let Some(t) = self.timer.take() {
            t.remove();
        }
        // If a save is already running, it goes on to the rest by itself.
        self.save();
    }

    fn start_game(self: &Rc<Self>, id: u32) {
        let name = self.games.borrow().iter().find(|g| g.id == id).map(|g| g.name.clone()).unwrap_or_default();
        if !self.open_steam(Some(id)) {
            return self.toast(self.t("Couldn't open Steam.", "تعذّر فتح Steam."));
        }
        self.toast(&match self.lang.get() {
            Lang::En => format!("Starting {name}…"),
            Lang::Ar => format!("جارٍ تشغيل {name}…"),
        });
        // Steam needs a moment, and a second click would ask it twice.
        let play = self.ui().play.clone();
        play.set_sensitive(false);
        glib::timeout_add_local_once(Duration::from_secs(4), move || play.set_sensitive(true));
    }

    /// Open Steam, and with it a game if one is given.
    fn open_steam(&self, game: Option<u32>) -> bool {
        #[cfg(test)]
        self.started.borrow_mut().extend(game);
        if self.steam.is_copy() {
            return true;
        }
        let link = game.map(|id| format!("steam://rungameid/{id}"));
        let links: Vec<&str> = link.iter().map(String::as_str).collect();
        // The desktop entry keeps any custom way the user starts Steam.
        let entry = gio::AppInfo::all().into_iter().find(|a| a.id().as_deref() == Some("steam.desktop"));
        match entry {
            Some(e) => e.launch_uris(&links, gio::AppLaunchContext::NONE).is_ok(),
            None => std::process::Command::new("steam").args(links).spawn().is_ok(),
        }
    }

    /// Steam is open and can't take the changes: restart it, or play without them.
    fn ask_play(self: &Rc<Self>, id: u32) {
        let d = adw::AlertDialog::new(
            Some(self.t("Restart Steam before playing?", "إعادة تشغيل Steam قبل اللعب؟")),
            Some(self.t(
                "Your changes only work after Steam restarts. The game starts right after.",
                "تغييراتك تعمل فقط بعد إعادة تشغيل Steam. ستبدأ اللعبة بعدها مباشرة.",
            )),
        );
        d.add_response("stay", self.t("Cancel", "إلغاء"));
        d.add_response("play", self.t("Play without changes", "اللعب بدون التغييرات"));
        d.add_response("restart", self.t("Restart and play", "إعادة التشغيل واللعب"));
        d.set_response_appearance("restart", adw::ResponseAppearance::Suggested);
        d.set_close_response("stay");
        let app = self.clone();
        d.connect_response(None, move |_, r| match r {
            "play" => app.start_game(id),
            "restart" => {
                app.play_next.set(Some(id));
                app.restart_steam(false);
            }
            _ => {}
        });
        d.present(Some(&self.window));
    }

    // ── Talking to Steam ─────────────────────────────────────────────────

    fn save(self: &Rc<Self>) {
        let changes = self.pending.borrow().clone();
        if self.saving.get() || changes.is_empty() {
            return;
        }
        self.saving.set(true);
        let (app, steam, sent) = (self.clone(), self.steam.clone(), changes.clone());
        background(move || steam.save(&sent), move |result| {
            app.saving.set(false);
            match result {
                Ok(Saved::SteamBusy) => {
                    app.pending.borrow_mut().forget_app_ids(&changes);
                    app.ui().saved.set_text(app.t("Not saved yet", "لم يُحفظ بعد"));
                    app.show_status(Status::Busy);
                    if let Some(id) = app.play_next.take() {
                        app.ask_play(id);
                    }
                }
                Ok(s) => {
                    app.pending.borrow_mut().forget(&changes);
                    app.ui().saved.set_text(app.t("Saved ✓", "تم الحفظ ✓"));
                    app.check_fix();
                    app.show_copied(&changes);
                    if !changes.tools.is_empty() {
                        // A game that never ran has nothing to back up yet.
                        let kept = changes.tools.keys().any(|id| app.steam.prefix(*id).is_some());
                        app.toast(if kept {
                            app.t("Proton changed. Saves were backed up.", "تم تغيير Proton. تم نسخ ملفات الحفظ احتياطيًا.")
                        } else {
                            app.t("Proton changed.", "تم تغيير Proton.")
                        });
                        // A new backup may have appeared.
                        app.refresh();
                    }
                    app.show_status(match s {
                        Saved::Live => Status::Live,
                        Saved::Game => app.status.get(),
                        _ => Status::Closed,
                    });
                    // Something changed again while we were saving.
                    if app.timer.borrow().is_none() {
                        app.save();
                    }
                    if app.pending.borrow().is_empty()
                        && let Some(id) = app.play_next.take()
                    {
                        app.start_game(id);
                    }
                }
                Err(e) => {
                    app.play_next.take();
                    app.copied.take();
                    app.ui().saved.set_text(app.t("Not saved", "لم يُحفظ"));
                    app.toast(&format!("{} {e}", app.t("Couldn't save:", "تعذّر الحفظ:")));
                    let fix = changes.options.values().any(|o| crate::fix::is_on(o));
                    if fix || !changes.tools.is_empty() || !changes.app_ids.is_empty()
                        || !changes.fake_app_ids.is_empty()
                    {
                        // Show what is really set, not what failed.
                        let mut pending = app.pending.borrow_mut();
                        pending.tools.clear();
                        pending.app_ids.clear();
                        pending.fake_app_ids.clear();
                        if fix || !changes.fake_app_ids.is_empty() {
                            pending.options.clear();
                        }
                        drop(pending);
                        app.sync();
                    }
                }
            }
        });
    }

    /// Re-read everything, unless there are edits of our own to store first.
    fn sync(self: &Rc<Self>) {
        if !self.pending.borrow().is_empty() {
            return self.save();
        }
        let ids: Vec<u32> = self.games.borrow().iter().map(|g| g.id).collect();
        let (app, steam) = (self.clone(), self.steam.clone());
        background(
            move || {
                let live = steam.read_live(&ids);
                let status = match (&live, steam.running()) {
                    (Some(_), _) => Status::Live,
                    (None, true) => Status::Busy,
                    (None, false) => Status::Closed,
                };
                (live, steam.games(), steam.app_ids(&ids), steam.fake_app_ids(&ids), status)
            },
            move |(live, disk, app_ids, fake_ids, status)| {
                app.show_status(status);
                if !app.pending.borrow().is_empty() || app.saving.get() {
                    return;
                }
                let mut changed = app.app_ids.replace(app_ids.clone()) != app_ids;
                if app.fake_ids.replace(fake_ids.clone()) != fake_ids {
                    changed = true;
                }
                for g in app.games.borrow_mut().iter_mut() {
                    let (options, tool) = if let Some(d) = live.as_ref().and_then(|l| l.get(&g.id)) {
                        let tool = (!is_native_tool(&d.tool)).then(|| d.tool.clone());
                        (d.options.clone(), tool)
                    } else if let Some(d) = disk.iter().find(|d| d.id == g.id) {
                        (d.options.clone(), d.tool.clone())
                    } else {
                        continue;
                    };
                    if g.options != options || g.tool != tool {
                        (g.options, g.tool) = (options, tool);
                        changed = true;
                    }
                }
                if changed {
                    app.refresh();
                    app.show_rows();
                    app.check_fix();
                    app.update_online_display();
                }
            },
        );
    }

    fn closing(self: &Rc<Self>) -> glib::Propagation {
        let changes = self.pending.borrow().clone();
        if self.leaving.get() || changes.is_empty() {
            return glib::Propagation::Proceed;
        }
        // The last toggle may still be waiting for its timer: store it now.
        match self.steam.save(&changes) {
            Ok(Saved::Live | Saved::File | Saved::Game) => glib::Propagation::Proceed,
            Ok(Saved::SteamBusy) => {
                self.ask_restart(true);
                glib::Propagation::Stop
            }
            Err(e) => {
                let d = adw::AlertDialog::new(Some(self.t("Changes weren't saved", "لم تُحفظ التغييرات")), Some(&e));
                d.add_response("stay", self.t("Go back", "رجوع"));
                d.add_response("quit", self.t("Close anyway", "إغلاق على أي حال"));
                d.set_response_appearance("quit", adw::ResponseAppearance::Destructive);
                self.ask(d);
                glib::Propagation::Stop
            }
        }
    }

    fn ask(self: &Rc<Self>, d: adw::AlertDialog) {
        d.set_close_response("stay");
        let app = self.clone();
        d.connect_response(None, move |_, r| match r {
            "quit" => app.quit(),
            "restart" => app.restart_steam(false),
            "restart-quit" => app.restart_steam(true),
            _ => {}
        });
        d.present(Some(&self.window));
    }

    fn quit(&self) {
        self.leaving.set(true);
        self.window.close();
    }

    fn ask_restart(self: &Rc<Self>, then_quit: bool) {
        let d = adw::AlertDialog::new(
            Some(self.t("Restart Steam to save?", "إعادة تشغيل Steam للحفظ؟")),
            Some(self.t(
                "Steam replaces these settings when it closes, so it has to be closed while saving. It opens again right after.",
                "برنامج Steam يستبدل هذه الإعدادات عند إغلاقه، لذلك يجب إغلاقه أثناء الحفظ، وسيفتح من جديد بعدها مباشرة.",
            )),
        );
        d.add_response("stay", self.t("Cancel", "إلغاء"));
        if then_quit {
            d.add_response("quit", self.t("Discard changes", "تجاهل التغييرات"));
            d.set_response_appearance("quit", adw::ResponseAppearance::Destructive);
        }
        let yes = if then_quit { "restart-quit" } else { "restart" };
        d.add_response(yes, self.t("Restart Steam", "إعادة التشغيل"));
        d.set_response_appearance(yes, adw::ResponseAppearance::Suggested);
        self.ask(d);
    }

    fn restart_steam(self: &Rc<Self>, then_quit: bool) {
        let changes = self.pending.borrow().clone();
        self.toast(self.t("Closing Steam…", "جارٍ إغلاق Steam…"));
        let (app, steam, sent) = (self.clone(), self.steam.clone(), changes.clone());
        background(move || steam.stop_and_save(&sent), move |result| match result {
            Ok(()) => {
                app.pending.borrow_mut().forget(&changes);
                app.ui().saved.set_text(app.t("Saved ✓", "تم الحفظ ✓"));
                app.show_status(Status::Closed);
                let started = app.open_steam(app.play_next.take());
                if !started {
                    app.toast(app.t("Saved. Please open Steam yourself.", "تم الحفظ. افتح Steam بنفسك."));
                } else if then_quit {
                    app.quit();
                }
            }
            Err(e) => {
                app.play_next.take();
                match e {
                    StopError::GameRunning => app.toast(app.t("Close your game first.", "أغلق اللعبة أولًا.")),
                    StopError::Timeout => app.toast(app.t("Steam is still open. Close it yourself, then try again.", "برنامج Steam ما زال مفتوحًا. أغلقه بنفسك ثم حاول مرة ثانية.")),
                    StopError::Other(e) => app.toast(&e),
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "ui_test.rs"]
mod tests;
