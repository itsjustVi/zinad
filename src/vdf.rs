//! Minimal reader/editor for Valve's text KeyValues format.
//!
//! Edits splice the original text, so everything Steam wrote that we do not
//! touch stays byte-for-byte identical.

use std::ops::Range;

#[derive(Debug, PartialEq)]
enum Tok {
    /// Range of the text between the quotes.
    Str(Range<usize>),
    Open(usize),
    Close(usize),
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Iterator for Lexer<'_> {
    type Item = Tok;
    fn next(&mut self) -> Option<Tok> {
        while let Some(&c) = self.s.get(self.i) {
            let start = self.i;
            self.i += 1;
            match c {
                b'{' => return Some(Tok::Open(start)),
                b'}' => return Some(Tok::Close(start)),
                b'"' => {
                    while let Some(&c) = self.s.get(self.i) {
                        match c {
                            b'\\' => self.i += 2,
                            b'"' => {
                                self.i += 1;
                                return Some(Tok::Str(start + 1..self.i - 1));
                            }
                            _ => self.i += 1,
                        }
                    }
                    return None;
                }
                b'/' if self.s.get(self.i) == Some(&b'/') => {
                    while self.s.get(self.i).is_some_and(|c| *c != b'\n') {
                        self.i += 1;
                    }
                }
                _ => {}
            }
        }
        None
    }
}

#[derive(Debug)]
pub enum Node {
    Value(Range<usize>),
    /// Range of the text between the braces.
    Block(Range<usize>),
}

/// The direct children of the block covering `within`.
pub fn children(text: &str, within: Range<usize>) -> Vec<(&str, Node)> {
    let mut lx = Lexer { s: &text.as_bytes()[..within.end], i: within.start };
    let mut out = Vec::new();
    let mut key: Option<Range<usize>> = None;
    while let Some(t) = lx.next() {
        match t {
            Tok::Str(r) => match key.take() {
                None => key = Some(r),
                Some(k) => out.push((&text[k], Node::Value(r))),
            },
            Tok::Open(at) => {
                let mut depth = 1;
                let mut end = within.end;
                for t in lx.by_ref() {
                    match t {
                        Tok::Open(_) => depth += 1,
                        Tok::Close(c) => {
                            depth -= 1;
                            if depth == 0 {
                                end = c;
                                break;
                            }
                        }
                        Tok::Str(_) => {}
                    }
                }
                if let Some(k) = key.take() {
                    out.push((&text[k], Node::Block(at + 1..end)));
                }
            }
            Tok::Close(_) => key = None,
        }
    }
    out
}

/// Follow `path` (case-insensitive, like Steam) through nested blocks.
pub fn block(text: &str, path: &[&str]) -> Option<Range<usize>> {
    let mut cur = 0..text.len();
    for want in path {
        cur = children(text, cur).into_iter().find_map(|(k, n)| match n {
            Node::Block(r) if k.eq_ignore_ascii_case(want) => Some(r),
            _ => None,
        })?;
    }
    Some(cur)
}

pub fn value(text: &str, within: Range<usize>, key: &str) -> Option<String> {
    value_range(text, within, key).map(|r| unescape(&text[r]))
}

fn value_range(text: &str, within: Range<usize>, key: &str) -> Option<Range<usize>> {
    children(text, within).into_iter().find_map(|(k, n)| match n {
        Node::Value(r) if k.eq_ignore_ascii_case(key) => Some(r),
        _ => None,
    })
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\t', "\\t")
}

pub const APPS: [&str; 5] = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"];

/// Return `text` with the launch options of `appid` replaced, or None when the
/// file does not look like a localconfig.vdf.
pub fn with_launch_options(text: &str, appid: u32, opts: &str) -> Option<String> {
    let apps = block(text, &APPS)?;
    let id = appid.to_string();
    let app = children(text, apps.clone()).into_iter().find_map(|(k, n)| match n {
        Node::Block(r) if k == id => Some(r),
        _ => None,
    });
    let line = format!("\t\t\t\t\t\t\"LaunchOptions\"\t\t\"{}\"\n", escape(opts));
    let mut out = text.to_owned();
    match app {
        Some(app) => match value_range(text, app.clone(), "LaunchOptions") {
            Some(r) => out.replace_range(r, &escape(opts)),
            None => out.insert_str(line_start(text, app.end), &line),
        },
        None => out.insert_str(
            line_start(text, apps.end),
            &format!("\t\t\t\t\t\"{id}\"\n\t\t\t\t\t{{\n{line}\t\t\t\t\t}}\n"),
        ),
    }
    Some(out)
}

pub const TOOLS: [&str; 5] = ["InstallConfigStore", "Software", "Valve", "Steam", "CompatToolMapping"];

/// Return config.vdf with the compatibility tool of `appid` replaced.
pub fn with_compat_tool(text: &str, appid: u32, tool: &str) -> Option<String> {
    let id = appid.to_string();
    let entry = format!(
        "\t\t\t\t\t\"{id}\"\n\t\t\t\t\t{{\n\t\t\t\t\t\t\"name\"\t\t\"{}\"\n\t\t\t\t\t\t\"config\"\t\t\"\"\n\t\t\t\t\t\t\"priority\"\t\t\"250\"\n\t\t\t\t\t}}\n",
        escape(tool)
    );
    let mut out = text.to_owned();
    let Some(map) = block(text, &TOOLS) else {
        let steam = block(text, &TOOLS[..4])?;
        let new = format!("\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{{\n{entry}\t\t\t\t}}\n");
        out.insert_str(line_start(text, steam.end), &new);
        return Some(out);
    };
    let app = children(text, map.clone()).into_iter().find_map(|(k, n)| match n {
        Node::Block(r) if k == id => Some(r),
        _ => None,
    });
    match app {
        // Replace the whole body; the range runs up to the closing brace's line.
        Some(r) => {
            let body = entry.split_once("{\n")?.1.rsplit_once("\t\t\t\t\t}")?.0;
            out.replace_range(r.start..line_start(text, r.end), &format!("\n{body}"));
        }
        None => out.insert_str(line_start(text, map.end), &entry),
    }
    Some(out)
}

/// Start of the line holding `at` if only whitespace precedes it, else `at`.
fn line_start(text: &str, at: usize) -> usize {
    let head = text[..at].trim_end_matches(['\t', ' ']);
    if head.ends_with('\n') { head.len() } else { at }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\"UserLocalConfigStore\"\n{\n\t\"friends\"\n\t{\n\t\t\"n\"\t\t\"a { \\\" } b\"\n\t}\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"10\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"A=\\\"x y\\\" %command%\"\n\t\t\t\t\t}\n\t\t\t\t\t\"20\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"Playtime\"\t\t\"3\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

    fn get(t: &str, id: &str) -> Option<String> {
        let mut p = APPS.to_vec();
        p.push(id);
        value(t, block(t, &p)?, "LaunchOptions")
    }

    #[test]
    fn reads_escaped_values_and_ignores_braces_in_strings() {
        assert_eq!(get(DOC, "10").unwrap(), "A=\"x y\" %command%");
        assert_eq!(get(DOC, "20"), None);
    }

    #[test]
    fn replaces_inserts_and_creates() {
        let v = "B=\"c\\d\" gamemoderun %command%";
        for id in [10, 20, 30] {
            let t = with_launch_options(DOC, id, v).unwrap();
            assert_eq!(get(&t, &id.to_string()).unwrap(), v);
            if id != 10 {
                assert_eq!(get(&t, "10"), get(DOC, "10"));
            }
            // Setting then restoring must give the same bytes back.
            if id == 10 {
                let back = with_launch_options(&t, 10, "A=\"x y\" %command%").unwrap();
                assert_eq!(back, DOC);
            }
        }
        let t = with_launch_options(DOC, 20, "x").unwrap();
        assert_eq!(t.replace("\t\t\t\t\t\t\"LaunchOptions\"\t\t\"x\"\n", ""), DOC);
    }

    #[test]
    fn compat_tool_is_added_changed_and_restored() {
        let doc = "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"x\"\t\t\"1\"\n\t\t\t}\n\t\t}\n\t}\n}\n";
        let get = |t: &str, id: &str| {
            let mut p = TOOLS.to_vec();
            p.push(id);
            value(t, block(t, &p)?, "name")
        };
        let a = with_compat_tool(doc, 10, "Proton-GE Latest").unwrap();
        let b = with_compat_tool(&a, 20, "proton_10").unwrap();
        let c = with_compat_tool(&b, 10, "proton_experimental").unwrap();
        assert_eq!(get(&c, "10").unwrap(), "proton_experimental");
        assert_eq!(get(&c, "20").unwrap(), "proton_10");
        assert_eq!(with_compat_tool(&c, 10, "Proton-GE Latest").unwrap(), b);
        assert!(with_compat_tool("\"a\"\n{\n}\n", 1, "x").is_none());
    }

    #[test]
    fn rejects_foreign_files() {
        assert!(with_launch_options("", 1, "x").is_none());
        assert!(with_launch_options("\"a\"\n{\n}\n", 1, "x").is_none());
    }
}
