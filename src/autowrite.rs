use super::*;
use std::path::Path;

fn enabled(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT coalesce((SELECT value='yes' FROM settings WHERE key='auto_metadata'),1)",
        [],
        |r| r.get(0),
    )?)
}

impl Store {
    pub fn auto_metadata(&self) -> bool {
        enabled(&self.0).unwrap_or(false)
    }

    pub fn set_auto_metadata(&self, on: bool) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES('auto_metadata',?1)",
            [if on { "yes" } else { "no" }],
        )?;
        if !on {
            tx.execute("DELETE FROM metadata_queue", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    // Record intent in the same transaction as the catalogue change. A new
    // ticket supersedes a staged write even if the archive stamp is unchanged.
    pub(crate) fn queue_metadata(db: &Connection, id: i64) -> Result<bool> {
        if !enabled(db)? {
            return Ok(false);
        }
        use rusqlite::OptionalExtension;
        let candidate = db
            .query_row(
                "SELECT f.path,f.stamp,s.value FROM files f
            JOIN books b ON b.id=f.book JOIN settings s ON s.key='scan_folder'
            WHERE f.book=?1 AND f.visible=1 AND json_extract(b.data,'$.format')='CBZ'",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((path, stamp, root)) = candidate else {
            return Ok(false);
        };
        if root.is_empty() || !Path::new(&path).starts_with(&root) {
            return Ok(false);
        }
        db.execute(
            "INSERT OR REPLACE INTO metadata_queue(book,stamp,due) VALUES(?1,?2,?3)",
            params![id, stamp, now() + 3],
        )?;
        Ok(true)
    }

    pub fn metadata_due(&self) -> bool {
        self.0
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM metadata_queue WHERE error IS NULL AND due<=?1)",
                [now()],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false)
            && self.auto_metadata()
    }

    pub fn metadata_failures(&self) -> i64 {
        self.0
            .query_row(
                "SELECT count(*) FROM metadata_queue WHERE error IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    pub fn retry_metadata(&self) -> Result<()> {
        self.0.execute(
            "UPDATE metadata_queue SET error=NULL,due=0 WHERE error IS NOT NULL",
            [],
        )?;
        Ok(())
    }

    pub(crate) fn verify_ticket(&self, ticket: i64) -> Result<()> {
        ensure!(
            self.auto_metadata()
                && self.0.query_row(
                    "SELECT EXISTS(SELECT 1 FROM metadata_queue WHERE ticket=?1 AND error IS NULL)",
                    [ticket],
                    |r| r.get::<_, bool>(0)
                )?,
            "Metadata changed or write cancelled"
        );
        Ok(())
    }

    pub fn flush_metadata(&self, report: &dyn Fn(usize, usize, &str)) -> Result<Value> {
        let mut errors = vec![];
        let mut updates = vec![];
        let tickets = self.0.prepare("SELECT ticket FROM metadata_queue WHERE error IS NULL AND due<=?1 ORDER BY due,ticket LIMIT 20")?
            .query_map([now()],|r|r.get::<_,i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for (i, t) in tickets.iter().copied().enumerate() {
            if !self.auto_metadata() {
                break;
            }
            // Only read the requested book. Never hold a SQLite cursor while copying files.
            use rusqlite::OptionalExtension;
            let raw = self.0.query_row("SELECT json_object('id',q.book,'stamp',q.stamp,'path',f.path,
                'file',json_extract(b.data,'$.file'),'format',json_extract(b.data,'$.format'),
                'ce',json((SELECT fields FROM legacy WHERE book=q.book ORDER BY rowid DESC LIMIT 1)),
                'comicvine',json_object('fields',json(l.fields)),'overrides',json(e.fields))
                FROM metadata_queue q JOIN books b ON b.id=q.book
                JOIN files f ON f.book=q.book AND f.stamp=q.stamp AND f.visible=1
                LEFT JOIN cv_links l ON l.book=q.book AND l.stamp=q.stamp
                LEFT JOIN metadata_edits e ON e.book=q.book AND e.stamp=q.stamp
                WHERE q.ticket=?1 AND (l.book IS NOT NULL OR e.book IS NOT NULL)", [t],|r|r.get::<_,String>(0)).optional()?;
            let Some(raw) = raw else {
                self.0
                    .execute("DELETE FROM metadata_queue WHERE ticket=?1", [t])?;
                continue;
            };
            let b: Value = serde_json::from_str(&raw)?;
            let file = b["file"].as_str().unwrap_or("CBZ");
            report(i, tickets.len(), file);
            match self.write_queued(&b, t) {
                Ok(()) => {
                    let (stamp,mb)=self.0.query_row("SELECT stamp,json_extract(data,'$.mb') FROM files JOIN books ON id=book WHERE book=?1",[b["id"].as_i64().unwrap()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,f64>(1)?)))?;
                    updates.push(json!({"id":b["id"],"stamp":stamp,"mb":mb}));
                }
                Err(e) => {
                    let message = format!("{file} · {e:#}");
                    if self.0.execute(
                        "UPDATE metadata_queue SET error=?1 WHERE ticket=?2",
                        params![message, t],
                    )? > 0
                    {
                        errors.push(message);
                    }
                }
            }
        }
        report(tickets.len(), tickets.len(), "Finished");
        Ok(json!({"auto_metadata":updates,"errors":errors}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{Read, Write},
    };

    fn workspace() -> Result<tempfile::TempDir> {
        let root = catalog::data()?;
        catalog::directory(&root)?;
        let inbox = root.join("Inbox");
        catalog::directory(&inbox)?;
        Ok(tempfile::tempdir_in(inbox)?)
    }
    fn edit(db: &Store, id: i64, name: &str) -> Result<Value> {
        db.call(
            "metadata",
            &[id.to_string(), json!({"Series":name}).to_string()],
        )
    }
    fn ready(db: &Store) -> Result<()> {
        db.0.execute("UPDATE metadata_queue SET due=0", [])?;
        Ok(())
    }
    #[test]
    fn automatic_write_lifecycle() -> Result<()> {
        let dir = workspace()?;
        let path = dir.path().join("Sample 001.cbz");
        let mut z = zip::ZipWriter::new(fs::File::create(&path)?);
        z.start_file("cover.png", zip::write::SimpleFileOptions::default())?;
        z.write_all(include_bytes!("../assets/icon.png"))?;
        drop(z.finish()?);
        let bytes = fs::read(&path)?;
        let open = || Store::init(Connection::open(dir.path().join("test.sqlite"))?, "[]");
        let db = open()?;
        let report = |_: usize, _: usize, _: &str| {};
        db.scan(Some(dir.path()), &report)?;
        let id = db.call("books", &[])?[0]["id"].as_i64().unwrap();
        assert!(db.auto_metadata());
        assert!(!db.metadata_due());
        assert_eq!(edit(&db, id, "First")?["queued"], true);
        db.set_auto_metadata(false)?;
        drop(db);
        let db = open()?;
        assert!(!db.auto_metadata());
        assert_eq!(edit(&db, id, "Off")?["queued"], false);
        db.set_auto_metadata(true)?;
        ready(&db)?;
        assert!(!db.metadata_due());
        edit(&db, id, "Second")?;
        edit(&db, id, "Final")?;
        ready(&db)?;
        drop(db);
        let db = open()?;
        assert!(db.metadata_due());
        fs::write(&path, b"external change")?;
        let failed = db.flush_metadata(&report)?;
        assert_eq!(failed["errors"].as_array().unwrap().len(), 1);
        assert_eq!(fs::read(&path)?, b"external change");
        assert_eq!(db.metadata_failures(), 1);
        assert!(!db.metadata_due());
        fs::write(&path, bytes)?;
        db.scan(None, &report)?;
        db.retry_metadata()?;
        assert!(db.metadata_due());
        assert_eq!(db.flush_metadata(&report)?["auto_metadata"], json!([]));
        edit(&db, id, "Second")?;
        edit(&db, id, "Final")?;
        ready(&db)?;
        db.0.execute_batch("CREATE TRIGGER block BEFORE UPDATE ON files BEGIN SELECT RAISE(ABORT,'forced failure'); END;")?;
        db.flush_metadata(&report)?;
        assert_eq!(db.metadata_failures(), 1);
        db.0.execute_batch("DROP TRIGGER block")?;
        db.retry_metadata()?;
        let result = db.flush_metadata(&report)?;
        assert_eq!(
            result["auto_metadata"].as_array().unwrap().len(),
            1,
            "{result}"
        );
        assert!(!db.metadata_due());
        assert_eq!(edit(&db, id, "Final")?["queued"], false);
        let mut xml = String::new();
        zip::ZipArchive::new(fs::File::open(path)?)?
            .by_name("ComicInfo.xml")?
            .read_to_string(&mut xml)?;
        assert!(xml.contains("<Series>Final</Series>"));
        assert_eq!(db.call("books", &[])?[0]["series"], "Final");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires REFORGED_BENCH_CBZ paths, copies only"]
    fn metadata_resources() -> Result<()> {
        use std::time::Instant;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn GetProcessIoCounters(h: isize, counters: *mut u64) -> i32;
            fn GetProcessTimes(
                h: isize,
                start: *mut u64,
                end: *mut u64,
                kernel: *mut u64,
                user: *mut u64,
            ) -> i32;
            fn K32GetProcessMemoryInfo(h: isize, mem: *mut usize, size: u32) -> i32;
        }
        fn sample() -> (u64, u64, u64, usize, usize) {
            let mut io = [0u64; 6];
            let mut mem = [0usize; 10];
            let (mut k, mut u) = (0, 0);
            unsafe {
                let h = GetCurrentProcess();
                assert_ne!(GetProcessIoCounters(h, io.as_mut_ptr()), 0);
                assert_ne!(GetProcessTimes(h, &mut 0, &mut 0, &mut k, &mut u), 0);
                assert_ne!(
                    K32GetProcessMemoryInfo(
                        h,
                        mem.as_mut_ptr(),
                        std::mem::size_of_val(&mem) as u32
                    ),
                    0
                );
            }
            (k + u, io[3], io[4], mem[2], mem[1])
        }
        let dir = workspace()?;
        let mut size = 0;
        for (i, p) in
            std::env::split_paths(&std::env::var_os("REFORGED_BENCH_CBZ").unwrap()).enumerate()
        {
            size += fs::copy(p, dir.path().join(format!("Sample {i:03}.cbz")))?;
        }
        let db = Store::init(Connection::open(dir.path().join("test.sqlite"))?, "[]")?;
        let report = |_: usize, _: usize, _: &str| {};
        db.scan(Some(dir.path()), &report)?;
        let books = db.call("books", &[])?;
        let books = books.as_array().unwrap();
        assert!(!books.is_empty() && books.len() <= 20);
        println!("{} files {} bytes", books.len(), size);
        for mode in ["catalogue", "automatic", "coalesced"] {
            db.set_auto_metadata(mode != "catalogue")?;
            let (stop, rx) = std::sync::mpsc::channel();
            let sampler = std::thread::spawn(move || {
                let mut peak = sample().3;
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    rx.recv_timeout(std::time::Duration::from_millis(5))
                {
                    peak = peak.max(sample().3);
                }
                peak
            });
            let before = sample();
            let start = Instant::now();
            for b in books {
                for j in 0..if mode == "coalesced" { 3 } else { 1 } {
                    edit(&db, b["id"].as_i64().unwrap(), &format!("{mode} {j}"))?;
                }
            }
            let saved = start.elapsed().as_secs_f64() * 1000.;
            ready(&db)?;
            let result = db.flush_metadata(&report)?;
            let ms = start.elapsed().as_secs_f64() * 1000.;
            let after = sample();
            stop.send(())?;
            let peak = sampler.join().unwrap().max(after.3);
            let writes = result["auto_metadata"].as_array().unwrap().len();
            assert_eq!(
                writes,
                if mode == "catalogue" { 0 } else { books.len() },
                "{result}"
            );
            println!(
                "{mode} writes={writes} save_ms={saved:.2} wall_ms={ms:.2} cpu_ms={:.2} read={} write={} rss_before={} rss_after={} sampled_peak={peak} process_peak={}",
                (after.0 - before.0) as f64 / 10000.,
                after.1 - before.1,
                after.2 - before.2,
                before.3,
                after.3,
                after.4
            );
        }
        Ok(())
    }
}
