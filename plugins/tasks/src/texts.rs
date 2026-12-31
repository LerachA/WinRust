//! Every text in WinRust's 15 languages (ui/texts.json), and which one to use: the language picked in WinRust, else the
//! Windows display language, else English.
use serde_json::{Map, Value, json};
use std::path::PathBuf;

const TABLE: &str = include_str!("../ui/texts.json");

pub struct Texts {
    pub code: &'static str,
    map: Map<String, Value>,
}

impl Texts {
    pub fn current() -> Self {
        Self::of(current_code())
    }

    pub fn of(code: &'static str) -> Self {
        let table: Value = serde_json::from_str(TABLE).expect("ui/texts.json");
        let list = |k: &str| table[k].as_array().cloned().unwrap_or_default();
        let map = list("keys").into_iter().zip(list(code)).filter_map(|(k, v)| Some((k.as_str()?.to_string(), v))).collect();
        Self { code, map }
    }

    pub fn get(&self, key: &str) -> &str {
        self.map.get(key).and_then(Value::as_str).unwrap_or_default()
    }

    /// For the page: the texts and the locale for dates.
    pub fn page(&self) -> Value {
        json!({"code": self.code, "map": self.map})
    }

    /// The WinRust mod file with the commands in this language.
    pub fn mod_file(&self) -> String {
        let (title, exe) = (self.get("title"), r#""%LOCALAPPDATA%\WinRust Tasks\tasks.exe""#);
        format!(
            "# name: {title}\n# description: Tasks with subtasks: an icon in the bar, a card, an optional desktop widget; fully offline\n\
             startup {title} = {exe} --start\n\
             command {title}: {} = {exe} --open\n\
             command {title}: {} = {exe} --widget\n\
             command {title}: {} = {exe} --quit\n",
            self.get("cmdOpen"),
            self.get("cmdWidget"),
            self.get("quit").to_lowercase(),
        )
    }
}

/// Cheap enough to ask whenever the card opens: one small file.
pub fn current_code() -> &'static str {
    let dir = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_default().join("WinRust");
    match std::fs::read_to_string(std::env::var_os("TASKS_LANG").map_or(dir.join("lang.txt"), PathBuf::from)) {
        Ok(s) => parse(&s),
        // SAFETY: no arguments
        Err(_) => of_langid(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() }),
    }
}

/// `de`, `de-DE`, `zh_TW` ...
fn parse(s: &str) -> &'static str {
    let s = s.trim_start_matches('\u{feff}').trim().to_ascii_lowercase().replace('_', "-");
    if ["zh-tw", "zh-hk", "zh-mo", "zh-hant"].iter().any(|p| s.starts_with(p)) {
        return "zh-TW";
    }
    ["ru", "ja", "pt", "zh", "cs", "es", "de", "fr", "tr", "ko", "uk", "ar", "pl"].into_iter().find(|c| s.starts_with(c)).unwrap_or("en")
}

/// A Windows LANGID: the primary language in the low 10 bits, the region above.
fn of_langid(id: u16) -> &'static str {
    match (id & 0x3FF, id >> 10) {
        (0x04, 1 | 3 | 5) => "zh-TW",
        (0x04, _) => "zh",
        (0x19, _) => "ru",
        (0x11, _) => "ja",
        (0x16, _) => "pt",
        (0x05, _) => "cs",
        (0x0A, _) => "es",
        (0x07, _) => "de",
        (0x0C, _) => "fr",
        (0x1F, _) => "tr",
        (0x12, _) => "ko",
        (0x22, _) => "uk",
        (0x01, _) => "ar",
        (0x15, _) => "pl",
        _ => "en",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [&str; 15] = ["en", "ru", "ja", "pt", "zh", "cs", "es", "de", "fr", "tr", "zh-TW", "ko", "uk", "ar", "pl"];

    #[test]
    fn every_language_has_every_text() {
        let table: Value = serde_json::from_str(TABLE).unwrap();
        let n = table["keys"].as_array().unwrap().len();
        assert_eq!(table.as_object().unwrap().len(), ALL.len() + 1);
        for code in ALL {
            assert_eq!(table[code].as_array().unwrap().len(), n, "{code}");
            let t = Texts::of(code);
            assert!(t.map.values().all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())), "{code}");
            assert!(t.get("of").contains("{0}") && t.get("of").contains("{1}") && t.get("open").contains("{0}"), "{code}");
            // WinRust splits a mod line at the first `=`
            assert_eq!(t.mod_file().lines().filter(|l| l.matches('=').count() == 1).count(), 4, "{code}");
        }
    }

    #[test]
    fn every_text_the_page_asks_for_exists() {
        let page = include_str!("../ui/index.html");
        let en = Texts::of("en");
        let mut asked = 0;
        for part in page.split("tr('").skip(1) {
            let key = part.split('\'').next().unwrap();
            assert!(!en.get(key).is_empty(), "{key}");
            asked += 1;
        }
        assert!(asked > 40);
    }

    #[test]
    fn reads_winrust_and_windows_languages() {
        assert_eq!([parse("\u{feff}zh"), parse("zh_CN\r\n"), parse("zh-Hant"), parse("de"), parse("ar_SA"), parse("xx")], ["zh", "zh", "zh-TW", "de", "ar", "en"]);
        assert_eq!([0x0407, 0x0404, 0x0C04, 0x0804, 0x0816, 0x0409, 0x0413].map(of_langid), ["de", "zh-TW", "zh-TW", "zh", "pt", "en", "en"]);
    }
}
