//! Online Fix: finds a game's multiplayer fix on online-fix.me, puts it in
//! the game's folder, and takes it out again.
//!
//! The site's archives are password-protected RAR files. They are downloaded
//! only from the uploads server's `Fix Repair/` folder, checked before and
//! after extraction, and applied through a private staging folder with backups
//! and a journal so a failed install can put the game back as it was.

use crate::launch::Line;
use crate::saves::data_dir;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const SITE: &str = "https://online-fix.me";
const UPLOADS_HOST: &str = "uploads.online-fix.me:2053";
const USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";
pub const PASSWORD: &str = "online-fix.me";

const MAX_ARCHIVE_ENTRIES: usize = 20_000;
const MAX_EXPANDED_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_PAGE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct Fix {
    pub archive_url: String,
    pub listing_url: String,
    /// Only used by tests, where a local fixture stands in for the site.
    pub local: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    New,
    Replaced,
}

impl Action {
    fn as_str(self) -> &'static str {
        match self {
            Action::New => "new",
            Action::Replaced => "replaced",
        }
    }
}

#[derive(Clone, Debug)]
struct Entry {
    path: String,
    action: Action,
    hash: String,
}

#[derive(Clone, Debug)]
struct Manifest {
    entries: Vec<Entry>,
    dirs: Vec<String>,
    winmm_added: bool,
}

/// Lowercase words only, so punctuation, spacing and case don't matter.
/// A few GTA abbreviations are expanded so the site's shorter names match
/// Steam's full display names.
pub fn normalize(name: &str) -> String {
    let words: Vec<String> = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    if words.is_empty() {
        return String::new();
    }
    let gta = words[0] == "gta"
        || (words.first().map(String::as_str) == Some("grand")
            && words.get(1).map(String::as_str) == Some("theft")
            && words.get(2).map(String::as_str) == Some("auto"));
    if !gta {
        return words.concat();
    }
    let mut out = vec!["grand".to_owned(), "theft".to_owned(), "auto".to_owned()];
    let start = if words[0] == "gta" { 1 } else { 3 };
    for (i, word) in words.iter().enumerate().skip(start) {
        match word.as_str() {
            "the" => {}
            "sa" => {
                out.push("san".into());
                out.push("andreas".into());
            }
            "de" => {
                out.push("definitive".into());
                out.push("edition".into());
            }
            "vice" if words.get(i + 1).map(String::as_str) != Some("city") => {
                out.push("vice".into());
                out.push("city".into());
            }
            "i" => out.push("1".into()),
            "ii" => out.push("2".into()),
            "iii" => out.push("3".into()),
            "iv" => out.push("4".into()),
            "v" => out.push("5".into()),
            "vi" => out.push("6".into()),
            _ => out.push(word.clone()),
        }
    }
    out.concat()
}

/// Add `winmm=n,b` to WINEDLLOVERRIDES while keeping every existing entry.
/// Returns the new options and whether an entry was actually added.
pub fn add_winmm(options: &str) -> (String, bool) {
    let mut line = Line::parse(options);
    let current = line.get_env("WINEDLLOVERRIDES").unwrap_or("").to_owned();
    let already = current.split(';').any(|entry| {
        entry
            .split_once('=')
            .map_or(entry, |(names, _)| names)
            .split(',')
            .any(|name| name.trim().eq_ignore_ascii_case("winmm"))
    });
    if already {
        return (options.to_owned(), false);
    }
    let new = if current.trim().is_empty() {
        "winmm=n,b".to_owned()
    } else {
        format!("{};winmm=n,b", current.trim_end_matches(';'))
    };
    line.set_env("WINEDLLOVERRIDES", Some(&new));
    (line.to_string(), true)
}

/// Remove only the standalone `winmm=n,b` entry Zinad added, leaving grouped
/// entries and every other launch option untouched.
pub fn remove_winmm(options: &str) -> String {
    let mut line = Line::parse(options);
    let Some(current) = line.get_env("WINEDLLOVERRIDES").map(str::to_owned) else {
        return options.to_owned();
    };
    let entries: Vec<&str> = current.split(';').collect();
    let kept: Vec<&str> = entries
        .iter()
        .copied()
        .filter(|entry| {
            let Some((names, mode)) = entry.split_once('=') else {
                return true;
            };
            !(names.trim().eq_ignore_ascii_case("winmm") && mode.trim().eq_ignore_ascii_case("n,b"))
        })
        .filter(|entry| !entry.trim().is_empty())
        .collect();
    if kept.len() == entries.iter().filter(|e| !e.trim().is_empty()).count() {
        return options.to_owned();
    }
    if kept.is_empty() {
        line.set_env("WINEDLLOVERRIDES", None);
    } else {
        line.set_env("WINEDLLOVERRIDES", Some(&kept.join(";")));
    }
    line.to_string()
}

fn base_dir() -> Result<PathBuf, String> {
    Ok(data_dir().ok_or("no home folder")?.join("onlinefix"))
}

fn record_dir(id: u32) -> Result<PathBuf, String> {
    Ok(base_dir()?.join(id.to_string()))
}

/// Whether Zinad has a record for this game's Online Fix.
pub fn installed(id: u32) -> bool {
    record_dir(id)
        .ok()
        .is_some_and(|d| fs::symlink_metadata(d.join("manifest.json")).is_ok_and(|m| m.is_file()))
}

fn private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
}

fn work_dir() -> Result<PathBuf, String> {
    let base = base_dir()?.join("work");
    private_dir(&base).map_err(|e| format!("{}: {e}", base.display()))?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let path = base.join(format!("{}-{stamp}-{n}", std::process::id()));
    private_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

// ── Looking up the fix on online-fix.me ─────────────────────────────────

fn decode_page(bytes: &[u8]) -> String {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let cp1251 = head.contains("charset=windows-1251") || head.contains("charset=cp1251");
    if cp1251 {
        return decode_cp1251(bytes);
    }
    match String::from_utf8(bytes.to_vec()) {
        Ok(text) => text,
        Err(_) => decode_cp1251(bytes),
    }
}

fn decode_cp1251(bytes: &[u8]) -> String {
    const TABLE: [char; 128] = [
        '\u{0402}', '\u{0403}', '\u{201A}', '\u{0453}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
        '\u{20AC}', '\u{2030}', '\u{0409}', '\u{2039}', '\u{040A}', '\u{040C}', '\u{040B}', '\u{040F}',
        '\u{0452}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
        '\u{FFFD}', '\u{2122}', '\u{0459}', '\u{203A}', '\u{045A}', '\u{045C}', '\u{045B}', '\u{045F}',
        '\u{00A0}', '\u{040E}', '\u{045E}', '\u{0408}', '\u{00A4}', '\u{0490}', '\u{00A6}', '\u{00A7}',
        '\u{0401}', '\u{00A9}', '\u{0404}', '\u{00AB}', '\u{00AC}', '\u{00AD}', '\u{00AE}', '\u{0407}',
        '\u{00B0}', '\u{00B1}', '\u{0406}', '\u{0456}', '\u{0491}', '\u{00B5}', '\u{00B6}', '\u{00B7}',
        '\u{0451}', '\u{2116}', '\u{0454}', '\u{00BB}', '\u{0458}', '\u{0405}', '\u{0455}', '\u{0457}',
        '\u{0410}', '\u{0411}', '\u{0412}', '\u{0413}', '\u{0414}', '\u{0415}', '\u{0416}', '\u{0417}',
        '\u{0418}', '\u{0419}', '\u{041A}', '\u{041B}', '\u{041C}', '\u{041D}', '\u{041E}', '\u{041F}',
        '\u{0420}', '\u{0421}', '\u{0422}', '\u{0423}', '\u{0424}', '\u{0425}', '\u{0426}', '\u{0427}',
        '\u{0428}', '\u{0429}', '\u{042A}', '\u{042B}', '\u{042C}', '\u{042D}', '\u{042E}', '\u{042F}',
        '\u{0430}', '\u{0431}', '\u{0432}', '\u{0433}', '\u{0434}', '\u{0435}', '\u{0436}', '\u{0437}',
        '\u{0438}', '\u{0439}', '\u{043A}', '\u{043B}', '\u{043C}', '\u{043D}', '\u{043E}', '\u{043F}',
        '\u{0440}', '\u{0441}', '\u{0442}', '\u{0443}', '\u{0444}', '\u{0445}', '\u{0446}', '\u{0447}',
        '\u{0448}', '\u{0449}', '\u{044A}', '\u{044B}', '\u{044C}', '\u{044D}', '\u{044E}', '\u{044F}',
    ];
    bytes
        .iter()
        .map(|b| if *b < 0x80 { char::from(*b) } else { TABLE[usize::from(*b - 0x80)] })
        .collect()
}

fn html_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';').filter(|end| *end <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        if let Some(c) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    html_unescape(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = name.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find(&needle) {
        let at = from + rel;
        let before_ok = at == 0
            || tag.as_bytes()[at - 1].is_ascii_whitespace()
            || tag.as_bytes()[at - 1] == b'<';
        let after = at + needle.len();
        if !before_ok {
            from = after;
            continue;
        }
        let mut i = after;
        let bytes = tag.as_bytes();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            from = after;
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            return Some(html_unescape(&tag[start..i]));
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
            i += 1;
        }
        return Some(html_unescape(&tag[start..i]));
    }
    None
}

fn find_tag<'a>(html: &'a str, name: &str, from: usize) -> Option<(usize, usize, &'a str)> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("<{}", name.to_ascii_lowercase());
    let mut pos = from;
    while let Some(rel) = lower.get(pos..)?.find(&needle) {
        let start = pos + rel;
        let after = start + needle.len();
        let boundary = html.as_bytes().get(after).copied();
        if boundary.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
            let end = html[start..].find('>')? + start;
            return Some((start, end, &html[start + 1..end]));
        }
        pos = after;
    }
    None
}

fn class_has(tag: &str, class: &str) -> bool {
    extract_attr(tag, "class")
        .is_some_and(|c| c.split_whitespace().any(|word| word.eq_ignore_ascii_case(class)))
}

fn extract_hrefs(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some((_, end, tag)) = find_tag(html, "a", from) {
        if let Some(href) = extract_attr(tag, "href") {
            out.push(href);
        }
        from = end + 1;
    }
    out
}

fn strip_online_suffix(title: &str) -> &str {
    let trimmed = title.trim();
    for suffix in [" по сети", " online"] {
        if let Some(cut) = trimmed.len().checked_sub(suffix.len())
            && let Some(tail) = trimmed.get(cut..)
            && tail.to_lowercase() == suffix
        {
            return trimmed[..cut].trim();
        }
    }
    trimmed
}

fn h2_title(block: &str) -> Option<String> {
    let mut from = 0;
    while let Some((_, end, tag)) = find_tag(block, "h2", from) {
        if class_has(tag, "title") {
            let lower = block.to_ascii_lowercase();
            let close = lower[end + 1..].find("</h2>")? + end + 1;
            return Some(strip_tags(&block[end + 1..close]));
        }
        from = end + 1;
    }
    None
}

fn big_link_href(block: &str) -> Option<String> {
    let mut from = 0;
    while let Some((_, end, tag)) = find_tag(block, "a", from) {
        if class_has(tag, "big-link")
            && let Some(href) = extract_attr(tag, "href")
        {
            return Some(href);
        }
        from = end + 1;
    }
    None
}

fn site_url(href: &str) -> Option<String> {
    let href = href.trim();
    let url = if let Some(rest) = href.strip_prefix("https://") {
        let authority = rest.split('/').next()?;
        if !authority.eq_ignore_ascii_case("online-fix.me") && !authority.eq_ignore_ascii_case("www.online-fix.me") {
            return None;
        }
        format!("https://{rest}")
    } else if let Some(rest) = href.strip_prefix("http://") {
        let authority = rest.split('/').next()?;
        if !authority.eq_ignore_ascii_case("online-fix.me") && !authority.eq_ignore_ascii_case("www.online-fix.me") {
            return None;
        }
        format!("https://{rest}")
    } else if href.starts_with('/') {
        format!("{SITE}{href}")
    } else {
        return None;
    };
    Some(url)
}

fn parse_search(html: &str, game_name: &str) -> Option<String> {
    let target = normalize(game_name);
    if target.is_empty() {
        return None;
    }
    for block in html.split("class=\"article clr\"").skip(1) {
        let Some(title) = h2_title(block) else { continue };
        let title = strip_online_suffix(&title);
        if normalize(title) != target {
            continue;
        }
        if let Some(url) = big_link_href(block).and_then(|h| site_url(&h)) {
            return Some(url);
        }
    }
    None
}

fn is_uploads_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let Some((authority, path)) = rest.split_once('/') else { return false };
    if !authority.eq_ignore_ascii_case(UPLOADS_HOST)
        && !authority.eq_ignore_ascii_case("uploads.online-fix.me")
    {
        return false;
    }
    if !path.starts_with("uploads/") || path.contains("..") || url.chars().any(char::is_whitespace) {
        return false;
    }
    true
}

fn parse_article_uploads(html: &str) -> Option<String> {
    extract_hrefs(html)
        .into_iter()
        .find(|href| is_uploads_url(href))
        .map(|url| if url.ends_with('/') { url } else { format!("{url}/") })
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(a * 16 + b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn safe_listing_name(raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw.contains('/')
        || raw.contains('\\')
        || raw.contains('\0')
        || raw.contains('?')
        || raw.contains('#')
        || raw.contains("..")
    {
        return None;
    }
    let name = percent_decode(raw);
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(|c| c.is_control())
    {
        return None;
    }
    Some(name)
}

fn join_listing(base: &str, raw_href: &str, directory: bool) -> Option<String> {
    let href = raw_href.trim();
    if href.starts_with('/')
        || href.contains("://")
        || href.contains('?')
        || href.contains('#')
        || href.contains("..")
        || href.contains('\\')
    {
        return None;
    }
    let (raw, trailing) = if directory {
        (href.trim_end_matches('/'), href.ends_with('/'))
    } else {
        (href, false)
    };
    if raw.contains('/') {
        return None;
    }
    let name = safe_listing_name(raw)?;
    let _ = name;
    let base = if base.ends_with('/') { base.to_owned() } else { format!("{base}/") };
    Some(if directory && trailing { format!("{base}{raw}/") } else { format!("{base}{raw}") })
}

fn parse_fix_repair_link(html: &str, base: &str) -> Option<String> {
    for href in extract_hrefs(html) {
        let href = href.trim();
        let decoded = percent_decode(href.trim_end_matches('/'));
        if decoded.eq_ignore_ascii_case("fix repair") {
            return join_listing(base, href, true);
        }
    }
    None
}

fn is_secondary_volume(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if let Some(pos) = lower.rfind(".part") {
        let rest = &lower[pos + 5..];
        if let Some(num) = rest.strip_suffix(".rar")
            && num.chars().all(|c| c.is_ascii_digit())
            && num.parse::<u32>().is_ok_and(|n| n > 1)
        {
            return true;
        }
    }
    false
}

fn pick_archive(html: &str, base: &str) -> Option<(String, String)> {
    let mut all = Vec::new();
    for href in extract_hrefs(html) {
        let href = href.trim();
        let raw = href.trim_end_matches('/');
        let Some(name) = safe_listing_name(raw) else { continue };
        if !name.to_ascii_lowercase().ends_with(".rar") || is_secondary_volume(&name) {
            continue;
        }
        let Some(url) = join_listing(base, raw, false) else { continue };
        all.push((url, name));
    }
    if all.is_empty() {
        return None;
    }
    let repair: Vec<(String, String)> = all
        .iter()
        .filter(|(_, name)| name.to_ascii_lowercase().contains("fix_repair"))
        .cloned()
        .collect();
    let mut chosen = if repair.is_empty() { all } else { repair };
    chosen.sort_by_key(|a| a.1.to_ascii_lowercase());
    chosen.pop()
}

fn curl() -> Command {
    let mut c = Command::new("curl");
    for var in ["LD_LIBRARY_PATH", "LD_PRELOAD", "LD_AUDIT", "STEAM_RUNTIME_LIBRARY_PATH", "STEAM_ZENITY"] {
        c.env_remove(var);
    }
    c
}

#[derive(Clone, Copy)]
enum Cookie<'a> {
    Write(&'a Path),
    Read(&'a Path),
}

fn curl_bytes(
    url: &str,
    timeout: u64,
    max_size: u64,
    cookie: Option<Cookie<'_>>,
) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("refusing a non-HTTPS address".into());
    }
    let mut c = curl();
    c.args([
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--max-time",
        &timeout.to_string(),
        "--max-filesize",
        &max_size.to_string(),
        "-A",
        USER_AGENT,
    ]);
    match cookie {
        Some(Cookie::Write(jar)) => {
            c.arg("-c").arg(jar);
        }
        Some(Cookie::Read(jar)) => {
            c.arg("-b").arg(jar);
        }
        None => {}
    }
    c.arg(url).stdin(Stdio::null());
    let out = c.output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.trim();
        return Err(if err.is_empty() { "download failed".into() } else { err.into() });
    }
    Ok(out.stdout)
}

fn curl_file(
    url: &str,
    dest: &Path,
    timeout: u64,
    max_size: u64,
    cookie: Option<Cookie<'_>>,
    referer: Option<&str>,
) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("refusing a non-HTTPS address".into());
    }
    let mut c = curl();
    c.args([
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--max-time",
        &timeout.to_string(),
        "--speed-limit",
        "10000",
        "--speed-time",
        "30",
        "--max-filesize",
        &max_size.to_string(),
        "-A",
        USER_AGENT,
    ]);
    match cookie {
        Some(Cookie::Write(jar)) => {
            c.arg("-c").arg(jar);
        }
        Some(Cookie::Read(jar)) => {
            c.arg("-b").arg(jar);
        }
        None => {}
    }
    if let Some(referer) = referer {
        c.arg("-e").arg(referer);
    }
    c.arg("-o").arg(dest).arg(url).stdin(Stdio::null());
    let out = c.output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        let _ = fs::remove_file(dest);
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.trim();
        return Err(if err.is_empty() { "download failed".into() } else { err.into() });
    }
    Ok(())
}

#[cfg(not(test))]
fn fetch_page(url: &str, timeout: u64) -> Result<String, String> {
    let bytes = curl_bytes(url, timeout, MAX_PAGE_BYTES, None)?;
    Ok(decode_page(&bytes))
}

#[cfg(test)]
fn fixture_dir() -> Option<PathBuf> {
    std::env::var_os("ZINAD_ONLINE_FIX_FIXTURE")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

#[cfg(test)]
fn fixture_lookup(dir: &Path, game_name: &str) -> Result<Option<Fix>, String> {
    let target = normalize(game_name);
    if target.is_empty() {
        return Ok(None);
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    entries.sort();
    for path in entries {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        if !matches!(ext.as_str(), "rar" | "zip" | "7z") {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if normalize(stem) != target {
            continue;
        }
        return Ok(Some(Fix {
            archive_url: String::new(),
            listing_url: String::new(),
            local: Some(path),
        }));
    }
    Ok(None)
}

/// Find the game's fix on online-fix.me. `Ok(None)` means the site has no
/// exact match or no `Fix Repair/` archive for it.
pub fn lookup(game_name: &str) -> Result<Option<Fix>, String> {
    #[cfg(test)]
    {
        match fixture_dir() {
            Some(dir) => fixture_lookup(&dir, game_name),
            None => Ok(None),
        }
    }
    #[cfg(not(test))]
    {
        let search = format!(
            "{SITE}/index.php?do=search&subaction=search&story={}",
            percent_encode(game_name)
        );
        let html = fetch_page(&search, 20)?;
        let Some(page_url) = parse_search(&html, game_name) else { return Ok(None) };
        let article = fetch_page(&page_url, 20)?;
        let Some(uploads) = parse_article_uploads(&article) else { return Ok(None) };
        let uploads = if uploads.ends_with('/') { uploads } else { format!("{uploads}/") };
        let root = fetch_page(&uploads, 20)?;
        let Some(fix_repair) = parse_fix_repair_link(&root, &uploads) else { return Ok(None) };
        let listing_url = if fix_repair.ends_with('/') { fix_repair } else { format!("{fix_repair}/") };

        let work = work_dir()?;
        let result = (|| {
            let jar = work.join("cookies.txt");
            let listing = curl_bytes(&listing_url, 25, MAX_PAGE_BYTES, Some(Cookie::Write(&jar)))?;
            let listing = decode_page(&listing);
            let Some((archive_url, _)) = pick_archive(&listing, &listing_url) else {
                return Ok(None);
            };
            Ok(Some(Fix {
                archive_url,
                listing_url: listing_url.clone(),
                local: None,
            }))
        })();
        let _ = fs::remove_dir_all(&work);
        result
    }
}

// ── Downloading and extracting ──────────────────────────────────────────

fn download_archive(fix: &Fix, dest: &Path, work: &Path) -> Result<(), String> {
    if let Some(local) = &fix.local {
        fs::copy(local, dest).map_err(|e| format!("{}: {e}", local.display()))?;
        return Ok(());
    }
    let jar = work.join("download-cookies.txt");
    // The uploads server only hands out the archive to a client that has just
    // requested its directory listing.
    curl_bytes(&fix.listing_url, 25, MAX_PAGE_BYTES, Some(Cookie::Write(&jar)))?;
    curl_file(
        &fix.archive_url,
        dest,
        600,
        MAX_DOWNLOAD_BYTES,
        Some(Cookie::Read(&jar)),
        Some(&fix.listing_url),
    )
}

fn find_7z() -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for bin in ["7z", "7zz"] {
        for dir in std::env::split_paths(&path) {
            let p = dir.join(bin);
            if p.metadata().is_ok_and(|m| m.is_file()) {
                return Some(bin.to_owned());
            }
        }
    }
    None
}

fn tool_command(bin: &str, args: &[&str]) -> Command {
    let mut c = Command::new(bin);
    for var in ["LD_LIBRARY_PATH", "LD_PRELOAD", "LD_AUDIT", "STEAM_RUNTIME_LIBRARY_PATH", "STEAM_ZENITY"] {
        c.env_remove(var);
    }
    c.args(args).stdin(Stdio::null());
    c
}

/// Validate an archive-relative path and return it with `/` separators.
fn safe_relative(path: &str) -> Option<String> {
    if path.is_empty() || path.contains('\0') || path.chars().any(|c| c.is_control()) {
        return None;
    }
    let normalized = path.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains("://") {
        return None;
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return None;
    }
    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
        if part.contains(':') && parts.is_empty() {
            return None;
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

fn parse_7z_listing(text: &str) -> Result<(usize, u64, usize), String> {
    let mut lines = text.lines();
    // The first `----------` separates archive properties from entries.
    let Some(_) = lines.find(|line| line.trim() == "----------") else {
        return Err("the archive listing was not understood".into());
    };
    let mut entries = 0usize;
    let mut expanded = 0u64;
    let mut files = 0usize;
    let mut block = Vec::new();
    let mut check = |block: &[String]| -> Result<(), String> {
        if block.is_empty() {
            return Ok(());
        }
        let get = |key: &str| -> Option<&str> {
            block.iter().find_map(|line| {
                let (k, v) = line.split_once(" = ")?;
                (k == key).then_some(v)
            })
        };
        let Some(path) = get("Path") else { return Ok(()) };
        if path.is_empty() {
            return Err("the archive contains an entry without a name".into());
        }
        let folder = get("Folder").is_some_and(|v| v.trim() == "+");
        for key in ["Symbolic Link", "Hard Link", "Copy Link"] {
            if get(key).is_some_and(|v| !v.trim().is_empty()) {
                return Err("the archive contains a link".into());
            }
        }
        if get("Alternate Stream").is_some_and(|v| !v.trim().is_empty() && v.trim() != "-") {
            return Err("the archive contains an alternate data stream".into());
        }
        safe_relative(path).ok_or_else(|| "the archive contains an unsafe path".to_owned())?;
        entries += 1;
        if entries > MAX_ARCHIVE_ENTRIES {
            return Err("the archive has too many files".into());
        }
        if !folder {
            files += 1;
            let size: u64 = get("Size")
                .unwrap_or("0")
                .trim()
                .parse()
                .map_err(|_| "the archive has an invalid file size".to_owned())?;
            expanded = expanded
                .checked_add(size)
                .filter(|n| *n <= MAX_EXPANDED_BYTES)
                .ok_or_else(|| "the archive is too large to extract".to_owned())?;
        }
        Ok(())
    };
    for line in lines {
        if line.trim().is_empty() {
            check(&block)?;
            block.clear();
        } else {
            block.push(line.to_owned());
        }
    }
    check(&block)?;
    if files == 0 {
        return Err("the archive has no files".into());
    }
    Ok((entries, expanded, files))
}

fn validate_tree(root: &Path) -> Result<usize, String> {
    fn walk(root: &Path, dir: &Path, files: &mut usize) -> Result<(), String> {
        let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let rel = path.strip_prefix(root).map_err(|_| "extracted file outside staging folder".to_owned())?;
            let rel = rel.to_str().ok_or("the archive contains a name that is not UTF-8")?;
            if safe_relative(rel).is_none() {
                return Err("the archive extracted an unsafe path".into());
            }
            if meta.file_type().is_symlink() {
                return Err("the archive contains a symbolic link".into());
            }
            if meta.is_dir() {
                walk(root, &path, files)?;
            } else if meta.is_file() {
                *files += 1;
            } else {
                return Err("the archive contains an unsafe file type".into());
            }
        }
        Ok(())
    }
    let mut files = 0;
    walk(root, root, &mut files)?;
    if files == 0 {
        return Err("the archive has no files".into());
    }
    Ok(files)
}

fn extract_archive(archive: &Path, stage: &Path) -> Result<(), String> {
    let bin = find_7z().ok_or("7z is needed to open the Online Fix archive")?;
    let pass = format!("-p{PASSWORD}");
    let listing = tool_command(&bin, &["l", "-slt", &pass, &archive.to_string_lossy()])
        .output()
        .map_err(|e| format!("7z: {e}"))?;
    if !listing.status.success() {
        return Err("the downloaded archive could not be opened".into());
    }
    let listing_text = String::from_utf8_lossy(&listing.stdout);
    parse_7z_listing(&listing_text)?;

    let out = format!("-o{}", stage.display());
    let extracted = tool_command(
        &bin,
        &["x", "-bd", "-y", &pass, &out, &archive.to_string_lossy()],
    )
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map_err(|e| format!("7z: {e}"))?;
    if !extracted.success() {
        return Err("the downloaded archive could not be extracted".into());
    }
    validate_tree(stage)?;
    Ok(())
}

// ── Applying and restoring files ────────────────────────────────────────

fn fingerprint(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let mut reader = BufReader::new(File::open(path).ok()?);
    let mut buf = [0u8; 64 * 1024];
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut len = 0u64;
    loop {
        let n = reader.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        len += n as u64;
        for b in &buf[..n] {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    Some(format!("{len}:{hash:016x}"))
}

fn copy_atomic(src: &Path, dest: &Path) -> io::Result<()> {
    let parent = dest.parent().ok_or_else(|| io::Error::other("file has no parent folder"))?;
    let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = parent.join(format!(".{name}.zinad-onlinefix-{}-{n}", std::process::id()));
    let result = (|| {
        fs::copy(src, &tmp)?;
        File::open(&tmp)?.sync_all()?;
        fs::rename(&tmp, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn check_parents(root: &Path, rel: &str) -> Result<(), String> {
    let rel = Path::new(rel);
    let Some(parent) = rel.parent() else { return Ok(()) };
    let mut current = root.to_owned();
    for component in parent.components() {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!("{} is a symbolic link", current.display()));
            }
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(format!("{} is not a folder", current.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", current.display())),
        }
    }
    Ok(())
}

fn check_target(root: &Path, rel: &str) -> Result<bool, String> {
    check_parents(root, rel)?;
    let target = root.join(rel);
    match fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() => Err(format!("{} is a symbolic link", target.display())),
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(format!("{} is not a regular file", target.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", target.display())),
    }
}

fn create_dirs(root: &Path, rel: &str, created: &mut Vec<String>) -> Result<(), String> {
    let Some(parent) = Path::new(rel).parent() else { return Ok(()) };
    let mut current = root.to_owned();
    let mut relative = PathBuf::new();
    for component in parent.components() {
        current.push(component);
        relative.push(component);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!("{} is a symbolic link", current.display()));
            }
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(format!("{} is not a folder", current.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|e| format!("{}: {e}", current.display()))?;
                let r = relative.to_str().ok_or("a folder name is not UTF-8")?.replace('\\', "/");
                if safe_relative(&r).is_none() {
                    return Err("unsafe folder path".into());
                }
                created.push(r);
            }
            Err(e) => return Err(format!("{}: {e}", current.display())),
        }
    }
    Ok(())
}

fn collect_stage(stage: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
        let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            if meta.file_type().is_symlink() {
                return Err("the archive contains a symbolic link".into());
            }
            let rel = path.strip_prefix(root).map_err(|_| "staged file outside folder".to_owned())?;
            let rel = rel.to_str().ok_or("the archive contains a name that is not UTF-8")?;
            let rel = safe_relative(rel).ok_or_else(|| "the archive extracted an unsafe path".to_owned())?;
            if meta.is_dir() {
                walk(root, &path, out)?;
            } else if meta.is_file() {
                out.push((rel, path));
            } else {
                return Err("the archive contains an unsafe file type".into());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(stage, stage, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        return Err("the archive has no files".into());
    }
    Ok(out)
}

fn write_manifest(path: &Path, manifest: &Manifest) -> Result<(), String> {
    let entries: Vec<Value> = manifest
        .entries
        .iter()
        .map(|e| json!({"path": e.path, "action": e.action.as_str(), "hash": e.hash}))
        .collect();
    let text = json!({
        "version": 1,
        "winmm_added": manifest.winmm_added,
        "entries": entries,
        "dirs": manifest.dirs,
    })
    .to_string();
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|_| "the Online Fix record is damaged".to_owned())?;
    let winmm_added = v["winmm_added"].as_bool().unwrap_or(false);
    let mut entries = Vec::new();
    for e in v["entries"].as_array().ok_or("the Online Fix record is damaged")? {
        let path = e["path"].as_str().ok_or("the Online Fix record is damaged")?;
        let path = safe_relative(path).ok_or("the Online Fix record has an unsafe path")?;
        let action = match e["action"].as_str() {
            Some("new") => Action::New,
            Some("replaced") => Action::Replaced,
            _ => return Err("the Online Fix record is damaged".into()),
        };
        let hash = e["hash"].as_str().ok_or("the Online Fix record is damaged")?;
        if hash.is_empty() {
            return Err("the Online Fix record is damaged".into());
        }
        entries.push(Entry { path, action, hash: hash.to_owned() });
    }
    let mut dirs = Vec::new();
    for d in v["dirs"].as_array().into_iter().flatten() {
        let path = d.as_str().ok_or("the Online Fix record is damaged")?;
        let path = safe_relative(path).ok_or("the Online Fix record has an unsafe path")?;
        dirs.push(path);
    }
    Ok(Manifest { entries, dirs, winmm_added })
}

fn rollback(root: &Path, txn: &Path, applied: &[Entry], dirs: &[String]) {
    for entry in applied.iter().rev() {
        let target = root.join(&entry.path);
        match entry.action {
            Action::New => {
                if fingerprint(&target).as_deref() == Some(entry.hash.as_str()) {
                    let _ = fs::remove_file(&target);
                }
            }
            Action::Replaced => {
                let backup = txn.join("files").join(&entry.path);
                if backup.is_file() && (fingerprint(&target).as_deref() == Some(entry.hash.as_str()) || !target.exists()) {
                    let _ = copy_atomic(&backup, &target);
                }
            }
        }
    }
    for dir in dirs.iter().rev() {
        let _ = fs::remove_dir(root.join(dir));
    }
}

fn install_stage(id: u32, game_root: &Path, stage: &Path, winmm_added: bool) -> Result<(), String> {
    let record = record_dir(id)?;
    if fs::symlink_metadata(&record).is_ok() {
        return Err("Online Fix is already installed".into());
    }
    let root = fs::canonicalize(game_root).map_err(|e| format!("{}: {e}", game_root.display()))?;
    if !root.is_dir() {
        return Err("the game's folder was not found".into());
    }
    let files = collect_stage(stage)?;
    for (rel, _) in &files {
        check_target(&root, rel)?;
    }

    let base = base_dir()?;
    private_dir(&base).map_err(|e| format!("{}: {e}", base.display()))?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let txn = base.join(format!(".txn-{id}-{}-{stamp}-{n}", std::process::id()));
    private_dir(&txn).map_err(|e| format!("{}: {e}", txn.display()))?;
    private_dir(&txn.join("files")).map_err(|e| format!("{}: {e}", txn.display()))?;

    let mut applied: Vec<Entry> = Vec::new();
    let mut dirs: Vec<String> = Vec::new();
    let mut result = (|| -> Result<(), String> {
        for (rel, source) in &files {
            let target = root.join(rel);
            let existed = check_target(&root, rel)?;
            let hash = fingerprint(source).ok_or_else(|| format!("{}: could not read the fix file", source.display()))?;
            let action = if existed {
                let backup = txn.join("files").join(rel);
                if let Some(parent) = backup.parent() {
                    private_dir(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
                }
                fs::copy(&target, &backup).map_err(|e| format!("{}: {e}", backup.display()))?;
                Action::Replaced
            } else {
                Action::New
            };
            create_dirs(&root, rel, &mut dirs)?;
            copy_atomic(source, &target).map_err(|e| format!("{}: {e}", target.display()))?;
            applied.push(Entry { path: rel.clone(), action, hash });
        }
        Ok(())
    })();
    if let Err(e) = result {
        rollback(&root, &txn, &applied, &dirs);
        let _ = fs::remove_dir_all(&txn);
        return Err(e);
    }
    let manifest = Manifest { entries: applied, dirs, winmm_added };
    if let Err(e) = write_manifest(&txn.join("manifest.json"), &manifest) {
        rollback(&root, &txn, &manifest.entries, &manifest.dirs);
        let _ = fs::remove_dir_all(&txn);
        return Err(e);
    }
    if let Err(e) = fs::rename(&txn, &record) {
        rollback(&root, &txn, &manifest.entries, &manifest.dirs);
        let _ = fs::remove_dir_all(&txn);
        return Err(format!("{}: {e}", record.display()));
    }
    result = Ok(());
    result
}

/// Download and install a fix into the game's folder. The caller adds the
/// launch option after this succeeds. `running` is checked before and after
/// the download, so a game started meanwhile is never changed.
pub fn install(
    id: u32,
    game_root: &Path,
    fix: &Fix,
    winmm_added: bool,
    running: impl Fn() -> bool,
) -> Result<(), String> {
    if installed(id) {
        return Err("Online Fix is already installed".into());
    }
    if !game_root.is_dir() {
        return Err("the game's folder was not found".into());
    }
    if running() {
        return Err("the game is running".into());
    }
    let work = work_dir()?;
    let result = (|| {
        let archive = work.join("fix.rar");
        download_archive(fix, &archive, &work)?;
        let stage = work.join("stage");
        private_dir(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
        extract_archive(&archive, &stage)?;
        if running() {
            return Err("the game is running".into());
        }
        install_stage(id, game_root, &stage, winmm_added)
    })();
    let _ = fs::remove_dir_all(&work);
    result
}

/// Remove Zinad's fix files, restoring backups only when the installed copy is
/// still untouched. Returns whether Zinad had added the `winmm` launch override.
pub fn remove(id: u32, game_root: &Path) -> Result<bool, String> {
    let record = record_dir(id)?;
    if !installed(id) {
        return Err("Online Fix is not installed".into());
    }
    let manifest = read_manifest(&record.join("manifest.json"))?;
    let root = fs::canonicalize(game_root).map_err(|e| format!("{}: {e}", game_root.display()))?;
    if !root.is_dir() {
        return Err("the game's folder was not found".into());
    }

    // Check everything before touching the game.
    for entry in &manifest.entries {
        let target = root.join(&entry.path);
        let meta = match fs::symlink_metadata(&target) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{}: {e}", target.display())),
        };
        // A folder or symbolic link in the fix's place is not ours to remove.
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        let unchanged = fingerprint(&target).as_deref() == Some(entry.hash.as_str());
        // A replaced game file that the user changed is left alone.
        if entry.action == Action::Replaced && !unchanged {
            continue;
        }
        check_parents(&root, &entry.path)?;
        if entry.action == Action::Replaced {
            let backup = record.join("files").join(&entry.path);
            let meta = fs::symlink_metadata(&backup).map_err(|_| "the Online Fix backup is missing".to_owned())?;
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err("the Online Fix backup is damaged".into());
            }
        }
    }

    for entry in &manifest.entries {
        let target = root.join(&entry.path);
        let Ok(meta) = fs::symlink_metadata(&target) else { continue };
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        match entry.action {
            // The fix's own files are removed even if the fix edited them at
            // runtime (OnlineFix.ini, for example).
            Action::New => {
                fs::remove_file(&target).map_err(|e| format!("{}: {e}", target.display()))?;
            }
            Action::Replaced => {
                if fingerprint(&target).as_deref() != Some(entry.hash.as_str()) {
                    continue;
                }
                let backup = record.join("files").join(&entry.path);
                copy_atomic(&backup, &target).map_err(|e| format!("{}: {e}", target.display()))?;
            }
        }
    }
    for dir in manifest.dirs.iter().rev() {
        let _ = fs::remove_dir(root.join(dir));
    }
    fs::remove_dir_all(&record).map_err(|e| format!("{}: {e}", record.display()))?;
    Ok(manifest.winmm_added)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = r#"
        <div class="article clr">
        <a class="big-link" href="https://online-fix.me/games/rpg/17783-elden-ring-nightreign-po-seti.html"></a>
        <a href="https://online-fix.me/games/rpg/17783-elden-ring-nightreign-po-seti.html"><h2 class="title">
        ELDEN RING NIGHTREIGN по сети
        </h2></a>
        </div>
        <div class="article clr">
        <a class="big-link" href="https://online-fix.me/games/adventures/17004-elden-ring-po-seti.html"></a>
        <a href="https://online-fix.me/games/adventures/17004-elden-ring-po-seti.html"><h2 class="title">
        Elden Ring по сети
        </h2></a>
        </div>
    "#;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("zinad-onlinefix-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct DataHome {
        _lock: std::sync::MutexGuard<'static, ()>,
        old: Option<std::ffi::OsString>,
    }

    impl DataHome {
        fn set(path: &Path) -> Self {
            let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let old = std::env::var_os("XDG_DATA_HOME");
            // SAFETY: ENV_LOCK serializes every test that changes the environment.
            unsafe { std::env::set_var("XDG_DATA_HOME", path) };
            DataHome { _lock: lock, old }
        }
    }

    impl Drop for DataHome {
        fn drop(&mut self) {
            // SAFETY: the lock is still held while this runs.
            match &self.old {
                Some(v) => unsafe { std::env::set_var("XDG_DATA_HOME", v) },
                None => unsafe { std::env::remove_var("XDG_DATA_HOME") },
            }
        }
    }

    #[test]
    fn decodes_cp1251_pages_and_encodes_queries() {
        let page = b"<meta charset=windows-1251><h2>Elden Ring \xef\xee \xf1\xe5\xf2\xe8</h2>";
        let html = decode_page(page);
        assert!(html.contains("Elden Ring по сети"), "{html}");
        assert_eq!(percent_encode("It Takes Two"), "It%20Takes%20Two");
        assert_eq!(percent_encode("GTA: SA"), "GTA%3A%20SA");
    }

    #[test]
    fn normalizes_and_matches_exact_titles() {
        assert_eq!(normalize("It Takes Two"), "ittakestwo");
        assert_eq!(normalize("It Takes Two™"), "ittakestwo");
        assert_eq!(normalize("GTA SA DE"), "grandtheftautosanandreasdefinitiveedition");
        assert_eq!(normalize("Grand Theft Auto: San Andreas – Definitive Edition"), "grandtheftautosanandreasdefinitiveedition");
        assert_eq!(parse_search(SEARCH, "Elden Ring").as_deref(), Some("https://online-fix.me/games/adventures/17004-elden-ring-po-seti.html"));
        assert_eq!(parse_search(SEARCH, "ELDEN RING NIGHTREIGN").as_deref(), Some("https://online-fix.me/games/rpg/17783-elden-ring-nightreign-po-seti.html"));
        assert_eq!(parse_search(SEARCH, "Risk of Rain 2"), None);
    }

    #[test]
    fn parses_uploads_and_picks_fix_repair_archive() {
        let article = r#"<a href="https://uploads.online-fix.me:2053/uploads/It%20Takes%20Two/">Скачать фикс с сервера</a>"#;
        let uploads = parse_article_uploads(article).unwrap();
        assert_eq!(uploads, "https://uploads.online-fix.me:2053/uploads/It%20Takes%20Two/");
        let root = r#"<a href="../">../</a><a href="Fix%20Repair/">Fix Repair/</a><a href="Full.Game.rar">Full.Game.rar</a>"#;
        let repair = parse_fix_repair_link(root, &uploads).unwrap();
        assert_eq!(repair, "https://uploads.online-fix.me:2053/uploads/It%20Takes%20Two/Fix%20Repair/");
        let listing = r#"<a href="../">../</a><a href="ItTakesTwo_Fix_Repair_Steam_Generic.rar">ItTakesTwo_Fix_Repair_Steam_Generic.rar</a>"#;
        let (url, name) = pick_archive(listing, &repair).unwrap();
        assert_eq!(url, "https://uploads.online-fix.me:2053/uploads/It%20Takes%20Two/Fix%20Repair/ItTakesTwo_Fix_Repair_Steam_Generic.rar");
        assert_eq!(name, "ItTakesTwo_Fix_Repair_Steam_Generic.rar");
        // Full-game archives are never chosen when there is no Fix Repair folder.
        assert_eq!(parse_fix_repair_link(r#"<a href="Full.Game.rar">Full</a>"#, &uploads), None);
    }

    #[test]
    fn keeps_existing_launch_options_and_overrides() {
        let (s, added) = add_winmm("MANGOHUD=1 WINEDLLOVERRIDES=\"winhttp=n,b\" gamemoderun %command% -novid");
        assert!(added);
        assert_eq!(s, "MANGOHUD=1 WINEDLLOVERRIDES=\"winhttp=n,b;winmm=n,b\" gamemoderun %command% -novid");
        assert_eq!(remove_winmm(&s), "MANGOHUD=1 WINEDLLOVERRIDES=\"winhttp=n,b\" gamemoderun %command% -novid");
        assert_eq!(remove_winmm("MANGOHUD=1 gamemoderun %command%"), "MANGOHUD=1 gamemoderun %command%");

        let grouped = "WINEDLLOVERRIDES=\"OnlineFix64,winmm,dnet=n,b\" LD_AUDIT=./fix.so %command%";
        let (same, added) = add_winmm(grouped);
        assert!(!added && same == grouped);
        assert_eq!(remove_winmm(grouped), grouped);

        let (s, added) = add_winmm("");
        assert!(added);
        assert_eq!(s, "WINEDLLOVERRIDES=\"winmm=n,b\" %command%");
        assert_eq!(remove_winmm(&s), "");
    }

    #[test]
    fn rejects_unsafe_archive_entries() {
        let good = "Path = a/b.dll\nFolder = -\nSize = 3\nSymbolic Link = \nHard Link = \nCopy Link = \n\n";
        assert_eq!(parse_7z_listing(&format!("----------\n{good}")).unwrap().0, 1);
        for bad in [
            "Path = ../evil\nFolder = -\nSize = 1\n",
            "Path = /etc/passwd\nFolder = -\nSize = 1\n",
            "Path = C:\\Windows\\evil\nFolder = -\nSize = 1\n",
            "Path = a\nFolder = -\nSize = 1\nSymbolic Link = /etc/passwd\n",
            "Path = a\nFolder = -\nSize = 1\nHard Link = b\n",
        ] {
            assert!(parse_7z_listing(&format!("----------\n{bad}")).is_err(), "{bad}");
        }
        let too_big = format!("----------\nPath = a\nFolder = -\nSize = {}\n", MAX_EXPANDED_BYTES + 1);
        assert!(parse_7z_listing(&too_big).is_err());
    }

    #[test]
    fn installs_backs_up_and_removes_its_files() {
        let root = temp_root("files");
        let data = root.join("data");
        let game = root.join("game");
        let stage = root.join("stage");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(stage.join("Nuts/Binaries/Win64")).unwrap();
        fs::write(game.join("steam_api64.dll"), "original").unwrap();
        fs::write(game.join("user.txt"), "keep").unwrap();
        fs::write(stage.join("Nuts/Binaries/Win64/OnlineFix.ini"), "fix").unwrap();
        fs::write(stage.join("steam_api64.dll"), "replaced").unwrap();

        // Point the module's data folder at the test folder.
        let _data = DataHome::set(&data);
        install_stage(7, &game, &stage, true).unwrap();
        assert!(installed(7));
        assert_eq!(fs::read_to_string(game.join("steam_api64.dll")).unwrap(), "replaced");
        assert_eq!(fs::read_to_string(game.join("Nuts/Binaries/Win64/OnlineFix.ini")).unwrap(), "fix");
        assert_eq!(fs::read_to_string(game.join("user.txt")).unwrap(), "keep");
        assert!(record_dir(7).unwrap().join("files/steam_api64.dll").is_file());

        // A fix-added file is removed even if the fix/game changed it at runtime.
        fs::write(game.join("Nuts/Binaries/Win64/OnlineFix.ini"), "runtime change").unwrap();
        assert!(remove(7, &game).unwrap());
        assert!(!installed(7));
        assert_eq!(fs::read_to_string(game.join("steam_api64.dll")).unwrap(), "original");
        assert!(!game.join("Nuts/Binaries/Win64/OnlineFix.ini").exists());
        assert_eq!(fs::read_to_string(game.join("user.txt")).unwrap(), "keep");
        assert!(!game.join("Nuts/Binaries/Win64/OnlineFix64.dll").exists());

        // A changed replaced game file is not overwritten.
        install_stage(7, &game, &stage, false).unwrap();
        fs::write(game.join("steam_api64.dll"), "user change").unwrap();
        assert!(!remove(7, &game).unwrap());
        assert_eq!(fs::read_to_string(game.join("steam_api64.dll")).unwrap(), "user change");
        assert!(!game.join("Nuts/Binaries/Win64/OnlineFix.ini").exists());

        drop(_data);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn refuses_symlinks_and_rolls_back_a_failed_apply() {
        let root = temp_root("safe");
        let data = root.join("data");
        let game = root.join("game");
        let stage = root.join("stage");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("ok.dll"), "new").unwrap();
        fs::write(stage.join("bad.dll"), "new").unwrap();
        fs::write(game.join("bad.dll"), "original").unwrap();
        let _data = DataHome::set(&data);

        // A symlink inside the game folder is refused before anything changes.
        let outside = root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, game.join("linked")).unwrap();
        fs::create_dir_all(stage.join("linked")).unwrap();
        fs::write(stage.join("linked/x.dll"), "new").unwrap();
        let err = install_stage(9, &game, &stage, true).unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
        assert!(!game.join("ok.dll").exists() && !installed(9));
        fs::remove_file(game.join("linked")).unwrap();
        fs::remove_dir_all(stage.join("linked")).unwrap();

        // A stage symlink is refused too.
        let stage2 = root.join("stage2");
        fs::create_dir_all(&stage2).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", stage2.join("leak")).unwrap();
        let err = install_stage(9, &game, &stage2, true).unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
        assert!(!game.join("ok.dll").exists());

        // Simulate an apply failure part-way through: rollback restores files.
        let stage3 = root.join("stage3");
        fs::create_dir_all(stage3.join("dir")).unwrap();
        fs::write(stage3.join("a.dll"), "new-a").unwrap();
        fs::write(stage3.join("bad.dll"), "new-bad").unwrap();
        // Make the target's parent a file after preflight would see it as absent
        // is hard; instead force copy failure by making one source unreadable.
        // Running as root ignores permissions, so use a directory as the target.
        fs::create_dir_all(game.join("dir")).unwrap();
        fs::write(stage3.join("dir/child.dll"), "child").unwrap();
        fs::create_dir_all(game.join("dir/child.dll")).unwrap();
        let err = install_stage(9, &game, &stage3, true).unwrap_err();
        assert!(err.contains("not a regular file"), "{err}");
        assert!(!game.join("a.dll").exists());
        assert_eq!(fs::read_to_string(game.join("bad.dll")).unwrap(), "original");
        assert!(!game.join("dir/child.dll").is_file());

        // Rollback puts overwritten files back and removes new ones and folders.
        let txn = data.join("zinad/onlinefix/.txn-test");
        fs::create_dir_all(txn.join("files")).unwrap();
        fs::write(txn.join("files/bad.dll"), "original").unwrap();
        fs::write(game.join("bad.dll"), "new-bad").unwrap();
        fs::write(game.join("a.dll"), "new-a").unwrap();
        fs::create_dir_all(game.join("made")).unwrap();
        let applied = vec![
            Entry { path: "a.dll".into(), action: Action::New, hash: fingerprint(&game.join("a.dll")).unwrap() },
            Entry { path: "bad.dll".into(), action: Action::Replaced, hash: fingerprint(&game.join("bad.dll")).unwrap() },
        ];
        rollback(&game, &txn, &applied, &["made".into()]);
        assert!(!game.join("a.dll").exists());
        assert_eq!(fs::read_to_string(game.join("bad.dll")).unwrap(), "original");
        assert!(!game.join("made").exists());

        drop(_data);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn installs_from_a_local_archive_and_restores_it() {
        if find_7z().is_none() {
            return;
        }
        let root = temp_root("full");
        let data = root.join("data");
        let game = root.join("game");
        let src = root.join("src");
        let fixture = root.join("fixtures");
        fs::create_dir_all(game.join("Nuts")).unwrap();
        fs::write(game.join("steam_api64.dll"), "original api").unwrap();
        fs::create_dir_all(src.join("Nuts/Binaries/Win64")).unwrap();
        fs::write(src.join("Nuts/Binaries/Win64/OnlineFix.ini"), "fix").unwrap();
        fs::write(src.join("steam_api64.dll"), "fix api").unwrap();
        fs::create_dir_all(&fixture).unwrap();
        let archive = fixture.join("It Takes Two.rar");
        let out = Command::new(find_7z().unwrap())
            .args(["a", "-tzip", &format!("-p{PASSWORD}"), &archive.to_string_lossy(), "."])
            .current_dir(&src)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(out.success());

        let _data = DataHome::set(&data);
        let fix = fixture_lookup(&fixture, "It Takes Two").unwrap().unwrap();
        assert!(install(11, &game, &fix, true, || true).unwrap_err().contains("running"));
        assert!(!installed(11));
        install(11, &game, &fix, true, || false).unwrap();
        assert!(installed(11));
        assert_eq!(fs::read_to_string(game.join("steam_api64.dll")).unwrap(), "fix api");
        assert_eq!(fs::read_to_string(game.join("Nuts/Binaries/Win64/OnlineFix.ini")).unwrap(), "fix");
        assert!(remove(11, &game).unwrap());
        assert!(!installed(11));
        assert_eq!(fs::read_to_string(game.join("steam_api64.dll")).unwrap(), "original api");
        assert!(!game.join("Nuts/Binaries/Win64/OnlineFix.ini").exists());
        assert!(!game.join("Nuts/Binaries").exists());
        drop(_data);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn extracts_a_password_protected_archive_safely() {
        if find_7z().is_none() {
            return;
        }
        let root = temp_root("archive");
        let src = root.join("src");
        let stage = root.join("stage");
        fs::create_dir_all(src.join("Nuts/Binaries/Win64")).unwrap();
        fs::write(src.join("Nuts/Binaries/Win64/OnlineFix.ini"), "fix").unwrap();
        let archive = root.join("fix.rar");
        let out = Command::new(find_7z().unwrap())
            .args(["a", "-tzip", &format!("-p{PASSWORD}"), &archive.to_string_lossy(), "."])
            .current_dir(&src)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(out.success());
        fs::create_dir_all(&stage).unwrap();
        extract_archive(&archive, &stage).unwrap();
        assert_eq!(fs::read_to_string(stage.join("Nuts/Binaries/Win64/OnlineFix.ini")).unwrap(), "fix");
        fs::remove_dir_all(&root).unwrap();
    }
}
