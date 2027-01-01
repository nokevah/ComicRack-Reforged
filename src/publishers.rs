use super::*;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};
pub const FIVE: [&str; 5] = [
    "Dark Horse Comics",
    "DC Comics",
    "IDW Publishing",
    "Image Comics",
    "Marvel",
];
pub fn publisher(s: &str) -> String {
    match s.trim().to_lowercase().as_str() {
        "dc" | "dc comics" => "DC Comics",
        "marvel" | "marvel comics" => "Marvel",
        "image" | "image comics" => "Image Comics",
        "idw" | "idw publishing" => "IDW Publishing",
        "dark horse" | "dark horse comics" => "Dark Horse Comics",
        "" | "?" | "unknown" | "other" | "unknown publisher" => "Unknown",
        _ => s.trim(),
    }
    .to_owned()
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    All,
    Keep,
    Exclude,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub mode: Mode,
    pub selected: BTreeSet<String>,
    #[serde(default)]
    pub exceptions: BTreeSet<i64>,
}
impl Rules {
    pub fn five() -> Self {
        Self {
            mode: Mode::Keep,
            selected: FIVE.map(String::from).into(),
            ..Default::default()
        }
    }
    pub fn excludes(&self, name: &str, id: i64) -> bool {
        if name == "Unknown" || self.exceptions.contains(&id) {
            return false;
        }
        let checked = self
            .selected
            .iter()
            .any(|s| publisher(s).eq_ignore_ascii_case(name));
        match self.mode {
            Mode::All => false,
            Mode::Keep => !checked,
            Mode::Exclude => checked,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub id: i64,
    pub publisher: String,
    pub file: String,
    pub stamp: String,
    pub excluded: bool,
}
pub(crate) fn install(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE publisher_names(name TEXT PRIMARY KEY COLLATE NOCASE);")?;
    for (table, column, field) in [
        ("books", "data", "pub"),
        ("cv_links", "fields", "Publisher"),
        ("metadata_edits", "fields", "Publisher"),
        ("legacy", "fields", "Publisher"),
    ] {
        let get = |prefix: &str| format!("trim(json_extract({prefix}{column},'$.{field}'))");
        let value = get("");
        db.execute_batch(&format!("INSERT OR IGNORE INTO publisher_names SELECT DISTINCT {value} FROM {table} WHERE length({value})>0;"))?;
        let value = get("NEW.");
        for event in ["INSERT", "UPDATE"] {
            db.execute_batch(&format!("CREATE TRIGGER publisher_{table}_{event} AFTER {event} ON {table} WHEN length({value})>0 BEGIN INSERT INTO publisher_names VALUES({value}) ON CONFLICT DO NOTHING; END;"))?;
        }
    }
    db.execute_batch("PRAGMA user_version=8;")?;
    Ok(())
}
impl Store {
    pub fn publisher_names(&self) -> Result<BTreeSet<String>> {
        let mut names: BTreeSet<_> = FIVE.map(String::from).into();
        for s in self
            .0
            .prepare("SELECT name FROM publisher_names")?
            .query_map([], |r| r.get::<_, String>(0))?
        {
            let name = publisher(&s?);
            if name != "Unknown" {
                names.insert(name);
            }
        }
        Ok(names)
    }
    pub fn rules(&self) -> Result<Rules> {
        let raw: String = self.0.query_row(
            "SELECT coalesce((SELECT value FROM settings WHERE key='publisher_rules'),'')",
            [],
            |r| r.get(0),
        )?;
        Ok(if raw.is_empty() {
            Rules::default()
        } else {
            serde_json::from_str(&raw)?
        })
    }
    pub fn publisher_preview(&self, rules: &Rules) -> Result<Vec<Item>> {
        let mut out = vec![];
        let mut stamps = self
            .0
            .prepare("SELECT stamp FROM files WHERE book=?1 AND visible IN (1,2)")?;
        let inactive = self.inactive_books()?;
        for b in self.call("publisher-books", &[])?.as_array().unwrap() {
            let id = b["id"].as_i64().unwrap();
            if inactive.contains(&id) { continue; }
            let Some(stamp) = stamps
                .query_map([id], |r| r.get::<_, String>(0))?
                .next()
                .transpose()?
            else {
                continue;
            };
            let name = publisher(b["pub"].as_str().unwrap_or(""));
            out.push(Item {
                id,
                excluded: rules.excludes(&name, id),
                publisher: name,
                file: b["relative"]
                    .as_str()
                    .or(b["file"].as_str())
                    .unwrap_or("")
                    .into(),
                stamp,
            });
        }
        Ok(out)
    }
    pub(crate) fn filter_scan(&self) -> Result<usize> {
        let r = self.rules()?;
        if r.mode == Mode::All {
            return Ok(0);
        }
        self.mark_publishers(&r)
    }
    fn mark_publishers(&self, r: &Rules) -> Result<usize> {
        ensure!(
            r.mode != Mode::Keep || r.selected.iter().any(|s| publisher(s) != "Unknown"),
            "Select at least one publisher to keep"
        );
        let mut n = 0;
        for i in self.publisher_preview(r)? {
            self.0.execute(
                "UPDATE files SET visible=?1 WHERE book=?2",
                params![if i.excluded { 2 } else { 1 }, i.id],
            )?;
            n += i.excluded as usize;
        }
        Ok(n)
    }
    pub fn apply_rules(&self, r: &Rules, save: bool) -> Result<Value> {
        let tx = self.0.unchecked_transaction()?;
        let excluded = self.mark_publishers(r)?;
        if save {
            let mut saved = r.clone();
            saved.exceptions.clear();
            tx.execute(
                "INSERT OR REPLACE INTO settings VALUES('publisher_rules',?1)",
                [serde_json::to_string(&saved)?],
            )?;
        }
        tx.commit()?;
        Ok(json!({"excluded":excluded}))
    }
    pub fn save_publisher_rules(&self, r: &Rules) -> Result<()> {
        ensure!(
            r.mode != Mode::Keep || !r.selected.is_empty(),
            "Choose publishers to keep"
        );
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES('publisher_rules',?1)",
            [serde_json::to_string(r)?],
        )?;
        Ok(())
    }
    pub fn first_start(&self) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM settings WHERE key='setup_done')",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn finish_setup(&self, settings: Option<(&Rules, u64, &str, &str)>) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        if let Some((r, level, folders, file)) = settings {
            self.save_publisher_rules(r)?;
            self.save_templates(folders, file)?;
            self.call("cv-tolerance", &["live".into(), level.to_string()])?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES('setup_done','1')",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn quarantined(&self) -> Result<usize> {
        Ok(self
            .0
            .query_row("SELECT count(*) FROM quarantine", [], |r| {
                r.get::<_, i64>(0)
            })? as usize)
    }
    pub fn quarantine(&self, r: &Rules, preview: &[Item]) -> Result<usize> {
        ensure!(
            r.mode != Mode::Keep || !r.selected.is_empty(),
            "Select publishers first"
        );
        let tx = self.0.unchecked_transaction()?;
        ensure!(
            self.publisher_preview(r)? == preview,
            "Library changed. Review the selection again."
        );
        let mut moves = vec![];
        for item in preview.iter().filter(|i| i.excluded) {
            let (src, dst) = self.locations(item.id)?;
            ensure!(
                catalog::fingerprint(&src)? == item.stamp
                    && is_private_path(&src)?
                    && src.is_file()
                    && !dst.try_exists()?,
                "File changed or already quarantined"
            );
            tx.execute(
                "INSERT INTO quarantine VALUES(?1,?2)",
                params![item.id, item.stamp],
            )?;
            tx.execute("UPDATE files SET visible=0 WHERE book=?1", [item.id])?;
            moves.push((src, dst));
        }
        // Persist recovery records before any move, including interrupted batches.
        tx.commit()?;
        for (src, dst) in &moves {
            move_new(src, dst).context("Quarantine interrupted. Use Restore and rescan.")?;
        }
        Ok(moves.len())
    }
    fn locations(&self, id: i64) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
        let path: String = self
            .0
            .query_row("SELECT path FROM files WHERE book=?1", [id], |r| r.get(0))?;
        let src = Path::new(&path);
        let root = catalog::data()?;
        ensure!(
            src.starts_with(root.join("Inbox")),
            "Quarantine is limited to the isolated Inbox"
        );
        catalog::approved(src.parent().context("Missing parent")?)?;
        let dir = root.join("Quarantine");
        catalog::directory(&dir)?;
        let ext = src
            .extension()
            .and_then(|v| v.to_str())
            .context("Missing extension")?;
        ensure!(
            matches!(ext.to_lowercase().as_str(), "cbr" | "cbz" | "zip" | "rar"),
            "Invalid archive"
        );
        Ok((src.to_owned(), dir.join(format!("{id}.{ext}"))))
    }
    pub fn restore_quarantine(&self) -> Result<usize> {
        let records = self
            .0
            .prepare("SELECT book,stamp FROM quarantine")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, stamp) in &records {
            let (original, held) = self.locations(*id)?;
            if held.try_exists()? {
                ensure!(
                    is_private_path(&held)? && catalog::fingerprint(&held)? == *stamp,
                    "Quarantine file changed"
                );
                move_new(&held, &original)
                    .context("Restore stopped. Check for a filename conflict.")?;
            }
            ensure!(
                is_private_path(&original)? && catalog::fingerprint(&original)? == *stamp,
                "Check the original file"
            );
            let tx = self.0.unchecked_transaction()?;
            if original.starts_with(self.folder()?) {
                tx.execute("UPDATE files SET visible=1 WHERE book=?1", [id])?;
            }
            tx.execute("DELETE FROM quarantine WHERE book=?1", [id])?;
            tx.commit()?;
        }
        Ok(records.len())
    }
}
pub(crate) fn move_new(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (a, b) = (wide(from), wide(to));
    // MoveFileW refuses existing targets. Both buffers are NUL terminated and live through the call.
    if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(a.as_ptr(), b.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovers_and_retains_publishers() -> Result<()> {
        let db = Store::init(Connection::open_in_memory()?, r#"[{"pub":"First Press"}]"#)?;
        db.0.execute(
            "UPDATE books SET data=json_object('pub','Second Press')",
            [],
        )?;
        db.0.execute(
            "INSERT INTO cv_links VALUES(1,'stamp',2,3,json_object('Publisher','Third Press'))",
            [],
        )?;
        db.0.execute("DELETE FROM cv_links", [])?;
        let names = db.publisher_names()?;
        for n in ["First Press", "Second Press", "Third Press"] {
            assert!(names.contains(n))
        }
        Ok(())
    }
    #[test]
    fn both_directions_and_exceptions() {
        let mut r = Rules::five();
        for s in ["DC", "Image", "Marvel Comics", "Dark Horse", "IDW"] {
            assert!(!r.excludes(&publisher(s), 1))
        }
        assert!(r.excludes("Oni Press", 1));
        assert!(!r.excludes(&publisher("Other"), 1));
        r.exceptions.insert(1);
        assert!(!r.excludes("Oni Press", 1));
        r.mode = Mode::Exclude;
        assert!(r.excludes("Marvel", 2));
        assert!(!r.excludes("Oni Press", 2));
        assert!(!r.excludes("Unknown", 2));
    }
    #[test]
    fn setup_is_atomic_and_optional() -> Result<()> {
        let db = Store::init(Connection::open_in_memory()?, "[]")?;
        assert!(db.first_start()?);
        assert!(
            db.finish_setup(Some((&Rules::five(), 9, "x", "y")))
                .is_err()
        );
        assert!(db.first_start()?);
        assert_eq!(db.templates()?, organize::DEFAULTS.map(String::from));
        db.finish_setup(None)?;
        assert!(!db.first_start()?);
        assert_eq!(db.rules()?, Rules::default());
        db.finish_setup(Some((&Rules::five(), 2, "{series}", "{issue}")))?;
        assert_eq!(db.rules()?, Rules::five());
        assert_eq!(db.templates()?[0], "{series}");
        assert_eq!(
            db.call("cv-option", &["live".into(), "limit".into()])?["tolerance"],
            2
        );
        Ok(())
    }
}
