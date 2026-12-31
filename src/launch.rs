//! Reading and editing a Steam launch-options line.
//!
//! The line is kept as raw tokens so anything we do not recognise survives
//! untouched, in its original order.

use crate::options::Kind;

pub const COMMAND: &str = "%command%";

/// Programs that wrap the game. Written without %command% they reach the game
/// as a useless argument, which is a very common mistake.
const WRAPPERS: [&str; 8] = [
    "gamemoderun", "mangohud", "gamescope", "prime-run", "obs-gamecapture",
    "game-performance", "dlss-swapper", "strangle",
];

#[derive(Clone, Debug, Default)]
pub struct Line {
    pre: Vec<String>,
    /// The raw token containing %command%, if there is one.
    cmd: Option<String>,
    post: Vec<String>,
}

fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                continue;
            }
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (q, '\\') if q != Some('\'') => {
                cur.push(c);
                if let Some(n) = it.next() {
                    cur.push(n);
                }
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Split `KEY=value` if the token is a shell-style assignment.
fn env(tok: &str) -> Option<(&str, &str)> {
    let (k, v) = tok.split_once('=')?;
    let ok = k.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then_some((k, v))
}

fn unquote(v: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = v.strip_prefix(q).and_then(|v| v.strip_suffix(q)) {
            return inner;
        }
    }
    v
}

pub fn assign(key: &str, val: &str) -> String {
    // DLL overrides are quoted by convention, and always once they contain a ';'.
    let plain = !val.is_empty()
        && key != "WINEDLLOVERRIDES"
        && val.chars().all(|c| c.is_ascii_alphanumeric() || "_./:,=+-@%".contains(c));
    if plain { format!("{key}={val}") } else { format!("{key}=\"{val}\"") }
}

fn base(tok: &str) -> &str {
    let t = unquote(tok);
    t.rsplit('/').next().unwrap_or(t)
}

/// Expand `-W -H` + `2560x1440` into the tokens to insert.
fn flag_tokens(flags: &[&str], val: &str) -> Vec<String> {
    if val.is_empty() {
        return flags.iter().map(|f| f.to_string()).collect();
    }
    let vals: Vec<&str> = if flags.len() > 1 { val.split('x').collect() } else { vec![val] };
    flags.iter().zip(vals).flat_map(|(f, v)| [f.to_string(), v.to_string()]).collect()
}

fn find_flags(toks: &[String], flags: &[&str], valued: bool) -> Option<String> {
    let mut vals = Vec::new();
    for f in flags {
        let i = toks.iter().position(|t| t == f)?;
        if valued {
            vals.push(toks.get(i + 1)?.clone());
        }
    }
    Some(vals.join("x"))
}

fn drop_flags(toks: &mut Vec<String>, flags: &[&str], valued: bool) {
    for f in flags {
        while let Some(i) = toks.iter().position(|t| t == f) {
            let n = if valued && i + 1 < toks.len() { 2 } else { 1 };
            toks.drain(i..i + n);
        }
    }
}

fn item_matches(entry: &str, item: &str, valued: bool) -> bool {
    match (valued, entry.split_once('=')) {
        (true, Some((k, _))) => k.trim() == item,
        (false, _) => entry.trim() == item,
        _ => false,
    }
}

impl Line {
    pub fn parse(s: &str) -> Line {
        let mut toks = tokenize(s);
        let at = toks
            .iter()
            .position(|t| t == COMMAND)
            .or_else(|| toks.iter().position(|t| t.contains(COMMAND)));
        if let Some(i) = at {
            let post = toks.split_off(i + 1);
            let cmd = toks.pop();
            return Line { pre: toks, cmd, post };
        }
        // Without %command% Steam appends the whole line to the game.
        let (pre, post) = toks
            .into_iter()
            .partition(|t| env(t).is_some() || WRAPPERS.contains(&base(t)));
        Line { pre, cmd: None, post }
    }

    /// True when prefixes are present but %command% is missing, so they do nothing.
    pub fn is_broken(&self) -> bool {
        self.cmd.is_none() && !self.pre.is_empty()
    }

    /// First token of the simple command that runs the game (after `foo;`, `&&`…).
    fn start(&self) -> usize {
        self.pre
            .iter()
            .rposition(|t| t.ends_with(';') || ["&&", "||", "|", "&"].contains(&t.as_str()))
            .map_or(0, |i| i + 1)
    }

    fn env_end(&self) -> usize {
        let s = self.start();
        s + self.pre[s..].iter().take_while(|t| env(t).is_some()).count()
    }

    pub fn get_env(&self, key: &str) -> Option<&str> {
        // The last assignment wins, as in a shell.
        self.pre.iter().rev().filter_map(|t| env(t)).find(|(k, _)| *k == key).map(|(_, v)| unquote(v))
    }

    pub fn set_env(&mut self, key: &str, val: Option<&str>) {
        let hits: Vec<usize> = (0..self.pre.len())
            .filter(|&i| env(&self.pre[i]).is_some_and(|(k, _)| k == key))
            .collect();
        match (val, hits.last()) {
            (Some(v), Some(&i)) => {
                // Keep the user's quotes even where they are not required.
                let quoted = self.pre[i].ends_with('"');
                self.pre[i] = if quoted { format!("{key}=\"{v}\"") } else { assign(key, v) };
            }
            (Some(v), None) => {
                let at = self.env_end();
                self.pre.insert(at, assign(key, v));
            }
            (None, _) => {
                for i in hits.into_iter().rev() {
                    self.pre.remove(i);
                }
            }
        }
    }

    /// Token range of gamescope's own flags.
    fn gamescope(&self) -> Option<std::ops::Range<usize>> {
        let g = self.pre.iter().position(|t| base(t) == "gamescope")?;
        let end = self.pre[g..].iter().position(|t| t == "--").map_or(self.pre.len(), |n| g + n);
        Some(g + 1..end)
    }

    /// The current value when the option is on ("" for options without one).
    pub fn get(&self, kind: &Kind) -> Option<String> {
        match kind {
            Kind::Env(key, vals) => {
                let v = self.get_env(key)?;
                (vals.len() > 1 || vals[0] == v).then(|| v.to_owned())
            }
            Kind::EnvSet(set) => {
                set.iter().all(|(k, v)| self.get_env(k) == Some(v)).then(String::new)
            }
            Kind::EnvItem(key, item, sep, vals) => {
                let valued = !vals.is_empty();
                let e = self.get_env(key)?.split(*sep).find(|e| item_matches(e, item, valued))?;
                Some(if valued { e.split_once('=')?.1.trim().to_owned() } else { String::new() })
            }
            Kind::Dll(name) => self
                .get_env("WINEDLLOVERRIDES")?
                .split(';')
                .any(|e| e.split('=').next().unwrap_or("").split(',').any(|d| d.trim() == *name))
                .then(String::new),
            Kind::Wrap(w) => self.pre.iter().any(|t| base(t) == *w).then(String::new),
            Kind::Gamescope(flags, vals) => {
                let r = self.gamescope()?;
                find_flags(&self.pre[r], flags, !vals.is_empty())
            }
            Kind::Arg(flags, vals) => find_flags(&self.post, flags, !vals.is_empty()),
        }
    }

    /// Turn an option on with `val`, or off with None.
    pub fn set(&mut self, kind: &Kind, val: Option<&str>) {
        match kind {
            Kind::Env(key, _) => self.set_env(key, val),
            Kind::EnvSet(set) => {
                for (k, v) in *set {
                    self.set_env(k, val.map(|_| *v));
                }
            }
            Kind::EnvItem(key, item, sep, vals) => {
                let cur = self.get_env(key).unwrap_or("").to_owned();
                let mut list: Vec<String> = cur
                    .split(*sep)
                    .filter(|e| !e.trim().is_empty() && !item_matches(e, item, !vals.is_empty()))
                    .map(str::to_owned)
                    .collect();
                if let Some(v) = val {
                    list.push(if vals.is_empty() { item.to_string() } else { format!("{item}={v}") });
                }
                let joined = list.join(&sep.to_string());
                self.set_env(key, (!list.is_empty()).then_some(&joined));
            }
            Kind::Dll(name) => {
                let cur = self.get_env("WINEDLLOVERRIDES").unwrap_or("").to_owned();
                let mut list: Vec<String> = Vec::new();
                for e in cur.split(';').filter(|e| !e.trim().is_empty()) {
                    let (names, mode) = e.split_once('=').unwrap_or((e, ""));
                    let keep: Vec<&str> = names.split(',').filter(|d| d.trim() != *name).collect();
                    if !keep.is_empty() {
                        list.push(format!("{}={mode}", keep.join(",")));
                    }
                }
                if val.is_some() {
                    list.push(format!("{name}=n,b"));
                }
                let joined = list.join(";");
                self.set_env("WINEDLLOVERRIDES", (!list.is_empty()).then_some(&joined));
            }
            Kind::Wrap(w) => {
                self.pre.retain(|t| base(t) != *w);
                if val.is_some() {
                    let at = self.env_end();
                    self.pre.insert(at, w.to_string());
                }
            }
            Kind::Gamescope(flags, vals) => self.set_gamescope(flags, !vals.is_empty(), val),
            Kind::Arg(flags, vals) => {
                drop_flags(&mut self.post, flags, !vals.is_empty());
                if let Some(v) = val {
                    self.post.extend(flag_tokens(flags, v));
                }
            }
        }
    }

    fn set_gamescope(&mut self, flags: &[&str], valued: bool, val: Option<&str>) {
        if self.gamescope().is_none() {
            if val.is_none() {
                return;
            }
            self.pre.extend(["gamescope".into(), "--".into()]);
        }
        let r = self.gamescope().unwrap();
        if flags.is_empty() {
            if val.is_none() {
                // Remove gamescope, its flags and the "--".
                let end = (r.end + 1).min(self.pre.len());
                self.pre.drain(r.start - 1..end);
            }
            return;
        }
        let mut mine: Vec<String> = self.pre[r.clone()].to_vec();
        drop_flags(&mut mine, flags, valued);
        if let Some(v) = val {
            mine.extend(flag_tokens(flags, v));
        }
        self.pre.splice(r, mine);
    }
}

impl std::fmt::Display for Line {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut all: Vec<&str> = self.pre.iter().map(String::as_str).collect();
        // A lone %command% means the same as an empty line.
        if !self.pre.is_empty() || (self.cmd.is_some() && !self.post.is_empty()) {
            all.push(self.cmd.as_deref().unwrap_or(COMMAND));
        } else if let Some(c) = self.cmd.as_deref().filter(|c| *c != COMMAND) {
            all.push(c);
        }
        all.extend(self.post.iter().map(String::as_str));
        f.write_str(&all.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{Kind::*, OPTIONS};

    fn edit(s: &str, k: Kind, v: Option<&str>) -> String {
        let mut l = Line::parse(s);
        l.set(&k, v);
        l.to_string()
    }

    #[test]
    fn keeps_unknown_text() {
        for s in [
            "WINEDLLOVERRIDES=\"OnlineFix64,winmm,dnet=n,b\" LD_AUDIT=./fix.so %command%",
            "MANGOHUD=1 gamemoderun WINEDLLOVERRIDES=\"version=n,b\" %command%",
            "bash -c 'cd \"a b\"; exec \"$@\"' -- %command% --launcher-skip",
            "-vulkan",
            "",
        ] {
            assert_eq!(Line::parse(s).to_string(), s);
        }
    }

    #[test]
    fn env_and_wrappers() {
        let s = edit("", Wrap("gamemoderun"), Some(""));
        assert_eq!(s, "gamemoderun %command%");
        let s = edit(&s, Env("MANGOHUD", &["1"]), Some("1"));
        assert_eq!(s, "MANGOHUD=1 gamemoderun %command%");
        assert_eq!(edit(&s, Wrap("gamemoderun"), None), "MANGOHUD=1 %command%");
        assert_eq!(edit("A=1 %command%", Env("A", &["1"]), None), "");
        assert_eq!(edit("A=1 %command% -x", Env("A", &["1"]), None), "%command% -x");
        assert_eq!(edit("%command%", Env("LD_PRELOAD", &[""]), Some("")), "LD_PRELOAD=\"\" %command%");
        // =0 is not "on"
        assert_eq!(Line::parse("PROTON_LOG=0 %command%").get(&Env("PROTON_LOG", &["1"])), None);
        // assignments go next to the game, not to an earlier command
        assert_eq!(edit("sleep 1; %command%", Env("A", &["1"]), Some("1")), "sleep 1; A=1 %command%");
    }

    #[test]
    fn missing_command_is_repaired() {
        let l = Line::parse("gamemoderun");
        assert!(l.is_broken());
        assert_eq!(l.to_string(), "gamemoderun %command%");
        assert!(!Line::parse("-novid -vulkan").is_broken());
        assert_eq!(edit("-novid", Wrap("mangohud"), Some("")), "mangohud %command% -novid");
    }

    #[test]
    fn dll_overrides_merge() {
        let s = "WINEDLLOVERRIDES=\"a,winmm=n,b\" %command%";
        assert!(Line::parse(s).get(&Dll("winmm")).is_some());
        let t = edit(s, Dll("dxgi"), Some(""));
        assert_eq!(t, "WINEDLLOVERRIDES=\"a,winmm=n,b;dxgi=n,b\" %command%");
        assert_eq!(edit(&t, Dll("winmm"), None), "WINEDLLOVERRIDES=\"a=n,b;dxgi=n,b\" %command%");
        assert_eq!(edit("WINEDLLOVERRIDES=dxgi=n,b %command%", Dll("dxgi"), None), "");
    }

    #[test]
    fn list_items() {
        let k = EnvItem("MANGOHUD_CONFIG", "fps_limit", ',', &["60", "144"]);
        let s = "MANGOHUD_CONFIG=fps_limit=144,position=top-left %command%";
        assert_eq!(Line::parse(s).get(&k).as_deref(), Some("144"));
        assert_eq!(edit(s, k, Some("60")), "MANGOHUD_CONFIG=position=top-left,fps_limit=60 %command%");
        assert_eq!(edit(s, k, None), "MANGOHUD_CONFIG=position=top-left %command%");
    }

    #[test]
    fn gamescope_flags() {
        let res = Gamescope(&["-W", "-H"], &["2560x1440"]);
        let s = edit("MANGOHUD=1 gamemoderun %command%", res, Some("2560x1440"));
        assert_eq!(s, "MANGOHUD=1 gamemoderun gamescope -W 2560 -H 1440 -- %command%");
        assert_eq!(Line::parse(&s).get(&res).as_deref(), Some("2560x1440"));
        let s = edit(&s, Gamescope(&["-f"], &[]), Some(""));
        let s = edit(&s, res, None);
        assert_eq!(s, "MANGOHUD=1 gamemoderun gamescope -f -- %command%");
        assert_eq!(edit(&s, Gamescope(&[], &[]), None), "MANGOHUD=1 gamemoderun %command%");
        assert_eq!(edit("%command%", res, None), "");
    }

    #[test]
    fn every_option_turns_on_and_off_cleanly() {
        let starts = [
            "",
            "FOO=1 gamemoderun %command% -bar",
            "WINEDLLOVERRIDES=\"zz=n,b\" VKD3D_CONFIG=zz DXVK_CONFIG=\"z.z=1\" %command%",
        ];
        for o in OPTIONS {
            for start in starts {
                let mut l = Line::parse(start);
                if l.get(&o.kind).is_some() {
                    continue;
                }
                for v in o.kind.choices() {
                    l.set(&o.kind, Some(v));
                    let again = Line::parse(&l.to_string());
                    assert_eq!(again.get(&o.kind).as_deref(), Some(*v), "{:?} in {l}", o.kind);
                }
                l.set(&o.kind, None);
                if matches!(o.kind, Gamescope(f, _) if !f.is_empty()) {
                    l.set(&Gamescope(&[], &[]), None);
                }
                assert_eq!(l.to_string(), start, "{:?}", o.kind);
            }
        }
    }
}
