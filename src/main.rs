mod fix;
mod launch;
mod live;
mod options;
mod saves;
mod steam;
mod ui;
mod vdf;

use adw::prelude::*;
use gtk::{gdk, glib};

pub const ID: &str = "io.github.zinad.Zinad";

const DARK: &str = ":root {
  --window-bg-color: #121518; --view-bg-color: #121518; --headerbar-bg-color: #121518;
  --sidebar-bg-color: #181c20; --sidebar-backdrop-color: #181c20; --card-bg-color: #20252b;
  --dialog-bg-color: #181c20; --popover-bg-color: #282e35;
  --accent-bg-color: #ff6a26; --accent-fg-color: #1d0b02; --accent-color: #ff9152;
}";
const LIGHT: &str = ":root {
  --window-bg-color: #eceef1; --view-bg-color: #eceef1; --headerbar-bg-color: #eceef1;
  --sidebar-bg-color: #e0e4e8; --sidebar-backdrop-color: #e0e4e8; --card-bg-color: #ffffff;
  --accent-bg-color: #c43c00; --accent-fg-color: #ffffff; --accent-color: #ad3500;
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
