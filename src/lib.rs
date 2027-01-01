mod archive;
mod autowrite;
pub const ISSUE_FIELDS: &[(&str,&str)] = archive::EDITABLE;
mod catalog;
mod conversion;
pub use conversion::{Original, Space};
mod migration;
pub mod organize;
pub mod workflow;
pub mod publishers;
mod removal;
pub mod review_log;
pub mod smart;
pub mod virtual_tags;
pub mod structure;
mod transfer;
mod vine;
mod checklist;
use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
const LEGACY_TTL: i64 = 30 * 86400;
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn is_private_path(p: &std::path::Path) -> Result<bool> {
    use std::os::windows::fs::MetadataExt;
    Ok(p.symlink_metadata()?.file_attributes() & 0x400 == 0)
}
pub struct Store(Connection);
// Cover dates can be months later than the day an issue went on sale.
// Only use the confirmed issue for this copy or its matching cached detail.
fn released_issues(db: &Connection) -> Result<std::collections::HashMap<i64, String>> {
    let mut stmt = db.prepare(
        "WITH linked AS (
            SELECT l.book, l.issue,
                json_extract(j.result, '$.rows[' || CAST(json_extract(j.result,'$.chosen') AS INTEGER) || '].issue') AS chosen
            FROM cv_links l JOIN files f ON f.book=l.book AND f.stamp=l.stamp AND f.visible=1
            LEFT JOIN cv_jobs j ON j.profile='live' AND j.book=l.book AND j.stamp=l.stamp AND j.state='matched'
        ), dates AS MATERIALIZED (
            SELECT book, coalesce(
                CASE WHEN json_extract(chosen,'$.id')=issue THEN json_extract(chosen,'$.store_date') END,
                (SELECT json_extract(data,'$.results.store_date') FROM cv_cache
                 WHERE k='live|issue/4000-'||issue||'|' AND json_valid(data) AND json_extract(data,'$.results.id')=issue)
            ) AS released FROM linked
        )
        SELECT book, released FROM dates WHERE released=date(released,'+0 days')
          AND released BETWEEN '0001-01-01' AND date('now','localtime')"
    )?;
    Ok(stmt.query_map([], |row| Ok((row.get(0)?,row.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}

impl Store {
    pub fn reader_close_action(&self) -> String {
        self.0.query_row("SELECT value FROM settings WHERE key='reader_close'", [], |r| r.get(0))
            .unwrap_or_default()
    }
    pub fn set_reader_close_action(&self, action: &str) -> Result<()> {
        ensure!(matches!(action, "return" | "quit" | ""), "Unknown reader close action");
        self.0.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('reader_close',?1)", [action])?;
        Ok(())
    }
    pub fn reader_open_action(&self) -> String {
        self.0.query_row("SELECT value FROM settings WHERE key='reader_open'", [], |r| r.get(0)).unwrap_or_default()
    }
    pub fn set_reader_open_action(&self, action:&str) -> Result<()> {
        ensure!(matches!(action,"window"|"inline"|""),"Unknown reader location");
        self.0.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('reader_open',?1)",[action])?;
        Ok(())
    }
    pub fn reading_settings(&self, id: i64) -> Result<String> {
        Ok(self.0.query_row("SELECT coalesce((SELECT value FROM settings WHERE key=?1),'{}')",
            [format!("reading:{id}")], |r| r.get(0))?)
    }
    pub fn save_reading_settings(&self, id: i64, stamp: &str, settings: &str) -> Result<()> {
        self.persist_place(id,stamp,settings,None)
    }
    pub fn save_progress(&self,id:i64,stamp:&str,settings:&str,finished:bool)->Result<()> {
        self.persist_place(id,stamp,settings,Some(finished))
    }
    fn persist_place(&self,id:i64,stamp:&str,settings:&str,finished:Option<bool>)->Result<()> {
        let tx=self.0.unchecked_transaction()?;
        let changed = tx.execute(
            "INSERT OR REPLACE INTO settings SELECT ?1,?2 FROM files WHERE book=?3 AND stamp=?4 AND visible=1",
            params![format!("reading:{id}"), settings, id, stamp])?;
        ensure!(changed == 1, "Issue changed. Reopen the reader.");
        if let Some(done) = finished {
            tx.execute("UPDATE books SET finished=?2 WHERE id=?1 AND finished<>?2",params![id,done])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn issue_page(&self, id: i64, stamp: &str, index: usize) -> Result<Vec<u8>> {
        self.page_preview(id,stamp,index,false)
    }
    pub fn page_preview(&self,id:i64,stamp:&str,index:usize,thumbnail:bool)->Result<Vec<u8>> {
        let path: String = self.0.query_row(
            "SELECT path FROM files WHERE book=?1 AND stamp=?2 AND visible=1",
            params![id, stamp],
            |r| r.get(0),
        )?;
        let path = std::path::Path::new(&path);
        Self::verify(path, stamp)?;
        archive::page_image(path, index,thumbnail)
    }

    pub fn window_origin(&self, reader: bool) -> Option<(String, f32, f32)> {
        let key = if reader { "reader_origin" } else { "window_origin" };
        let raw: String = self.0.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).ok()?;
        serde_json::from_str(&raw).ok()
    }
    pub fn save_window_origin(&self, reader: bool, display: &str, x: f32, y: f32) -> Result<()> {
        let key = if reader { "reader_origin" } else { "window_origin" };
        self.0.execute("INSERT OR REPLACE INTO settings VALUES(?1,?2)",
            params![key, json!([display,x,y]).to_string()])?;
        Ok(())
    }
    pub fn window_size(&self) -> Option<(u32,u32,bool)> { self.placement("window_size") }
    pub fn reader_size(&self) -> Option<(u32,u32,bool)> { self.placement("reader_size") }
    fn placement(&self, key:&str) -> Option<(u32, u32, bool)> {
        let raw: String = self
            .0
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                [key],
                |r| r.get(0),
            )
            .ok()?;
        serde_json::from_str(&raw).ok()
    }
    pub fn save_window_size(&self, width: u32, height: u32, maximized: bool) -> Result<()> {
        self.save_placement("window_size", width,height,maximized)
    }
    pub fn save_reader_size(&self,width:u32,height:u32,maximized:bool)->Result<()> {
        self.save_placement("reader_size",width,height,maximized)
    }
    fn save_placement(&self,key:&str,width:u32,height:u32,maximized:bool)->Result<()> {
        ensure!(width > 0 && height > 0, "Empty window");
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES(?1,?2)",
            params![key,json!([width, height, maximized]).to_string()],
        )?;
        Ok(())
    }
    pub fn migration_dir() -> Result<std::path::PathBuf> {
        let root = catalog::data()?;
        ensure!(is_private_path(&root)?, "Invalid data directory");
        let dir = root.join("Migration");
        if !dir.exists() {
            std::fs::create_dir(&dir)?;
        }
        ensure!(
            is_private_path(&dir)? && dir.is_dir(),
            "Invalid migration folder"
        );
        Ok(dir)
    }
    pub fn open() -> Result<Self> {
        let root = std::env::current_exe()?
            .parent()
            .unwrap()
            .join("ReforgedData");
        std::fs::create_dir_all(&root)?;
        ensure!(is_private_path(&root)?, "Invalid data directory");
        for file in [
            "Sandbox.sqlite3",
            "Sandbox.sqlite3-wal",
            "Sandbox.sqlite3-shm",
            "Sandbox.sqlite3-journal",
        ] {
            let path = root.join(file);
            if path.symlink_metadata().is_ok() {
                ensure!(is_private_path(&path)?, "Refusing linked database");
            }
        }
        let path = root.join("Sandbox.sqlite3");
        let c = Connection::open(&path)?;
        let signature: i64 = c.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        ensure!(
            signature == 0x43525231
                || (signature == 0
                    && c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r
                        .get::<_, i64>(0))?
                        == 0),
            "Unrecognized database"
        );
        Self::init(c, "[]")
    }
    fn init(mut c: Connection, seed: &str) -> Result<Self> {
        c.busy_timeout(std::time::Duration::from_secs(2))?;
        c.execute_batch("PRAGMA journal_mode=WAL;PRAGMA foreign_keys=ON;")?;
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let v: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(v <= 12, "Newer schema");
        if v == 0 {
            tx.execute_batch("CREATE TABLE books(id INTEGER PRIMARY KEY,data TEXT NOT NULL,fav INTEGER DEFAULT 0,finished INTEGER DEFAULT 0);
   CREATE TABLE lists(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT COLLATE NOCASE NOT NULL,term TEXT NOT NULL,deleted INTEGER);
   CREATE UNIQUE INDEX active_names ON lists(name) WHERE deleted IS NULL;
   CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
   INSERT INTO lists(name,term) VALUES('Absolute titles','Absolute'),('2024 titles','2024');
   PRAGMA application_id=0x43525231; PRAGMA user_version=1;")?;
            for (i, row) in serde_json::from_str::<Vec<Value>>(seed)?.iter().enumerate() {
                tx.execute(
                    "INSERT INTO books(id,data) VALUES(?1,?2)",
                    params![i as i64 + 1, row.to_string()],
                )?;
            }
        }
        if v < 2 {
            tx.execute_batch("CREATE TABLE files(path TEXT PRIMARY KEY,book INTEGER UNIQUE REFERENCES books(id),stamp TEXT NOT NULL,cover BLOB NOT NULL,visible INTEGER NOT NULL);
            CREATE TABLE legacy(source_id TEXT PRIMARY KEY,book INTEGER REFERENCES books(id),xml TEXT NOT NULL);
            CREATE TABLE legacy_lists(id INTEGER PRIMARY KEY,xml TEXT NOT NULL);
            PRAGMA user_version=2;")?;
        }
        if v < 3 {
            tx.execute_batch("ALTER TABLE legacy ADD COLUMN fields TEXT NOT NULL DEFAULT '{}'; CREATE INDEX legacy_book ON legacy(book); PRAGMA user_version=3;")?;
        }
        if v < 4 {
            tx.execute_batch("CREATE TABLE metadata_edits(book INTEGER PRIMARY KEY REFERENCES books(id), stamp TEXT NOT NULL, fields TEXT NOT NULL); PRAGMA user_version=4;")?;
        }
        if v < 5 {
            tx.execute_batch(vine::SCHEMA)?;
        }
        if v < 6 {
            tx.execute_batch(
                "ALTER TABLE cv_attempt ADD COLUMN resource TEXT NOT NULL DEFAULT 'legacy';
        ALTER TABLE cv_attempt ADD COLUMN millis INTEGER NOT NULL DEFAULT 0;
        CREATE TABLE cover_hash(k TEXT PRIMARY KEY,bits INTEGER NOT NULL);
        PRAGMA user_version=6;",
            )?;
        }
        if v < 7 {
            tx.execute_batch("CREATE TABLE quarantine(book INTEGER PRIMARY KEY REFERENCES books(id), stamp TEXT NOT NULL); PRAGMA user_version=7;")?;
        }
        if v < 8 {
            publishers::install(&tx)?;
        }
        tx.execute_batch("CREATE TABLE IF NOT EXISTS removed_books(book INTEGER PRIMARY KEY REFERENCES books(id), stamp TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS book_bin(book INTEGER PRIMARY KEY REFERENCES books(id), path TEXT NOT NULL, stamp TEXT NOT NULL, expires INTEGER NOT NULL, disk INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS list_deadline(id INTEGER PRIMARY KEY REFERENCES lists(id) ON DELETE CASCADE, expires INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS smart_rules(list_id INTEGER PRIMARY KEY REFERENCES lists(id) ON DELETE CASCADE, definition TEXT NOT NULL);")?;
        if v < 9 {
            tx.execute("INSERT OR IGNORE INTO book_bin SELECT r.book,f.path,r.stamp,?1,0 FROM removed_books r JOIN files f ON f.book=r.book AND f.stamp=r.stamp",[now()+14*86400])?;
            tx.execute_batch("PRAGMA user_version=9;")?;
        }
        if v < 10 {
            tx.execute_batch("CREATE TABLE originals(id INTEGER PRIMARY KEY AUTOINCREMENT,book INTEGER UNIQUE REFERENCES books(id),path TEXT NOT NULL,stamp TEXT NOT NULL,new_stamp TEXT NOT NULL,expires INTEGER NOT NULL,pending INTEGER NOT NULL);
            PRAGMA user_version=10;")?;
        }
        if v < 11 {
            tx.execute_batch("CREATE TABLE kept_cbr(path TEXT PRIMARY KEY,stamp TEXT NOT NULL,book INTEGER REFERENCES books(id)); PRAGMA user_version=11;")?;
        }
        if v < 12 {
            tx.execute_batch("CREATE TABLE review_log(
                demo INTEGER NOT NULL, run INTEGER NOT NULL, at INTEGER NOT NULL,
                book INTEGER NOT NULL, stamp TEXT NOT NULL, outcome TEXT NOT NULL,
                caption TEXT NOT NULL, detail TEXT NOT NULL, PRIMARY KEY(demo,run,book));
                PRAGMA user_version=12;")?;
        }
        tx.execute_batch("CREATE TABLE IF NOT EXISTS virtual_tags(
            id INTEGER PRIMARY KEY,name TEXT NOT NULL UNIQUE COLLATE NOCASE,
            caption TEXT NOT NULL,enabled INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS custom_fields(
            book INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
            stamp TEXT NOT NULL, fields TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS archive_identity(
            book INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
            stamp TEXT NOT NULL, digest BLOB NOT NULL)")?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS metadata_queue(
            ticket INTEGER PRIMARY KEY AUTOINCREMENT,
            book INTEGER UNIQUE NOT NULL REFERENCES books(id) ON DELETE CASCADE,
            stamp TEXT NOT NULL, due INTEGER NOT NULL, error TEXT);
            CREATE INDEX IF NOT EXISTS metadata_due ON metadata_queue(error,due);")?;
        tx.commit()?;
        Ok(Self(c))
    }
    pub fn call(&self, op: &str, a: &[String]) -> Result<Value> {
        self.at(op, a, now())
    }
    fn at(&self, op: &str, a: &[String], time: i64) -> Result<Value> {
        let db = &self.0;
        let arg = |i: usize| -> Result<&str> {
            let s = a.get(i).map(|v| v.trim()).unwrap_or("");
            ensure!(
                !s.is_empty() && s.len() <= 240,
                "Expected nonempty argument {}",
                i + 1
            );
            Ok(s)
        };
        let id = || -> Result<i64> { Ok(arg(0)?.parse()?) };
        let ok = |n: usize| -> Result<Value> {
            ensure!(n == 1, "No matching record, already changed or expired");
            Ok(json!({"changed":n}))
        };
        match op {
            s if s.starts_with("cv-") => self.vine(s, a),
            "library-scan" => self.scan_library(std::path::Path::new(arg(0)?), &|_, _, _| {}),
            "scan" => self.scan(a.first().map(std::path::Path::new), &|_, _, _| {}),
            "ce-preview" => self.migrate(&migration::staged()?, None),
            "ce-import" => self.migrate(&migration::staged()?, Some(arg(0)?)),
            "organize" => {
                let [f, n] = self.templates()?;
                let books = self.call("books", &[])?;
                Ok(json!(organize::plan(
                    books.as_array().unwrap(),
                    a.first().unwrap_or(&f),
                    a.get(1).unwrap_or(&n)
                )))
            }
            "metadata" => {
                let book = id()?;
                ensure!(
                    (2..=3).contains(&a.len()) && a[1].len() <= 65536,
                    "Expected ID and JSON object up to 64 KiB"
                );
                let patch: Value = serde_json::from_str(&a[1])?;
                archive::validate_metadata(&patch)?;
                let tx = db.unchecked_transaction()?;
                if let Some(raw) = a.get(2) {
                    ensure!(raw.len() <= 65536, "Custom fields exceed 64 KiB");
                    let rows: Vec<(String,String)> = serde_json::from_str(raw)?;
                    let mut custom = serde_json::Map::new();
                    let mut names = std::collections::HashSet::new();
                    for (key, value) in &rows {
                        let (key, value) = (key.trim(), value.trim());
                        if key.is_empty() && value.is_empty() {continue;}
                        ensure!(!key.is_empty() && key.chars().count()<=64 && !key.contains('=') && !key.chars().any(char::is_control), "Enter a field name up to 64 characters without =");
                        ensure!(!value.is_empty() && value.chars().count()<=256 && !value.chars().any(char::is_control), "Enter a value up to 256 characters for {key}");
                        ensure!(names.insert(key.to_lowercase()), "Duplicate custom field: {key}");
                        custom.insert(key.into(), json!(value));
                    }
                    ensure!(custom.len()<=32, "Use up to 32 custom fields per issue");
                    let (stamp, old): (String,String) = tx.query_row(
                        "SELECT f.stamp,coalesce(e.fields,'{}') FROM files f LEFT JOIN metadata_edits e ON e.book=f.book AND e.stamp=f.stamp WHERE f.visible=1 AND f.book=?1",
                        [book], |r|Ok((r.get(0)?,r.get(1)?)))?;
                    if custom.is_empty() {
                        tx.execute("DELETE FROM custom_fields WHERE book=?1",[book])?;
                    } else {
                        tx.execute("INSERT OR REPLACE INTO custom_fields(book,stamp,fields) VALUES(?1,?2,?3)",
                            params![book,stamp,Value::Object(custom).to_string()])?;
                    }
                    // Personal annotations alone must never queue an archive rewrite.
                    if patch == serde_json::from_str::<Value>(&old)? {
                        tx.commit()?;
                        return Ok(json!({"ok":true,"queued":false}));
                    }
                }
                let unchanged: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM metadata_edits e JOIN files f ON e.book=f.book AND e.stamp=f.stamp WHERE f.visible=1 AND e.book=?1 AND e.fields=?2)",
                    params![book, patch.to_string()], |r| r.get(0))?;
                let mut result = ok(tx.execute("INSERT INTO metadata_edits(book,stamp,fields) SELECT book,stamp,?2 FROM files WHERE visible=1 AND book=?1 ON CONFLICT(book) DO UPDATE SET fields=excluded.fields,stamp=excluded.stamp",params![book,patch.to_string()])?)?;
                result["queued"] = json!(if unchanged {
                    false
                } else if patch == json!({}) && !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM cv_links l JOIN files f ON l.book=f.book AND l.stamp=f.stamp WHERE l.book=?1)",[book],|r|r.get::<_,bool>(0))? {
                    tx.execute("DELETE FROM metadata_queue WHERE book=?1",[book])?;
                    false
                } else {
                    Self::queue_metadata(&tx, book)?
                });
                tx.commit()?;
                Ok(result)
            }
            "publisher-names" => Ok(json!(self.publisher_names()?)),
            "publishers" => Ok(json!(self.rules()?)),
            "publisher-preview" | "publisher-apply" | "publisher-save" => {
                let rules = serde_json::from_str(
                    a.first()
                        .ok_or_else(|| anyhow::anyhow!("Expected publisher rules"))?,
                )?;
                if op == "publisher-preview" {
                    Ok(json!(self.publisher_preview(&rules)?))
                } else {
                    self.apply_rules(&rules, op == "publisher-save")
                }
            }
            "folder" => Ok(json!(self.folder()?)),
            "conversion-space" => {
                let s=self.conversion_space(&a.iter().map(|v|v.parse()).collect::<std::result::Result<Vec<i64>,_>>()?)?;
                Ok(json!({"source":s.source,"output":s.output,"peak_delete":s.peak_delete,"available":s.available,"skipped":s.skipped}))
            }
            "convert-in-place" => self.convert_in_place(&a.iter().map(|s|s.parse()).collect::<std::result::Result<Vec<i64>,_>>()?,&|_,_,_|{}),
            "convert" | "repack" => self.export_mode(
                &a.iter()
                    .map(|s| s.parse())
                    .collect::<std::result::Result<Vec<i64>, _>>()?,
                6,
                &|_, _, _| {},
                op == "convert",
            ),
            "batch" => {
                let workers = arg(0)?.parse()?;
                ensure!((1..=6).contains(&workers), "1-6 workers");
                self.export(&[], workers, &|_, _, _| {})
            }
            "books" | "publisher-books" => {
                let tags=self.virtual_tags()?;
                let mut released = released_issues(db)?;
                let mut stmt = db.prepare("SELECT id,data,fav,finished,(SELECT fields FROM legacy WHERE book=books.id ORDER BY rowid DESC LIMIT 1),(SELECT e.fields FROM metadata_edits e JOIN files f ON e.book=f.book AND e.stamp=f.stamp WHERE e.book=books.id),(SELECT json_object('volume',l.volume,'issue',l.issue,'fields',json(l.fields)) FROM cv_links l JOIN files f ON l.book=f.book AND l.stamp=f.stamp WHERE l.book=books.id) , (SELECT path FROM files WHERE book=books.id LIMIT 1), (SELECT stamp FROM files WHERE book=books.id LIMIT 1),
                (SELECT j.state FROM cv_jobs j JOIN files f ON f.book=j.book AND j.stamp=f.stamp WHERE j.book=books.id AND j.profile='live'), (SELECT value FROM settings WHERE key='reading:'||books.id),
                (SELECT c.fields FROM custom_fields c JOIN files f ON f.book=c.book AND f.stamp=c.stamp WHERE c.book=books.id)
                FROM books WHERE id IN (SELECT book FROM files WHERE visible=1 OR (visible=2 AND ?1)) OR NOT EXISTS(SELECT 1 FROM settings WHERE key='scan_folder') ORDER BY id")?;
                let mut rows = stmt.query([op == "publisher-books"])?;
                let mut items = vec![];
                while let Some(r) = rows.next()? {
                    let mut b: Value = serde_json::from_str(&r.get::<_, String>(1)?)?;
                    if let Some(fields) = r.get::<_, Option<String>>(4)? {
                        let fields: Value = serde_json::from_str(&fields)?;
                        if let Some(map) = fields.as_object() {
                            for (k, v) in map {
                                if b[k].is_null() || b[k] == "" || b[k] == "?" {
                                    b[k] = v.clone();
                                }
                            }
                        }
                        b["ce"] = fields;
                    }
                    if let Some(link) = r.get::<_, Option<String>>(6)? {
                        let cv: Value = serde_json::from_str(&link)?;
                        for (tag, key) in archive::EDITABLE {
                            if let Some(v) = cv["fields"].get(*tag) {
                                b[*key] = v.clone()
                            }
                        }
                        b["comicvine"] = cv;
                    }
                    if let Some(edits) = r.get::<_, Option<String>>(5)? {
                        let fields: Value = serde_json::from_str(&edits)?;
                        for (tag, key) in archive::EDITABLE {
                            if let Some(v) = fields.get(*tag) {
                                b[*key] = v.clone();
                            }
                        }
                        b["overrides"] = fields;
                    }
                    let id = r.get::<_, i64>(0)?;
                    b["id"] = json!(id);
                    if let Some(custom) = r.get::<_, Option<String>>(11)? {
                        b["custom"] = serde_json::from_str(&custom)?;
                    }
                    if let Some(date) = released.remove(&id) {
                        b["store_date"] = date.into();
                    }
                    b["path"] = json!(r.get::<_, Option<String>>(7)?);
                    b["stamp"] = json!(r.get::<_, Option<String>>(8)?);
                    b["matching_status"] = json!(match r.get::<_, Option<String>>(9)?.as_deref() {
                        Some("waiting") => "Saved for Later",
                        Some("review") => "Needs Review",
                        Some("pending") => "Pending",
                        Some("matched") => "Matched",
                        _ if b["comicvine"]["issue"].is_number() => "Matched",
                        _ => "New",
                    });
                    b["organized"] = json!(b["organized"]==true);
                    b["favorite"] = json!(r.get::<_, bool>(2)?);
                    b["read"] = json!(r.get::<_, bool>(3)?);
                    if let Some(raw)=r.get::<_,Option<String>>(10)? {
                        if let Ok(place)=serde_json::from_str::<Value>(&raw) {
                            b["progress"]=place["page"].clone();
                        }
                    }
                    tags.apply(&mut b);
                    if matches(&b, a.first().map(String::as_str).unwrap_or("")) {
                        items.push(b)
                    }
                }
                Ok(json!(items))
            }
            "lists" | "bin" => {
                let mut stmt=db.prepare("SELECT l.id,name,term,deleted,definition,coalesce(d.expires,deleted+?3) FROM lists l LEFT JOIN smart_rules ON list_id=l.id LEFT JOIN list_deadline d ON d.id=l.id WHERE (deleted IS NULL AND ?1=0) OR (?1=1 AND deleted IS NOT NULL AND coalesce(d.expires,deleted+?3)>?2) ORDER BY l.id")?;
                let items=stmt.query_map(params![op=="bin",time,LEGACY_TTL],|r|{
     let d=r.get::<_,Option<i64>>(3)?;
     Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"term":r.get::<_,String>(2)?,"definition":r.get::<_,Option<String>>(4)?,"deleted":d,"expires":r.get::<_,Option<i64>>(5)?}))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(json!(items))
            }
            "smart-create" => {
                let query: smart::Query = serde_json::from_str(
                    a.get(1)
                        .ok_or_else(|| anyhow::anyhow!("Expected query JSON"))?,
                )?;
                Ok(json!({"id":self.save_rules(None,arg(0)?,&query)?}))
            }
            "smart-results" => {
                let list_id = id()?;
                let lists = self.call("lists", &[])?;
                let list = lists
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|l| l["id"] == list_id)
                    .ok_or_else(|| anyhow::anyhow!("Unknown list"))?;
                let q = smart::Query::from_list(list)?;
                let mut books = self.call("books", &[])?;
                if q.depends_on_deck() {smart::update_on_deck(books.as_array_mut().unwrap());}
                Ok(json!(
                    books
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|b| q.test(b))
                        .map(|b| &b["id"])
                        .collect::<Vec<_>>()
                ))
            }
            "create" => {
                db.execute(
                    "INSERT INTO lists(name,term) VALUES(?1,?2)",
                    [arg(0)?, arg(1)?],
                )?;
                Ok(json!({"id":db.last_insert_rowid()}))
            }
            "edit" => {
                let tx = db.unchecked_transaction()?;
                let result = ok(tx.execute(
                    "UPDATE lists SET name=?2,term=?3 WHERE id=?1 AND deleted IS NULL",
                    params![id()?, arg(1)?, arg(2)?],
                )?)?;
                tx.execute("DELETE FROM smart_rules WHERE list_id=?1", [id()?])?;
                tx.commit()?;
                Ok(result)
            }
            "trash" => {
                let tx=db.unchecked_transaction()?;
                let result=ok(tx.execute("UPDATE lists SET deleted=?2 WHERE id=?1 AND deleted IS NULL", params![id()?,time])?)?;
                tx.execute("INSERT OR REPLACE INTO list_deadline VALUES(?1,?2)",params![id()?,time+self.retention()*86400])?;
                tx.commit()?;
                Ok(result)
            },
            "restore" => ok(db.execute(
                "UPDATE lists SET deleted=NULL,name=coalesce(?3,name) WHERE id=?1 AND deleted IS NOT NULL AND coalesce((SELECT expires FROM list_deadline WHERE id=?1),deleted+?4)>?2",
                params![
                    id()?,
                    time,
                    if a.len() > 1 { Some(arg(1)?) } else { None }, LEGACY_TTL
                ],
            )?),
            "favorite" | "read" => {
                let field = if op == "favorite" { "fav" } else { "finished" };
                if op=="read" && !arg(1)?.parse::<bool>()? {
                    db.execute("UPDATE settings SET value=json_set(value,'$.page',0) WHERE key=?1",[format!("reading:{}",id()?)])?;
                }
                ok(db.execute(
                    &format!("UPDATE books SET {field}=?2 WHERE id=?1"),
                    params![id()?, arg(1)?.parse::<bool>()?],
                )?)
            }
            "transfer" => {
                if !a.is_empty() {
                    let method = arg(0)?;
                    ensure!(
                        matches!(method, "auto" | "direct" | "local" | "pipeline"),
                        "Expected auto, direct, local or pipeline"
                    );
                    db.execute(
                        "INSERT OR REPLACE INTO settings VALUES('transfer',?1)",
                        [method],
                    )?;
                }
                Ok(json!(db.query_row(
                    "SELECT coalesce((SELECT value FROM settings WHERE key='transfer'),'auto')",
                    [],
                    |r| r.get::<_, String>(0)
                )?))
            }
            "appearance" => {
                if let Some(raw) = a.first() {
                    let v: Value = serde_json::from_str(raw)?;
                    ensure!(
                        v["name"].as_str().is_some_and(|s| s.len() < 40)
                            && v["follow"].is_boolean()
                            && v["custom"].as_u64().is_some_and(|n| n <= 0xffffff),
                        "Invalid appearance"
                    );
                    db.execute(
                        "INSERT OR REPLACE INTO settings VALUES('appearance',?1)",
                        [raw],
                    )?;
                }
                let s: String = db.query_row(
                    "SELECT coalesce((SELECT value FROM settings WHERE key='appearance'),'{}')",
                    [],
                    |r| r.get(0),
                )?;
                Ok(serde_json::from_str(&s)?)
            }
            "theme" => {
                if !a.is_empty() {
                    ensure!(
                        matches!(arg(0)?, "light" | "dark" | "system" | "hybrid"),
                        "Expected light, dark, system or hybrid"
                    );
                    db.execute(
                        "INSERT OR REPLACE INTO settings VALUES('theme',?1)",
                        [arg(0)?],
                    )?;
                }
                Ok(json!(db.query_row(
                    "SELECT coalesce((SELECT value FROM settings WHERE key='theme'),'light')",
                    [],
                    |r| r.get::<_, String>(0)
                )?))
            }
            "check" => {
                Ok(json!(db.query_row("PRAGMA quick_check", [], |r| {
                    r.get::<_, String>(0)
                })?))
            }
            _ => bail!(
                "Commands: cv-status live|demo, cv-scrape PROFILE ID..., cv-pause live, cv-resume PROFILE, cv-previous PROFILE ID, cv-search PROFILE ID SERIES, cv-use PROFILE ID INDEX [series], cv-clear PROFILE ID, organize [FOLDER_PATTERN NAME_PATTERN], ce-preview, ce-import TOKEN, scan [FOLDER], library-scan FOLDER, folder, metadata ID JSON, convert [ID...], repack [ID...], batch WORKERS, books [query], lists, smart-create NAME JSON, smart-results ID, bin, create NAME QUERY, edit ID NAME QUERY, trash ID, restore ID [NAME], favorite ID BOOL, read ID BOOL, transfer [auto|direct|local|pipeline], theme [dark|light|system|hybrid], check"
            ),
        }
    }
}
pub struct Search {
    terms: Vec<SearchTerm>,
    series_name: String,
}

struct SearchTerm {
    exclude: bool,
    issue: bool,
    phrase: bool,
    word: String,
}

// First matching field wins per term. Keep descriptions and filenames searchable
// without letting a repeated reference outrank a title or creator credit.
const SEARCH_FIELDS: &[(&str, u32)] = &[
    ("series", 80), ("title", 65), ("pub", 55), ("characters", 50),
    ("writer", 45), ("penciller", 45), ("inker", 45), ("cover_artist", 45),
    ("colorist", 45), ("letterer", 45), ("editor", 45), ("issue", 40),
    ("story_arc", 35), ("teams", 35), ("locations", 35), ("genre", 35),
    ("imprint", 35), ("vol", 30), ("year", 30), ("tags", 30),
    ("summary", 15), ("description", 15), ("series_description", 15), ("file", 10),
];


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Series, Title, Publisher, Creator, Character, Team, Arc, Description, Tag, Number, Other, File,
}
impl Category {
    pub const ALL: [Self; 12] = [Self::Series, Self::Title, Self::Publisher, Self::Creator,
        Self::Character, Self::Team, Self::Arc, Self::Description, Self::Tag, Self::Number, Self::Other, Self::File];
    pub fn label(self) -> &'static str {
        use Category::*;
        match self {
            Series=>"Series", Title=>"Issue Title", Publisher=>"Publisher", Creator=>"Creators",
            Character=>"Characters", Team=>"Teams", Arc=>"Story Arc", Description=>"Description",
            Tag=>"Tags", Number=>"Issue Number", Other=>"Other Metadata", File=>"Filename",
        }
    }
    fn field(key: &str) -> Self {
        use Category::*;
        match key {
            "series"=>Series, "title"=>Title, "pub"=>Publisher, "characters"=>Character,
            "writer"|"penciller"|"inker"|"cover_artist"|"colorist"|"letterer"|"editor"=>Creator,
            "teams"=>Team, "story_arc"=>Arc, "summary"|"description"|"series_description"=>Description,
            "tags"=>Tag, "issue"=>Number, "file"=>File, _=>Other,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct MatchInfo {
    groups: u16,
    pub exact_series: bool,
    pub primary: Option<Category>,
}
impl MatchInfo {
    fn add(&mut self, category: Category, weight: u32, best: &mut u32) {
        self.groups |= 1 << category as usize;
        if weight > *best {
            *best = weight;
            self.primary = Some(category);
        }
    }
    pub fn has(self, category: Category) -> bool {
        self.groups & (1 << category as usize) != 0
    }
    pub fn count(self) -> u32 { self.groups.count_ones() }
}

impl SearchTerm {
    fn position(&self, field: &str) -> Option<usize> {
        if !self.phrase { return field.find(&self.word); }
        field.match_indices(&self.word).find_map(|(i, _)| {
            (!field[..i].ends_with(char::is_alphanumeric)
                && !field[i + self.word.len()..].starts_with(char::is_alphanumeric)).then_some(i)
        })
    }
}

impl Search {
    pub fn new(query: &str) -> Self {
        let mut terms = Vec::new();
        let mut quoted = false;
        let mut phrase = false;
        let mut token = String::new();
        for c in query.trim().to_lowercase().chars().chain(['\0']) {
            if matches!(c, '"' | '“' | '”') {
                quoted = !quoted;
                phrase = true;
            } else if c == '\0' || (!quoted && c.is_whitespace()) {
                let exclude = token.starts_with('-');
                let word = token.strip_prefix(['-', '+']).unwrap_or(&token);
                let issue = !phrase && word.starts_with('#');
                let word = if issue { &word[1..] } else { word };
                if !word.is_empty() {
                    terms.push(SearchTerm { exclude, issue, phrase, word: word.to_owned() });
                }
                phrase = false;
                token.clear();
            } else {
                token.push(c);
            }
        }
        let series_name = terms.iter().filter(|t| !t.issue && !t.exclude)
            .map(|t| t.word.as_str()).collect::<Vec<_>>().join(" ");
        Self { terms, series_name }
    }

    pub fn test(&self, b: &Value) -> bool {
        self.relevance(b).is_some()
    }

    pub fn relevance(&self, b: &Value) -> Option<u32> {
        self.evaluate(b, false).map(|v| v.0)
    }

    pub fn explain(&self, b: &Value) -> Option<(u32, MatchInfo)> {
        self.evaluate(b, true)
    }

    fn evaluate(&self, b: &Value, explain: bool) -> Option<(u32, MatchInfo)> {
        let mut info = MatchInfo::default();
        let mut best = 0;
        let mut score = 0;
        let mut folded = String::new();
        for term in &self.terms {
            if term.issue {
                let value = &b["issue"];
                let n = value.as_str().map(std::borrow::Cow::Borrowed)
                    .unwrap_or_else(|| std::borrow::Cow::Owned(value.to_string()));
                let hit = !value.is_null() && match (n.parse::<u64>(), term.word.parse::<u64>()) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => n.eq_ignore_ascii_case(&term.word),
                };
                if hit == term.exclude { return None; }
                if hit { info.add(Category::Number, 40, &mut best); }
                continue;
            }
            let mut hit = None;
            for &(key, weight) in SEARCH_FIELDS {
                // Filenames commonly repeat series names. Only credit them as a fallback.
                if key == "file" && hit.is_some() { break; }
                let value = &b[key];
                folded.clear();
                match value {
                    Value::String(raw) if raw.is_ascii() => {
                        folded.push_str(raw);
                        folded.make_ascii_lowercase();
                    }
                    Value::String(raw) => folded = raw.to_lowercase(),
                    Value::Number(n) => {
                        use std::fmt::Write;
                        let _ = write!(folded, "{n}");
                    }
                    _ => continue,
                }
                if term.position(&folded).is_some() {
                    if term.exclude { return None; }
                    hit.get_or_insert(weight);
                    if !explain { break; }
                    info.add(Category::field(key), weight, &mut best);
                }
            }
            if hit.is_some() == term.exclude { return None; }
            score += hit.unwrap_or(0);
        }
        if !self.series_name.is_empty() && b["series"].as_str().is_some_and(|s|
            s.eq_ignore_ascii_case(&self.series_name) || (!s.is_ascii() && s.to_lowercase() == self.series_name))
        {
            info.exact_series = true;
            score += 100;
        }
        Some((score, info))
    }

    // Build excerpts only for visible cards. Folded byte positions can differ from the original.
    pub fn excerpt(&self, b: &Value, before: usize) -> Option<(String, std::ops::Range<usize>)> {
        for key in ["summary", "description", "series_description"] {
            let Some(raw) = b[key].as_str() else { continue };
            let folded = raw.to_lowercase();
            for term in self.terms.iter().filter(|t| !t.exclude && !t.issue) {
                let Some(pos) = term.position(&folded) else { continue };
                let start = folded[..pos].chars().count();
                let end = start + term.word.chars().count();
                let mut text = String::new();
                if start > before { text.push('…'); }
                let mut offset = 0;
                let mut highlight = 0..0;
                for c in raw.chars() {
                    let next = offset + c.to_lowercase().count();
                    if offset >= end + 55 { text.push('…'); break; }
                    if next > start.saturating_sub(before) {
                        if offset <= start && start < next { highlight.start = text.len(); }
                        text.push(if c.is_whitespace() { ' ' } else { c });
                        if offset < end && end <= next { highlight.end = text.len(); }
                    }
                    offset = next;
                }
                return Some((text, highlight));
            }
        }
        None
    }
}

pub fn matches(b: &Value, q: &str) -> bool {
    Search::new(q).test(b)
}

#[test]
fn explains_overlapping_fields_without_changing_ranking() {
    let b = serde_json::json!({"series":"Nova","characters":"Nova","writer":"Nova","inker":"Nova",
        "file":"Nova.cbz","summary":"İstanbul — NOVA flies.","issue":"05"});
    let q = Search::new("nova -#7");
    let (score,info) = q.explain(&b).unwrap();
    assert_eq!(Some(score), q.relevance(&b));
    assert_eq!(score,180);
    assert!(info.exact_series && info.has(Category::Creator) && info.has(Category::Character));
    assert_eq!(info.count(),4);
    let (text,range) = q.excerpt(&b,3).unwrap();
    assert_eq!(&text[range],"NOVA");
    assert!(Search::new("nova -#5").explain(&b).is_none());
    assert_eq!(Search::new("#5").explain(&b).unwrap().1.primary,Some(Category::Number));
}

#[test]
fn search_phrases_and_issue_operators() {
    let book = serde_json::json!({"series":"Series 021","issue":"022","title":"Chapter 22"});
    for q in [r#""Series 021""#, "“series 021”", "Series 21 -#21", "Series 021 -#21", "Series 21 +22"] {
        assert!(matches(&book,q), "{q}");
    }
    for q in ["Series 21 -#22", "Series 021 +#21", "Series 0210", r#""Series 02Z""#] {
        assert!(!matches(&book,q), "{q}");
    }
    let other = serde_json::json!({"series":"Series 058","writer":"Writer 21","issue":22});
    for q in ["Series 21 -#21", "Series 21 +#22", "Series 21 +22"] {
        assert!(matches(&other,q), "{q}");
    }
    assert!(matches(&serde_json::json!({"series":"The District 009","issue":3}), "The District 9 +#3"));
    assert!(matches(&serde_json::json!({"series":"The District 019","writer":"Writer 9","issue":3}), "The District 9 +#3"));
    assert!(matches(&book, "+#22"));
    assert!(matches(&serde_json::json!({"issue":2, "title":"Team 22"}), "+22"));
    assert!(!matches(&serde_json::json!({"issue":2, "title":"Team 22"}), "+#22"));
    assert!(matches(&serde_json::json!({"series":"Series 210","issue":22}), "Series 21 +22"));
    assert!(!matches(&serde_json::json!({"series":"Series 021","issue":21}), "Series 21 -#21"));
}
#[test]
fn broad_search_ranks_titles_and_keeps_metadata_matches() {
    use serde_json::json;
    let search = Search::new("Marvel");
    let ranked = [json!({"series":"Marvel"}), json!({"series":"Ms. Marvel"}),
        json!({"title":"Captain Marvel"}), json!({"pub":"Marvel Comics"}),
        json!({"characters":"Captain Marvel"}), json!({"summary":"Published by Marvel."})];
    let scores = ranked.map(|b| search.relevance(&b).unwrap());
    assert!(scores.windows(2).all(|w| w[0] > w[1]));
    let credit = json!({"writer":"Frank Miller"});
    let mention = json!({"series_description":"A story by Frank Miller."});
    let names = Search::new("Frank Miller");
    assert!(names.relevance(&credit).unwrap() > names.relevance(&mention).unwrap());
    assert!(names.test(&json!({"summary":"Frank meets a miller."})));
    assert!(!matches(&json!({"summary":"Frank meets a miller."}), r#""Frank Miller""#));
    assert!(!matches(&mention,"Frank -Miller"));
    for series in ["Series 021","Series 121","Series 210"] {
        let book = json!({"series":series,"issue":121});
        assert!(matches(&book, "Series 21"));
        assert!(!matches(&book, "Series 21 #21"));
        assert_eq!(matches(&book, r#""Series 021""#),series == "Series 021");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SEED: &str = r#"[{"series":"Test Series","vol":"2024","year":"2025"}]"#;
    #[test]
    fn recovery() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "reforged-test-{}-{}.sqlite",
            std::process::id(),
            now()
        ));
        ensure!(!path.exists(), "test path already taken");
        let open = || Store::init(Connection::open(&path)?, SEED);
        let db = open()?;
        let id = &["1".to_string()];
        db.at("trash", id, 100)?;
        db.call("edit", &["2".into(), "Other".into(), "Series".into()])?;
        db.call("favorite", &["1".into(), "true".into()])?;
        drop(db);
        let db = open()?;
        assert_eq!(
            db.call("books", &["TEST 2024".into()])?[0]["favorite"],
            true
        );
        db.call("create", &["Absolute titles".into(), "Test".into()])?;
        assert!(db.at("restore", id, 100 + 13 * 86400).is_err());
        db.at(
            "restore",
            &["1".into(), "Recovered".into()],
            100 + 13 * 86400,
        )?;
        assert_eq!(db.call("lists", &[])?[0]["term"], "Absolute");
        assert_eq!(db.call("lists", &[])?[1]["name"], "Other");
        db.at("trash", id, 200)?;
        assert!(db.at("restore", id, 200 + 14 * 86400).is_err());
        assert_eq!(db.at("bin", &[], 200 + 14 * 86400)?, json!([]));
        drop(db);
        std::fs::remove_file(path)?;
        Ok(())
    }
}

impl Store {
    #[doc(hidden)]
    pub fn fixture() -> Self {
        Self::init(Connection::open_in_memory().unwrap(),r#"[{"series":"Demo","file":"Demo 001.cbz","issue":1,"pub":"Example","folder":"Demo (2024)","vol":"2024","year":"2025","pages":"24","mb":4}]"#).unwrap()
    }
}

#[test]
fn releases_use_the_matched_store_date_and_ignore_stale_or_future_data() -> Result<()> {
    let store = Store::fixture();
    store.0.execute_batch("INSERT INTO files VALUES('example.cbz',1,'v1',x'',1);
        INSERT INTO cv_links VALUES(1,'v1',8,99,'{}');")?;
    let save = |date: &str| store.0.execute(
        "INSERT OR REPLACE INTO cv_jobs VALUES('live',1,'v1','','matched',?1)",
        [json!({"chosen":1,"rows":[{"issue":{"id":9,"store_date":"2000-01-01"}},
             {"issue":{"id":99,"cover_date":"2025-02-01","store_date":date}}]}).to_string()]);
    save("2024-12-18")?;
    assert_eq!(store.call("books",&[])?[0]["store_date"], "2024-12-18");
    for bad in ["9999-01-01","2024-02-31","unknown"] {
        save(bad)?;
        assert!(released_issues(&store.0)?.is_empty());
    }
    store.0.execute("DELETE FROM cv_jobs",[])?;
    assert!(released_issues(&store.0)?.is_empty());
    store.0.execute("INSERT INTO cv_cache VALUES('live|issue/4000-99|',1,?1)",
        [json!({"results":{"id":99,"store_date":"2024-12-18"}}).to_string()])?;
    assert_eq!(released_issues(&store.0)?[&1], "2024-12-18");
    store.0.execute("UPDATE files SET stamp='v2'",[])?;
    assert!(released_issues(&store.0)?.is_empty());
    Ok(())
}

#[test]
fn custom_field_rules_and_isolation() -> Result<()> {
    let db = Store::fixture();
    db.0.execute_batch("INSERT INTO files VALUES('example.cbz',1,'v1',x'',1)")?;
    let save = |rows: Value| db.call("metadata", &["1".into(), "{}".into(), rows.to_string()]);
    let fields = json!([["Box","12"],["Source","A:B = C"]]);
    assert_eq!(save(fields)?["queued"], false);
    assert!(save(json!([["BOX","10"],["Box","11"]])).is_err());
    assert!(save(json!([["","empty"]])).is_err());
    assert!(save(json!([["bad=name","empty"]])).is_err());
    let books = db.call("books",&[])?;
    assert_eq!(books[0]["custom"]["Box"],"12");
    assert_eq!(db.0.query_row("SELECT count(*) FROM metadata_queue",[],|r|r.get::<_,i64>(0))?,0);
    let q=smart::Query{rules:vec![smart::Rule{field:"Custom Fields".into(),op:"Has value".into(),value:"Source = A:B = C".into()}],..Default::default()};
    let id = db.save_rules(None,"Custom",&q)?.to_string();
    let hits=||db.call("smart-results",std::slice::from_ref(&id));
    assert_eq!(hits()?,json!([1]));
    db.0.execute("UPDATE files SET stamp='other'",[])?;
    assert_eq!(hits()?,json!([]));
    db.0.execute("UPDATE files SET stamp='v1'",[])?;
    save(json!([]))?;
    assert_eq!(hits()?,json!([]));
    Ok(())
}
