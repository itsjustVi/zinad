//! Makes a game tell Steam another App ID.
//!
//! Steam always gives a game its own ID in the `SteamAppId` variable, and a
//! `steam_appid.txt` is only read when that is missing.
//!
//! Proton games need no launch option: Windows variables kept in the game's own
//! registry win over the ones it is started with, and Proton hands `SteamAppId`
//! on to Steam. Linux games have no such place, so there the variable goes into
//! the launch options. Either way, removing it is all it takes to go back.

use crate::launch::Line;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

/// Spacewar, Valve's own test game.
pub const DEFAULT: u32 = 480;

const VAR: &str = "SteamAppId";
const REG: &str = "user.reg";
const SECTION: &[u8] = b"[Environment]";
const KEY: &[u8] = b"\"SteamAppId\"=";

/// A typed App ID. Arabic keyboards may give ٤٨٠.
pub fn parse(text: &str) -> Option<u32> {
    let ascii: String = text
        .trim()
        .chars()
        .map(|c| match c {
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            c => c,
        })
        .collect();
    if !ascii.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    ascii.parse().ok().filter(|id| *id != 0)
}

/// The App ID set in launch options.
pub fn in_options(options: &str) -> Option<u32> {
    parse(Line::parse(options).get_env(VAR)?)
}

/// The launch options with this App ID, or without any.
pub fn with_options(options: &str, id: Option<u32>) -> String {
    let mut line = Line::parse(options);
    line.set_env(VAR, id.map(|id| id.to_string()).as_deref());
    line.to_string()
}

/// Whether the game has a registry to write to, so it was started before.
pub fn ready(pfx: &Path) -> bool {
    pfx.join(REG).is_file()
}

/// The App ID set for this game, or None when it uses its own.
pub fn read(pfx: &Path) -> Option<u32> {
    find(&fs::read(pfx.join(REG)).ok()?)
}

/// Set the App ID, or go back to the game's own. The game must be closed, or
/// Wine would write its own copy of the registry over this.
pub fn write(pfx: &Path, id: Option<u32>) -> io::Result<()> {
    let path = pfx.join(REG);
    let old = fs::read(&path)?;
    if !old.starts_with(b"WINE REGISTRY") {
        return Err(io::Error::other("the game's registry has an unexpected format"));
    }
    let new = edit(&old, id);
    if new == old {
        return Ok(());
    }
    // Games keep progress in here: write a sibling, then rename.
    let tmp = pfx.join("user.reg.zinad-tmp");
    let done = fs::copy(&path, &tmp)
        .and_then(|_| fs::write(&tmp, &new))
        .and_then(|()| fs::File::open(&tmp)?.sync_all())
        .and_then(|()| fs::rename(&tmp, &path));
    done.inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

fn is_key(line: &[u8]) -> bool {
    line.get(..KEY.len()).is_some_and(|k| k.eq_ignore_ascii_case(KEY))
}

fn is_section(line: &[u8]) -> bool {
    line.get(..SECTION.len()).is_some_and(|k| k.eq_ignore_ascii_case(SECTION))
}

fn find(reg: &[u8]) -> Option<u32> {
    let line = reg
        .split(|b| *b == b'\n')
        .skip_while(|l| !is_section(l))
        .skip(1)
        .take_while(|l| !l.starts_with(b"["))
        .find(|l| is_key(l))?;
    std::str::from_utf8(&line[KEY.len()..]).ok()?.trim().trim_matches('"').parse().ok()
}

/// The file is handled as bytes, so everything else in it stays exactly as it is.
fn edit(reg: &[u8], id: Option<u32>) -> Vec<u8> {
    let entry = id.map(|id| [KEY, format!("\"{id}\"\n").as_bytes()].concat());
    let mut out = Vec::with_capacity(reg.len() + 64);
    // `due`: the section has started, but its own "#time" line may still follow.
    let (mut inside, mut found, mut due) = (false, false, false);
    let add = |out: &mut Vec<u8>| {
        if !out.ends_with(b"\n") {
            out.push(b'\n');
        }
        out.extend(entry.iter().flatten());
    };
    for line in reg.split_inclusive(|b| *b == b'\n') {
        if due && !line.starts_with(b"#") {
            due = false;
            add(&mut out);
        }
        if line.starts_with(b"[") {
            inside = is_section(line);
            due = inside && !found && entry.is_some();
            found |= inside;
        } else if inside && is_key(line) {
            continue;
        }
        out.extend_from_slice(line);
    }
    if due {
        add(&mut out);
    }
    if let Some(entry) = entry.filter(|_| !found) {
        if !out.ends_with(b"\n") {
            out.push(b'\n');
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        out.extend_from_slice(format!("\n[Environment] {now}\n").as_bytes());
        out.extend(entry);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const REG: &[u8] = b"WINE REGISTRY Version 2\n;; All keys relative to X\n\n[Control Panel] 1\n\"SteamAppId\"=\"7\"\n\n[Environment] 1789805657\n#time=1dd480eddbb1076\n\"TEMP\"=\"C:\\\\Temp\"\n\"Odd\"=\"\xff\"\n\n[Keyboard Layout\\\\Preload] 2\n\"1\"=\"0409\"\n";

    #[test]
    fn set_change_and_go_back() {
        assert_eq!(find(REG), None);
        let on = edit(REG, Some(480));
        assert_eq!(find(&on), Some(480));
        let other = edit(&on, Some(4_000_000_000));
        assert_eq!(find(&other), Some(4_000_000_000));
        assert!(String::from_utf8_lossy(&on).contains("\n#time=1dd480eddbb1076\n\"SteamAppId\"=\"480\"\n\"TEMP\""));
        assert_eq!(edit(&other, None), REG);
        // A section with nothing in it, at the very end
        assert_eq!(edit(b"[Environment] 1\n#time=2\n", Some(5)), b"[Environment] 1\n#time=2\n\"SteamAppId\"=\"5\"\n");
        assert_eq!(edit(REG, None), REG);
    }

    #[test]
    fn makes_a_missing_section() {
        let on = edit(b"WINE REGISTRY Version 2\n\n[Software] 1\n\"a\"=\"b\"", Some(480));
        assert_eq!(find(&on), Some(480));
        assert_eq!(find(&edit(&on, None)), None);
    }

    #[test]
    fn launch_options() {
        let on = with_options("MANGOHUD=1 gamemoderun %command% -novid", Some(480));
        assert_eq!(on, "MANGOHUD=1 SteamAppId=480 gamemoderun %command% -novid");
        assert_eq!(in_options(&on), Some(480));
        assert_eq!(with_options(&on, None), "MANGOHUD=1 gamemoderun %command% -novid");
        assert_eq!(with_options("", Some(620)), "SteamAppId=620 %command%");
        assert_eq!(with_options("SteamAppId=620 %command%", None), "");
        assert_eq!(in_options("SteamAppId=abc %command%"), None);
    }

    #[test]
    fn typed_ids() {
        assert_eq!(parse(" 480 "), Some(480));
        assert_eq!(parse("٤٨٠"), Some(480));
        for bad in ["", "0", "-5", "+5", "48o", "99999999999"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    /// Writes to a made-up prefix, to see what Wine makes of it.
    /// ZINAD_PFX=<folder> ZINAD_APPID=<id, or 0 to go back> cargo test real_prefix -- --ignored
    #[test]
    #[ignore = "needs ZINAD_PFX and ZINAD_APPID"]
    fn real_prefix() {
        let id: u32 = std::env::var("ZINAD_APPID").unwrap().parse().unwrap();
        write(Path::new(&std::env::var_os("ZINAD_PFX").unwrap()), Some(id).filter(|i| *i != 0)).unwrap();
    }

    #[test]
    fn only_touches_a_registry() {
        let dir = std::env::temp_dir().join(format!("zinad-appid-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(!ready(&dir) && write(&dir, Some(480)).is_err());
        fs::write(dir.join("user.reg"), "something else").unwrap();
        assert!(write(&dir, Some(480)).is_err());
        assert_eq!(fs::read(dir.join("user.reg")).unwrap(), b"something else");
        fs::write(dir.join("user.reg"), REG).unwrap();
        write(&dir, Some(480)).unwrap();
        assert_eq!(read(&dir), Some(480));
        write(&dir, None).unwrap();
        assert_eq!(fs::read(dir.join("user.reg")).unwrap(), REG);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
