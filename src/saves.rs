//! Keeps a game's saves safe while its Proton version changes.
//!
//! Proton keeps the game's folder when moving to the same or a newer version.
//! Moving to an older one makes it delete the files it created itself. That
//! leaves save files alone but includes `user.reg`, the registry, where many
//! Unity games keep settings and progress.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Once this many backups exist, for all games together, the old ones go.
const LIMIT: usize = 3;

#[derive(Clone, Debug)]
pub struct Backup {
    pub id: u32,
    pub path: PathBuf,
    /// Seconds since 1970.
    pub when: i64,
    /// The Proton build in use when it was made.
    pub tool: String,
}

/// Where Zinad keeps its own files.
pub fn data_dir() -> Option<PathBuf> {
    let data = match std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".local/share"),
    };
    Some(data.join("zinad"))
}

fn store() -> Option<PathBuf> {
    Some(data_dir()?.join("saves"))
}

/// Backups of one game, newest first.
pub fn list(id: u32) -> Vec<Backup> {
    let mut all = list_all();
    all.retain(|b| b.id == id);
    all
}

/// Backups of every game, newest first.
pub fn list_all() -> Vec<Backup> {
    store().map(|d| list_in(&d)).unwrap_or_default()
}

fn list_in(store: &Path) -> Vec<Backup> {
    let entries = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten();
    let mut all: Vec<Backup> = entries(store)
        .filter_map(|g| Some((g.file_name().to_str()?.parse::<u32>().ok()?, g.path())))
        .flat_map(|(id, dir)| {
            entries(&dir)
                .filter_map(|e| {
                    Some(Backup {
                        id,
                        when: e.file_name().to_str()?.parse().ok()?,
                        tool: fs::read_to_string(e.path().join("proton")).ok()?,
                        path: e.path(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    all.sort_by_key(|b| std::cmp::Reverse(b.when));
    all
}

/// Once there are LIMIT backups, delete all but the newest. The only copy of a
/// game that has not been started since is kept: nobody knows yet if it works.
/// `played` gives the time a game was last played, in seconds since 1970.
pub fn prune(played: impl Fn(u32) -> Option<i64>) {
    if let Some(d) = store() {
        prune_in(&d, played);
    }
}

fn prune_in(store: &Path, played: impl Fn(u32) -> Option<i64>) {
    let all = list_in(store);
    if all.len() < LIMIT {
        return;
    }
    let mut seen = vec![all[0].id];
    for b in &all[1..] {
        let newest_of_game = !seen.contains(&b.id);
        seen.push(b.id);
        if newest_of_game && played(b.id).is_none_or(|t| t <= b.when) {
            continue;
        }
        let _ = delete(b);
    }
}

pub fn delete(b: &Backup) -> io::Result<()> {
    fs::remove_dir_all(&b.path)?;
    // Drop the game's folder too when this was its last backup.
    let _ = b.path.parent().map(fs::remove_dir);
    Ok(())
}

/// Bytes in all files of a backup.
pub fn size(b: &Backup) -> u64 {
    fn walk(d: &Path) -> u64 {
        fs::read_dir(d).into_iter().flatten().flatten().map(|e| match e.file_type() {
            Ok(k) if k.is_dir() => walk(&e.path()),
            Ok(k) if k.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        }).sum()
    }
    walk(&b.path)
}

/// Copy the saves of `id` aside. `pfx` is the game's Proton folder.
pub fn backup(id: u32, pfx: &Path, tool: &str) -> io::Result<()> {
    let dir = store().ok_or_else(|| io::Error::other("no home folder"))?;
    backup_in(&dir.join(id.to_string()), pfx, tool)
}

fn backup_in(dir: &Path, pfx: &Path, tool: &str) -> io::Result<()> {
    let mut when = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    while dir.join(when.to_string()).exists() {
        when += 1;
    }
    // Only a finished copy gets its final name.
    let part = dir.join(format!("{when}.part"));
    let copy = || -> io::Result<()> {
        fs::create_dir_all(&part)?;
        copy_tree(&pfx.join("drive_c/users"), &part.join("users"))?;
        for reg in ["user.reg", "system.reg"] {
            if pfx.join(reg).is_file() {
                copy_file(&pfx.join(reg), &part.join(reg))?;
            }
        }
        fs::write(part.join("proton"), tool)?;
        fs::rename(&part, dir.join(when.to_string()))
    };
    if let Err(e) = copy() {
        let _ = fs::remove_dir_all(&part);
        return Err(e);
    }
    Ok(())
}

/// Put saved files and registry back. Files made since then are kept.
pub fn restore(b: &Backup, pfx: &Path) -> io::Result<()> {
    if !b.path.join("proton").is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "this backup no longer exists"));
    }
    copy_tree(&b.path.join("users"), &pfx.join("drive_c/users"))?;
    let reg = b.path.join("user.reg");
    if reg.is_file() {
        let tmp = pfx.join("user.reg.zinad-tmp");
        copy_file(&reg, &tmp)?;
        fs::rename(&tmp, pfx.join("user.reg"))?;
    }
    Ok(())
}

/// Temporary files and installed launchers: large, and never saves.
fn is_junk(p: &Path) -> bool {
    ["Local/Temp", "Local Settings/Temp", "AppData/Local/Programs"].iter().any(|j| p.ends_with(j))
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let kind = e.file_type()?;
        if is_junk(&src) {
            continue;
        } else if kind.is_symlink() {
            if dst.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(fs::read_link(&src)?, &dst)?;
            }
        } else if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else if kind.is_file() {
            copy_file(&src, &dst)?;
        }
    }
    Ok(())
}

/// Copy with the modification time, which games use to order their saves.
/// On btrfs and XFS the copy shares disk space with the original.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to)?;
    let time = fs::metadata(from)?.modified()?;
    // A read-only file can't be opened to set its time; the content matters more.
    let _ = fs::File::options().append(true).open(to).and_then(|f| f.set_modified(time));
    Ok(())
}

/// Major and minor of a prefix version: "10.1000-105", "GE-Proton11-5", "CachyOS-11.0-100".
pub fn version(v: &str) -> Option<(u32, u32)> {
    let v = v.trim();
    if let Some((_, ge)) = v.split_once("GE-Proton") {
        return Some((ge.split('-').next()?.parse().ok()?, 0));
    }
    let (major, minor) = v.split('-').find_map(|p| p.split_once('.'))?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// The prefix version a `proton` script upgrades game folders to.
pub fn script_version(script: &str) -> Option<(u32, u32)> {
    let line = script.lines().find(|l| l.starts_with("CURRENT_PREFIX_VERSION"))?;
    version(line.split('"').nth(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn versions() {
        assert_eq!(version("11.0-100\n"), Some((11, 0)));
        assert_eq!(version("10.1000-105"), Some((10, 1000)));
        assert_eq!(version("GE-Proton11-5"), Some((11, 0)));
        assert_eq!(version("CachyOS-11.0-100"), Some((11, 0)));
        assert_eq!(version("junk"), None);
        assert!(script_version("x\nCURRENT_PREFIX_VERSION=\"9.0-203\"\n") < version("GE-Proton11-3"));
    }

    #[test]
    fn backup_survives_loss_and_keeps_newer_files() {
        let root = std::env::temp_dir().join(format!("zinad-saves-{}", std::process::id()));
        let (store, pfx) = (root.join("store"), root.join("pfx"));
        let game = store.join("7");
        let me = pfx.join("drive_c/users/steamuser");
        let save = me.join("Saved Games/slot1.sav");
        fs::create_dir_all(save.parent().unwrap()).unwrap();
        fs::create_dir_all(me.join("AppData/Local/Temp")).unwrap();
        fs::write(me.join("AppData/Local/Temp/big"), "x").unwrap();
        fs::write(&save, "level 9").unwrap();
        let old = SystemTime::now() - Duration::from_secs(9999);
        fs::File::options().append(true).open(&save).unwrap().set_modified(old).unwrap();
        fs::write(pfx.join("user.reg"), "progress").unwrap();
        std::os::unix::fs::symlink("./Saved Games", me.join("link")).unwrap();

        backup_in(&game, &pfx, "proton_experimental").unwrap();
        let b = list_in(&store).remove(0);
        assert_eq!(b.tool, "proton_experimental");
        assert!(!b.path.join("users/steamuser/AppData/Local/Temp").exists());

        // What an older Proton does, plus a save made afterwards.
        fs::remove_file(pfx.join("user.reg")).unwrap();
        fs::write(&save, "corrupt").unwrap();
        fs::write(me.join("Saved Games/slot2.sav"), "new").unwrap();
        restore(&b, &pfx).unwrap();
        assert_eq!(fs::read_to_string(&save).unwrap(), "level 9");
        assert_eq!(fs::metadata(&save).unwrap().modified().unwrap(), old);
        assert_eq!(fs::read_to_string(pfx.join("user.reg")).unwrap(), "progress");
        assert!(me.join("Saved Games/slot2.sav").exists());

        // A backup that is gone must be reported, not "restored".
        delete(&b).unwrap();
        assert!(!game.exists());
        assert!(restore(&b, &pfx).is_err());
        // A copy that can't be finished must not look like a backup.
        assert!(backup_in(&pfx.join("user.reg/no"), &pfx, "x").is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn third_backup_clears_the_old_two() {
        let root = std::env::temp_dir().join(format!("zinad-prune-{}", std::process::id()));
        let add = |id: u32, when: i64| {
            let d = root.join(id.to_string()).join(when.to_string());
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("proton"), "x").unwrap();
        };
        let left = || list_in(&root).iter().map(|b| (b.id, b.when)).collect::<Vec<_>>();
        let played = |_| Some(1000);

        // Two different games: nothing happens yet. The third clears both.
        add(1, 100);
        add(2, 200);
        prune_in(&root, played);
        assert_eq!(left(), [(2, 200), (1, 100)]);
        add(3, 300);
        prune_in(&root, played);
        assert_eq!(left(), [(3, 300)]);

        // Game 4 was not started since its backup, so its only copy stays.
        add(4, 400);
        add(5, 500);
        prune_in(&root, |id| (id != 4).then_some(1000));
        assert_eq!(left(), [(5, 500), (4, 400)]);

        // Older copies of one game go even if it was not started in between.
        add(5, 600);
        prune_in(&root, |_| None);
        assert_eq!(left(), [(5, 600), (4, 400)]);
        fs::remove_dir_all(&root).unwrap();
    }

    /// Times a real backup. Reads the game folder and writes to a temporary one.
    /// ZINAD_PFX=<.../compatdata/ID/pfx> ZINAD_OUT=<dir> cargo test real_size -- --ignored
    #[test]
    #[ignore = "needs ZINAD_PFX and ZINAD_OUT"]
    fn real_size() {
        let (pfx, out) = (std::env::var("ZINAD_PFX").unwrap(), std::env::var("ZINAD_OUT").unwrap());
        let t = std::time::Instant::now();
        backup_in(Path::new(&out), Path::new(&pfx), "x").unwrap();
        println!("backup took {:?}", t.elapsed());
    }
}
