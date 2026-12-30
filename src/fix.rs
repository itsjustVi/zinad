//! Fix.so: puts Zinad's `fix.so` into a game's folder and takes it out again.
//!
//! The file is only ever copied, never read for any other purpose. A `fix.so`
//! that Zinad did not put there is neither replaced nor deleted.

use crate::launch::Line;
use crate::options::Kind;
use crate::saves::data_dir;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

const FILE: &str = "fix.so";
pub const KIND: Kind = Kind::Env("LD_AUDIT", &["./fix.so"]);

/// Whether these launch options load the fix.
pub fn is_on(options: &str) -> bool {
    Line::parse(options).get(&KIND).as_deref() == Some("./fix.so")
}

/// Size and date, enough to recognise a copy without reading it.
fn stamp(p: &Path) -> Option<String> {
    let m = fs::symlink_metadata(p).ok().filter(|m| m.is_file())?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    Some(format!("{}.{}", m.len(), t.as_nanos()))
}

/// The copies made for one game: stamp and path.
fn copies(record: &Path) -> Vec<(String, PathBuf)> {
    let text = fs::read_to_string(record).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once(' ')).map(|(s, p)| (s.into(), p.into())).collect()
}

/// The user's own fix.so, or the one that came with a system-wide install.
fn source() -> Option<PathBuf> {
    let own = data_dir()?.join(FILE);
    let system = Path::new("/usr/share/zinad").join(FILE);
    // Tests must not depend on what is installed on this PC.
    Some(if !own.is_file() && system.is_file() && !cfg!(test) { system } else { own })
}

/// Whether there is a fix.so to copy. Without one the switch is hidden.
pub fn available() -> bool {
    source().is_some_and(|s| s.is_file())
}

fn paths(id: u32) -> Result<(PathBuf, PathBuf), String> {
    let data = data_dir().ok_or("no home folder")?;
    Ok((source().ok_or("no home folder")?, data.join("fix").join(id.to_string())))
}

/// Make sure the fix is in all of these folders of a game.
pub fn put(id: u32, dirs: &[PathBuf]) -> Result<(), String> {
    let (source, record) = paths(id)?;
    if dirs.is_empty() {
        return Err("the game's folder was not found".into());
    }
    put_in(&source, &record, dirs)
}

fn put_in(source: &Path, record: &Path, dirs: &[PathBuf]) -> Result<(), String> {
    let mut mine = copies(record);
    for dir in dirs {
        let target = dir.join(FILE);
        let now = stamp(&target);
        let ours = now.is_some() && mine.iter().any(|(s, p)| *p == target && Some(s) == now.as_ref());
        let new = stamp(source);
        if fs::symlink_metadata(&target).is_ok() && (!ours || new.is_none() || new == now) {
            continue;
        }
        if new.is_none() {
            return Err(format!("{} is missing", source.display()));
        }
        let tmp = dir.join(".fix.so.zinad");
        let copy = || -> io::Result<SystemTime> {
            fs::copy(source, &tmp)?;
            let date = fs::metadata(source)?.modified()?;
            fs::File::options().write(true).open(&tmp)?.set_modified(date)?;
            // Renaming leaves a running game with the file it already opened.
            fs::rename(&tmp, &target)?;
            Ok(date)
        };
        copy().map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("{}: {e}", target.display())
        })?;
        mine.retain(|(_, p)| *p != target);
        mine.extend(stamp(&target).map(|s| (s, target)));
        let text: String = mine.iter().map(|(s, p)| format!("{s} {}\n", p.display())).collect();
        fs::create_dir_all(record.parent().unwrap_or(record))
            .and_then(|()| fs::write(record, text))
            .map_err(|e| format!("{}: {e}", record.display()))?;
    }
    Ok(())
}

/// Bring the copies already in games up to date after Zinad itself was updated.
/// Files that are gone or were changed since are left as they are.
pub fn refresh() -> Result<(), String> {
    let (Some(source), Some(data)) = (source(), data_dir()) else { return Ok(()) };
    refresh_in(&source, &data.join("fix"))
}

fn refresh_in(source: &Path, records: &Path) -> Result<(), String> {
    let mut result = Ok(());
    for record in fs::read_dir(records).into_iter().flatten().flatten().map(|e| e.path()) {
        let dirs: Vec<PathBuf> = copies(&record)
            .into_iter()
            .filter(|(s, p)| stamp(p).as_ref() == Some(s))
            .filter_map(|(_, p)| p.parent().map(Path::to_owned))
            .collect();
        // One game that can't be written to must not hold back the others.
        result = result.and(put_in(source, &record, &dirs));
    }
    result
}

/// Delete the copies made for a game.
pub fn take(id: u32) {
    if let Ok((_, record)) = paths(id) {
        take_in(&record);
    }
}

fn take_in(record: &Path) {
    for (s, p) in copies(record) {
        if stamp(&p) == Some(s) {
            let _ = fs::remove_file(p);
        }
    }
    let _ = fs::remove_file(record);
}

/// Whether every folder has a fix.so, ours or not.
pub fn is_in(dirs: &[PathBuf]) -> bool {
    !dirs.is_empty() && dirs.iter().all(|d| d.join(FILE).is_file())
}

/// The folder Steam last started a game in, found in Steam's log.
pub fn start_dir(log: &str, game: &Path) -> Option<PathBuf> {
    log.lines().rev().find_map(|l| {
        let dir = Path::new(l.split_once("chdir \"")?.1.trim_end().strip_suffix('"')?);
        // Cheap check first: most lines are about other games.
        (dir.components().any(|c| Some(c.as_os_str()) == game.file_name())).then_some(())?;
        dir.canonicalize().ok().filter(|d| d.starts_with(game) && d.is_dir())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_updates_and_removes_only_its_own() {
        let root = std::env::temp_dir().join(format!("zinad-fix-{}", std::process::id()));
        let (source, record) = (root.join("data/fix.so"), root.join("data/fix/7"));
        let (a, b) = (root.join("a game"), root.join("a game/bin"));
        for d in [&b, &root.join("data")] {
            fs::create_dir_all(d).unwrap();
        }
        let dirs = [a.clone(), b.clone()];
        assert!(put_in(&source, &record, &dirs).is_err());
        assert!(!is_in(&dirs));

        fs::write(&source, "one").unwrap();
        fs::write(b.join(FILE), "by hand").unwrap();
        put_in(&source, &record, &dirs).unwrap();
        assert!(is_in(&dirs));
        assert_eq!(fs::read_to_string(a.join(FILE)).unwrap(), "one");
        assert_eq!(fs::read_to_string(b.join(FILE)).unwrap(), "by hand");

        // A newer fix replaces our copy.
        fs::write(&source, "two!").unwrap();
        put_in(&source, &record, &dirs).unwrap();
        assert_eq!(fs::read_to_string(a.join(FILE)).unwrap(), "two!");

        take_in(&record);
        assert!(!a.join(FILE).exists() && !record.exists());
        assert_eq!(fs::read_to_string(b.join(FILE)).unwrap(), "by hand");

        // Our copy, replaced by the user since: theirs now.
        put_in(&source, &record, &dirs).unwrap();
        fs::write(a.join(FILE), "changed").unwrap();
        take_in(&record);
        assert_eq!(fs::read_to_string(a.join(FILE)).unwrap(), "changed");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn refresh_updates_only_untouched_copies() {
        let root = std::env::temp_dir().join(format!("zinad-refresh-{}", std::process::id()));
        let (source, records) = (root.join("data/fix.so"), root.join("data/fix"));
        let dirs = ["ours", "changed", "gone", "by hand"].map(|d| root.join(d));
        for d in dirs.iter().chain([&root.join("data")]) {
            fs::create_dir_all(d).unwrap();
        }
        let read = |d: &PathBuf| fs::read_to_string(d.join(FILE)).ok();
        // Nothing was ever copied.
        refresh_in(&source, &records).unwrap();

        fs::write(&source, "one").unwrap();
        fs::write(dirs[3].join(FILE), "by hand").unwrap();
        put_in(&source, &records.join("7"), &dirs[..2]).unwrap();
        put_in(&source, &records.join("8"), &dirs[2..]).unwrap();
        fs::write(dirs[1].join(FILE), "changed").unwrap();
        fs::remove_file(dirs[2].join(FILE)).unwrap();

        fs::write(&source, "two!").unwrap();
        refresh_in(&source, &records).unwrap();
        assert_eq!(read(&dirs[0]).as_deref(), Some("two!"));
        assert_eq!(read(&dirs[1]).as_deref(), Some("changed"));
        assert_eq!(read(&dirs[2]), None);
        assert_eq!(read(&dirs[3]).as_deref(), Some("by hand"));

        // Without a source the copies stay, and they can still be taken out.
        fs::remove_file(&source).unwrap();
        refresh_in(&source, &records).unwrap();
        assert_eq!(read(&dirs[0]).as_deref(), Some("two!"));
        take_in(&records.join("7"));
        assert_eq!(read(&dirs[0]), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_the_start_folder() {
        let root = std::env::temp_dir().join(format!("zinad-start-{}", std::process::id()));
        fs::create_dir_all(root.join("Hades/x64Vk")).unwrap();
        fs::create_dir_all(root.join("Hades 2")).unwrap();
        let root = root.canonicalize().unwrap();
        let r = root.display();
        let log = format!("[1] chdir \"{r}/Hades\"\n[2] chdir \"{r}/Hades/x64Vk/\"\n[3] chdir \"{r}/Hades 2\"\nx\n");
        assert_eq!(start_dir(&log, &root.join("Hades")), Some(root.join("Hades/x64Vk")));
        assert_eq!(start_dir(&log, &root.join("Hades 2")), Some(root.join("Hades 2")));
        assert_eq!(start_dir(&log, &root.join("Other")), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn knows_when_it_is_on() {
        assert!(is_on("MANGOHUD=1 LD_AUDIT=./fix.so gamemoderun %command%"));
        assert!(!is_on("LD_AUDIT=/other.so %command%"));
        assert!(!is_on(""));
    }
}
