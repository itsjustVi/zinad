//! Finding Steam, its installed games, and saving launch options.

use crate::{appid, fix, live, onlinefix, saves, slsteam, vdf};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Game {
    pub id: u32,
    pub name: String,
    pub options: String,
    /// Internal name of the Proton build, or None for a native Linux game.
    pub tool: Option<String>,
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub logo: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Steam {
    root: PathBuf,
    config: PathBuf,
    /// A test copy: never talk to the real Steam.
    sandbox: bool,
}

/// Edits waiting to be stored, by app id.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub options: BTreeMap<u32, String>,
    pub tools: BTreeMap<u32, String>,
    /// The App ID to use instead of the game's own, or None to go back.
    pub app_ids: BTreeMap<u32, Option<u32>>,
    /// The same, for SLSsteam's `FakeAppIds` map in its config.yaml.
    pub fake_app_ids: BTreeMap<u32, Option<u32>>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
            && self.tools.is_empty()
            && self.app_ids.is_empty()
            && self.fake_app_ids.is_empty()
    }

    /// Drop everything that `sent` has stored, unless it changed again since.
    pub fn forget(&mut self, sent: &Changes) {
        self.options.retain(|id, v| sent.options.get(id) != Some(v));
        self.tools.retain(|id, v| sent.tools.get(id) != Some(v));
        self.forget_app_ids(sent);
    }

    /// App IDs are stored even while Steam can't take the rest.
    pub fn forget_app_ids(&mut self, sent: &Changes) {
        self.app_ids.retain(|id, v| sent.app_ids.get(id) != Some(v));
        self.fake_app_ids.retain(|id, v| sent.fake_app_ids.get(id) != Some(v));
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Saved {
    /// Steam accepted the change while running.
    Live,
    /// Written to the config file; Steam is closed.
    File,
    /// Only the game's own folder changed, which Steam has no part in.
    Game,
    /// Steam is running but unreachable. Writing now would be overwritten.
    SteamBusy,
}

/// Runtimes and tools Steam installs next to the games.
fn is_tool(id: u32, name: &str) -> bool {
    id == 228980 || name.starts_with("Proton ") || name.starts_with("Steam Linux Runtime")
}

static SAVE: Mutex<()> = Mutex::new(());
static ONLINE_FIX: Mutex<()> = Mutex::new(());

impl Steam {
    pub fn find() -> Option<Steam> {
        let custom = std::env::var_os("ZINAD_STEAM_ROOT").map(PathBuf::from);
        let sandbox = custom.is_some();
        let roots = match custom {
            Some(r) => vec![r],
            None => {
                let home = PathBuf::from(std::env::var_os("HOME")?);
                vec![home.join(".steam/steam"), home.join(".local/share/Steam")]
            }
        };
        roots.into_iter().find_map(|r| {
            let root = r.canonicalize().ok()?;
            let config = user_config(&root)?;
            Some(Steam { root, config, sandbox })
        })
    }

    /// Whether this is a test copy, where no game may be started.
    pub fn is_copy(&self) -> bool {
        self.sandbox
    }

    pub fn games(&self) -> Vec<Game> {
        let read = |p: PathBuf| fs::read_to_string(p).unwrap_or_default();
        let local = read(self.config.clone());
        let apps: HashMap<&str, vdf::Node> = vdf::block(&local, &vdf::APPS)
            .map(|r| vdf::children(&local, r).into_iter().collect())
            .unwrap_or_default();

        let config = read(self.root.join("config/config.vdf"));
        let tools: HashMap<&str, String> = vdf::block(&config, &vdf::TOOLS)
            .map(|r| {
                vdf::children(&config, r)
                    .into_iter()
                    .filter_map(|(k, n)| match n {
                        vdf::Node::Block(b) => Some((k, vdf::value(&config, b, "name")?)),
                        _ => None,
                    })
                    .filter(|(_, v)| !v.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        // Steam lists here the games it runs as Windows builds.
        let compat = read(self.config.with_file_name("compat.vdf"));
        let windows: Vec<&str> = vdf::block(&compat, &["platform_overrides"])
            .map(|r| {
                vdf::children(&compat, r)
                    .into_iter()
                    .filter_map(|(k, n)| match n {
                        vdf::Node::Block(b) => {
                            (vdf::value(&compat, b, "src")? == "windows").then_some(k)
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut games: BTreeMap<u32, Game> = BTreeMap::new();
        for dir in self.libraries() {
            for e in fs::read_dir(dir.join("steamapps")).into_iter().flatten().flatten() {
                let file = e.file_name();
                let Some(id) = file
                    .to_str()
                    .and_then(|f| f.strip_prefix("appmanifest_")?.strip_suffix(".acf")?.parse().ok())
                else {
                    continue;
                };
                let text = read(e.path());
                let Some(name) =
                    vdf::block(&text, &["AppState"]).and_then(|r| vdf::value(&text, r, "name"))
                else {
                    continue;
                };
                if is_tool(id, &name) {
                    continue;
                }
                let key = id.to_string();
                let options = match apps.get(key.as_str()) {
                    Some(vdf::Node::Block(r)) => vdf::value(&local, r.clone(), "LaunchOptions"),
                    _ => None,
                };
                let own = tools.get(key.as_str());
                let tool = if own.is_some_and(|t| is_native_tool(t)) {
                    None
                } else if own.is_some() || windows.contains(&key.as_str()) {
                    own.or(tools.get("0")).cloned().or(Some("proton_experimental".into()))
                } else {
                    None
                };
                let art = self.root.join("appcache/librarycache").join(&key);
                games.insert(id, Game {
                    id,
                    name,
                    options: options.unwrap_or_default(),
                    tool,
                    cover: art_file(&art, &["library_600x900.jpg", "library_capsule.jpg"]),
                    hero: art_file(&art, &["library_hero.jpg"]),
                    logo: art_file(&art, &["logo.png"]),
                });
            }
        }
        let mut games: Vec<Game> = games.into_values().collect();
        games.sort_by_cached_key(|g| g.name.to_lowercase());
        games
    }

    fn libraries(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.root.clone()];
        let text = fs::read_to_string(self.root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        if let Some(r) = vdf::block(&text, &["libraryfolders"]) {
            for (_, n) in vdf::children(&text, r) {
                if let vdf::Node::Block(b) = n
                    && let Some(p) = vdf::value(&text, b, "path")
                    && let Ok(p) = Path::new(&p).canonicalize()
                    && !dirs.contains(&p)
                {
                    dirs.push(p);
                }
            }
        }
        dirs
    }

    /// Current launch options and Proton build straight from a running Steam.
    pub fn read_live(&self, ids: &[u32]) -> Option<HashMap<u32, live::Details>> {
        if self.sandbox {
            return None;
        }
        live::Session::open().ok()?.details(ids).ok()
    }

    /// Save everything in `changes`. Safe to call from any thread.
    pub fn save(&self, changes: &Changes) -> Result<Saved, String> {
        let _guard = SAVE.lock().unwrap_or_else(|e| e.into_inner());
        if changes.is_empty() {
            return Ok(Saved::File);
        }
        self.write_app_ids(&changes.app_ids)?;
        self.write_fake_app_ids(&changes.fake_app_ids)?;
        if changes.options.is_empty() && changes.tools.is_empty() {
            return Ok(Saved::Game);
        }
        if self.running() {
            let Ok(mut s) = live::Session::open() else {
                return Ok(Saved::SteamBusy);
            };
            self.place_fix(&changes.options)?;
            self.protect(&changes.tools)?;
            for (id, tool) in &changes.tools {
                s.set_tool(*id, tool)?;
            }
            for (id, opts) in &changes.options {
                s.set(*id, opts)?;
            }
            Self::remove_fix(&changes.options);
            return Ok(Saved::Live);
        }
        self.write(changes)?;
        Ok(Saved::File)
    }

    pub fn running(&self) -> bool {
        !self.sandbox && steam_pid().is_some()
    }

    fn write(&self, changes: &Changes) -> Result<(), String> {
        self.write_app_ids(&changes.app_ids)?;
        self.write_fake_app_ids(&changes.fake_app_ids)?;
        self.place_fix(&changes.options)?;
        self.protect(&changes.tools)?;
        if !changes.tools.is_empty() {
            edit_file(&self.root.join("config/config.vdf"), |mut text| {
                for (id, tool) in &changes.tools {
                    text = vdf::with_compat_tool(&text, *id, tool)?;
                }
                Some(text)
            })?;
        }
        if !changes.options.is_empty() {
            edit_file(&self.config, |mut text| {
                for (id, opts) in &changes.options {
                    text = vdf::with_launch_options(&text, *id, opts)?;
                }
                Some(text)
            })?;
            Self::remove_fix(&changes.options);
        }
        Ok(())
    }

    fn write_app_ids(&self, app_ids: &BTreeMap<u32, Option<u32>>) -> Result<(), String> {
        for (id, want) in app_ids {
            let pfx = self.prefix(*id).ok_or("App ID: start the game once first")?;
            if appid::read(&pfx) == *want {
                continue;
            }
            if playing(*id) {
                return Err("App ID: the game is running".into());
            }
            appid::write(&pfx, *want).map_err(|e| format!("App ID: {e}"))?;
        }
        Ok(())
    }

    fn write_fake_app_ids(&self, app_ids: &BTreeMap<u32, Option<u32>>) -> Result<(), String> {
        for (id, want) in app_ids {
            match want {
                Some(fake) => slsteam::set(*id, *fake)?,
                None => slsteam::unset(*id)?,
            }
        }
        Ok(())
    }

    /// The games that use another App ID than their own.
    pub fn app_ids(&self, ids: &[u32]) -> HashMap<u32, u32> {
        ids.iter().filter_map(|id| Some((*id, appid::read(&self.prefix(*id)?)?))).collect()
    }

    /// The games whose fake App ID is set in SLSsteam's config.
    pub fn fake_app_ids(&self, ids: &[u32]) -> HashMap<u32, u32> {
        let map = slsteam::all();
        ids.iter().filter_map(|id| Some((*id, *map.get(id)?))).collect()
    }

    /// Whether the game has been started with Proton, so its App ID can change.
    pub fn can_set_app_id(&self, id: u32) -> bool {
        self.prefix(id).is_some_and(|p| appid::ready(&p))
    }

    /// Put fix.so into the games that load it. Runs before the options are
    /// stored, so a game is never told to load a file that isn't there.
    fn place_fix(&self, options: &BTreeMap<u32, String>) -> Result<(), String> {
        for (id, _) in options.iter().filter(|(_, o)| fix::is_on(o)) {
            fix::put(*id, &self.fix_dirs(*id)).map_err(|e| format!("Fix.so: {e}"))?;
        }
        Ok(())
    }

    fn remove_fix(options: &BTreeMap<u32, String>) {
        options.iter().filter(|(_, o)| !fix::is_on(o)).for_each(|(id, _)| fix::take(*id));
    }

    /// Give games the fix.so of this version of Zinad, if they have an older one.
    pub fn refresh_fixes(&self) -> Result<(), String> {
        let _guard = SAVE.lock().unwrap_or_else(|e| e.into_inner());
        fix::refresh()
    }

    /// Whether fix.so is everywhere the game may look for it.
    pub fn has_fix(&self, id: u32) -> bool {
        fix::is_in(&self.fix_dirs(id))
    }

    /// The game's main folder, as named by its appmanifest.
    pub fn game_dir(&self, id: u32) -> Option<PathBuf> {
        self.libraries().iter().map(|l| l.join("steamapps")).find_map(|apps| {
            let text = fs::read_to_string(apps.join(format!("appmanifest_{id}.acf"))).ok()?;
            let name = vdf::value(&text, vdf::block(&text, &["AppState"])?, "installdir")?;
            let common = apps.join("common").canonicalize().ok()?;
            let dir = common.join(name).canonicalize().ok()?;
            (dir != common && dir.is_dir()).then_some(dir)
        })
    }

    /// Download and apply an Online Fix. The caller adds its launch option
    /// once this succeeds.
    pub fn install_online_fix(&self, id: u32, fix: &onlinefix::Fix, winmm_added: bool) -> Result<(), String> {
        let _guard = ONLINE_FIX.lock().unwrap_or_else(|e| e.into_inner());
        if playing(id) {
            return Err("the game is running".into());
        }
        if !self.games().into_iter().any(|g| g.id == id && g.tool.is_some()) {
            return Err("Online Fix is only for Proton games".into());
        }
        let root = self.game_dir(id).ok_or("the game's folder was not found")?;
        onlinefix::install(id, &root, fix, winmm_added, || playing(id))
    }

    /// Remove an Online Fix and return whether Zinad had added `winmm`.
    pub fn remove_online_fix(&self, id: u32) -> Result<bool, String> {
        let _guard = ONLINE_FIX.lock().unwrap_or_else(|e| e.into_inner());
        if playing(id) {
            return Err("the game is running".into());
        }
        let root = self.game_dir(id).ok_or("the game's folder was not found")?;
        onlinefix::remove(id, &root)
    }

    /// `./fix.so` is looked up in the folder Steam starts the game in. That is
    /// the game's main folder, or for some games one inside it.
    fn fix_dirs(&self, id: u32) -> Vec<PathBuf> {
        let Some(game) = self.game_dir(id) else {
            return Vec::new();
        };
        let start = ["console-linux.txt", "console-linux.previous.txt"].iter().find_map(|f| {
            let log = fs::read(self.root.join("logs").join(f)).ok()?;
            fix::start_dir(&String::from_utf8_lossy(&log), &game)
        });
        let mut dirs = vec![game];
        dirs.extend(start.filter(|s| *s != dirs[0]));
        dirs
    }

    /// Back up the saves of every game about to change its Proton build. If that
    /// fails nothing is changed.
    fn protect(&self, tools: &BTreeMap<u32, String>) -> Result<(), String> {
        for id in tools.keys() {
            if playing(*id) {
                return Err("the game is running".into());
            }
            if let Some(pfx) = self.prefix(*id) {
                let now = fs::read_to_string(pfx.with_file_name("version")).unwrap_or_default();
                saves::backup(*id, &pfx, now.trim()).map_err(|e| format!("backup of saves: {e}"))?;
            }
        }
        if !tools.is_empty() {
            self.prune();
        }
        Ok(())
    }

    /// The Windows folder Proton made for a game, once it has been started.
    pub fn prefix(&self, id: u32) -> Option<PathBuf> {
        self.libraries()
            .iter()
            .map(|l| l.join("steamapps/compatdata").join(id.to_string()).join("pfx"))
            .find(|p| p.join("drive_c").is_dir())
    }

    fn prune(&self) {
        let local = fs::read_to_string(&self.config).unwrap_or_default();
        saves::prune(|id| {
            let id = id.to_string();
            let app = vdf::block(&local, &[&vdf::APPS[..], &[id.as_str()]].concat())?;
            vdf::value(&local, app, "LastPlayed")?.parse().ok()
        });
    }

    /// Delete the given backups. Never touches the games' own saves.
    pub fn clear_backups(&self, all: &[saves::Backup]) -> Result<(), String> {
        let _guard = SAVE.lock().unwrap_or_else(|e| e.into_inner());
        all.iter().try_for_each(|b| saves::delete(b).map_err(|e| e.to_string()))
    }

    /// Put a backup back, keeping a copy of how things are now.
    pub fn restore(&self, id: u32, b: &saves::Backup) -> Result<(), String> {
        let _guard = SAVE.lock().unwrap_or_else(|e| e.into_inner());
        if playing(id) {
            return Err("the game is running".into());
        }
        let pfx = self.prefix(id).ok_or("the game has no save folder")?;
        let now = fs::read_to_string(pfx.with_file_name("version")).unwrap_or_default();
        saves::backup(id, &pfx, now.trim()).map_err(|e| e.to_string())?;
        saves::restore(b, &pfx).map_err(|e| e.to_string())?;
        // Only now: cleaning up earlier could delete the backup being restored.
        self.prune();
        Ok(())
    }

    /// Whether `script`'s Proton is older than the one that last ran the game.
    pub fn is_older(&self, id: u32, script: &str) -> bool {
        let last = self
            .prefix(id)
            .and_then(|p| fs::read_to_string(p.with_file_name("version")).ok())
            .and_then(|v| saves::version(&v));
        matches!((saves::script_version(script), last), (Some(new), Some(old)) if new < old)
    }

    /// Internal names of the installed Proton builds, Valve's first, newest first.
    pub fn tools(&self) -> Vec<String> {
        let names = |dir: PathBuf| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        let mut valve: Vec<String> = Vec::new();
        for l in self.libraries() {
            for dir in names(l.join("steamapps/common")).filter(|d| d.join("proton").is_file()) {
                let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                valve.extend(match name {
                    "Proton - Experimental" => Some("proton_experimental".to_owned()),
                    "Proton Hotfix" => Some("proton_hotfix".to_owned()),
                    _ => name
                        .strip_prefix("Proton ")
                        .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
                        .map(|v| format!("proton_{v}")),
                });
            }
        }
        let mut custom: Vec<String> = Vec::new();
        for dir in names(self.root.join("compatibilitytools.d")).filter(|d| d.join("proton").is_file()) {
            let text = fs::read_to_string(dir.join("compatibilitytool.vdf")).unwrap_or_default();
            if let Some(r) = vdf::block(&text, &["compatibilitytools", "compat_tools"]) {
                custom.extend(vdf::children(&text, r).into_iter().map(|(k, _)| k.to_owned()));
            }
        }
        let rank = |t: &String| match t.as_str() {
            "proton_experimental" => 0,
            "proton_hotfix" => 2,
            _ => 1,
        };
        valve.sort_by_key(|t| (rank(t), std::cmp::Reverse(numbers(t))));
        // "Latest" builds carry no number: list them before the numbered ones.
        custom.sort_by_key(|t| (!t.contains("Latest"), std::cmp::Reverse(numbers(t)), t.clone()));
        valve.extend(custom);
        let mut seen = std::collections::HashSet::new();
        valve.retain(|t| seen.insert(t.clone()));
        valve
    }

    /// Close Steam and save. The caller starts Steam again afterwards.
    pub fn stop_and_save(&self, changes: &Changes) -> Result<(), StopError> {
        if game_running() {
            return Err(StopError::GameRunning);
        }
        Command::new("steam")
            .arg("-shutdown")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| StopError::Other(format!("steam: {e}")))?;
        let start = Instant::now();
        while self.running() {
            if start.elapsed() > Duration::from_secs(40) {
                return Err(StopError::Timeout);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        // Steam writes its config as it goes down; let that finish.
        std::thread::sleep(Duration::from_millis(500));
        self.write(changes).map_err(StopError::Other)
    }

    /// Source of the `proton` script of a tool, to see which variables it knows.
    pub fn proton_script(&self, tool: &str) -> Option<String> {
        let tools = self.root.join("compatibilitytools.d");
        for e in fs::read_dir(tools).into_iter().flatten().flatten() {
            let manifest = fs::read_to_string(e.path().join("compatibilitytool.vdf")).unwrap_or_default();
            let names_it = vdf::block(&manifest, &["compatibilitytools", "compat_tools"])
                .is_some_and(|r| vdf::children(&manifest, r).iter().any(|(k, _)| *k == tool));
            if names_it {
                return fs::read_to_string(e.path().join("proton")).ok();
            }
        }
        let dir = match tool {
            "proton_experimental" => "Proton - Experimental".to_owned(),
            "proton_hotfix" => "Proton Hotfix".to_owned(),
            t => format!("Proton {}.0", t.strip_prefix("proton_")?),
        };
        self.libraries().iter().find_map(|l| {
            let common = l.join("steamapps/common");
            [dir.clone(), format!("{dir} (Beta)")]
                .iter()
                .find_map(|d| fs::read_to_string(common.join(d).join("proton")).ok())
        })
    }
}

/// "GE-Proton11-14" → [11, 14], so 11-14 sorts after 11-3.
fn numbers(s: &str) -> Vec<u32> {
    s.trim_end_matches("-x86_64").split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}

/// Rewrite one of Steam's files, keeping the previous version beside it.
fn edit_file(path: &Path, edit: impl FnOnce(String) -> Option<String>) -> Result<(), String> {
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    let old = fs::read_to_string(path).map_err(at)?;
    let new = edit(old.clone())
        .ok_or_else(|| format!("{} has an unexpected format; nothing was changed", path.display()))?;
    if new == old {
        return Ok(());
    }
    // These files can hold sign-in data, so copies keep the same permissions.
    fs::copy(path, path.with_extension("vdf.zinad-backup")).map_err(at)?;
    // Write a sibling then rename, so a crash can never leave half a file.
    let tmp = path.with_extension("vdf.zinad-tmp");
    let done = fs::copy(path, &tmp)
        .and_then(|_| fs::write(&tmp, &new))
        .and_then(|()| fs::File::open(&tmp)?.sync_all())
        .and_then(|()| fs::rename(&tmp, path));
    done.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        at(e)
    })
}

pub fn is_native_tool(tool: &str) -> bool {
    tool.is_empty() || tool.starts_with("steamlinuxruntime")
}

/// "proton_experimental" → "Proton Experimental"
pub fn tool_title(tool: &str) -> String {
    match tool.strip_prefix("proton_") {
        Some("experimental") => "Proton Experimental".into(),
        Some("hotfix") => "Proton Hotfix".into(),
        Some(v) => format!("Proton {v}"),
        None => tool.trim_end_matches("-x86_64").into(),
    }
}

/// The config of the account used most recently.
fn user_config(root: &Path) -> Option<PathBuf> {
    fs::read_dir(root.join("userdata"))
        .ok()?
        .flatten()
        .filter(|e| e.file_name() != "0")
        .map(|e| e.path().join("config/localconfig.vdf"))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .max()
        .map(|(_, p)| p)
}

/// Artwork sits in the game's cache folder or one hashed folder below it.
fn art_file(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let subs: Vec<PathBuf> =
        fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    names.iter().find_map(|n| {
        std::iter::once(dir).chain(subs.iter().map(PathBuf::as_path)).map(|d| d.join(n)).find(|p| p.is_file())
    })
}

fn steam_pid() -> Option<u32> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let pid: u32 = fs::read_to_string(home.join(".steam/steam.pid")).ok()?.trim().parse().ok()?;
    let comm = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    comm.starts_with("steam").then_some(pid)
}

pub fn cmdlines() -> impl Iterator<Item = String> {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().as_encoded_bytes()[0].is_ascii_digit())
        .filter_map(|e| fs::read(e.path().join("cmdline")).ok())
        .map(|b| String::from_utf8_lossy(&b).replace('\0', " "))
}

/// Whether this game is running right now.
pub fn playing(id: u32) -> bool {
    let mark = format!("SteamLaunch AppId={id} ");
    cmdlines().any(|c| c.contains(&mark))
}

fn game_running() -> bool {
    cmdlines().any(|c| c.contains("SteamLaunch AppId="))
}

pub enum StopError {
    GameRunning,
    Timeout,
    Other(String),
}
