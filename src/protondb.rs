//! How well a game runs on Linux, as rated by players on protondb.com.
use gtk::glib;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Ratings move slowly, so one answer is good for a few days.
const FRESH: Duration = Duration::from_secs(3 * 24 * 60 * 60);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tier {
    Native,
    Platinum,
    Gold,
    Silver,
    Bronze,
    Borked,
    /// Too few reports for a rating, or none.
    Pending,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rating {
    pub tier: Tier,
    pub reports: u64,
}

impl Tier {
    /// Style class, English and Arabic name.
    pub fn look(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Tier::Native => ("native", "Native", "أصلية"),
            Tier::Platinum => ("platinum", "Platinum", "بلاتيني"),
            Tier::Gold => ("gold", "Gold", "ذهبي"),
            Tier::Silver => ("silver", "Silver", "فضي"),
            Tier::Bronze => ("bronze", "Bronze", "برونزي"),
            Tier::Borked => ("borked", "Borked", "لا تعمل"),
            Tier::Pending => ("pending", "Not rated yet", "بدون تقييم بعد"),
        }
    }
}

pub fn page(id: u32) -> String {
    format!("https://www.protondb.com/app/{id}")
}

fn parse(text: &str) -> Option<Rating> {
    let v: Value = serde_json::from_str(text).ok()?;
    let tier = match v["tier"].as_str()? {
        "native" => Tier::Native,
        "platinum" => Tier::Platinum,
        "gold" => Tier::Gold,
        "silver" => Tier::Silver,
        "bronze" => Tier::Bronze,
        "borked" => Tier::Borked,
        _ => Tier::Pending,
    };
    Some(Rating { tier, reports: v["total"].as_u64().unwrap_or(0) })
}

fn file(id: u32) -> PathBuf {
    glib::user_cache_dir().join(format!("zinad/ratings/{id}.json"))
}

fn stored(file: &Path) -> Option<Rating> {
    parse(&std::fs::read_to_string(file).ok()?)
}

/// The rating from an earlier visit, unless it is too old.
pub fn remembered(id: u32) -> Option<Rating> {
    let file = file(id);
    let age = file.metadata().ok()?.modified().ok()?.elapsed().unwrap_or_default();
    if age < FRESH { stored(&file) } else { None }
}

/// Ask protondb.com. Sends nothing but the game's public Steam number. Takes a moment.
pub fn ask(id: u32) -> Option<Rating> {
    let file = file(id);
    // Tests stay off the network.
    if cfg!(test) {
        return stored(&file);
    }
    let store = format!("https://store.steampowered.com/api/appdetails?appids={id}&filters=platforms");
    let store = std::thread::spawn(move || download(&store));
    let players = download(&format!("https://www.protondb.com/api/v1/reports/summaries/{id}.json"));
    let linux = store.join().ok().flatten().and_then(|t| has_linux_version(&t, id));
    let Some(players) = players else { return stored(&file) };
    let rating = rate(&players, linux == Some(true))?;
    // Without the store's answer "native" may be missing, so ask again next time.
    if linux.is_some() {
        let text = json!({ "tier": rating.tier.look().0, "total": rating.reports }).to_string();
        let _ = std::fs::create_dir_all(file.parent()?).and_then(|()| std::fs::write(&file, text));
    }
    Some(rating)
}

/// ProtonDB's data only rates how a game runs in Proton. Its website shows "Native"
/// instead when the Steam store lists a Linux version, so this does the same.
fn rate(players: &str, linux: bool) -> Option<Rating> {
    let rating = parse(players)?;
    Some(if linux { Rating { tier: Tier::Native, ..rating } } else { rating })
}

fn has_linux_version(store: &str, id: u32) -> Option<bool> {
    let v: Value = serde_json::from_str(store).ok()?;
    let game = &v[id.to_string()];
    // Games taken off the store have no details; ProtonDB can't call them native either.
    if game["success"] == false { Some(false) } else { game["data"]["platforms"]["linux"].as_bool() }
}

fn download(url: &str) -> Option<String> {
    // curl is on nearly every system, and saves building a web client into the app.
    let out = std::process::Command::new("curl")
        .args(["-sS", "--proto", "=https", "--max-time", "8", "--max-filesize", "100000", "-w", "\n%{http_code}", url])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    match text.rsplit_once('\n')? {
        (body, "200") => Some(body.to_owned()),
        // Nobody has reported this game yet.
        (_, "404") => Some(r#"{"tier":"pending","total":0}"#.to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_answer() {
        let text = r#"{"bestReportedTier":"platinum","confidence":"strong","score":0.7,"tier":"gold","total":768,"trendingTier":"gold"}"#;
        assert_eq!(parse(text), Some(Rating { tier: Tier::Gold, reports: 768 }));
        assert_eq!(parse(r#"{"tier":"pending","total":0}"#).unwrap().tier, Tier::Pending);
        assert_eq!(parse("<!DOCTYPE html>"), None);
        assert_eq!(parse("{}"), None);
    }
    #[test]
    fn games_with_a_linux_version_are_native() {
        let store = |linux| format!(r#"{{"108600":{{"success":true,"data":{{"platforms":{{"windows":true,"mac":true,"linux":{linux}}}}}}}}}"#);
        assert_eq!(has_linux_version(&store(true), 108600), Some(true));
        assert_eq!(has_linux_version(&store(false), 108600), Some(false));
        assert_eq!(has_linux_version(r#"{"108600":{"success":false}}"#, 108600), Some(false));
        assert_eq!(has_linux_version("null", 108600), None);
        let players = r#"{"tier":"platinum","total":306}"#;
        assert_eq!(rate(players, true), Some(Rating { tier: Tier::Native, reports: 306 }));
        assert_eq!(rate(players, false), Some(Rating { tier: Tier::Platinum, reports: 306 }));
    }

    #[test]
    #[ignore = "asks the real sites"]
    fn live_answers() {
        let ask = |id: u32| {
            let players = download(&format!("https://www.protondb.com/api/v1/reports/summaries/{id}.json")).unwrap();
            let store = download(&format!("https://store.steampowered.com/api/appdetails?appids={id}&filters=platforms")).unwrap();
            rate(&players, has_linux_version(&store, id).unwrap()).unwrap().tier
        };
        assert_eq!(ask(108600), Tier::Native);
        assert_eq!(ask(285900), Tier::Native);
        assert_ne!(ask(632360), Tier::Native);
        assert_ne!(ask(1086940), Tier::Native);
    }
}
