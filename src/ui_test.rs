//! Drives the real window on an offscreen display. Run with tests/ui.sh.
use super::*;
use std::time::Instant;

thread_local!(static SIZE: Cell<(i32, i32)> = const { Cell::new((1180, 860)) });

fn spin(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    let ctx = glib::MainContext::default();
    while Instant::now() < end {
        if !ctx.iteration(false) {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn shot(app: &App, name: &str) {
    let Some(dir) = std::env::var_os("ZINAD_SHOTS") else { return };
    // The offscreen server produces no frames, so lay out and draw by hand.
    let (width, height) = SIZE.get();
    let child = app.window.first_child().unwrap();
    for _ in 0..4 {
        child.queue_resize();
        child.measure(gtk::Orientation::Horizontal, -1);
        child.measure(gtk::Orientation::Vertical, width);
        child.allocate(width, height, -1, None);
        spin(60);
    }
    // The server may have put its own window size back in the meantime.
    child.queue_resize();
    child.measure(gtk::Orientation::Horizontal, -1);
    child.measure(gtk::Orientation::Vertical, width);
    child.allocate(width, height, -1, None);
    let snap = gtk::Snapshot::new();
    let bg = if adw::StyleManager::default().is_dark() { "#0b0c0e" } else { "#f7f7f9" };
    let area = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    snap.append_color(&bg.parse().unwrap(), &area);
    app.window.snapshot_child(&child, &snap);
    let r = gtk::gsk::CairoRenderer::new();
    r.realize(gdk::Surface::NONE).unwrap();
    r.render_texture(snap.to_node().unwrap(), None)
        .save_to_png(PathBuf::from(dir).join(format!("{name}.png")))
        .unwrap();
    r.unrealize();
}

fn row(app: &App, cmd: &str) -> usize {
    app.ui().rows.iter().position(|r| r.cmd.text().starts_with(cmd)).unwrap_or_else(|| panic!("no {cmd}"))
}

fn visible(app: &App) -> Vec<String> {
    let ui = app.ui();
    ui.rows.iter().filter(|r| r.row.is_visible()).map(|r| r.cmd.text().to_string()).collect()
}

fn stored(app: &App) -> String {
    let id = app.games.borrow()[app.sel.get()].id;
    app.steam.games().into_iter().find(|g| g.id == id).unwrap().options
}

fn pick_game(app: &App, name: &str) {
    let i = app.games.borrow().iter().position(|g| g.name.starts_with(name)).unwrap();
    app.ui().games.select_row(app.ui().games.row_at_index(i as i32).as_ref());
    spin(150);
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn walkthrough() {
    assert!(std::env::var_os("ZINAD_STEAM_ROOT").is_some(), "never run against the real Steam");
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(900);
    let ui = app.ui();

    // Switches write to the file, and other text in the line survives.
    pick_game(&app, "Risk of Rain 2");
    shot(&app, "1-en-popular");
    app.edited("PROTON_ENABLE_WAYLAND=1 MANGOHUD=1 gamemoderun %command%".into(), 0);
    spin(300);
    let before = stored(&app);
    let i = row(&app, "WINEDLLOVERRIDES=\"winhttp");
    ui.rows[i].switch.set_active(true);
    spin(500);
    assert_eq!(stored(&app), "PROTON_ENABLE_WAYLAND=1 MANGOHUD=1 WINEDLLOVERRIDES=\"winhttp=n,b\" gamemoderun %command%");
    ui.rows[i].switch.set_active(false);
    spin(500);
    assert_eq!(stored(&app), before);

    // Picking a value of an active option rewrites it.
    let i = row(&app, "DXVK_FRAME_RATE");
    ui.rows[i].switch.set_active(true);
    spin(300);
    assert!(stored(&app).contains("DXVK_FRAME_RATE=60 "), "{}", stored(&app));
    ui.rows[i].drop.as_ref().unwrap().0.set_selected(6);
    spin(500);
    assert!(stored(&app).contains("DXVK_FRAME_RATE=144 "), "{}", stored(&app));
    ui.rows[i].switch.set_active(false);
    spin(400);
    assert_eq!(stored(&app), before);

    // Play waits until the last change is stored, then starts the game once.
    let id = app.games.borrow()[app.sel.get()].id;
    let i = row(&app, "PROTON_LOG");
    ui.rows[i].switch.set_active(true);
    ui.play.emit_clicked();
    assert!(app.started.borrow().is_empty());
    spin(500);
    assert_eq!(*app.started.borrow(), [id]);
    assert!(stored(&app).contains("PROTON_LOG=1"), "{}", stored(&app));
    assert!(!ui.play.is_sensitive());
    ui.rows[i].switch.set_active(false);
    spin(400);
    assert_eq!(stored(&app), before);

    // The rating comes from the last answer of ProtonDB.
    assert_eq!(ui.rating_text.text(), "Platinum · ProtonDB");
    assert!(ui.gem.has_css_class("platinum") && ui.rating.tooltip_text().unwrap().contains("1163"));

    // Editing by hand moves the switches, but only once confirmed.
    let type_in = |s: &str| {
        ui.edit.emit_clicked();
        ui.entry.set_text(s);
    };
    type_in("PROTON_LOG=1 %command% -novid");
    spin(400);
    assert_eq!(stored(&app), before);
    ui.entry.emit_activate();
    spin(400);
    assert_eq!(ui.line.text(), "PROTON_LOG=1 %command% -novid");
    assert_eq!(stored(&app), "PROTON_LOG=1 %command% -novid");
    assert!(ui.rows[row(&app, "PROTON_LOG")].switch.is_active());
    assert!(ui.rows[row(&app, "-novid")].switch.is_active());
    assert!(!ui.rows[row(&app, "gamemoderun")].switch.is_active());

    // Options in one group replace each other.
    ui.rows[row(&app, "-dx11")].switch.set_active(true);
    ui.rows[row(&app, "-dx12")].switch.set_active(true);
    spin(400);
    assert_eq!(stored(&app), "PROTON_LOG=1 %command% -novid -dx12");
    type_in(&before);
    ui.edit.emit_clicked();
    spin(400);
    assert_eq!(stored(&app), before);

    // The missing %command% is spotted and repaired.
    pick_game(&app, "Cuphead");
    assert_eq!(ui.rating_text.text(), "ProtonDB");
    app.edited("gamemoderun".into(), 0);
    spin(300);
    assert!(ui.fix.is_visible());
    shot(&app, "2-en-fix");
    ui.fix.last_child().and_downcast::<gtk::Button>().unwrap().emit_clicked();
    spin(500);
    assert!(!ui.fix.is_visible());
    assert_eq!(stored(&app), "gamemoderun %command%");

    // A filter with nothing for the next game falls back to Popular.
    ui.chips.iter().find(|c| c.0 == Filter::Cat(Cat::Mods)).unwrap().1.set_active(true);

    // Native games only get options that apply to them.
    pick_game(&app, "Project Zomboid");
    assert_eq!(ui.rating_text.text(), "Native · ProtonDB");
    assert!(app.filter.get() == Filter::Popular && !visible(&app).is_empty());
    ui.chips[2].1.set_active(true);
    spin(50);
    let v = visible(&app);
    assert!(v.iter().any(|c| c.starts_with("SDL_")) && !v.iter().any(|c| c.starts_with("PROTON_")));
    // Let the colours finish changing.
    spin(900);
    shot(&app, "3-en-native-all");

    // Search, in both languages at once.
    ui.search.set_text("fps limit");
    spin(200);
    assert!(visible(&app).iter().any(|c| c.contains("fps_limit")));
    ui.search.set_text("zzzz");
    spin(200);
    assert!(ui.empty.is_visible());

    // Arabic.
    app.switch_language();
    spin(400);
    let ui = app.ui();
    assert_eq!(app.window.direction(), gtk::TextDirection::Rtl);
    pick_game(&app, "Cyberpunk");
    ui.chips[0].1.set_active(true);
    shot(&app, "4-ar-popular");
    ui.search.set_text("تقطيع");
    spin(200);
    assert!(visible(&app).iter().any(|c| c.starts_with("LD_PRELOAD")));
    shot(&app, "5-ar-search");
    ui.search.set_text("");
    spin(200);
    ui.chips.iter().find(|c| c.0 == Filter::Cat(Cat::Upscale)).unwrap().1.set_active(true);
    shot(&app, "6-ar-upscale");

    // Closing right after a click must not lose it.
    app.edited("WINEDLLOVERRIDES=\"winmm=n,b\" gamemoderun %command%".into(), 0);
    spin(300);
    let i = row(&app, "PROTON_LOG");
    ui.rows[i].switch.set_active(true);
    app.window.close();
    assert!(stored(&app).starts_with("WINEDLLOVERRIDES=\"winmm=n,b\" PROTON_LOG=1 gamemoderun %command%"), "{}", stored(&app));
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn light_and_narrow() {
    assert!(std::env::var_os("ZINAD_STEAM_ROOT").is_some());
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test2").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceLight);
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(900);
    pick_game(&app, "KINGDOM");
    // Everything must fit the narrowest window, 360 minus the side margins.
    for w in [app.ui().proton.upcast_ref::<gtk::Widget>(), app.ui().fix.upcast_ref()] {
        let min = w.measure(gtk::Orientation::Horizontal, -1).0;
        assert!(min <= 320, "{min} is too wide");
    }
    app.filter.set(Filter::Cat(Cat::Gamescope));
    app.show_rows();
    shot(&app, "7-light");
    SIZE.set((420, 860));
    // Breakpoints are not applied offscreen.
    app.split.set_collapsed(true);
    app.split.add_css_class("narrow");
    for f in [Filter::Popular, Filter::All] {
        app.filter.set(f);
        app.show_rows();
        let min = app.ui().page.measure(gtk::Orientation::Horizontal, -1).0;
        assert!(min <= 360, "{f:?}: {min} is too wide");
    }
    app.filter.set(Filter::Popular);
    app.show_rows();
    app.split.set_show_content(true);
    spin(500);
    shot(&app, "8-narrow");
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn proton_change() {
    let root = PathBuf::from(std::env::var_os("ZINAD_STEAM_ROOT").expect("never run against the real Steam"));
    assert!(std::env::var_os("XDG_DATA_HOME").is_some_and(|d| !PathBuf::from(d).starts_with(glib::home_dir())));
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test3").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(700);
    let ui = app.ui();
    let id = 1145360;
    let pfx = root.join("steamapps/compatdata/1145360/pfx");
    let tool = |app: &App| app.steam.games().into_iter().find(|g| g.id == id).unwrap().tool.unwrap();
    let pick = |name: &str| {
        let i = app.tools.iter().position(|t| t == name).unwrap_or_else(|| panic!("{name} in {:?}", app.tools));
        ui.proton_drop.set_selected(i as u32);
        spin(500);
    };
    println!("installed: {:?}", app.tools);

    // Native games have nothing to choose.
    pick_game(&app, "Project Zomboid");
    assert!(!ui.proton.is_visible());

    pick_game(&app, "Hades");
    assert_eq!(tool(&app), "proton_experimental");
    assert!(ui.proton.is_visible() && !ui.proton_restore.is_visible());
    let wayland = &ui.rows[row(&app, "PROTON_ENABLE_WAYLAND")];
    assert!(wayland.note.is_visible());

    // Same prefix version: no question asked, saves backed up, warning gone.
    pick("Proton-GE Latest");
    assert!(app.window.visible_dialog().is_none());
    assert_eq!(tool(&app), "Proton-GE Latest");
    assert_eq!(saves::list(id).len(), 1);
    assert!(ui.proton_restore.is_visible() && !wayland.note.is_visible());
    let others = app.steam.games().into_iter().find(|g| g.id == 632360).unwrap();
    assert_eq!(others.tool.as_deref(), Some("proton_experimental"));
    shot(&app, "p1-ge");

    // Older: must ask, and refusing changes nothing.
    let answer = |r: &str| {
        let d = app.window.visible_dialog().expect("a warning").downcast::<adw::AlertDialog>().unwrap();
        d.emit_by_name_with_details::<()>("response", glib::Quark::from_str(r), &[&r]);
        d.force_close();
        spin(500);
    };
    pick("proton_10");
    assert_eq!(tool(&app), "Proton-GE Latest");
    answer("stay");
    assert_eq!(tool(&app), "Proton-GE Latest");
    assert_eq!(app.tools[ui.proton_drop.selected() as usize], "Proton-GE Latest");
    assert_eq!(saves::list(id).len(), 1);
    pick("proton_10");
    answer("go");
    assert_eq!(tool(&app), "proton_10");
    assert_eq!(saves::list(id).len(), 2);

    // Lose the registry like an old Proton would, then restore from the app.
    std::fs::remove_file(pfx.join("user.reg")).unwrap();
    ui.proton_restore.emit_clicked();
    spin(200);
    answer("go");
    assert_eq!(std::fs::read_to_string(pfx.join("user.reg")).unwrap(), "progress\n");
    // That made a third backup, so the old two are gone.
    assert_eq!(saves::list_all().len(), 1);
    assert_eq!(std::fs::read_to_string(pfx.join("drive_c/users/steamuser/Saved Games/slot1.sav")).unwrap(), "level 9\n");

    // If the backup cannot be made, Proton must not change.
    let store = PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap()).join("zinad/saves/632360");
    std::fs::write(&store, "in the way").unwrap();
    pick_game(&app, "Risk of Rain 2");
    pick("Proton-GE Latest");
    spin(400);
    assert_eq!(app.steam.games().into_iter().find(|g| g.id == 632360).unwrap().tool.as_deref(), Some("proton_experimental"));
    assert_eq!(app.tools[ui.proton_drop.selected() as usize], "proton_experimental");

    // Clearing deletes the copies and leaves the game's own saves alone.
    pick_game(&app, "Hades");
    shot(&app, "p3-buttons");
    ui.proton_clear.emit_clicked();
    spin(200);
    answer("stay");
    assert_eq!(saves::list_all().len(), 1);
    ui.proton_clear.emit_clicked();
    spin(200);
    shot(&app, "p4-clear");
    answer("go");
    assert!(saves::list_all().is_empty());
    assert!(!ui.proton_clear.is_visible() && !ui.proton_restore.is_visible());
    assert_eq!(std::fs::read_to_string(pfx.join("drive_c/users/steamuser/Saved Games/slot1.sav")).unwrap(), "level 9\n");

    pick("Proton-CachyOS Latest");
    app.switch_language();
    spin(300);
    pick_game(&app, "Hades");
    shot(&app, "p2-ar");
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn fix_so() {
    let root = PathBuf::from(std::env::var_os("ZINAD_STEAM_ROOT").expect("never run against the real Steam"));
    let data = PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
    assert!(!data.starts_with(glib::home_dir()) && !root.starts_with(glib::home_dir()));
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test4").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(700);
    let ui = app.ui();
    let common = root.join("steamapps/common");
    let read = |p: &str| std::fs::read_to_string(common.join(p)).ok();
    let vi = row(&app, "LD_AUDIT=./fix.so");
    let flip = |on: bool| {
        ui.rows[vi].switch.set_active(on);
        spin(500);
    };
    let start = |name: &str, options: &str| {
        pick_game(&app, name);
        app.edited(options.into(), 0);
        spin(400);
    };

    // A Proton game that starts in a folder of its own gets both copies.
    start("Hades", "MANGOHUD=1 gamemoderun %command%");
    assert_eq!(visible(&app)[0], "LD_AUDIT=./fix.so");
    flip(true);
    assert_eq!(stored(&app), "MANGOHUD=1 LD_AUDIT=./fix.so gamemoderun %command%");
    assert_eq!(read("Hades/fix.so").as_deref(), Some("stand-in\n"));
    assert_eq!(read("Hades/x64Vk/fix.so").as_deref(), Some("stand-in\n"));
    assert!(!ui.rows[vi].note.get_visible(), "{}", ui.rows[vi].note.text());
    shot(&app, "v1-on");
    // Another option leaves it in place, and turning it off takes it out.
    let hud = row(&app, "MANGOHUD=1");
    ui.rows[hud].switch.set_active(false);
    spin(500);
    assert!(read("Hades/fix.so").is_some());
    flip(false);
    assert_eq!(stored(&app), "gamemoderun %command%");
    assert!(read("Hades/fix.so").is_none() && read("Hades/x64Vk/fix.so").is_none());

    // A native game, with a file the user put there.
    start("Project Zomboid", "");
    std::fs::write(common.join("ProjectZomboid/fix.so"), "by hand").unwrap();
    flip(true);
    assert_eq!(stored(&app), "LD_AUDIT=./fix.so %command%");
    flip(false);
    assert_eq!(stored(&app), "");
    assert_eq!(read("ProjectZomboid/fix.so").as_deref(), Some("by hand"));

    // Clearing all options removes the copy too.
    start("Cuphead", "");
    flip(true);
    assert!(read("Cuphead/fix.so").is_some());
    app.clear();
    spin(500);
    assert!(read("Cuphead/fix.so").is_none());

    // On, but the file is gone: say so.
    flip(true);
    std::fs::remove_file(common.join("Cuphead/fix.so")).unwrap();
    pick_game(&app, "Hades");
    pick_game(&app, "Cuphead");
    spin(300);
    assert!(ui.rows[vi].note.get_visible());
    flip(false);

    // Without Zinad's file nothing is turned on.
    std::fs::remove_file(data.join("zinad/fix.so")).unwrap();
    flip(true);
    assert_eq!(stored(&app), "");
    assert!(!ui.rows[vi].switch.is_active());
    // ... and there is no switch for it at all.
    pick_game(&app, "Hades");
    assert!(!visible(&app).iter().any(|c| c.starts_with("LD_AUDIT")));
    std::fs::write(data.join("zinad/fix.so"), "stand-in").unwrap();
    pick_game(&app, "Cuphead");
    assert_eq!(visible(&app)[0], "LD_AUDIT=./fix.so");

    // Opening a Zinad that came with a newer file updates the game.
    flip(true);
    assert_eq!(read("Cuphead/fix.so").as_deref(), Some("stand-in"));
    std::fs::write(data.join("zinad/fix.so"), "newer").unwrap();
    let again = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(500);
    assert_eq!(read("Cuphead/fix.so").as_deref(), Some("newer"));
    again.window.destroy();
    flip(false);
    assert!(read("Cuphead/fix.so").is_none());

    app.switch_language();
    spin(300);
    pick_game(&app, "Hades");
    shot(&app, "v2-ar");
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn copy_options() {
    let root = PathBuf::from(std::env::var_os("ZINAD_STEAM_ROOT").expect("never run against the real Steam"));
    assert!(std::env::var_os("XDG_DATA_HOME").is_some_and(|d| !PathBuf::from(d).starts_with(glib::home_dir())));
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test5").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(900);
    let start = |name: &str, options: &str| {
        pick_game(&app, name);
        app.edited(options.into(), 0);
        spin(400);
    };
    let of = |name: &str| app.steam.games().into_iter().find(|g| g.name.starts_with(name)).unwrap().options;
    let shot_dialog = |d: &CopyDialog, name: &str| {
        let Some(dir) = std::env::var_os("ZINAD_SHOTS") else { return };
        // Dialogs are not drawn offscreen, so borrow the content for a plain window.
        let view = d.dialog.child().unwrap();
        d.dialog.set_child(gtk::Widget::NONE);
        let window = adw::Window::builder().content(&view).default_width(480).default_height(860).build();
        window.present();
        let child = window.first_child().unwrap();
        for _ in 0..4 {
            child.queue_resize();
            child.measure(gtk::Orientation::Horizontal, -1);
            child.measure(gtk::Orientation::Vertical, 480);
            child.allocate(480, 860, -1, None);
            spin(60);
        }
        let snap = gtk::Snapshot::new();
        snap.append_color(&"#131417".parse().unwrap(), &gtk::graphene::Rect::new(0.0, 0.0, 480.0, 860.0));
        window.snapshot_child(&child, &snap);
        let r = gtk::gsk::CairoRenderer::new();
        r.realize(gdk::Surface::NONE).unwrap();
        if let Some(node) = snap.to_node() {
            r.render_texture(node, None).save_to_png(PathBuf::from(dir).join(format!("{name}.png"))).unwrap();
        }
        r.unrealize();
        window.set_content(gtk::Widget::NONE);
        d.dialog.set_child(Some(&view));
        window.destroy();
    };

    let mods = "WINEDLLOVERRIDES=\"winhttp=n,b\" MANGOHUD=0 %command%";
    start("Cuphead", mods);
    start("Project Zomboid", "-novid");
    start("Hades", "");
    assert!(!app.ui().copy_to.get_visible());
    start("Hades", "FOO=1 PROTON_ENABLE_WAYLAND=1 MANGOHUD=1 WINEDLLOVERRIDES=\"winmm=n,b\" LD_AUDIT=./fix.so gamemoderun %command% -dx11");
    assert!(app.ui().copy_to.get_visible());
    shot(&app, "c0-button");

    let d = app.ask_copy();
    spin(300);
    let pick = |d: &CopyDialog, name: &str| {
        d.games.iter().find(|(_, r, _)| r.title().starts_with(name)).unwrap().2.set_active(true);
    };
    let ticked = |d: &CopyDialog| -> Vec<String> {
        d.picks.iter().filter(|(.., c)| c.is_active()).map(|(o, v, _)| o.kind.show(v)).collect()
    };
    let on = ticked(&d);
    assert!(on.iter().any(|c| c == "LD_AUDIT=./fix.so") && on.iter().any(|c| c == "gamemoderun"));
    assert!(!on.iter().any(|c| c.contains("winmm") || c.contains("-dx11")), "{on:?}");
    assert!(!d.go.is_sensitive());
    // The app's own styles must not leak into the rows.
    for (_, r, _) in &d.games {
        let height = r.measure(gtk::Orientation::Vertical, 440).0;
        assert!(height < 100, "{}: {height} is too tall", r.title());
    }
    pick(&d, "Cuphead");
    pick(&d, "Project Zomboid");
    assert_eq!(d.go.label().unwrap(), "Copy to 2 games");
    shot_dialog(&d, "c1-copy");
    d.go.emit_clicked();
    spin(700);
    // Mods and the game's own arguments stay; Proton options skip a Linux game.
    let cup = of("Cuphead");
    for part in ["WINEDLLOVERRIDES=\"winhttp=n,b\"", "MANGOHUD=1", "PROTON_ENABLE_WAYLAND=1", "LD_AUDIT=./fix.so", "gamemoderun %command%"] {
        assert!(cup.contains(part), "{part} in {cup}");
    }
    assert!(!cup.contains("winmm") && !cup.contains("dx11") && !cup.contains("FOO") && !cup.contains("MANGOHUD=0"), "{cup}");
    let zomboid = of("Project Zomboid");
    assert!(zomboid.contains("MANGOHUD=1") && zomboid.ends_with("gamemoderun %command% -novid"), "{zomboid}");
    assert!(!zomboid.contains("PROTON_"), "{zomboid}");
    assert!(root.join("steamapps/common/Cuphead/fix.so").exists());
    assert!(root.join("steamapps/common/ProjectZomboid/fix.so").exists());

    // Both have everything now, so they can't be picked again.
    let d = app.ask_copy();
    spin(200);
    let row = &d.games.iter().find(|(_, r, _)| r.title().starts_with("Cuphead")).unwrap().1;
    assert!(!row.is_sensitive());
    assert_eq!(row.subtitle().unwrap(), "Already has these");
    // Select all follows the search.
    d.search.set_text("cup");
    spin(300);
    d.all.emit_clicked();
    assert!(!d.go.is_sensitive());
    d.search.set_text("");
    spin(300);
    d.all.emit_clicked();
    assert!(d.games.iter().all(|(_, r, c)| c.is_active() == r.is_sensitive()));
    d.dialog.close();
    spin(200);

    // Undo skips a game that was changed after the copy.
    start("Project Zomboid", "gamemoderun %command%");
    app.undo_copy(&[
        Copied { id: 268910, old: mods.into(), new: cup },
        Copied { id: 108600, old: "-novid".into(), new: zomboid },
    ]);
    spin(700);
    assert_eq!(of("Cuphead"), mods);
    assert_eq!(of("Project Zomboid"), "gamemoderun %command%");
    assert!(!root.join("steamapps/common/Cuphead/fix.so").exists());

    app.switch_language();
    spin(300);
    pick_game(&app, "Hades");
    let d = app.ask_copy();
    spin(300);
    pick(&d, "Cuphead");
    shot_dialog(&d, "c2-ar");
    d.dialog.close();
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn app_id() {
    let root = PathBuf::from(std::env::var_os("ZINAD_STEAM_ROOT").expect("never run against the real Steam"));
    assert!(!root.starts_with(glib::home_dir()));
    // A registry like the one Proton makes.
    let reg = root.join("steamapps/compatdata/1145360/pfx/user.reg");
    let clean = "WINE REGISTRY Version 2\n\n[Environment] 1\n\"TEMP\"=\"C:\\\\Temp\"\n\n[Software\\\\Hades] 1\n\"Level\"=\"9\"\n";
    std::fs::write(&reg, clean).unwrap();
    // SLSsteam's config, with an unrelated Spacewar mapping and other settings.
    let config_root = PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").expect("sandbox config"));
    assert!(!config_root.starts_with(glib::home_dir()));
    let slsteam_cfg = config_root.join("SLSsteam/config.yaml");
    std::fs::create_dir_all(slsteam_cfg.parent().unwrap()).unwrap();
    let slsteam_clean = "FakeAppIds:\n  570: 480\n\nLogLevel: 2\n";
    std::fs::write(&slsteam_cfg, slsteam_clean).unwrap();
    let fake = |id: u32| crate::slsteam::read(id);
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test6").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(700);
    let ui = app.ui();
    let tile = &ui.app_id;
    let set = || appid::read(reg.parent().unwrap());

    pick_game(&app, "Hades");
    let options = stored(&app);
    assert!(tile.row.is_visible() && tile.switch.is_sensitive() && !tile.switch.is_active());
    assert_eq!(tile.entry.text(), "480");
    shot(&app, "a1-off");

    // On: 480, and nothing in the launch options.
    let on_before = app.count_on(&app.games.borrow()[app.sel.get()].clone());
    tile.switch.set_active(true);
    spin(500);
    assert_eq!(set(), Some(480));
    assert_eq!(fake(1145360), Some(480));
    assert_eq!(fake(570), Some(480));
    assert_eq!(stored(&app), options);
    assert_eq!(app.count_on(&app.games.borrow()[app.sel.get()].clone()), on_before + 1);
    assert!(app.pending.borrow().is_empty() && app.status.get() == Status::Closed);
    shot(&app, "a2-on");

    // Another number counts once typed; half a number or none does not.
    tile.entry.set_text("");
    spin(900);
    assert!(tile.entry.has_css_class("wrong"));
    assert_eq!(set(), Some(480));
    tile.entry.set_text("620");
    assert!(!tile.entry.has_css_class("wrong"));
    tile.entry.emit_activate();
    spin(400);
    assert_eq!(set(), Some(620));
    assert_eq!(fake(1145360), Some(620));

    // It is remembered per game, and other games start from 480.
    pick_game(&app, "Risk of Rain 2");
    assert!(!tile.switch.is_active());
    assert_eq!(tile.entry.text(), "480");
    pick_game(&app, "Hades");
    assert!(tile.switch.is_active());
    assert_eq!(tile.entry.text(), "620");

    // Play stores a waiting change first.
    tile.entry.set_text("730");
    ui.play.emit_clicked();
    spin(500);
    assert_eq!(set(), Some(730));
    assert_eq!(fake(1145360), Some(730));
    assert_eq!(*app.started.borrow(), [1145360]);

    // Off: the registry is as it was, and SLSsteam keeps everything else.
    tile.switch.set_active(false);
    spin(500);
    assert_eq!(std::fs::read_to_string(&reg).unwrap(), clean);
    assert_eq!(fake(1145360), None);
    assert_eq!(fake(570), Some(480));
    let sls = std::fs::read_to_string(&slsteam_cfg).unwrap();
    assert!(sls.contains("LogLevel: 2") && sls.contains("570: 480"), "{sls}");

    // A native game gets it in its launch options, and in SLSsteam too.
    pick_game(&app, "Project Zomboid");
    app.edited("MANGOHUD=1 gamemoderun %command%".into(), 0);
    spin(300);
    assert!(tile.switch.is_sensitive() && !tile.switch.is_active() && !tile.note.is_visible());
    tile.switch.set_active(true);
    spin(500);
    assert_eq!(stored(&app), "MANGOHUD=1 SteamAppId=480 gamemoderun %command%");
    assert_eq!(fake(108600), Some(480));
    assert!(tile.switch.is_active() && app.app_ids.borrow().is_empty());
    tile.entry.set_text("620");
    tile.entry.emit_activate();
    spin(400);
    assert_eq!(stored(&app), "MANGOHUD=1 SteamAppId=620 gamemoderun %command%");
    assert_eq!(fake(108600), Some(620));
    shot(&app, "a5-native");
    tile.switch.set_active(false);
    spin(400);
    assert_eq!(stored(&app), "MANGOHUD=1 gamemoderun %command%");
    assert_eq!(fake(108600), None);

    // Typed by hand for a Proton game: shown, and gone when turned off.
    pick_game(&app, "Hades");
    app.edited(appid::with_options(&options, Some(480)), 0);
    spin(300);
    assert!(tile.switch.is_active());
    tile.switch.set_active(false);
    spin(400);
    assert_eq!(stored(&app), options);
    assert_eq!(std::fs::read_to_string(&reg).unwrap(), clean);
    assert_eq!(fake(1145360), None);

    // One that Proton has not run yet.
    pick_game(&app, "Cuphead");
    assert!(!tile.switch.is_sensitive() && tile.note.is_visible() && !tile.entry.get_visible());
    shot(&app, "a3-not-started");

    // Closing right after a click must not lose it.
    pick_game(&app, "Hades");
    app.switch_language();
    spin(300);
    let ui = app.ui();
    ui.app_id.switch.set_active(true);
    shot(&app, "a4-ar");
    app.window.close();
    assert_eq!(set(), Some(480));
    assert_eq!(fake(1145360), Some(480));
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn online_fix() {
    let root = PathBuf::from(std::env::var_os("ZINAD_STEAM_ROOT").expect("never run against the real Steam"));
    let data = PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("sandbox data"));
    let config = PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").expect("sandbox config"));
    assert!(!data.starts_with(glib::home_dir()) && !root.starts_with(glib::home_dir()));
    assert!(!config.starts_with(glib::home_dir()));
    let fixture = PathBuf::from(std::env::var_os("ZINAD_ONLINE_FIX_FIXTURE").expect("sandbox fixture"));
    assert!(!fixture.starts_with(glib::home_dir()));
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test8").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(900);
    let ui = app.ui();
    let common = root.join("steamapps/common");

    // A Linux game is never offered a Windows fix.
    pick_game(&app, "Project Zomboid");
    spin(500);
    assert!(!ui.online.is_visible());

    // A Proton game with no fix says so, and can't be clicked.
    pick_game(&app, "Hades");
    spin(800);
    assert!(ui.online.is_visible());
    assert_eq!(ui.online_label.text().as_str(), "Online Fix unavailable");
    assert!(!ui.online.is_sensitive());
    shot(&app, "o0-unavailable");

    // A Proton game with a fix in the sandbox can install and remove it.
    let game = common.join("Cuphead");
    std::fs::create_dir_all(game.join("Nuts/Binaries/Win64")).unwrap();
    std::fs::write(game.join("steam_api64.dll"), "original api").unwrap();
    std::fs::write(game.join("keep.txt"), "keep").unwrap();
    pick_game(&app, "Cuphead");
    spin(800);
    assert!(ui.online.is_visible());
    assert_eq!(ui.online_label.text().as_str(), "Install Online Fix");
    assert!(ui.online.is_sensitive());
    let face = ui.online.child().unwrap().downcast::<gtk::Box>().unwrap();
    assert!(face.first_child().is_some_and(|w| w.is::<gtk::Image>()));

    let before = "MANGOHUD=1 WINEDLLOVERRIDES=\"winhttp=n,b\" gamemoderun %command% -novid";
    app.edited(before.into(), 0);
    spin(400);
    let id = app.games.borrow()[app.sel.get()].id;
    ui.online.emit_clicked();
    spin(1500);
    assert!(onlinefix::installed(id));
    assert_eq!(ui.online_label.text().as_str(), "Remove Online Fix");
    assert!(ui.online.has_css_class("installed"));
    assert_eq!(stored(&app), "MANGOHUD=1 WINEDLLOVERRIDES=\"winhttp=n,b;winmm=n,b\" gamemoderun %command% -novid");
    assert_eq!(std::fs::read_to_string(game.join("Nuts/Binaries/Win64/OnlineFix.ini")).unwrap(), "fix\n");
    assert_eq!(std::fs::read_to_string(game.join("steam_api64.dll")).unwrap(), "fix api\n");
    assert_eq!(std::fs::read_to_string(game.join("keep.txt")).unwrap(), "keep");
    shot(&app, "o1-installed");

    // The fix edits OnlineFix.ini while running; removing still takes it out,
    // while the game file it replaced is restored.
    std::fs::write(game.join("Nuts/Binaries/Win64/OnlineFix.ini"), "runtime change").unwrap();
    ui.online.emit_clicked();
    spin(1500);
    assert!(!onlinefix::installed(id));
    assert_eq!(ui.online_label.text().as_str(), "Install Online Fix");
    assert!(!ui.online.has_css_class("installed"));
    assert_eq!(stored(&app), before);
    assert_eq!(std::fs::read_to_string(game.join("steam_api64.dll")).unwrap(), "original api");
    assert!(!game.join("Nuts/Binaries/Win64/OnlineFix.ini").exists());
    assert_eq!(std::fs::read_to_string(game.join("keep.txt")).unwrap(), "keep");

    // Installing again does not duplicate an override the user already had.
    app.edited("WINEDLLOVERRIDES=\"OnlineFix64,winmm,dnet=n,b\" %command%".into(), 0);
    spin(400);
    ui.online.emit_clicked();
    spin(1500);
    assert_eq!(stored(&app), "WINEDLLOVERRIDES=\"OnlineFix64,winmm,dnet=n,b\" %command%");
    ui.online.emit_clicked();
    spin(1500);
    assert_eq!(stored(&app), "WINEDLLOVERRIDES=\"OnlineFix64,winmm,dnet=n,b\" %command%");

    app.switch_language();
    spin(400);
    let ui = app.ui();
    assert_eq!(ui.online_label.text().as_str(), "تثبيت إصلاح الأونلاين");
    pick_game(&app, "Hades");
    spin(500);
    assert_eq!(ui.online_label.text().as_str(), "إصلاح الأونلاين غير متوفر");

    // Without SLSsteam's config, Online Fix never makes one.
    assert!(!config.join("SLSsteam/config.yaml").exists());
}

#[test]
#[ignore = "needs tests/ui.sh"]
fn themes() {
    assert!(std::env::var_os("ZINAD_STEAM_ROOT").is_some(), "never run against the real Steam");
    let gtk_app = adw::Application::builder()
        .application_id("io.github.zinad.Test7").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    gtk_app.connect_startup(|_| crate::themes::start());
    gtk_app.register(gio::Cancellable::NONE).unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    let file = glib::user_config_dir().join("zinad/theme");
    assert!(!file.starts_with(glib::home_dir()));
    assert!(themes::current() == Theme::Zinad && !file.exists());
    let app = App::start(&gtk_app, Steam::find().unwrap(), Lang::En);
    spin(900);
    pick_game(&app, "Hades");
    app.edited("MANGOHUD=1 gamemoderun %command%".into(), 0);
    for t in Theme::ALL.into_iter().rev() {
        themes::pick(t);
        app.show_art();
        spin(1500);
        shot(&app, &format!("t-{t:?}"));
        if let Some(p) = t.paint() {
            assert!(app.accent.to_str().contains("--accent-bg-color") && !p.accent[0].is_empty());
        }
        app.ui().scroll.vadjustment().set_value(420.0);
        spin(50);
        shot(&app, &format!("t-{t:?}-down"));
        app.ui().scroll.vadjustment().set_value(0.0);
    }
    // Picking from the list changes the look, and is remembered.
    fn find(w: &gtk::Widget, class: &str, out: &mut Vec<gtk::Widget>) {
        if w.has_css_class(class) {
            out.push(w.clone());
        }
        let mut next = w.first_child();
        while let Some(c) = next {
            find(&c, class, out);
            next = c.next_sibling();
        }
    }
    let mut found = Vec::new();
    find(app.window.upcast_ref(), "theme-button", &mut found);
    let pop = found[0].downcast_ref::<gtk::MenuButton>().unwrap().popover().unwrap();
    pop.set_visible(true);
    spin(700);
    let mut cards = Vec::new();
    find(pop.upcast_ref(), "theme-card", &mut cards);
    assert_eq!(cards.len(), Theme::ALL.len());
    cards[3].downcast_ref::<gtk::ToggleButton>().unwrap().set_active(true);
    spin(900);
    assert!(themes::current() == Theme::Desert && adw::StyleManager::default().is_dark());
    if let Some(dir) = std::env::var_os("ZINAD_SHOTS") {
        let grid = pop.child().unwrap();
        let w = grid.measure(gtk::Orientation::Horizontal, -1).1;
        let h = grid.measure(gtk::Orientation::Vertical, w).1;
        grid.allocate(w, h, -1, None);
        let snap = gtk::Snapshot::new();
        snap.append_color(&"#341738".parse().unwrap(), &gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32));
        cards.iter().for_each(|c| grid.snapshot_child(c, &snap));
        let r = gtk::gsk::CairoRenderer::new();
        r.realize(gdk::Surface::NONE).unwrap();
        let area = gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32);
        r.render_texture(snap.to_node().unwrap(), Some(&area)).save_to_png(PathBuf::from(dir).join("t-list.png")).unwrap();
        r.unrealize();
    }
    pop.set_visible(false);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "desert");
    if let Some(dir) = std::env::var_os("ZINAD_SHOTS") {
        for t in Theme::ALL {
            themes::preview(t).unwrap().save_to_png(PathBuf::from(&dir).join(format!("p-{t:?}.png"))).unwrap();
        }
    }
}
