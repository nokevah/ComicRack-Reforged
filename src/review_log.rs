use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Matched,
    Waiting,
    Skipped,
    Deleted,
}
impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Matched => "Matched",
            Self::Waiting => "Saved for Later",
            Self::Skipped => "Skipped",
            Self::Deleted => "Deleted",
        }
    }
    pub const ALL: [Self; 4] = [Self::Matched, Self::Waiting, Self::Skipped, Self::Deleted];
}

pub struct Entry {
    pub book: i64,
    pub stamp: String,
    pub outcome: Outcome,
    pub caption: String,
    pub detail: String,
}

impl Store {
    pub fn log_review(&self, demo: bool, run: Option<i64>, entry: &Entry) -> Result<i64> {
        let tx = self.0.unchecked_transaction()?;
        let id = match run {
            Some(id) => id,
            None => tx.query_row(
                "SELECT coalesce(max(run),0)+1 FROM review_log WHERE demo=?1",
                [demo],
                |r| r.get(0),
            )?,
        };
        tx.execute(
            "INSERT OR REPLACE INTO review_log VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                demo,
                id,
                now(),
                entry.book,
                entry.stamp,
                entry.outcome.label(),
                entry.caption,
                entry.detail
            ],
        )?;
        if run.is_none() {
            tx.execute(
                "DELETE FROM review_log WHERE demo=?1 AND run<=?2",
                params![demo, id - 20],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }
    pub fn review_runs(&self, demo: bool) -> Result<Vec<(i64, String)>> {
        let mut stmt=self.0.prepare("SELECT run,strftime('%Y-%m-%d  %H:%M',max(at),'unixepoch','localtime') FROM review_log WHERE demo=?1 GROUP BY run ORDER BY run DESC")?;
        Ok(stmt
            .query_map([demo], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn review_entries(&self, demo: bool, run: i64) -> Result<Vec<Entry>> {
        let mut stmt=self.0.prepare("SELECT book,stamp,outcome,caption,detail FROM review_log WHERE demo=?1 AND run=?2 ORDER BY rowid")?;
        let mut rows = stmt.query(params![demo, run])?;
        let mut entries = vec![];
        while let Some(row) = rows.next()? {
            let name: String = row.get(2)?;
            let outcome = Outcome::ALL
                .into_iter()
                .find(|o| o.label() == name)
                .ok_or_else(|| anyhow::anyhow!("Unknown review outcome"))?;
            entries.push(Entry {
                book: row.get(0)?,
                stamp: row.get(1)?,
                outcome,
                caption: row.get(3)?,
                detail: row.get(4)?,
            });
        }
        Ok(entries)
    }
    pub fn review_cover(&self, entry: &Entry) -> Result<Vec<u8>> {
        Ok(self.0.query_row(
            "SELECT cover FROM files WHERE book=?1 AND stamp=?2 AND length(cover)>0",
            params![entry.book, entry.stamp],
            |r| r.get(0),
        )?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_and_profile_specific() -> Result<()> {
        let db = Store::fixture();
        let mut entry = Entry {
            book: 1,
            stamp: "test".into(),
            caption: "One".into(),
            detail: String::new(),
            outcome: Outcome::Skipped,
        };
        let id = db.log_review(true, None, &entry)?;
        entry.book = 2;
        entry.outcome = Outcome::Deleted;
        db.log_review(true, Some(id), &entry)?;
        for _ in 0..23 {
            db.log_review(false, None, &entry)?;
        }
        assert_eq!(db.review_runs(false)?.len(), 20);
        assert!(db.review_entries(false, 1)?.is_empty());
        let saved = db.review_entries(true, id)?;
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].outcome, Outcome::Skipped);
        assert_eq!(saved[1].outcome, Outcome::Deleted);
        Ok(())
    }
}
