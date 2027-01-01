use super::*;
use anyhow::Context;
use catalog::{approved, fingerprint};
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

fn check_source(path: &Path) -> Result<()> {
    ensure!(
        path.parent().is_some()
            && path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("cbr")),
        "Select a CBR in this build's Inbox"
    );
    Store::import_path(path.parent().context("Missing parent folder")?)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Original {
    Delete,
    #[default]
    Recycle,
    Keep,
}
impl Original {
    pub fn key(self) -> &'static str {
        match self {
            Self::Delete => "delete",
            Self::Recycle => "recycle",
            Self::Keep => "keep",
        }
    }
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "delete" => Ok(Self::Delete),
            "keep" => Ok(Self::Keep),
            "recycle" => Ok(Self::Recycle),
            _ => bail!("Unknown conversion option"),
        }
    }
}
#[derive(Default, Debug)]
pub struct Space {
    pub output: u64,
    pub source: u64,
    pub peak_delete: u64,
    pub available: u64,
    pub skipped: usize,
}
impl Space {
    pub fn needed(&self, policy: Original) -> u64 {
        if policy == Original::Delete {
            self.peak_delete
        } else {
            self.output
        }
    }
}
impl Store {
    pub fn original_policy(&self) -> Original {
        self.0
            .query_row(
                "SELECT value FROM settings WHERE key='original_policy'",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|s| Original::parse(&s).ok())
            .unwrap_or_default()
    }
    pub fn set_original_policy(&self, value: Original) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES('original_policy',?1)",
            [value.key()],
        )?;
        Ok(())
    }
    pub fn conversion_space(&self, ids: &[i64]) -> Result<Space> {
        let mut space = Space {
            available: transfer::capacity(&self.folder()?),
            ..Default::default()
        };
        for id in ids {
            let (path, stamp): (String, String) = self.0.query_row(
                "SELECT path,stamp FROM files WHERE book=?1 AND visible=1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let p = Path::new(&path);
            check_source(p)?;
            Self::verify(p, &stamp)?;
            if p.with_extension("cbz").try_exists()? {
                space.skipped += 1;
                continue;
            }
            let output = archive::estimated_cbz(p)
                .with_context(|| format!("Cannot estimate {}", p.display()))?;
            space.output += output;
            // The current original still exists until its entire CBZ has been verified.
            space.peak_delete = space
                .peak_delete
                .max(space.output.saturating_sub(space.source));
            space.source += p.metadata()?.len();
        }
        Ok(space)
    }
    pub fn convert_in_place(&self, ids: &[i64], report: &catalog::Progress) -> Result<Value> {
        self.convert_with_policy(ids, Original::Recycle, report)
    }
    pub fn convert_with_policy(
        &self,
        ids: &[i64],
        policy: Original,
        report: &catalog::Progress,
    ) -> Result<Value> {
        ensure!(!ids.is_empty(), "Select CBR files to convert");
        let start = Instant::now();
        let root = approved(&self.folder()?)?;
        let mut errors = vec![];
        let (mut converted, mut pages) = (0, 0);
        for (n, &id) in ids.iter().enumerate() {
            let (path, stamp): (String, String) = self.0.query_row(
                "SELECT path,stamp FROM files WHERE book=?1 AND visible=1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let source = Path::new(&path);
            let name = source.file_name().unwrap_or_default().to_string_lossy();
            match self.convert_one(id, source, &stamp, &root, policy) {
                Ok(count) => {
                    converted += 1;
                    pages += count;
                }
                Err(e) => errors.push(format!("{name} · {e:#}")),
            }
            report(n + 1, ids.len(), &name);
        }
        Ok(
            json!({"in_place":true,"original":policy.key(),"converted":converted,"pages":pages,"ms":start.elapsed().as_millis(),"errors":errors}),
        )
    }
    fn convert_one(
        &self,
        id: i64,
        src: &Path,
        stamp: &str,
        root: &Path,
        policy: Original,
    ) -> Result<usize> {
        check_source(src)?;
        ensure!(src.starts_with(root), "Import folder changed");
        Self::verify(src, stamp)?;
        let dst = src.with_extension("cbz");
        ensure!(!dst.try_exists()?, "CBZ already exists");
        let busy:bool=self.0.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE path=?1 COLLATE NOCASE) OR EXISTS(SELECT 1 FROM originals WHERE book=?2)",params![dst.to_string_lossy(),id],|r|r.get(0))?;
        ensure!(!busy, "Destination or original already tracked");
        // The archive writer reads every entry back and checks CRC, size and name
        // before publishing a sibling with persist_noclobber.
        let pages = archive::convert(src, &dst)?;
        let next = fingerprint(&dst)?;
        Self::verify(src, stamp)?;
        self.0.execute("INSERT INTO originals(book,path,stamp,new_stamp,expires,pending) VALUES(?1,?2,?3,?4,?5,1)",params![id,src.to_string_lossy(),stamp,next,now()+self.retention()*86400])?;
        let record = self.0.last_insert_rowid();
        if policy == Original::Keep {
            self.finish_conversion(record, true)?;
            return Ok(pages);
        }
        let held = Self::held_path(-record, stamp)?;
        if let Err(err) = publishers::move_new(src, &held) {
            self.0
                .execute("DELETE FROM originals WHERE id=?1 AND pending=1", [record])?;
            return Err(err.context("CBZ created, original could not be moved"));
        }
        self.finish_conversion(record, false)?;
        // Only discard the staged original after a committed catalogue switch.
        // Interrupted jobs always recover into the bin, never into a deletion.
        if policy == Original::Delete {
            Self::verify(&dst, &next)?;
            Self::verify(&held, stamp)?;
            std::fs::remove_file(&held)
                .context("Converted, but the original remains in the Recycle Bin")?;
            self.0
                .execute("DELETE FROM originals WHERE id=?1 AND pending=0", [record])?;
        }
        Ok(pages)
    }
    fn finish_conversion(&self, record: i64, keep: bool) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let (id, path, old, next): (i64, String, String, String) = tx.query_row(
            "SELECT book,path,stamp,new_stamp FROM originals WHERE id=?1 AND pending=1",
            [record],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let src = Path::new(&path);
        check_source(src)?;
        let dst = src.with_extension("cbz");
        Self::verify(&dst, &next)?;
        if keep {
            Self::verify(src, &old)?;
        } else {
            Self::verify(&Self::held_path(-record, &old)?, &old)?;
        }
        ensure!(
            tx.execute(
                "UPDATE files SET path=?1,stamp=?2 WHERE book=?3 AND stamp=?4 AND path=?5",
                params![dst.to_string_lossy(), next, id, old, path]
            )? == 1,
            "Catalogue changed during conversion"
        );
        tx.execute("UPDATE books SET data=json_set(data,'$.file',?1,'$.format','CBZ','$.relative',?2,'$.mb',?3) WHERE id=?4",params![dst.file_name().unwrap().to_string_lossy(),dst.strip_prefix(self.folder()?)?.to_string_lossy(),(dst.metadata()?.len() as f64/10485.76).round()/100.,id])?;
        for table in ["custom_fields", "metadata_edits", "cv_links", "cv_jobs", "cv_history","review_log"] {
            tx.execute(
                &format!("UPDATE {table} SET stamp=?1 WHERE book=?2 AND stamp=?3"),
                params![next, id, old],
            )?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO cover_hash SELECT ?1,bits FROM cover_hash WHERE k=?2",
            params![format!("local:{id}:{next}"), format!("local:{id}:{old}")],
        )?;
        if keep {
            tx.execute(
                "INSERT OR REPLACE INTO kept_cbr VALUES(?1,?2,?3)",
                params![path, old, id],
            )?;
            tx.execute("DELETE FROM originals WHERE id=?1", [record])?;
        } else {
            tx.execute("UPDATE originals SET pending=0 WHERE id=?1", [record])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn recover_conversions(&self) -> Result<()> {
        let rows = self
            .0
            .prepare("SELECT id,path,stamp FROM originals WHERE pending=1")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (record, path, stamp) in rows {
            if Self::held_path(-record, &stamp)?.try_exists()? {
                self.finish_conversion(record, false)?;
            } else {
                Self::verify(Path::new(&path), &stamp)?;
                self.0
                    .execute("DELETE FROM originals WHERE id=?1 AND pending=1", [record])?;
            }
        }
        Ok(())
    }
    pub(crate) fn restore_original(&self, id: i64) -> Result<()> {
        let (path, stamp): (String, String) = self.0.query_row(
            "SELECT path,stamp FROM originals WHERE id=?1 AND pending=0 AND expires>?2",
            params![id, now()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let src = PathBuf::from(path);
        check_source(&src)?;
        let held = Self::held_path(-id, &stamp)?;
        Self::verify(&held, &stamp)?;
        publishers::move_new(&held, &src)?;
        self.0.execute("DELETE FROM originals WHERE id=?1", [id])?;
        Ok(())
    }
}
