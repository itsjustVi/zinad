mod backdrop;
mod fix;
mod launch;
mod live;
mod options;
mod protondb;
mod saves;
mod steam;
mod tiles;
mod ui;
mod vdf;

use adw::prelude::*;
use gtk::{gdk, glib};

pub const ID: &str = "io.github.zinad.Zinad";

const DARK: &str = ":root {
  --window-bg-color: #0b0c0e; --view-bg-color: #0b0c0e; --headerbar-bg-color: #0b0c0e; --window-fg-color: #f5f5f7;
  --sidebar-bg-color: rgba(11,12,14,.55); --sidebar-backdrop-color: rgba(11,12,14,.55); --sidebar-border-color: transparent;
  --glass: rgba(255,255,255,.07); --glass-up: rgba(255,255,255,.13); --veil: rgba(11,12,14,.5);
  --card-bg-color: #1c1d21; --dialog-bg-color: #131417; --popover-bg-color: #1f2025;
}";
const LIGHT: &str = ":root {
  --window-bg-color: #f7f7f9; --view-bg-color: #f7f7f9; --headerbar-bg-color: #f7f7f9; --window-fg-color: #141518;
  --sidebar-bg-color: rgba(255,255,255,.5); --sidebar-backdrop-color: rgba(255,255,255,.5); --sidebar-border-color: transparent;
  --glass: rgba(255,255,255,.55); --glass-up: rgba(255,255,255,.85); --veil: rgba(255,255,255,.7);
  --card-bg-color: #ffffff; --dialog-bg-color: #f1f1f4;
}";

fn load_css() {
    let provider = gtk::CssProvider::new();
    let style = adw::StyleManager::default();
    let apply = {
        let provider = provider.clone();
        move |s: &adw::StyleManager| {
            let colors = if s.is_dark() { DARK } else { LIGHT };
            provider.load_from_string(&format!("{colors}\n{}", include_str!("../data/style.css")));
        }
    };
    apply(&style);
    style.connect_dark_notify(apply);
    let display = gdk::Display::default().expect("a display");
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

fn no_steam(app: &adw::Application, ar: bool) {
    let (title, text) = if ar {
        ("لم يتم العثور على Steam", "ثبّت Steam وسجّل الدخول مرة واحدة، ثم افتح البرنامج من جديد.")
    } else {
        ("Steam wasn't found", "Install Steam and sign in once, then open this app again.")
    };
    let page = adw::StatusPage::builder()
        .icon_name("dialog-warning-symbolic").title(title).description(text).build();
    let view = adw::ToolbarView::builder().content(&page).build();
    view.add_top_bar(&adw::HeaderBar::new());
    adw::ApplicationWindow::builder()
        .application(app).title("Zinad").default_width(520).default_height(400).content(&view)
        .build().present();
}

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(ID).build();
    app.connect_startup(|_| load_css());
    app.connect_activate(|app| {
        if let Some(w) = app.active_window() {
            return w.present();
        }
        let lang = ui::saved_lang();
        match steam::Steam::find() {
            Some(s) => {
                ui::App::start(app, s, lang);
            }
            None => no_steam(app, lang == ui::Lang::Ar),
        }
    });
    app.run()
}
