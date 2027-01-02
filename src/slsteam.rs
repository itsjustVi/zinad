//! Reading and editing SLSsteam's `config.yaml` without parsing all of YAML.
//!
//! Spacewar simulation is a per-game entry in SLSsteam's `FakeAppIds` map. It
//! tells Steam itself that the game runs under another App ID, so ownership,
//! presence, matchmaking and tickets use that ID too. The map is edited as
//! text, so comments, ordering and everything else in the file stay as they
//! are.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

const HEADER: &str = "FakeAppIds";

/// Where SLSsteam keeps its config, following the same XDG rules as SLSsteam.
pub fn config_path() -> Option<PathBuf> {
    let base = match env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env::var_os("HOME").filter(|v| !v.is_empty())?).join(".config"),
    };
    Some(base.join("SLSsteam/config.yaml"))
}

/// SLSsteam is installed and has a config we can edit.
pub fn available() -> bool {
    config_path().is_some_and(|p| p.is_file())
}

/// The fake App ID set for one game, if it has one.
pub fn read(appid: u32) -> Option<u32> {
    let text = fs::read_to_string(config_path()?).ok()?;
    fake_id(&text, appid)
}

/// Every per-game fake App ID in the config.
pub fn all() -> HashMap<u32, u32> {
    let Some(text) = config_path().and_then(|p| fs::read_to_string(p).ok()) else {
        return HashMap::new();
    };
    fake_ids(&text)
}

/// Give `appid` a fake App ID in SLSsteam.
pub fn set(appid: u32, fake: u32) -> Result<(), String> {
    update(appid, Some(fake))
}

/// Remove `appid` from SLSsteam's fake App IDs.
pub fn unset(appid: u32) -> Result<(), String> {
    update(appid, None)
}

fn update(appid: u32, fake: Option<u32>) -> Result<(), String> {
    let Some(path) = config_path() else { return Ok(()) };
    let old = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("SLSsteam config: {e}")),
    };
    let new = edit(&old, appid, fake).map_err(|e| format!("SLSsteam: {e}"))?;
    if new == old {
        return Ok(());
    }
    write_atomic(&path, &new).map_err(|e| format!("SLSsteam config: {e}"))
}

fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    // Keep the permissions of the original and swap it in atomically.
    let tmp = path.with_extension("yaml.zinad-tmp");
    let done = fs::copy(path, &tmp)
        .and_then(|_| fs::write(&tmp, text))
        .and_then(|()| fs::File::open(&tmp)?.sync_all())
        .and_then(|()| fs::rename(&tmp, path));
    done.inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// A config split into lines without losing its line-ending style.
struct Text {
    lines: Vec<String>,
    trailing: bool,
    eol: &'static str,
}

impl Text {
    fn parse(text: &str) -> Text {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let trailing = text.ends_with('\n');
        if text.is_empty() {
            return Text { lines: Vec::new(), trailing: false, eol };
        }
        let body = if trailing { &text[..text.len() - 1] } else { text };
        let lines = body
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
            .collect();
        Text { lines, trailing, eol }
    }

    fn render(&self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let mut out = self.lines.join(self.eol);
        if self.trailing {
            out.push_str(self.eol);
        }
        out
    }
}

fn header(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(HEADER)?;
    let rest = rest.trim_start_matches([' ', '\t']);
    rest.strip_prefix(':')
}

fn is_inline(line: &str) -> bool {
    let after = header(line).unwrap_or("");
    let code = after.split('#').next().unwrap_or("");
    !code.trim().is_empty()
}

struct Entry {
    idx: usize,
    value_start: usize,
    value_end: usize,
    value: String,
}

fn leading_ws_len(s: &str) -> usize {
    s.bytes().take_while(|b| *b == b' ' || *b == b'\t').count()
}

fn parse_id(s: &str) -> Option<u32> {
    let s = s.trim().trim_matches(['"', '\'']);
    let id: u32 = s.parse().ok()?;
    (id != 0).then_some(id)
}

fn scan(lines: &[String], header_idx: usize) -> (HashMap<u32, Entry>, usize, String) {
    let mut entries = HashMap::new();
    let mut last = header_idx;
    let mut indent = "  ".to_owned();

    for (idx, line) in lines.iter().enumerate().skip(header_idx + 1) {
        let stripped = line.trim_start_matches([' ', '\t']);
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        let indent_len = leading_ws_len(line);
        if indent_len == 0 {
            break;
        }
        let rest = &line[indent_len..];
        let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len == 0 {
            break;
        }
        let key: u32 = match rest[..digits_len].parse() {
            Ok(k) => k,
            Err(_) => break,
        };
        let after_key = &line[indent_len + digits_len..];
        let ws = leading_ws_len(after_key);
        let colon = indent_len + digits_len + ws;
        if line.as_bytes().get(colon) != Some(&b':') {
            break;
        }
        let after_colon_start = colon + 1;
        let after_colon = &line[after_colon_start..];
        let code_end = after_colon_start + after_colon.find('#').unwrap_or(after_colon.len());
        let code = &line[after_colon_start..code_end];
        let pad = leading_ws_len(code);
        let value_start = after_colon_start + pad;
        let value = code[pad..].trim_end();
        let value_end = value_start + value.len();

        indent = line[..indent_len].to_owned();
        last = idx;
        entries.insert(key, Entry { idx, value_start, value_end, value: value.to_owned() });
    }
    (entries, last, indent)
}

fn find_header(lines: &[String]) -> Option<usize> {
    lines.iter().position(|l| header(l).is_some())
}

/// The fake App ID of one game in the given config text.
pub fn fake_id(text: &str, appid: u32) -> Option<u32> {
    let config = Text::parse(text);
    let header_idx = find_header(&config.lines)?;
    if is_inline(&config.lines[header_idx]) {
        return None;
    }
    let (entries, ..) = scan(&config.lines, header_idx);
    parse_id(&entries.get(&appid)?.value)
}

/// All per-game fake App IDs in the given config text.
pub fn fake_ids(text: &str) -> HashMap<u32, u32> {
    let config = Text::parse(text);
    let Some(header_idx) = find_header(&config.lines) else { return HashMap::new() };
    if is_inline(&config.lines[header_idx]) {
        return HashMap::new();
    }
    let (entries, ..) = scan(&config.lines, header_idx);
    entries
        .into_iter()
        .filter(|(id, _)| *id != 0)
        .filter_map(|(id, entry)| Some((id, parse_id(&entry.value)?)))
        .collect()
}

/// Set or remove one game's fake App ID in a config text.
pub fn edit(text: &str, appid: u32, fake: Option<u32>) -> Result<String, String> {
    let mut config = Text::parse(text);
    let header_idx = find_header(&config.lines);

    let Some(header_idx) = header_idx else {
        let Some(fake) = fake else { return Ok(text.to_owned()) };
        if !config.lines.is_empty() && !config.lines.last().is_some_and(String::is_empty) {
            config.lines.push(String::new());
        }
        config.lines.push(format!("{HEADER}:"));
        config.lines.push(format!("  {appid}: {fake}"));
        return Ok(config.render());
    };

    if is_inline(&config.lines[header_idx]) {
        return Err("FakeAppIds: has an inline value, refusing to rewrite".into());
    }

    let (entries, last, indent) = scan(&config.lines, header_idx);
    match (fake, entries.get(&appid)) {
        (Some(fake), Some(entry)) => {
            if parse_id(&entry.value) == Some(fake)
                || entry.value == fake.to_string()
            {
                return Ok(text.to_owned());
            }
            let line = &mut config.lines[entry.idx];
            line.replace_range(entry.value_start..entry.value_end, &fake.to_string());
            Ok(config.render())
        }
        (Some(fake), None) => {
            config.lines.insert(last + 1, format!("{indent}{appid}: {fake}"));
            Ok(config.render())
        }
        (None, Some(entry)) => {
            config.lines.remove(entry.idx);
            Ok(config.render())
        }
        (None, None) => Ok(text.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_edits_map_preserving_the_rest() {
        let original = "DisableFamilyShareLock: yes\nFakeAppIds:\n  730: 480   # existing\n\nSafeMode: no\n";
        assert_eq!(fake_id(original, 730), Some(480));
        assert_eq!(fake_id(original, 620), None);

        let added = edit(original, 440, Some(480)).unwrap();
        assert_eq!(fake_id(&added, 440), Some(480));
        assert_eq!(fake_id(&added, 730), Some(480));
        assert!(added.contains("730: 480   # existing"));
        assert!(added.contains("SafeMode: no"));

        let updated = edit(&added, 730, Some(620)).unwrap();
        assert_eq!(fake_id(&updated, 730), Some(620));
        assert!(updated.contains("620   # existing"));
        assert_eq!(updated.matches("730:").count(), 1);

        let removed = edit(&updated, 730, None).unwrap();
        assert_eq!(fake_id(&removed, 730), None);
        assert_eq!(fake_id(&removed, 440), Some(480));
        assert!(removed.contains("SafeMode: no"));
    }

    #[test]
    fn creates_a_missing_header_and_preserves_indent() {
        let original = "PlayNotOwnedGames: yes\n";
        let added = edit(original, 620, Some(480)).unwrap();
        assert!(added.contains("PlayNotOwnedGames: yes\n\nFakeAppIds:\n  620: 480\n"));

        let wide = "FakeAppIds:\n    111: 480\n";
        let added = edit(wide, 222, Some(480)).unwrap();
        assert!(added.contains("    222: 480"));
    }

    #[test]
    fn keeps_line_endings_and_trailing_newline_state() {
        let text = "FakeAppIds:\r\n  10: 480\r\nNext: yes\r\n";
        let added = edit(text, 20, Some(480)).unwrap();
        assert_eq!(added, "FakeAppIds:\r\n  10: 480\r\n  20: 480\r\nNext: yes\r\n");

        let no_trailing = "FakeAppIds:\n  10: 480";
        let added = edit(no_trailing, 20, Some(480)).unwrap();
        assert_eq!(added, "FakeAppIds:\n  10: 480\n  20: 480");
        let removed = edit(&added, 20, None).unwrap();
        assert_eq!(removed, no_trailing);
    }

    #[test]
    fn refuses_inline_map() {
        let text = "FakeAppIds: {1: 2}\n";
        assert!(edit(text, 9, Some(480)).is_err());
        assert!(edit(text, 1, None).is_err());
        assert_eq!(fake_id(text, 1), None);
    }

    #[test]
    fn reads_all_and_skips_zero_entries() {
        let text = "FakeAppIds:\n  0: 480\n  10: 480\n  20: \"620\"\n";
        let all = fake_ids(text);
        assert_eq!(all.get(&10), Some(&480));
        assert_eq!(all.get(&20), Some(&620));
        assert!(!all.contains_key(&0));
    }

    #[test]
    fn writes_files_atomically_and_ignores_missing_ones() {
        let dir = env::temp_dir().join(format!("zinad-slsteam-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.yaml");
        fs::write(&path, "FakeAppIds:\n  10: 480\n").unwrap();
        let old = fs::read_to_string(&path).unwrap();
        let new = edit(&old, 20, Some(480)).unwrap();
        write_atomic(&path, &new).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), new);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
