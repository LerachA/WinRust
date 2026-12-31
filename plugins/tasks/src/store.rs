//! Tasks and settings, kept in two local JSON files. Nothing here talks to a network.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io};

pub struct Store {
    dir: PathBuf,
    pub data: Value,
    pub settings: Value,
    dirty: Option<Instant>,
}

impl Store {
    pub fn open(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let data = read(&dir.join("tasks.json")).filter(valid).unwrap_or_else(|| json!({"lists": [], "cur": "", "showDone": false}));
        let settings = read(&dir.join("settings.json")).filter(Value::is_object).unwrap_or_else(|| json!({"widget": false, "lock": false}));
        Ok(Self { dir, data, settings, dirty: None })
    }

    /// Takes the page's state. Anything that does not look like task lists is refused, so a bug cannot wipe the file.
    pub fn set_data(&mut self, data: Value) -> bool {
        if !valid(&data) || data["lists"].as_array().is_none_or(|l| l.is_empty()) {
            return false;
        }
        self.data = data;
        self.touch();
        true
    }

    pub fn flag(&self, name: &str) -> bool {
        self.settings[name].as_bool().unwrap_or(false)
    }

    pub fn set(&mut self, name: &str, v: Value) {
        if self.settings[name] != v {
            self.settings[name] = v;
            self.touch();
        }
    }

    fn touch(&mut self) {
        self.dirty.get_or_insert_with(Instant::now);
    }

    /// Writes when the oldest unsaved change is 400 ms old. Returns when to look again.
    pub fn tick(&mut self) -> Option<Instant> {
        let due = self.dirty? + Duration::from_millis(400);
        if Instant::now() < due {
            return Some(due);
        }
        if self.flush().is_err() {
            // e.g. a backup program holds the file: try again shortly
            self.dirty = Some(Instant::now() + Duration::from_secs(2));
            return self.dirty;
        }
        None
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if self.dirty.is_some() {
            write(&self.dir.join("tasks.json"), &self.data)?;
            write(&self.dir.join("settings.json"), &self.settings)?;
            self.dirty = None;
        }
        Ok(())
    }

    pub fn open_count(&self) -> usize {
        let lists = self.data["lists"].as_array().map(Vec::as_slice).unwrap_or_default();
        lists.iter().filter_map(|l| l["items"].as_array()).flatten().filter(|t| t["done"] != json!(true)).count()
    }
}

fn valid(v: &Value) -> bool {
    v["lists"].as_array().is_some_and(|lists| {
        lists.iter().all(|l| l["id"].is_string() && l["name"].is_string() && l["items"].as_array().is_some_and(|items| items.iter().all(|t| t["id"].is_string() && t["t"].is_string() && t["steps"].is_array())))
    })
}

fn bak(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

/// The file, or its backup when the file is damaged. A damaged file is kept beside it.
fn read(path: &Path) -> Option<Value> {
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(v) = serde_json::from_str(&text) {
            return Some(v);
        }
        let _ = fs::copy(path, path.with_extension("json.damaged"));
    }
    serde_json::from_str(&fs::read_to_string(bak(path)).ok()?).ok()
}

/// Whole file or nothing: written beside it, flushed to disk, then renamed over it. The previous one stays as .bak.
fn write(path: &Path, v: &Value) -> io::Result<()> {
    use io::Write;
    let tmp = path.with_extension("json.tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(serde_json::to_string_pretty(v)?.as_bytes())?;
    f.sync_all()?;
    drop(f);
    if path.exists() {
        fs::copy(path, bak(path))?;
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tasks-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn sample(title: &str) -> Value {
        json!({"cur": "a", "showDone": false, "lists": [{"id": "a", "name": "L", "sort": "own", "items": [
            {"id": "1", "t": title, "done": false, "steps": [{"id": "s", "t": "Küche", "done": true}]},
            {"id": "2", "t": "fertig", "done": true, "steps": []}]}]})
    }

    #[test]
    fn saves_and_loads_again() {
        let d = dir("roundtrip");
        let mut s = Store::open(d.clone()).unwrap();
        assert!(!s.flag("widget"), "the widget is off until it is asked for");
        assert!(s.set_data(sample("Wohnung putzen")));
        s.set("widget", json!(true));
        s.flush().unwrap();
        let s = Store::open(d.clone()).unwrap();
        assert_eq!(s.data, sample("Wohnung putzen"));
        assert!(s.flag("widget"));
        assert_eq!(s.open_count(), 1);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn refuses_junk() {
        let d = dir("junk");
        let mut s = Store::open(d.clone()).unwrap();
        assert!(s.set_data(sample("x")));
        for bad in [json!(null), json!({}), json!({"lists": []}), json!({"lists": [{"id": 1}]})] {
            assert!(!s.set_data(bad));
        }
        assert_eq!(s.data, sample("x"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_backup() {
        let d = dir("damaged");
        let mut s = Store::open(d.clone()).unwrap();
        s.set_data(sample("eins"));
        s.flush().unwrap();
        s.set_data(sample("zwei"));
        s.flush().unwrap();
        fs::write(d.join("tasks.json"), "{ kaputt").unwrap();
        let s = Store::open(d.clone()).unwrap();
        assert_eq!(s.data, sample("eins"));
        assert!(d.join("tasks.json.damaged").exists());
        fs::remove_dir_all(d).unwrap();
    }
}
