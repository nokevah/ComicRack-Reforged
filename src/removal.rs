use super::*;
use std::path::PathBuf;
use windows::{
    Win32::{System::Com::*, UI::Shell::*},
    core::HSTRING,
};

// Use a separate apartment so the shell never inherits the renderer's COM mode.
fn recycle(paths: Vec<PathBuf>) -> Result<()> {
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| -> Result<()> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING)?;
            for path in &paths {
                let item: IShellItem =
                    SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
                op.DeleteItem(&item, None)?;
            }
            op.PerformOperations()?;
            ensure!(
                !op.GetAnyOperationsAborted()?.as_bool(),
                "Windows cancelled the operation"
            );
            Ok(())
        })();
        CoUninitialize();
        result
    })
    .join()
    .map_err(|_| anyhow::anyhow!("Windows recycle operation failed"))?
}
impl Store {
    pub fn skip_remove(&self) -> bool {
        self.0
            .query_row(
                "SELECT value='yes' FROM settings WHERE key='skip_remove'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }
    pub fn ask_remove(&self) -> Result<()> {
        self.0
            .execute("DELETE FROM settings WHERE key='skip_remove'", [])?;
        Ok(())
    }
    pub fn retention(&self) -> i64 {
        self.0.query_row("SELECT cast(value AS INTEGER) FROM settings WHERE key='bin_days' AND value IN ('7','14','30')",[],|r|r.get(0)).unwrap_or(14)
    }
    pub fn set_retention(&self, days: i64) -> Result<()> {
        ensure!(matches!(days, 7 | 14 | 30), "Choose 7, 14 or 30 days");
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES('bin_days',?1)",
            [days.to_string()],
        )?;
        Ok(())
    }
    // Only use catalogue artwork for the exact item held in the bin.
    pub fn bin_cover(&self, id: i64, expires: i64) -> Result<Vec<u8>> {
        let sql = if id < 0 {
            "SELECT f.cover FROM originals o JOIN files f ON f.book=o.book AND f.stamp=o.new_stamp
             WHERE o.id=-?1 AND o.expires=?2 AND o.pending=0"
        } else {
            "SELECT f.cover FROM book_bin b JOIN files f ON f.book=b.book AND f.stamp=b.stamp
             WHERE b.book=?1 AND b.expires=?2"
        };
        Ok(self.0.query_row(sql, [id,expires], |r|r.get(0))?)
    }
    pub fn removed(&self) -> Result<Vec<(i64, String, i64, bool)>> {
        let mut stmt = self.0.prepare(
            "SELECT book,path,expires,disk FROM book_bin WHERE expires>?1 UNION ALL SELECT -id,path,expires,1 FROM originals WHERE pending=0 AND expires>?1 ORDER BY path",
        )?;
        Ok(stmt
            .query_map([now()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub(crate) fn held_path(id: i64, stamp: &str) -> Result<PathBuf> {
        let root = catalog::data()?;
        ensure!(is_private_path(&root)?, "Invalid data folder");
        let bin = root.join("RecycleBin");
        catalog::directory(&bin)?;
        let (size, date) = stamp
            .split_once(':')
            .ok_or_else(|| anyhow::anyhow!("Invalid stamp"))?;
        Ok(bin.join(format!(
            "{id}-{}-{}.held",
            size.parse::<u64>()?,
            date.parse::<u128>()?
        )))
    }
    pub(crate) fn verify(p: &std::path::Path, stamp: &str) -> Result<()> {
        ensure!(
            is_private_path(p)? && p.is_file() && catalog::fingerprint(p)? == stamp,
            "File changed. Check the original folder."
        );
        Ok(())
    }
    pub fn restore_book(&self, id: i64) -> Result<()> {
        if id < 0 {
            return self.restore_original(-id);
        }
        let tx = self.0.unchecked_transaction()?;
        let (path, stamp, disk): (String, String, bool) = tx.query_row(
            "SELECT path,stamp,disk FROM book_bin WHERE book=?1 AND expires>?2",
            params![id, now()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let p = PathBuf::from(&path);
        ensure!(
            catalog::matching_root(&p, &self.folder()?).is_some(),
            "Switch to the original folder first"
        );
        if disk {
            ensure!(
                catalog::matching_root(&p, &catalog::data()?.join("Inbox")).is_some(),
                "Invalid destination"
            );
            catalog::approved(p.parent().unwrap())?;
            let held = Self::held_path(id, &stamp)?;
            if held.try_exists()? {
                Self::verify(&held, &stamp)?;
                publishers::move_new(&held, &p)?;
            }
        }
        Self::verify(&p, &stamp)?;
        tx.execute(
            "DELETE FROM removed_books WHERE book=?1 AND stamp=?2",
            params![id, stamp],
        )?;
        tx.execute("DELETE FROM book_bin WHERE book=?1", [id])?;
        tx.execute(
            "UPDATE files SET visible=1 WHERE book=?1 AND path=?2 AND stamp=?3",
            params![id, path, stamp],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn purge_entry(&self, list: bool, id: i64, expires: i64) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.0,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if list {
            ensure!(tx.execute("DELETE FROM lists WHERE id=?1 AND deleted IS NOT NULL AND coalesce((SELECT expires FROM list_deadline WHERE id=lists.id),deleted+?3)=?2",params![id,expires,LEGACY_TTL])?==1,"List changed or restored");
        } else {
            let (stamp, disk): (String, bool) = tx.query_row(
                if id < 0 {
                    "SELECT stamp,1 FROM originals WHERE id=-?1 AND pending=0 AND expires=?2"
                } else {
                    "SELECT stamp,disk FROM book_bin WHERE book=?1 AND expires=?2"
                },
                params![id, expires],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if disk {
                let held = Self::held_path(id, &stamp)?;
                if held.try_exists()? {
                    Self::verify(&held, &stamp)?;
                    std::fs::remove_file(held)?;
                }
            }
            tx.execute(
                if id < 0 {
                    "DELETE FROM originals WHERE id=-?1 AND pending=0"
                } else {
                    "DELETE FROM book_bin WHERE book=?1"
                },
                [id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn expire_bin(&self) -> Result<()> {
        self.expire_with(now(), recycle)
    }
    fn expire_with(
        &self,
        time: i64,
        mut send: impl FnMut(Vec<PathBuf>) -> Result<()>,
    ) -> Result<()> {
        self.0.execute("DELETE FROM lists WHERE deleted IS NOT NULL AND coalesce((SELECT expires FROM list_deadline WHERE id=lists.id),deleted+?2)<=?1",params![time,LEGACY_TTL])?;
        let mut stmt = self
            .0
            .prepare("SELECT book,stamp,disk FROM book_bin WHERE expires<=?1 UNION ALL SELECT -id,stamp,1 FROM originals WHERE expires<=?1 AND pending=0")?;
        let expired = stmt
            .query_map([time], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut failed = 0;
        for (id, stamp, disk) in expired {
            if disk {
                let held = Self::held_path(id, &stamp)?;
                if held.try_exists()?
                    && (Self::verify(&held, &stamp).is_err()
                        || send(vec![held.clone()]).is_err()
                        || held.try_exists()?)
                {
                    failed += 1;
                    continue;
                }
            }
            self.0.execute(
                if id < 0 {
                    "DELETE FROM originals WHERE id=-?1 AND expires<=?2 AND pending=0"
                } else {
                    "DELETE FROM book_bin WHERE book=?1 AND expires<=?2"
                },
                params![id, time],
            )?;
        }
        ensure!(
            failed == 0,
            "{failed} expired files could not be recycled. Will retry on startup."
        );
        Ok(())
    }
    pub fn remove_books(
        &self,
        items: &[(i64, String)],
        disk: bool,
        remember: bool,
    ) -> Result<usize> {
        self.remove_checked(items, disk, remember, &[])
    }
    pub fn recycle_duplicates(
        &self,
        keep: &[(i64, String)],
        recycle: &[(i64, String)],
    ) -> Result<usize> {
        ensure!(!keep.is_empty(), "Choose at least one copy to keep");
        self.remove_checked(recycle, true, false, keep)
    }
    fn remove_checked(
        &self,
        items: &[(i64, String)],
        disk: bool,
        remember: bool,
        keep: &[(i64, String)],
    ) -> Result<usize> {
        ensure!(!items.is_empty(), "Select comics first");
        let tx = self.0.unchecked_transaction()?;
        let root = self.folder()?;
        let expires = now() + self.retention() * 86400;
        let mut moves = vec![];
        for (id, stamp) in keep {
            ensure!(
                !items.iter().any(|(n, _)| n == id),
                "A keeper cannot be recycled"
            );
            let path: String = tx.query_row(
                "SELECT path FROM files WHERE visible=1 AND book=?1 AND stamp=?2",
                params![id, stamp],
                |r| r.get(0),
            )?;
            Self::verify(std::path::Path::new(&path), stamp)?;
        }
        for (id, stamp) in items {
            let path: String = tx.query_row(
                "SELECT path FROM files WHERE visible=1 AND book=?1 AND stamp=?2",
                params![id, stamp],
                |r| r.get(0),
            )?;
            let p = PathBuf::from(&path);
            ensure!(
                catalog::matching_root(&p, &root).is_some(),
                "Folder changed"
            );
            if disk {
                ensure!(
                    catalog::matching_root(&p, &catalog::data()?.join("Inbox")).is_some(),
                    "Disk removal is limited to this build’s Inbox"
                );
                catalog::approved(p.parent().unwrap())?;
                ensure!(
                    matches!(
                        p.extension()
                            .and_then(|x| x.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .as_str(),
                        "cbr" | "cbz"
                    ),
                    "Unsupported file"
                );
                Self::verify(&p, stamp)?;
                let held = Self::held_path(*id, stamp)?;
                ensure!(!held.try_exists()?, "File already held");
                moves.push((*id, p, held));
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO removed_books VALUES(?1,?2)",
                    params![id, stamp],
                )?;
            }
            tx.execute(
                "INSERT INTO book_bin VALUES(?1,?2,?3,?4,?5)",
                params![id, path, stamp, expires, disk],
            )?;
            tx.execute("UPDATE files SET visible=0 WHERE book=?1", [id])?;
        }
        if !disk && remember {
            tx.execute(
                "INSERT OR REPLACE INTO settings VALUES('skip_remove','yes')",
                [],
            )?;
        }
        // Commit the recovery record first. Restore also handles interrupted moves.
        tx.commit()?;
        let mut failed = 0;
        for (id, p, held) in moves {
            if publishers::move_new(&p, &held).is_err() {
                let tx = self.0.unchecked_transaction()?;
                tx.execute("DELETE FROM book_bin WHERE book=?1", [id])?;
                tx.execute("UPDATE files SET visible=1 WHERE book=?1", [id])?;
                tx.commit()?;
                failed += 1;
            }
        }
        ensure!(
            failed == 0,
            "{failed} files could not be moved. They remain in the library."
        );
        Ok(items.len())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_requires_an_unchanged_keeper_and_restores_copy() -> Result<()> {
        let db = Store::fixture();
        let root = catalog::data()?;
        catalog::directory(&root)?;
        let inbox = root.join("Inbox");
        catalog::directory(&inbox)?;
        let dir = tempfile::tempdir_in(&inbox)?;
        db.0.execute(
            "INSERT OR REPLACE INTO settings VALUES('scan_folder',?1)",
            [dir.path().to_string_lossy()],
        )?;
        db.0.execute("INSERT INTO books(id,data) VALUES(2,'{}')", [])?;
        let mut items = vec![];
        for id in [1, 2] {
            let path = dir.path().join(format!("{id}.cbz"));
            std::fs::write(&path, b"duplicate")?;
            let stamp = catalog::fingerprint(&path)?;
            db.0.execute(
                "INSERT INTO files VALUES(?1,?2,?3,X'01',1)",
                params![path.to_string_lossy(), id, stamp],
            )?;
            items.push((id, stamp));
        }
        let keeper = dir.path().join("1.cbz");
        let copy = dir.path().join("2.cbz");
        std::fs::rename(&keeper, dir.path().join("moved"))?;
        assert!(db.recycle_duplicates(&items[..1], &items[1..]).is_err());
        assert!(copy.exists());
        std::fs::rename(dir.path().join("moved"), &keeper)?;
        assert_eq!(db.recycle_duplicates(&items[..1], &items[1..])?, 1);
        assert!(keeper.exists() && !copy.exists());
        db.restore_book(2)?;
        assert_eq!(std::fs::read(copy)?, std::fs::read(keeper)?);
        Ok(())
    }
    #[test]
    fn reversible_removal_and_recycle_outcomes() -> Result<()> {
        let db = Store::fixture();
        let data = catalog::data()?;
        catalog::directory(&data)?;
        let inbox = data.join("Inbox");
        catalog::directory(&inbox)?;
        let dir = tempfile::tempdir_in(&inbox)?;
        let file = dir.path().join("demo.cbz");
        std::fs::write(&file, b"test")?;
        let stamp = catalog::fingerprint(&file)?;
        db.0.execute(
            "INSERT OR REPLACE INTO settings VALUES('scan_folder',?1)",
            [dir.path().to_string_lossy()],
        )?;
        db.0.execute(
            "INSERT INTO files(path,book,stamp,cover,visible) VALUES(?1,1,?2,X'01',1)",
            params![file.to_string_lossy().to_ascii_lowercase(), stamp],
        )?;
        let items = [(1, stamp)];
        assert!(db.recycle_duplicates(&[], &items).is_err());
        assert!(db.recycle_duplicates(&items, &items).is_err());
        assert!(db.recycle_duplicates(&[(2, "old".into())], &items).is_err());
        assert!(file.exists());
        assert_eq!(db.retention(), 14);
        assert!(db.set_retention(1).is_err());
        assert!(db.remove_books(&[(1, "old".into())], true, false).is_err());
        assert_eq!(db.remove_books(&items, false, true)?, 1);
        assert!(db.skip_remove() && file.exists());
        let expires = db.removed()?[0].2;
        assert_eq!(db.bin_cover(1,expires)?, vec![1]);
        assert!(db.bin_cover(1,expires+1).is_err());
        assert!(db.purge_entry(false, 1, expires + 1).is_err());
        db.restore_book(1)?;
        assert!(db.purge_entry(false, 1, expires).is_err());
        db.ask_remove()?;
        db.set_retention(7)?;
        db.remove_books(&items, true, true)?;
        assert!(!file.exists() && !db.skip_remove());
        std::fs::write(&file, b"replacement")?;
        assert!(db.restore_book(1).is_err());
        std::fs::rename(&file, dir.path().join("replacement"))?;
        db.restore_book(1)?;
        assert_eq!(std::fs::read(&file)?, b"test");
        db.remove_books(&items, true, false)?;
        let deadline = db.removed()?[0].2;
        assert!((deadline - now() - 7 * 86400).abs() < 10);
        db.set_retention(30)?;
        db.expire_with(deadline - 1, |_| panic!())?;
        assert_eq!(db.removed()?.len(), 1);
        db.expire_with(deadline, |paths| {
            assert_eq!(paths[0].extension().unwrap(), "held");
            std::fs::rename(&paths[0], dir.path().join("simulated-bin"))?;
            Ok(())
        })?;
        assert!(db.removed()?.is_empty());
        db.call("create", &["Example".into(), "Demo".into()])?;
        db.at("trash", &["1".into()], 100)?;
        db.set_retention(7)?;
        assert_eq!(db.at("bin", &[], 101)?[0]["expires"], 100 + 30 * 86400);
        db.purge_entry(true, 1, 100 + 30 * 86400)?;
        assert!(db.restore_book(1).is_err());
        db.expire_with(100 + 30 * 86400, |_| panic!())?;
        assert_eq!(db.at("bin", &[], 101)?, json!([]));
        std::fs::rename(dir.path().join("simulated-bin"), &file)?;
        db.0.execute("UPDATE files SET visible=1 WHERE book=1", [])?;
        db.remove_books(&items, true, false)?;
        let held = Store::held_path(1, &items[0].1)?;
        assert!(held.exists());
        std::fs::write(&file, b"new file")?;
        db.purge_entry(false, 1, db.removed()?[0].2)?;
        assert!(!held.exists() && db.removed()?.is_empty());
        assert_eq!(std::fs::read(file)?, b"new file");
        Ok(())
    }
}
