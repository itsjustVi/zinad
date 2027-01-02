mod appid;
mod backdrop;
mod fix;
mod launch;
mod live;
mod onlinefix;
mod options;
mod protondb;
mod saves;
mod slsteam;
mod steam;
mod themes;
mod tiles;
mod ui;
mod vdf;

use adw::prelude::*;
use gtk::glib;

pub const ID: &str = "io.github.zinad.Zinad";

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
    app.connect_startup(|_| themes::start());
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
