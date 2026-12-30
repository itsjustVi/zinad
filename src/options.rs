//! The catalogue of launch options, with plain explanations in both languages.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// `KEY=value` before %command%. Several values become a drop-down.
    Env(&'static str, &'static [&'static str]),
    /// Several variables that only make sense together.
    EnvSet(&'static [(&'static str, &'static str)]),
    /// One entry of a list variable: key, entry, separator, values.
    EnvItem(&'static str, &'static str, char, &'static [&'static str]),
    /// A DLL in WINEDLLOVERRIDES.
    Dll(&'static str),
    /// A program that wraps the game.
    Wrap(&'static str),
    /// gamescope itself (no flags) or one of its flags.
    Gamescope(&'static [&'static str], &'static [&'static str]),
    /// An argument for the game, after %command%.
    Arg(&'static [&'static str], &'static [&'static str]),
}

impl Kind {
    pub fn choices(&self) -> &'static [&'static str] {
        match self {
            Kind::Env(_, v) => v,
            Kind::EnvItem(.., v) | Kind::Gamescope(_, v) | Kind::Arg(_, v) if !v.is_empty() => v,
            _ => &[""],
        }
    }

    /// The command as the user would type it.
    pub fn show(&self, val: &str) -> String {
        use crate::launch::assign;
        let flags = |f: &[&str]| {
            if val.is_empty() {
                return f.join(" ");
            }
            let parts: Vec<&str> = if f.len() > 1 { val.split('x').collect() } else { vec![val] };
            f.iter().zip(parts).map(|(f, v)| format!("{f} {v}")).collect::<Vec<_>>().join(" ")
        };
        match self {
            Kind::Env(k, _) => assign(k, val),
            Kind::EnvSet(s) => s.iter().map(|(k, v)| assign(k, v)).collect::<Vec<_>>().join(" "),
            Kind::EnvItem(k, item, _, v) if v.is_empty() => assign(k, item),
            Kind::EnvItem(k, item, ..) => assign(k, &format!("{item}={val}")),
            Kind::Dll(d) => format!("WINEDLLOVERRIDES=\"{d}=n,b\""),
            Kind::Wrap(w) => w.to_string(),
            Kind::Gamescope(f, _) if f.is_empty() => "gamescope".into(),
            Kind::Gamescope(f, _) => format!("gamescope {}", flags(f)),
            Kind::Arg(f, _) => flags(f),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plat {
    Any,
    Proton,
    Native,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gpu {
    Nvidia,
    Amd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cat {
    FixSo,
    Perf,
    Hud,
    Display,
    Gamescope,
    Upscale,
    Gpu,
    Fix,
    Mods,
    Input,
    Args,
    Logs,
}

impl Cat {
    pub const ALL: [Cat; 12] = [
        Cat::FixSo, Cat::Perf, Cat::Hud, Cat::Display, Cat::Gamescope, Cat::Upscale, Cat::Gpu,
        Cat::Fix, Cat::Mods, Cat::Input, Cat::Args, Cat::Logs,
    ];

    pub fn name(self) -> (&'static str, &'static str) {
        match self {
            Cat::FixSo => ("Fix.so", "Fix.so"),
            Cat::Perf => ("Performance", "الأداء"),
            Cat::Hud => ("FPS & overlay", "عداد الإطارات"),
            Cat::Display => ("Display", "الشاشة"),
            Cat::Gamescope => ("Gamescope", "Gamescope"),
            Cat::Upscale => ("DLSS, FSR & ray tracing", "تتبع الأشعة و DLSS و FSR"),
            Cat::Gpu => ("Graphics driver", "تعريف كرت الشاشة"),
            Cat::Fix => ("Fixes", "حل المشاكل"),
            Cat::Mods => ("Mods", "المودات"),
            Cat::Input => ("Controller & sound", "اليد والصوت"),
            Cat::Args => ("Game arguments", "أوامر اللعبة نفسها"),
            Cat::Logs => ("Troubleshooting logs", "سجلات الأخطاء"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Opt {
    pub kind: Kind,
    pub cat: Cat,
    pub plat: Plat,
    pub en: &'static str,
    pub ar: &'static str,
    /// Extra words people search for, in either language.
    pub words: &'static str,
    pub popular: bool,
    pub gpu: Option<Gpu>,
    /// Program that must be installed, or the game will not start.
    pub needs: Option<&'static str>,
    /// Options sharing a group replace each other.
    pub group: Option<&'static str>,
}

const fn o(cat: Cat, plat: Plat, kind: Kind, en: &'static str, ar: &'static str, words: &'static str) -> Opt {
    Opt { kind, cat, plat, en, ar, words, popular: false, gpu: None, needs: None, group: None }
}

impl Opt {
    const fn pop(mut self) -> Opt {
        self.popular = true;
        self
    }
    const fn nv(mut self) -> Opt {
        self.gpu = Some(Gpu::Nvidia);
        self
    }
    const fn amd(mut self) -> Opt {
        self.gpu = Some(Gpu::Amd);
        self
    }
    const fn needs(mut self, bin: &'static str) -> Opt {
        self.needs = Some(bin);
        self
    }
    const fn group(mut self, g: &'static str) -> Opt {
        self.group = Some(g);
        self
    }
}

use Cat::{Args, Logs, Display, Fix, Hud, Input, Mods, Perf, Upscale};
use Kind::*;
use Plat::*;

const FPS: &[&str] = &["30", "40", "60", "75", "90", "120", "144", "165", "240"];
const RES: &[&str] = &["1280x720", "1920x1080", "2560x1440", "3440x1440", "3840x2160"];
const ON: &[&str] = &["1"];

pub const OPTIONS: &[Opt] = &[
    o(Cat::FixSo, Any, crate::fix::KIND,
        "Don't use it if you don't know what it is, and never in games with anti-cheat. Copies fix.so into the game's folder and loads it when the game starts. Turning it off removes the file again.",
        "لا تستخدمه إذا كنت لا تعرف ما هو، ولا تستخدمه أبدًا في ألعاب فيها حماية ضد الغش (Anti-Cheat). ينسخ ملف fix.so إلى مجلد اللعبة ويشغّله مع بدايتها. عند إيقافه يُحذف الملف من اللعبة.",
        "fix.so fixso حل فكس").pop(),
    // ── Performance ──────────────────────────────────────────────────────
    o(Perf, Any, Wrap("gamemoderun"),
        "Puts your PC in performance mode while the game runs, then returns to normal when you quit.",
        "يشغّل وضع الأداء العالي في جهازك وقت اللعب، ويرجع كل شيء طبيعي لما تطلع من اللعبة.",
        "gamemode feral cpu boost fast سرعة تسريع معالج قيم مود").pop().needs("gamemoderun"),
    o(Perf, Any, Wrap("game-performance"),
        "CachyOS version of performance mode. Switches the power profile while you play.",
        "وضع الأداء الخاص بنظام CachyOS. يغيّر وضع الطاقة وقت اللعب.",
        "cachyos power profile طاقة").needs("game-performance"),
    o(Perf, Proton, Env("DXVK_FRAME_RATE", FPS),
        "Limits FPS in DirectX 8 to 11 games. For GE, CachyOS and Proton 10 or older; newer official Proton ignores it.",
        "يحدد أعلى عدد إطارات لألعاب DirectX 8 إلى 11. يعمل مع GE و CachyOS و Proton 10 وأقدم، والإصدارات الرسمية الأحدث تتجاهله.",
        "fps limit cap lock تحديد فريمات حد").pop(),
    o(Perf, Proton, EnvItem("DXVK_CONFIG", "dxgi.maxFrameRate", ';', FPS),
        "Limits FPS in DirectX 10 and 11 games. Works on every Proton version, including the newest.",
        "يحدد أعلى عدد إطارات لألعاب DirectX 10 و 11. يعمل مع كل إصدارات Proton حتى الأحدث.",
        "fps limit cap lock تحديد فريمات حد"),
    o(Perf, Proton, Env("VKD3D_FRAME_RATE", FPS),
        "Limits FPS in DirectX 12 games.",
        "يحدد أعلى عدد إطارات لألعاب DirectX 12.",
        "fps limit cap lock dx12 تحديد فريمات حد"),
    o(Perf, Proton, Env("PROTON_USE_NTSYNC", ON),
        "Turned on faster thread syncing in some older GE builds. New Proton does this by itself.",
        "كان يشغّل مزامنة أسرع في بعض إصدارات GE القديمة. إصدارات Proton الجديدة تشغّلها تلقائيًا.",
        "ntsync sync kernel مزامنة"),
    o(Perf, Proton, Env("PROTON_NO_NTSYNC", ON),
        "Turns NTSYNC off. Try it if a game freezes or stutters after a Proton update.",
        "يوقف NTSYNC. جرّبه إذا صارت اللعبة تعلّق أو تتقطع بعد تحديث Proton.",
        "ntsync sync freeze hang تعليق تقطيع مزامنة"),
    o(Perf, Proton, Env("PROTON_LOCAL_SHADER_CACHE", ON),
        "Gives this game its own shader cache folder, so other games don't push its shaders out.",
        "يعطي اللعبة مجلد شيدرات خاص بها، حتى لا تحذفه ألعاب ثانية.",
        "stutter shader تقطيع شيدر كاش"),
    o(Perf, Proton, Env("WINE_CPU_TOPOLOGY", &["4:0,1,2,3", "6:0,1,2,3,4,5", "8:0,1,2,3,4,5,6,7", "12:0,1,2,3,4,5,6,7,8,9,10,11"]),
        "Makes the game see only some of your CPU cores. Fixes old games that crash on CPUs with many cores.",
        "يخلي اللعبة تشوف عددًا محددًا من أنوية المعالج. يحل مشكلة الألعاب القديمة التي تنهار مع المعالجات كثيرة الأنوية.",
        "cpu cores crash معالج أنوية كراش"),
    o(Perf, Proton, Env("DXVK_ASYNC", ON),
        "Builds shaders in the background for less stutter. Only works on Proton builds that include the async patch.",
        "يجهّز الشيدرات في الخلفية لتقليل التقطيع. يعمل فقط مع إصدارات Proton التي تحتوي تعديل async.",
        "stutter shader gplasync تقطيع شيدر"),
    o(Perf, Any, Env("LD_PRELOAD", &[""]),
        "Stops the Steam overlay from loading into the game. Fixes stutter that starts after about 30 minutes. Shift+Tab stops working.",
        "يمنع تحميل واجهة Steam داخل اللعبة. يحل التقطيع الذي يبدأ بعد نصف ساعة تقريبًا، لكن Shift+Tab يتوقف.",
        "stutter overlay lag 30 minutes تقطيع لاق أوفرلاي").pop(),

    // ── HUD ──────────────────────────────────────────────────────────────
    o(Hud, Any, Env("MANGOHUD", ON),
        "Shows FPS, temperatures and CPU/GPU usage on screen. For Vulkan and most Proton games.",
        "يعرض الإطارات والحرارة واستهلاك المعالج وكرت الشاشة. لألعاب Vulkan وأغلب ألعاب Proton.",
        "fps counter temperature monitor فريمات عداد حرارة مانقو").pop().needs("mangohud").group("mangohud"),
    o(Hud, Any, Wrap("mangohud"),
        "Same FPS display, started as a program. Use it for OpenGL games where MANGOHUD=1 shows nothing.",
        "نفس عداد الإطارات لكن بطريقة تشغيل ثانية. استخدمه لألعاب OpenGL إذا ما ظهر شيء مع MANGOHUD=1.",
        "fps counter opengl فريمات عداد مانقو").needs("mangohud").group("mangohud"),
    o(Hud, Any, EnvItem("MANGOHUD_CONFIG", "fps_limit", ',', FPS),
        "Limits FPS through MangoHud. Works for almost any game, but MangoHud must be on too.",
        "يحدد أعلى عدد إطارات عن طريق MangoHud. يعمل مع أغلب الألعاب، بشرط تشغيل MangoHud معه.",
        "fps limit cap lock تحديد فريمات حد").pop().needs("mangohud"),
    o(Hud, Any, EnvItem("MANGOHUD_CONFIG", "preset", ',', &["1", "2", "3", "4"]),
        "How much MangoHud shows: 1 is FPS only, 4 is everything.",
        "كمية المعلومات في MangoHud: رقم 1 للإطارات فقط، ورقم 4 لكل شيء.",
        "fps counter style شكل").needs("mangohud"),
    o(Hud, Any, EnvItem("MANGOHUD_CONFIG", "position", ',', &["top-left", "top-center", "top-right", "bottom-left", "bottom-right"]),
        "Moves MangoHud to another corner of the screen.",
        "ينقل عداد MangoHud إلى زاوية ثانية من الشاشة.",
        "corner place مكان زاوية").needs("mangohud"),
    o(Hud, Any, EnvItem("MANGOHUD_CONFIG", "no_display", ',', &[]),
        "Starts MangoHud hidden. Press right Shift + F12 to show it. The FPS limit still works.",
        "يبدأ MangoHud مخفيًا. اضغط Shift اليمين + F12 لإظهاره. تحديد الإطارات يبقى شغّالًا.",
        "hide hidden إخفاء").needs("mangohud"),
    o(Hud, Proton, Env("DXVK_HUD", &["fps", "compiler", "fps,frametimes", "full"]),
        "Small built-in FPS counter for DirectX 8 to 11 games. Nothing to install.",
        "عداد إطارات بسيط ومدمج لألعاب DirectX 8 إلى 11. لا يحتاج تثبيت شيء.",
        "fps counter فريمات عداد").pop(),
    o(Hud, Any, Env("ENABLE_VKBASALT", ON),
        "Adds sharpening and ReShade-style effects to Vulkan and Proton games. vkBasalt must be installed.",
        "يضيف زيادة حدة الصورة وتأثيرات مثل ReShade. لازم يكون vkBasalt مثبتًا.",
        "reshade sharpen filter vkbasalt فلتر حدة ألوان"),
    o(Hud, Any, Wrap("obs-gamecapture"),
        "Lets OBS record the game directly, with better performance than recording the screen.",
        "يخلي OBS يسجل اللعبة مباشرة، وأداؤه أفضل من تسجيل الشاشة كاملة.",
        "record stream obs تسجيل بث").needs("obs-gamecapture"),
    o(Hud, Any, Env("DISABLE_VK_LAYER_VALVE_steam_overlay_1", ON),
        "Turns off the Steam overlay in Vulkan and Proton games. Helps with crashes and black screens.",
        "يوقف واجهة Steam داخل ألعاب Vulkan و Proton. يفيد مع الانهيار والشاشة السوداء.",
        "overlay black screen أوفرلاي شاشة سوداء"),

    // ── Display ──────────────────────────────────────────────────────────
    o(Display, Proton, Env("PROTON_ENABLE_WAYLAND", ON),
        "Runs the game directly on Wayland instead of XWayland. Smoother, and needed for HDR. The Steam overlay may not show.",
        "يشغّل اللعبة على Wayland مباشرة بدل XWayland. أنعم، ومطلوب لتشغيل HDR. قد لا تظهر واجهة Steam.",
        "wayland hyprland kde gnome ويلاند").pop(),
    o(Display, Proton, Env("PROTON_ENABLE_HDR", ON),
        "Turns on HDR colours. You need an HDR monitor, and Wayland mode or gamescope.",
        "يشغّل ألوان HDR. تحتاج شاشة HDR مع وضع Wayland أو gamescope.",
        "hdr colors ألوان").pop(),
    o(Display, Proton, Env("DXVK_HDR", ON),
        "Lets DirectX games show their HDR setting. Use it together with gamescope or Wayland HDR.",
        "يظهر خيار HDR داخل ألعاب DirectX. استخدمه مع gamescope أو Wayland.",
        "hdr colors ألوان"),
    o(Display, Proton, Env("WINE_FULLSCREEN_FSR", ON),
        "Lower the resolution in the game and FSR 1 stretches it to fill the screen. More FPS on weak GPUs. GE and CachyOS only.",
        "قلّل الدقة من داخل اللعبة و FSR 1 يكبّرها لملء الشاشة. إطارات أكثر للكروت الضعيفة. فقط مع GE و CachyOS.",
        "fsr upscale resolution دقة رفع"),
    o(Display, Proton, Env("PROTON_NO_WM_DECORATION", ON),
        "Removes the title bar and borders. Fixes borderless games that don't fill the screen.",
        "يزيل شريط العنوان والحواف. يحل مشكلة الألعاب التي لا تملأ الشاشة.",
        "border title bar borderless حواف إطار نافذة"),
    o(Display, Native, Env("SDL_VIDEODRIVER", &["wayland", "x11", "wayland,x11"]),
        "Chooses Wayland or X11 for native games made with SDL2. Pick x11 if the game won't open.",
        "يختار Wayland أو X11 لألعاب لينكس المبنية على SDL2. اختر x11 إذا اللعبة ما تفتح.",
        "sdl wayland xwayland window ويلاند نافذة").pop(),
    o(Display, Native, Env("SDL_VIDEO_DRIVER", &["wayland", "x11"]),
        "Same choice for newer native games made with SDL3.",
        "نفس الخيار لألعاب لينكس الأحدث المبنية على SDL3.",
        "sdl3 wayland xwayland ويلاند"),
    o(Display, Native, Env("SDL_VIDEO_MINIMIZE_ON_FOCUS_LOSS", &["0"]),
        "Stops the game from minimising when you click another screen or Alt+Tab.",
        "يمنع اللعبة من التصغير لما تضغط على شاشة ثانية أو Alt+Tab.",
        "alt tab minimize second monitor تصغير شاشتين").pop(),
    o(Display, Native, Env("SDL_VIDEO_FULLSCREEN_HEAD", &["0", "1", "2"]),
        "Chooses which monitor older native games open on when using X11.",
        "يحدد الشاشة التي تفتح عليها ألعاب لينكس القديمة مع X11.",
        "monitor second screen شاشتين"),
    o(Display, Any, Env("vk_xwayland_wait_ready", &["false"]),
        "Can reduce lag and raise FPS for games running through XWayland on Mesa drivers.",
        "قد يقلل التأخير ويرفع الإطارات للألعاب التي تعمل عبر XWayland مع تعريفات Mesa.",
        "xwayland input lag تأخير").amd(),

    // ── Gamescope ────────────────────────────────────────────────────────
    o(Cat::Gamescope, Any, Gamescope(&[], &[]),
        "Runs the game in its own small screen, like the Steam Deck does. Fixes resolution, scaling and Alt+Tab problems.",
        "يشغّل اللعبة داخل شاشة مستقلة مثل Steam Deck. يحل مشاكل الدقة والتكبير و Alt+Tab.",
        "gamescope steam deck compositor قيم سكوب").pop().needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["-f"], &[]),
        "Opens gamescope in full screen.",
        "يفتح gamescope بملء الشاشة.",
        "fullscreen ملء الشاشة").needs("gamescope").group("gs-window"),
    o(Cat::Gamescope, Any, Gamescope(&["-b"], &[]),
        "Opens gamescope as a borderless window.",
        "يفتح gamescope كنافذة بدون حواف.",
        "borderless window نافذة").needs("gamescope").group("gs-window"),
    o(Cat::Gamescope, Any, Gamescope(&["-W", "-H"], RES),
        "The size you see on your monitor. Set it to your monitor's resolution.",
        "حجم الصورة النهائي على شاشتك. اجعله مثل دقة شاشتك.",
        "resolution output دقة").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["-w", "-h"], RES),
        "The size the game is drawn at. Set it lower than your monitor for more FPS.",
        "الدقة التي ترسم بها اللعبة. اجعلها أقل من شاشتك لإطارات أكثر.",
        "resolution internal render دقة").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["-r"], FPS),
        "Limits FPS or refresh rate inside gamescope.",
        "يحدد أعلى عدد إطارات داخل gamescope.",
        "fps limit refresh hz تحديد فريمات").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["-F"], &["fsr", "nis", "linear", "nearest", "pixel"]),
        "How a low resolution is enlarged. fsr or nis look sharp, pixel suits retro games.",
        "طريقة تكبير الدقة المنخفضة. fsr و nis للوضوح، و pixel للألعاب القديمة.",
        "fsr nis upscale filter رفع الدقة").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["--hdr-enabled"], &[]),
        "Turns on HDR inside gamescope.",
        "يشغّل HDR داخل gamescope.",
        "hdr colors ألوان").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["--adaptive-sync"], &[]),
        "Turns on VRR (FreeSync / G-Sync) for smoother motion with no tearing.",
        "يشغّل VRR (FreeSync / G-Sync) لحركة أنعم بدون تقطع في الصورة.",
        "vrr gsync freesync tearing تمزق").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["--immediate-flips"], &[]),
        "Shows frames as fast as possible for less input delay. The picture may tear.",
        "يعرض الإطارات بأسرع وقت لتقليل التأخير. قد يظهر تمزق في الصورة.",
        "tearing latency input lag تأخير تمزق").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["--force-grab-cursor"], &[]),
        "Keeps the mouse locked inside the game. Fixes a camera that stops turning.",
        "يثبّت الماوس داخل اللعبة. يحل مشكلة توقف الكاميرا عن الدوران.",
        "mouse cursor camera ماوس كاميرا").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["--mangoapp"], &[]),
        "The correct way to show MangoHud when using gamescope. Turn off MANGOHUD=1 with it.",
        "الطريقة الصحيحة لإظهار MangoHud مع gamescope. أوقف MANGOHUD=1 معه.",
        "fps mangohud عداد فريمات").needs("gamescope"),
    o(Cat::Gamescope, Any, Gamescope(&["-e"], &[]),
        "Connects gamescope with Steam so the overlay and controller work better.",
        "يربط gamescope مع Steam ليعمل الأوفرلاي واليد بشكل أفضل.",
        "steam overlay أوفرلاي").needs("gamescope"),

    // ── Upscaling / RT ───────────────────────────────────────────────────
    o(Upscale, Proton, Env("PROTON_DLSS_UPGRADE", ON),
        "Swaps the game's DLSS for the newest version, for a sharper picture. GE and CachyOS only.",
        "يبدّل DLSS الموجود في اللعبة بأحدث إصدار لصورة أوضح. فقط مع GE و CachyOS.",
        "dlss nvidia latest transformer ديل اس اس تحديث").pop().nv(),
    o(Upscale, Proton, EnvSet(&[("DXVK_NVAPI_DRS_NGX_DLSS_SR_OVERRIDE", "on"), ("DXVK_NVAPI_DRS_NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION", "render_preset_latest")]),
        "Makes DLSS use its newest AI model, even if the game doesn't offer it.",
        "يجبر DLSS على استخدام أحدث نموذج ذكاء اصطناعي حتى لو اللعبة ما تدعم اختياره.",
        "dlss preset k transformer model نموذج").nv(),
    o(Upscale, Proton, Env("PROTON_DLSS_INDICATOR", ON),
        "Shows DLSS information on screen so you can check it's working. GE and CachyOS only.",
        "يعرض معلومات DLSS على الشاشة لتتأكد أنه يعمل. فقط مع GE و CachyOS.",
        "dlss hud overlay معلومات").nv(),
    o(Upscale, Proton, Env("WINE_DISABLE_HARDWARE_SCHEDULING", &["0"]),
        "Tells the game that GPU scheduling is on. Some games need this to show DLSS frame generation.",
        "يخبر اللعبة أن جدولة كرت الشاشة مفعّلة. بعض الألعاب تحتاجه لإظهار توليد الإطارات DLSS.",
        "hags frame generation dlss توليد إطارات فريمات").nv(),
    o(Upscale, Any, Env("NVPRESENT_ENABLE_SMOOTH_MOTION", ON),
        "NVIDIA Smooth Motion: adds extra frames from the driver in any game. RTX 40 and 50 cards only.",
        "ميزة Smooth Motion من NVIDIA: التعريف يضيف إطارات إضافية لأي لعبة. لكروت RTX 40 و 50 فقط.",
        "frame generation smooth motion توليد إطارات فريمات").pop().nv(),
    o(Upscale, Proton, Env("PROTON_FSR4_UPGRADE", ON),
        "Upgrades FSR 3.1 games to FSR 4 for a cleaner picture. Made for AMD RX 9000 cards.",
        "يرقّي ألعاب FSR 3.1 إلى FSR 4 لصورة أنقى. مخصص لكروت AMD RX 9000.",
        "fsr amd upscale رفع الدقة").pop().amd(),
    o(Upscale, Proton, Env("PROTON_FSR4_INDICATOR", ON),
        "Shows on screen whether FSR 4 is really running.",
        "يعرض على الشاشة إذا كان FSR 4 شغّالًا فعلًا.",
        "fsr amd hud معلومات").amd(),
    o(Upscale, Proton, Env("PROTON_FSR3_UPGRADE", ON),
        "Swaps the game's FSR 3 for the newest FSR 3 version. GE only.",
        "يبدّل FSR 3 الموجود في اللعبة بأحدث إصدار منه. فقط مع GE.",
        "fsr upscale رفع الدقة"),
    o(Upscale, Proton, Env("PROTON_XESS_UPGRADE", ON),
        "Swaps the game's XeSS for the newest version. Works on every GPU. GE and CachyOS only.",
        "يبدّل XeSS الموجود في اللعبة بأحدث إصدار. يعمل على كل الكروت. فقط مع GE و CachyOS.",
        "xess intel upscale رفع الدقة"),
    o(Upscale, Proton, Env("PROTON_USE_OPTISCALER", ON),
        "Adds OptiScaler, so you can swap between DLSS, FSR and XeSS inside the game. Not for online games.",
        "يضيف OptiScaler للتبديل بين DLSS و FSR و XeSS داخل اللعبة. لا تستخدمه في ألعاب الأونلاين.",
        "optiscaler fsr dlss mod مود"),
    o(Upscale, Proton, EnvItem("VKD3D_CONFIG", "dxr", ',', &[]),
        "Turns on ray tracing in DirectX 12 games when the option is missing or greyed out.",
        "يفعّل تتبع الأشعة في ألعاب DirectX 12 إذا كان الخيار مخفيًا أو معطلًا.",
        "ray tracing rtx dx12 راي تريسنق").pop().group("dxr"),
    o(Upscale, Proton, EnvItem("VKD3D_CONFIG", "nodxr", ',', &[]),
        "Hides ray tracing from DirectX 12 games. Can fix crashes and raise FPS.",
        "يخفي تتبع الأشعة عن ألعاب DirectX 12. قد يحل الانهيار ويرفع الإطارات.",
        "ray tracing rtx off crash راي تريسنق إيقاف").group("dxr"),

    // ── Driver ───────────────────────────────────────────────────────────
    o(Cat::Gpu, Any, EnvSet(&[("__NV_PRIME_RENDER_OFFLOAD", "1"), ("__VK_LAYER_NV_optimus", "NVIDIA_only"), ("__GLX_VENDOR_LIBRARY_NAME", "nvidia")]),
        "For laptops with two GPUs: runs the game on the NVIDIA card.",
        "للابتوبات التي فيها كرتان: يشغّل اللعبة على كرت NVIDIA.",
        "laptop hybrid optimus prime لابتوب").nv(),
    o(Cat::Gpu, Any, Wrap("prime-run"),
        "Short way to run the game on the NVIDIA card in laptops with two GPUs.",
        "طريقة مختصرة لتشغيل اللعبة على كرت NVIDIA في اللابتوبات التي فيها كرتان.",
        "laptop hybrid optimus لابتوب").nv().needs("prime-run"),
    o(Cat::Gpu, Any, Env("DRI_PRIME", &["1", "0"]),
        "For PCs with two GPUs on Mesa drivers: 1 uses the stronger card.",
        "للأجهزة التي فيها كرتان مع تعريفات Mesa: رقم 1 يستخدم الكرت الأقوى.",
        "laptop hybrid second gpu لابتوب").amd(),
    o(Cat::Gpu, Any, Env("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", ON),
        "Stops the NVIDIA driver from deleting saved shaders. Less stutter, a bit more disk space.",
        "يمنع تعريف NVIDIA من حذف الشيدرات المحفوظة. تقطيع أقل مقابل مساحة أكثر قليلًا.",
        "stutter shader cache تقطيع شيدر").pop().nv(),
    o(Cat::Gpu, Any, Env("__GL_SHADER_DISK_CACHE_SIZE", &["10000000000", "12000000000", "20000000000"]),
        "Lets the NVIDIA shader cache grow bigger (10, 12 or 20 GB).",
        "يكبّر مساحة كاش الشيدرات في NVIDIA (10 أو 12 أو 20 قيقا).",
        "stutter shader cache تقطيع شيدر").nv(),
    o(Cat::Gpu, Any, Env("__GL_THREADED_OPTIMIZATIONS", &["1", "0"]),
        "Uses more CPU threads for OpenGL games. Often faster; choose 0 if the game crashes.",
        "يستخدم أنوية أكثر لألعاب OpenGL. غالبًا أسرع، واختر 0 إذا انهارت اللعبة.",
        "opengl minecraft threads أنوية").nv(),
    o(Cat::Gpu, Any, Env("__GL_SYNC_TO_VBLANK", &["0", "1"]),
        "Forces V-Sync off (0) or on (1) in OpenGL games.",
        "يوقف V-Sync (0) أو يشغّله (1) في ألعاب OpenGL.",
        "vsync tearing في سنك تمزق").nv(),
    o(Cat::Gpu, Any, Env("__GL_MaxFramesAllowed", ON),
        "Keeps fewer frames waiting in OpenGL games, so controls feel faster.",
        "يقلل الإطارات المنتظرة في ألعاب OpenGL، فتصير الاستجابة أسرع.",
        "latency input lag تأخير استجابة").nv(),
    o(Cat::Gpu, Any, Env("__GL_VRR_ALLOWED", &["0", "1"]),
        "Turns variable refresh rate off (0) or on (1) for OpenGL. Off can fix flickering.",
        "يوقف تردد الشاشة المتغير (0) أو يشغّله (1) في OpenGL. إيقافه قد يحل وميض الشاشة.",
        "vrr gsync flicker وميض").nv(),
    o(Cat::Gpu, Any, EnvItem("RADV_PERFTEST", "sam", ',', &[]),
        "Uses Smart Access Memory (Resizable BAR) fully. Can add a few FPS on AMD.",
        "يستفيد من ميزة Smart Access Memory بالكامل. قد يزيد الإطارات قليلًا على AMD.",
        "resizable bar rebar sam ذاكرة").amd(),
    o(Cat::Gpu, Any, Env("AMD_VULKAN_ICD", &["RADV", "AMDVLK"]),
        "Chooses the AMD Vulkan driver. RADV is the best one for games.",
        "يختار تعريف Vulkan لكروت AMD. الأفضل للألعاب هو RADV.",
        "radv amdvlk vulkan driver تعريف").amd(),
    o(Cat::Gpu, Any, Env("ENABLE_LAYER_MESA_ANTI_LAG", ON),
        "AMD Anti-Lag 2 for games that support it: less delay between your click and the screen.",
        "ميزة Anti-Lag 2 من AMD للألعاب التي تدعمها: تأخير أقل بين ضغطتك والشاشة.",
        "latency reflex anti lag تأخير").amd(),
    o(Cat::Gpu, Any, Env("MESA_SHADER_CACHE_MAX_SIZE", &["5G", "10G", "20G"]),
        "Lets the Mesa shader cache grow bigger, for less stutter on AMD and Intel.",
        "يكبّر كاش الشيدرات في Mesa لتقليل التقطيع على AMD و Intel.",
        "stutter shader cache تقطيع شيدر").amd(),
    o(Cat::Gpu, Any, Env("mesa_glthread", &["true", "false"]),
        "Uses more CPU threads for OpenGL games on AMD and Intel. Often faster.",
        "يستخدم أنوية أكثر لألعاب OpenGL على AMD و Intel. غالبًا أسرع.",
        "opengl threads أنوية").amd(),
    o(Cat::Gpu, Any, Env("vblank_mode", &["0", "3"]),
        "Forces V-Sync off (0) or on (3) in OpenGL games on AMD and Intel.",
        "يوقف V-Sync (0) أو يشغّله (3) في ألعاب OpenGL على AMD و Intel.",
        "vsync tearing في سنك تمزق").amd(),
    o(Cat::Gpu, Any, Env("MESA_VK_WSI_PRESENT_MODE", &["mailbox", "immediate", "fifo"]),
        "How Vulkan shows frames on Mesa: mailbox is smooth and fast, immediate has the least delay, fifo is V-Sync.",
        "طريقة عرض الإطارات في Vulkan مع Mesa: mailbox ناعم وسريع، و immediate أقل تأخير، و fifo هو V-Sync.",
        "vsync tearing latency تأخير تمزق").amd(),
    o(Cat::Gpu, Native, Env("MESA_LOADER_DRIVER_OVERRIDE", &["zink"]),
        "Runs OpenGL games through Vulkan. Can fix graphics glitches in older native games.",
        "يشغّل ألعاب OpenGL عن طريق Vulkan. قد يحل مشاكل الرسوم في ألعاب لينكس القديمة.",
        "zink opengl vulkan رسوم").amd(),

    // ── Fixes ────────────────────────────────────────────────────────────
    o(Fix, Proton, Env("PROTON_USE_WINED3D", ON),
        "Uses OpenGL instead of Vulkan. Slower, but can open very old games or run on old GPUs.",
        "يستخدم OpenGL بدل Vulkan. أبطأ، لكنه قد يشغّل الألعاب القديمة جدًا أو الكروت القديمة.",
        "old gpu opengl black screen شاشة سوداء قديم").pop(),
    o(Fix, Proton, Env("PROTON_NO_ESYNC", ON),
        "Turns ESYNC off. Fixes some games that freeze or won't start. Newest official Proton no longer has ESYNC.",
        "يوقف ESYNC. يحل مشكلة بعض الألعاب التي تعلّق أو لا تفتح. أحدث إصدارات Proton الرسمية لم يعد فيها ESYNC.",
        "esync freeze hang تعليق مزامنة"),
    o(Fix, Proton, Env("PROTON_NO_FSYNC", ON),
        "Turns FSYNC off. Try it when a game freezes, hangs on loading or won't start.",
        "يوقف FSYNC. جرّبه إذا علّقت اللعبة أو توقفت عند التحميل أو لم تفتح.",
        "fsync freeze hang loading تعليق تحميل مزامنة").pop(),
    o(Fix, Proton, Env("PROTON_USE_WOW64", ON),
        "Runs 32-bit games without 32-bit system libraries. Helps when an old game won't open.",
        "يشغّل ألعاب 32 بت بدون مكتبات 32 بت في النظام. يفيد إذا لعبة قديمة ما تفتح.",
        "32bit old multilib قديم"),
    o(Fix, Proton, Env("PROTON_FORCE_LARGE_ADDRESS_AWARE", ON),
        "Lets old 32-bit games use 4 GB of memory instead of 2. Fixes out-of-memory crashes, mostly with mods.",
        "يسمح لألعاب 32 بت القديمة باستخدام 4 قيقا رام بدل 2. يحل الانهيار بسبب الذاكرة، خصوصًا مع المودات.",
        "4gb memory ram skyrim fallout ذاكرة رام"),
    o(Fix, Proton, Env("PROTON_HEAP_DELAY_FREE", ON),
        "Waits before freeing memory. Fixes random crashes in games with memory bugs.",
        "يؤخر تحرير الذاكرة. يحل الانهيار العشوائي في الألعاب التي فيها أخطاء ذاكرة.",
        "crash memory random كراش انهيار ذاكرة"),
    o(Fix, Proton, Env("PROTON_OLD_GL_STRING", ON),
        "Fixes very old games that crash because your GPU supports too many features.",
        "يحل انهيار الألعاب القديمة جدًا بسبب كثرة مميزات كرت الشاشة الحديث.",
        "old opengl crash قديم كراش"),
    o(Fix, Proton, Env("PROTON_NO_D3D11", ON),
        "Hides DirectX 11 so the game uses DirectX 9 instead, if it can.",
        "يخفي DirectX 11 لتستخدم اللعبة DirectX 9 إذا كانت تدعمه.",
        "dx9 dx11 directx دايركت"),
    o(Fix, Proton, Env("PROTON_HIDE_NVIDIA_GPU", &["0", "1"]),
        "0 lets the game see your NVIDIA card, for DLSS. 1 hides it, which fixes some crashes.",
        "الرقم 0 يظهر كرت NVIDIA للعبة من أجل DLSS. والرقم 1 يخفيه، وهذا يحل بعض الانهيارات.",
        "dlss nvidia crash كراش").nv(),
    o(Fix, Proton, Env("PROTON_FORCE_NVAPI", ON),
        "Turns on NVIDIA features (DLSS, Reflex) in games where Proton keeps them off.",
        "يشغّل مميزات NVIDIA مثل DLSS و Reflex في الألعاب التي يوقفها Proton فيها.",
        "nvapi dlss reflex").nv(),
    o(Fix, Proton, Env("PROTON_DISABLE_NVAPI", ON),
        "Turns off NVIDIA features. Fixes some crashes at startup.",
        "يوقف مميزات NVIDIA الخاصة. يحل بعض الانهيارات عند التشغيل.",
        "nvapi crash startup كراش").nv(),
    o(Fix, Any, Env("SteamDeck", &["1", "0"]),
        "1 makes the game think it's on a Steam Deck. Can skip launchers or unlock Deck settings.",
        "الرقم 1 يوهم اللعبة أنها على Steam Deck. قد يتخطى اللانشر أو يفتح إعدادات الجهاز.",
        "deck launcher skip ستيم ديك لانشر").pop(),
    o(Fix, Any, Env("LC_ALL", &["C.UTF-8", "en_US.UTF-8", "ar_SA.UTF-8", "ja_JP.UTF-8"]),
        "Changes the language and number format the game sees. Fixes games that break on non-English systems.",
        "يغيّر لغة النظام وشكل الأرقام للعبة. يحل مشاكل الألعاب التي لا تعمل إلا على نظام إنجليزي.",
        "language locale arabic japanese لغة عربي ياباني"),
    o(Fix, Proton, EnvItem("VKD3D_CONFIG", "no_upload_hvv", ',', &[]),
        "Saves video memory in DirectX 12 games. Helps cards with 8 GB or less.",
        "يوفر ذاكرة كرت الشاشة في ألعاب DirectX 12. يفيد الكروت التي ذاكرتها 8 قيقا أو أقل.",
        "vram memory dx12 ذاكرة"),
    o(Fix, Proton, Env("PROTON_USE_XALIA", &["0", "1"]),
        "0 turns off Proton's controller helper for launchers. Fixes some launchers that crash or lag.",
        "الرقم 0 يوقف مساعد اليد في نوافذ اللانشر. يحل انهيار أو بطء بعض اللانشرات.",
        "launcher crash لانشر كراش"),

    // ── Mods ─────────────────────────────────────────────────────────────
    o(Mods, Proton, Dll("winhttp"),
        "Needed for BepInEx mods (most Unity games: Lethal Company, Valheim, Risk of Rain 2).",
        "مطلوب لمودات BepInEx في أغلب ألعاب Unity مثل Lethal Company و Valheim و Risk of Rain 2.",
        "bepinex unity r2modman thunderstore مود").pop(),
    o(Mods, Proton, Dll("version"),
        "Needed for MelonLoader, and mods that add a version.dll file (Cyber Engine Tweaks for Cyberpunk 2077).",
        "مطلوب لـ MelonLoader والمودات التي تضيف ملف version.dll مثل Cyber Engine Tweaks في Cyberpunk 2077.",
        "melonloader cyber engine tweaks red4ext مود").pop(),
    o(Mods, Proton, Dll("dxgi"),
        "Needed for ReShade and OptiScaler in DirectX 10, 11 and 12 games.",
        "مطلوب لـ ReShade و OptiScaler في ألعاب DirectX 10 و 11 و 12.",
        "reshade optiscaler فلتر مود"),
    o(Mods, Proton, Dll("dinput8"),
        "Needed for mods that add dinput8.dll (Elden Ring, Resident Evil, many ASI loaders).",
        "مطلوب للمودات التي تضيف ملف dinput8.dll مثل Elden Ring و Resident Evil.",
        "asi loader reframework mod engine مود"),
    o(Mods, Proton, Dll("winmm"),
        "Needed for mods that add winmm.dll (ASI loaders, some fix packs).",
        "مطلوب للمودات التي تضيف ملف winmm.dll.",
        "asi loader مود"),
    o(Mods, Proton, Dll("d3d9"),
        "Needed for mods that add d3d9.dll, like ReShade or ENB in DirectX 9 games.",
        "مطلوب للمودات التي تضيف ملف d3d9.dll مثل ReShade و ENB في ألعاب DirectX 9.",
        "enb reshade dx9 مود"),
    o(Mods, Proton, Dll("d3d11"),
        "Needed for mods that add d3d11.dll, like ENB for Skyrim Special Edition.",
        "مطلوب للمودات التي تضيف ملف d3d11.dll مثل ENB في Skyrim Special Edition.",
        "enb skyrim dx11 مود"),
    o(Mods, Proton, Dll("dsound"),
        "Needed for mods that add dsound.dll (sound fixes, widescreen fixes).",
        "مطلوب للمودات التي تضيف ملف dsound.dll مثل إصلاحات الصوت والشاشة العريضة.",
        "sound widescreen صوت مود"),
    o(Mods, Proton, Dll("xinput1_3"),
        "Needed for mods that add xinput1_3.dll (older mod loaders and co-op mods).",
        "مطلوب للمودات التي تضيف ملف xinput1_3.dll.",
        "controller coop مود يد"),

    // ── Input & sound ────────────────────────────────────────────────────
    o(Input, Any, Env("PULSE_LATENCY_MSEC", &["30", "60", "90"]),
        "Gives sound a little more time. Fixes crackling and popping audio.",
        "يعطي الصوت وقتًا أكثر قليلًا. يحل طقطقة وتقطيع الصوت.",
        "audio crackling sound popping صوت طقطقة تقطيع").pop(),
    o(Input, Proton, Env("PROTON_PREFER_SDL", ON),
        "Reads the controller through SDL. Fixes controllers that aren't detected or have wrong buttons.",
        "يقرأ اليد عن طريق SDL. يحل مشكلة اليد التي لا تتعرف عليها اللعبة أو أزرارها غلط.",
        "controller gamepad ps5 dualsense xbox يد تحكم سوني").pop(),
    o(Input, Proton, Env("PROTON_NO_STEAMINPUT", ON),
        "Turns Steam Input off for this game only. Fixes double button presses.",
        "يوقف Steam Input لهذه اللعبة فقط. يحل مشكلة تكرار الضغطات.",
        "controller gamepad double يد تحكم"),
    o(Input, Proton, Env("PROTON_DISABLE_HIDRAW", ON),
        "Stops games talking to the controller directly. Fixes some PlayStation controllers.",
        "يمنع اللعبة من الاتصال باليد مباشرة. يحل مشاكل بعض أيدي PlayStation.",
        "controller ps4 ps5 dualsense يد سوني"),
    o(Input, Proton, Env("PROTON_USE_PIPEWIRE", ON),
        "Sends sound straight to PipeWire for less delay. GE and CachyOS only.",
        "يرسل الصوت مباشرة إلى PipeWire لتقليل التأخير. فقط مع GE و CachyOS.",
        "audio pipewire latency صوت تأخير"),
    o(Input, Native, Env("SDL_AUDIODRIVER", &["pipewire", "pulseaudio", "alsa"]),
        "Chooses the sound system for native games. Try it when there's no sound.",
        "يختار نظام الصوت لألعاب لينكس. جرّبه إذا ما فيه صوت.",
        "audio sound no صوت").pop(),
    o(Input, Native, Env("ALSOFT_DRIVERS", &["pipewire", "pulse", "alsa"]),
        "Same choice for native games that use OpenAL for sound.",
        "نفس الخيار لألعاب لينكس التي تستخدم OpenAL للصوت.",
        "audio openal sound صوت"),
    o(Input, Native, Env("SDL_JOYSTICK_HIDAPI", &["0"]),
        "Uses the normal Linux controller driver. Fixes controllers with wrong or missing buttons.",
        "يستخدم تعريف اليد العادي في لينكس. يحل مشكلة الأزرار الخاطئة أو المفقودة.",
        "controller gamepad يد تحكم"),
    o(Input, Native, Env("SDL_GAMECONTROLLER_USE_BUTTON_LABELS", &["0"]),
        "Swaps A/B and X/Y back to normal on Nintendo-style controllers.",
        "يرجّع ترتيب A/B و X/Y الطبيعي في أيدي Nintendo.",
        "controller switch nintendo يد نينتندو سويتش"),

    // ── Game arguments ───────────────────────────────────────────────────
    o(Args, Proton, Arg(&["--launcher-skip"], &[]),
        "Skips the launcher in Cyberpunk 2077 and The Witcher 3.",
        "يتخطى اللانشر في Cyberpunk 2077 و The Witcher 3.",
        "redlauncher witcher cyberpunk لانشر تخطي").pop(),
    o(Args, Proton, Arg(&["-skipStartScreen"], &[]),
        "Skips the start screen in Cyberpunk 2077.",
        "يتخطى شاشة البداية في Cyberpunk 2077.",
        "intro cyberpunk مقدمة تخطي"),
    o(Args, Any, Arg(&["--skip-launcher"], &[]),
        "Skips the Larian launcher in Baldur's Gate 3.",
        "يتخطى لانشر Larian في Baldur's Gate 3.",
        "larian bg3 baldur لانشر تخطي"),
    o(Args, Any, Arg(&["-nolauncher"], &[]),
        "Skips the launcher in games that support it (Arma 3, some 2K games).",
        "يتخطى اللانشر في الألعاب التي تدعمه مثل Arma 3 وبعض ألعاب 2K.",
        "2k arma launcher لانشر تخطي"),
    o(Args, Any, Arg(&["-novid"], &[]),
        "Skips the intro video in Valve games (CS2, Dota 2, Portal, Left 4 Dead).",
        "يتخطى فيديو البداية في ألعاب Valve مثل CS2 و Dota 2 و Portal.",
        "intro video source valve مقدمة تخطي").pop(),
    o(Args, Any, Arg(&["-nosplash"], &[]),
        "Skips the logo picture at startup (Unreal Engine, Arma, DayZ).",
        "يتخطى صورة الشعار عند البداية في ألعاب Unreal و Arma و DayZ.",
        "intro logo unreal مقدمة شعار"),
    o(Args, Any, Arg(&["-windowed"], &[]),
        "Starts the game in a window. Good when full screen shows a black screen.",
        "يفتح اللعبة في نافذة. مفيد إذا ظهرت شاشة سوداء مع ملء الشاشة.",
        "window black screen نافذة شاشة سوداء").pop().group("window"),
    o(Args, Any, Arg(&["-fullscreen"], &[]),
        "Starts the game in full screen.",
        "يفتح اللعبة بملء الشاشة.",
        "full screen ملء الشاشة").group("window"),
    o(Args, Any, Arg(&["-w", "-h"], RES),
        "Sets the window size in Valve (Source) games.",
        "يحدد حجم النافذة في ألعاب Valve.",
        "resolution source دقة"),
    o(Args, Any, Arg(&["-noborder"], &[]),
        "Removes the window border in Valve (Source) games. Use it with -windowed.",
        "يزيل حواف النافذة في ألعاب Valve. استخدمه مع -windowed.",
        "borderless window نافذة حواف"),
    o(Args, Any, Arg(&["-popupwindow"], &[]),
        "Borderless window for Unity games.",
        "نافذة بدون حواف لألعاب Unity.",
        "borderless unity نافذة حواف"),
    o(Args, Any, Arg(&["-screen-width", "-screen-height"], RES),
        "Sets the resolution in Unity games before they open.",
        "يحدد الدقة في ألعاب Unity قبل فتحها.",
        "resolution unity دقة"),
    o(Args, Any, Arg(&["-screen-fullscreen"], &["0", "1"]),
        "Unity games: 0 opens in a window, 1 opens in full screen.",
        "لألعاب Unity: الرقم 0 نافذة، والرقم 1 ملء الشاشة.",
        "unity window نافذة ملء الشاشة"),
    o(Args, Any, Arg(&["-monitor"], &["1", "2", "3"]),
        "Unity games: chooses which monitor the game opens on.",
        "لألعاب Unity: يحدد الشاشة التي تفتح عليها اللعبة.",
        "unity second screen شاشتين"),
    o(Args, Any, Arg(&["-vulkan"], &[]),
        "Uses Vulkan if the game supports it (Source and Unreal games). Usually best on Linux.",
        "يستخدم Vulkan إذا كانت اللعبة تدعمه مثل ألعاب Source و Unreal. غالبًا الأفضل على لينكس.",
        "renderer api فولكان").pop().group("api"),
    o(Args, Proton, Arg(&["-dx11"], &[]),
        "Runs the game on DirectX 11. Often steadier than DirectX 12 on Linux.",
        "يشغّل اللعبة على DirectX 11. غالبًا أثبت من DirectX 12 على لينكس.",
        "directx d3d11 unreal دايركت").pop().group("api"),
    o(Args, Proton, Arg(&["-dx12"], &[]),
        "Runs the game on DirectX 12. Needed for ray tracing and frame generation.",
        "يشغّل اللعبة على DirectX 12. مطلوب لتتبع الأشعة وتوليد الإطارات.",
        "directx d3d12 unreal دايركت راي").group("api"),
    o(Args, Proton, Arg(&["-d3d11"], &[]),
        "Another spelling of the DirectX 11 switch, used by many Unreal games.",
        "كتابة ثانية لأمر DirectX 11، تستخدمها ألعاب Unreal كثيرة.",
        "directx dx11 unreal دايركت").group("api"),
    o(Args, Proton, Arg(&["-d3d12"], &[]),
        "Another spelling of the DirectX 12 switch, used by many Unreal games.",
        "كتابة ثانية لأمر DirectX 12، تستخدمها ألعاب Unreal كثيرة.",
        "directx dx12 unreal دايركت").group("api"),
    o(Args, Any, Arg(&["-force-vulkan"], &[]),
        "Unity games: use Vulkan.",
        "لألعاب Unity: استخدام Vulkan.",
        "unity renderer فولكان").group("api"),
    o(Args, Proton, Arg(&["-force-d3d11"], &[]),
        "Unity games: use DirectX 11.",
        "لألعاب Unity: استخدام DirectX 11.",
        "unity directx dx11 دايركت").group("api"),
    o(Args, Any, Arg(&["-force-glcore"], &[]),
        "Unity games: use OpenGL. Fixes graphics problems in some native games.",
        "لألعاب Unity: استخدام OpenGL. يحل مشاكل الرسوم في بعض ألعاب لينكس.",
        "unity opengl رسوم").group("api"),
    o(Args, Any, Arg(&["+fps_max"], &["0", "60", "120", "144", "165", "240", "400"]),
        "FPS limit in Valve games. 0 means no limit.",
        "حد الإطارات في ألعاب Valve. الرقم 0 يعني بدون حد.",
        "fps limit unlock cs2 تحديد فريمات"),
    o(Args, Any, Arg(&["-high"], &[]),
        "Asks for high CPU priority in Valve games. Makes little difference on Linux.",
        "يطلب أولوية عالية للمعالج في ألعاب Valve. فرقه بسيط على لينكس.",
        "priority cpu أولوية معالج"),
    o(Args, Any, Arg(&["-USEALLAVAILABLECORES"], &[]),
        "Asks Unreal games to use all CPU cores. Most games already do, so expect little change.",
        "يطلب من ألعاب Unreal استخدام كل أنوية المعالج. أغلب الألعاب تفعل ذلك أصلًا، فلا تتوقع فرقًا كبيرًا.",
        "unreal cpu cores أنوية معالج"),
    o(Args, Any, Arg(&["-culture=ar"], &[]),
        "Opens Unreal Engine games in Arabic, if the game includes Arabic.",
        "يفتح ألعاب Unreal باللغة العربية، إذا كانت اللعبة تدعمها.",
        "arabic language unreal عربي لغة تعريب"),
    o(Args, Any, Arg(&["-nojoy"], &[]),
        "Turns off controller support in Valve games. Slightly faster start.",
        "يوقف دعم اليد في ألعاب Valve. تشغيل أسرع قليلًا.",
        "controller joystick يد"),
    o(Args, Any, Arg(&["-nohmd"], &[]),
        "Stops Unreal games from starting in VR or opening SteamVR.",
        "يمنع ألعاب Unreal من التشغيل بوضع VR أو فتح SteamVR.",
        "vr steamvr headset نظارة"),
    o(Args, Any, Arg(&["-console"], &[]),
        "Turns on the developer console in Valve games.",
        "يفعّل نافذة أوامر المطور (الكونسول) في ألعاب Valve.",
        "developer console commands كونسول أوامر"),

    // ── Logs ─────────────────────────────────────────────────────────────
    o(Logs, Proton, Env("PROTON_LOG", ON),
        "Saves a log file named steam-<game id>.log in your home folder. Use it to find out why a game crashes.",
        "يحفظ ملف سجل باسم steam-<رقم اللعبة>.log في مجلد المنزل. استخدمه لمعرفة سبب انهيار اللعبة.",
        "log crash debug كراش سجل").pop(),
    o(Logs, Proton, Env("WINEDEBUG", &["-all"]),
        "Turns off Wine's debug messages.",
        "يوقف رسائل التصحيح من Wine.",
        "log wine quiet سجل"),
    o(Logs, Proton, Env("DXVK_LOG_LEVEL", &["none", "info", "debug"]),
        "How much the DirectX 8 to 11 layer writes to its log. none stops it.",
        "كمية ما يكتبه DXVK في السجل. الخيار none يوقفه.",
        "log dxvk سجل"),
    o(Logs, Proton, Env("VKD3D_DEBUG", &["none", "warn", "trace"]),
        "How much the DirectX 12 layer writes to its log. none stops it.",
        "كمية ما يكتبه VKD3D الخاص بـ DirectX 12 في السجل. الخيار none يوقفه.",
        "log vkd3d dx12 سجل"),
    o(Logs, Any, Env("VK_LOADER_DEBUG", &["error", "warn", "all"]),
        "Prints Vulkan driver messages. Helps when a Vulkan game won't open.",
        "يطبع رسائل تعريف Vulkan. يفيد إذا لعبة Vulkan ما تفتح.",
        "log vulkan driver سجل فولكان"),
];

/// Fold case and the Arabic spelling variants people type interchangeably.
pub fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{064B}'..='\u{0652}' | '\u{0640}'))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            c => c,
        })
        .collect()
}

impl Opt {
    /// Everything searchable, already folded.
    pub fn haystack(&self) -> String {
        let (c_en, c_ar) = self.cat.name();
        let cmds: Vec<String> = self.kind.choices().iter().map(|v| self.kind.show(v)).collect();
        fold(&[&cmds.join(" "), self.en, self.ar, self.words, c_en, c_ar].join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_commands() {
        let mut seen = std::collections::HashSet::new();
        for o in OPTIONS {
            assert!(seen.insert(o.kind.show(o.kind.choices()[0])), "{:?}", o.kind);
        }
    }

    #[test]
    fn arabic_search_ignores_spelling_variants() {
        let hit = |q: &str| OPTIONS.iter().filter(|o| o.haystack().contains(&fold(q))).count();
        assert!(hit("شاشة") > 0);
        assert_eq!(hit("شاشة"), hit("شاشه"));
        assert_eq!(hit("أنوية"), hit("انويه"));
        assert!(hit("fps limit") >= 3);
    }
}
