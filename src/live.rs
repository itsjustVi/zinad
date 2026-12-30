//! Talks to a running Steam through the local debugging port of its interface.
//!
//! Steam only opens the port when the user has enabled it (for example with the
//! `.cef-enable-remote-debugging` file or a tool such as Decky). Without it the
//! app falls back to editing the config file while Steam is closed.

use crate::steam::cmdlines;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

#[derive(Debug, Clone)]
pub struct Details {
    pub options: String,
    pub tool: String,
}

pub struct Session {
    ws: WebSocket<TcpStream>,
    seq: u64,
}

fn port() -> Option<u16> {
    cmdlines().filter(|c| c.contains("steamwebhelper")).find_map(|c| {
        let rest = c.split_once("--remote-debugging-port=")?.1;
        rest.split(' ').next()?.parse().ok()
    })
}

fn dial(port: u16) -> std::io::Result<TcpStream> {
    let s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(500))?;
    s.set_read_timeout(Some(Duration::from_secs(4)))?;
    s.set_write_timeout(Some(Duration::from_secs(4)))?;
    s.set_nodelay(true)?;
    Ok(s)
}

impl Session {
    pub fn open() -> Result<Session, String> {
        let port = port().ok_or("Steam's debugging port is off")?;
        let err = |e: &dyn std::fmt::Display| format!("Steam connection: {e}");

        let mut http = dial(port).map_err(|e| err(&e))?;
        write!(http, "GET /json HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
            .map_err(|e| err(&e))?;
        let targets = read_json(&mut http).ok_or("Steam sent an unreadable reply")?;
        let path = targets
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["title"] == "SharedJSContext")
            .and_then(|t| t["webSocketDebuggerUrl"].as_str())
            .and_then(|u| u.find("/devtools").map(|i| u[i..].to_owned()))
            .ok_or("Steam's interface is not ready")?;

        let stream = dial(port).map_err(|e| err(&e))?;
        let (ws, _) = tungstenite::client(format!("ws://127.0.0.1:{port}{path}"), stream)
            .map_err(|e| err(&e))?;
        Ok(Session { ws, seq: 0 })
    }

    fn eval(&mut self, js: &str) -> Result<Value, String> {
        self.seq += 1;
        let req = json!({
            "id": self.seq,
            "method": "Runtime.evaluate",
            "params": { "expression": js, "awaitPromise": true, "returnByValue": true }
        });
        self.ws.send(Message::text(req.to_string())).map_err(|e| e.to_string())?;
        loop {
            let Message::Text(t) = self.ws.read().map_err(|e| e.to_string())? else { continue };
            let v: Value = serde_json::from_str(t.as_str()).map_err(|e| e.to_string())?;
            if v["id"] != self.seq {
                continue;
            }
            let r = &v["result"];
            if let Some(e) = r["exceptionDetails"].as_object() {
                return Err(format!("Steam: {}", e.get("text").and_then(Value::as_str).unwrap_or("error")));
            }
            return Ok(r["result"]["value"].clone());
        }
    }

    pub fn details(&mut self, ids: &[u32]) -> Result<HashMap<u32, Details>, String> {
        let js = format!(
            "Promise.all({ids:?}.map(id => new Promise(done => {{
                let sub;
                const end = v => {{ clearTimeout(t); setTimeout(() => sub?.unregister(), 0); done(v); }};
                const t = setTimeout(() => end(null), 2000);
                sub = SteamClient.Apps.RegisterForAppDetails(id, d =>
                    end([id, d.strLaunchOptions ?? '', d.strCompatToolName ?? '']));
            }})))"
        );
        let v = self.eval(&js)?;
        let rows = v.as_array().ok_or("Steam sent an unexpected reply")?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                Some((r[0].as_u64()? as u32, Details {
                    options: r[1].as_str()?.to_owned(),
                    tool: r[2].as_str()?.to_owned(),
                }))
            })
            .collect())
    }

    /// Set launch options and wait until Steam reports them back.
    pub fn set(&mut self, id: u32, options: &str) -> Result<(), String> {
        self.apply(id, options, "SetAppLaunchOptions", "strLaunchOptions")
    }

    /// Choose the Proton build and wait until Steam reports it back.
    pub fn set_tool(&mut self, id: u32, tool: &str) -> Result<(), String> {
        self.apply(id, tool, "SpecifyCompatTool", "strCompatToolName")
    }

    fn apply(&mut self, id: u32, want: &str, call: &str, field: &str) -> Result<(), String> {
        let want = Value::from(want);
        let js = format!(
            "new Promise(done => {{
                const want = {want};
                SteamClient.Apps.{call}({id}, want);
                let sub;
                const end = v => {{ clearTimeout(t); setTimeout(() => sub?.unregister(), 0); done(v); }};
                const t = setTimeout(() => end(false), 2500);
                sub = SteamClient.Apps.RegisterForAppDetails({id}, d => {{
                    if ((d.{field} ?? '').trim() === want.trim()) end(true);
                }});
            }})"
        );
        match self.eval(&js)? {
            Value::Bool(true) => Ok(()),
            _ => Err("Steam did not confirm the change".into()),
        }
    }
}

fn read_json(s: &mut TcpStream) -> Option<Value> {
    // Steam keeps the connection open, so honour Content-Length.
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16384];
    loop {
        let n = s.read(&mut chunk).ok()?;
        buf.extend_from_slice(&chunk[..n]);
        if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
            let len: usize = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse().ok())?;
            if buf.len() >= h + 4 + len {
                return serde_json::from_slice(&buf[h + 4..h + 4 + len]).ok();
            }
        }
        if n == 0 {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes one game in the running Steam and puts it back.
    /// ZINAD_LIVE_APP=<id> cargo test live_roundtrip -- --ignored
    #[test]
    #[ignore = "needs a running Steam and ZINAD_LIVE_APP"]
    fn live_roundtrip() {
        let id: u32 = std::env::var("ZINAD_LIVE_APP").unwrap().parse().unwrap();
        let read = |s: &mut Session| s.details(&[id]).unwrap()[&id].options.clone();
        let mut s = Session::open().unwrap();
        let before = read(&mut s);
        let probe = "ZINAD_TEST=\"a b\" %command%";
        let set = s.set(id, probe);
        let during = Session::open().map(|mut s| read(&mut s));
        let back = s.set(id, &before);
        assert_eq!((set, back), (Ok(()), Ok(())));
        assert_eq!(during.unwrap(), probe);
        assert_eq!(read(&mut s), before);
    }

    /// Tries Proton builds on one game and puts the first one back. The game is not
    /// started, so its files are never touched.
    /// ZINAD_LIVE_APP=<id> ZINAD_LIVE_TOOL=<name,name> cargo test live_tool -- --ignored
    #[test]
    #[ignore = "needs a running Steam, ZINAD_LIVE_APP and ZINAD_LIVE_TOOL"]
    fn live_tool() {
        let id: u32 = std::env::var("ZINAD_LIVE_APP").unwrap().parse().unwrap();
        let tools = std::env::var("ZINAD_LIVE_TOOL").unwrap();
        let mut s = Session::open().unwrap();
        let before = s.details(&[id]).unwrap()[&id].tool.clone();
        assert!(!before.is_empty() && !crate::steam::playing(id));
        let mut seen = Vec::new();
        for tool in tools.split(',') {
            let set = s.set_tool(id, tool);
            // Steam only knows a title for builds that exist.
            let title = s.eval(&format!(
                "new Promise(r => {{ const u = SteamClient.Apps.RegisterForAppDetails({id}, d => {{
                    r(d.strCompatToolDisplayName); setTimeout(() => u.unregister(), 0); }}) }})"
            ));
            seen.push((tool, set, title));
        }
        let back = s.set_tool(id, &before);
        println!("{seen:#?}");
        assert_eq!(back, Ok(()));
        assert_eq!(s.details(&[id]).unwrap()[&id].tool, before);
        for (tool, set, title) in seen {
            assert_eq!(set, Ok(()), "{tool}");
            assert!(title.unwrap().as_str().is_some_and(|t| !t.is_empty()), "{tool}");
        }
    }
}
