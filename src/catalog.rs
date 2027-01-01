use super::*;
use anyhow::Context;
use rayon::prelude::*;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
pub(crate) fn data() -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .unwrap()
        .join("ReforgedData"))
}
pub(crate) fn directory(p: &Path) -> Result<()> {
    if !p.exists() {
        if let Err(e) = fs::create_dir(p) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e.into());
            }
        }
    }
    ensure!(
        is_private_path(p)? && p.is_dir(),
        "Linked or invalid directory"
    );
    Ok(())
}
fn sandbox() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing LocalAppData")?)
            .join("ComicRackReforged"),
    )
}
// Windows launchers can change the case of the executable path. Keep the
// catalog spelling for file keys, but require the same resolved root too.
pub(crate) fn matching_root(path: &Path, root: &Path) -> Option<PathBuf> {
    if path.starts_with(root) {
        return Some(root.to_owned());
    }
    let prefix: PathBuf = path.components().take(root.components().count()).collect();
    if prefix.as_os_str().eq_ignore_ascii_case(root.as_os_str())
        && fs::canonicalize(&prefix).ok()? == fs::canonicalize(root).ok()?
    {
        return Some(prefix);
    }
    None
}

#[cfg(test)]
mod case_tests {
    use super::matching_root;
    #[test]
    fn launcher_case_preserves_catalog_paths() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let lower = std::path::PathBuf::from(root.as_os_str().to_ascii_lowercase());
        let path = root.join("Inbox");
        assert_eq!(matching_root(&path, &lower), Some(root.clone()));
        assert_eq!(matching_root(&path, &root.join("Other")), None);
    }
}
pub(crate) fn approved(path: &Path) -> Result<PathBuf> {
    let base = sandbox()?;
    let inbox = data()?.join("Inbox");
    directory(&inbox)?;
    let sample = base.join("BrowseSample");
    if base.exists() {
        ensure!(is_private_path(&base)?, "Linked sandbox");
    }
    for root in [inbox, sample] {
        if let Some(root) = matching_root(path, &root) {
            let rel = path.strip_prefix(&root)?;
            let mut p = root.clone();
            ensure!(is_private_path(&p)?, "Linked root");
            for c in rel.components() {
                ensure!(matches!(c, std::path::Component::Normal(_)), "Invalid path");
                p.push(c);
                ensure!(is_private_path(&p)?, "Linked subfolder");
            }
            ensure!(p.is_dir(), "Choose a folder");
            return Ok(p);
        }
    }
    bail!("Choose BrowseSample or ReforgedData\\Inbox (or a subfolder)")
}
fn walk(root: &Path, paths: &mut Vec<PathBuf>, depth: u32) -> Result<()> {
    ensure!(depth < 48, "Directory nesting too deep");
    for entry in fs::read_dir(root)? {
        let p = entry?.path();
        if !is_private_path(&p)? {
            continue;
        }
        if p.is_dir() {
            walk(&p, paths, depth + 1)?
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "cbr" | "cbz" | "zip" | "rar"
            )
        }) {
            paths.push(p)
        }
    }
    Ok(())
}
pub(crate) fn fingerprint(p: &Path) -> Result<String> {
    let m = fs::metadata(p)?;
    Ok(format!(
        "{}:{}",
        m.len(),
        m.modified()?.duration_since(UNIX_EPOCH)?.as_nanos()
    ))
}
fn overlap(a: &Path, b: &Path) -> bool {
    let fold = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let (a,b) = (fold(a),fold(b));
    a.starts_with(&b) || b.starts_with(&a)
}

fn validate_library(path: &Path) -> Result<()> {
    use std::path::{Component, Prefix};
    ensure!(path.is_absolute() && path.parent().is_some() && path.to_str().is_some(),
        "Select a library folder, not a drive root");
    for c in path.components() {
        match c {
            Component::Prefix(p) if matches!(p.kind(), Prefix::Disk(_) | Prefix::UNC(_, _)) => (),
            Component::RootDir | Component::Normal(_) => (),
            _ => bail!("Unsupported library path"),
        }
    }
    for p in path.ancestors().filter(|p| p.parent().is_some()) {
        ensure!(p.is_dir() && is_private_path(p)?, "Location offline or linked. Reconnect the library before scanning.");
    }
    Ok(())
}

fn archive_digest(path: &Path) -> Result<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    use std::io::Read;
    let mut file = fs::File::open(path)?;
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 { break; }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().to_vec())
}
fn pool(workers: usize) -> Result<rayon::ThreadPool> {
    Ok(rayon::ThreadPoolBuilder::new()
        .num_threads(workers.clamp(1, 6))
        .build()?)
}
pub type Progress<'a> = dyn Fn(usize, usize, &str) + Sync + 'a;
impl Store {
    pub fn import_path(path:&Path)->Result<PathBuf>{
        let root=approved(path)?;
        ensure!(matching_root(&root,&data()?.join("Inbox")).is_some(),"Select this build’s Inbox or one of its subfolders");
        Ok(root)
    }
    pub fn watching(&self)->bool{
        self.0.query_row("SELECT value='yes' FROM settings WHERE key='watch_import'",[],|r|r.get(0)).unwrap_or(false)
    }
    pub fn set_watching(&self,on:bool)->Result<()>{
        self.0.execute("INSERT OR REPLACE INTO settings VALUES('watch_import',?1)",[if on {"yes"} else {"no"}])?;
        Ok(())
    }
    fn import_files(&self,root:&Path)->Result<Vec<PathBuf>>{
        let mut paths=vec![];
        walk(root,&mut paths,0)?;
        let kept=self.0.prepare("SELECT k.path,k.stamp,f.path FROM kept_cbr k JOIN files f ON f.book=k.book")?
          .query_map([],|r|Ok((PathBuf::from(r.get::<_,String>(0)?),(r.get::<_,String>(1)?,PathBuf::from(r.get::<_,String>(2)?)))))?.collect::<rusqlite::Result<HashMap<_,_>>>()?;
        paths.retain(|path|!kept.get(path).is_some_and(|(stamp,cbz)|cbz.is_file() && fingerprint(path).as_ref().ok()==Some(stamp)));
        paths.sort();
        Ok(paths)
    }
    pub fn import_changes(&self)->Result<Option<u64>> {
        use std::hash::{DefaultHasher,Hash,Hasher};
        let root=Self::import_path(&self.folder()?)?;
        let paths=self.import_files(&root)?;
        let mut known=self.0.prepare("SELECT f.path,f.stamp FROM files f WHERE visible IN (1,2) OR EXISTS(SELECT 1 FROM removed_books r WHERE r.book=f.book AND r.stamp=f.stamp)")?
            .query_map([],|r|Ok((PathBuf::from(r.get::<_,String>(0)?),r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<HashMap<_,_>>>()?;
        let mut state=DefaultHasher::new();
        let mut changed=false;
        for path in paths {
            let stamp=fingerprint(&path)?;
            path.hash(&mut state);
            stamp.hash(&mut state);
            changed |= known.remove(&path).as_ref()!=Some(&stamp);
        }
        changed |= known.keys().any(|p|p.starts_with(&root) && !p.exists());
        Ok(changed.then(||state.finish()))
    }
    pub fn folder(&self) -> Result<PathBuf> {
        let s: String = self.0.query_row(
            "SELECT coalesce((SELECT value FROM settings WHERE key='scan_folder'),'')",
            [],
            |r| r.get(0),
        )?;
        if s.is_empty() {
            let p = sandbox()?.join("BrowseSample");
            if p.exists() && !data()?.join("Inbox").is_dir() {
                return Ok(p);
            }
            return Ok(data()?.join("Inbox"));
        }
        Ok(s.into())
    }
    pub fn cover(&self, id: i64) -> Result<Vec<u8>> {
        Ok(self
            .0
            .query_row("SELECT cover FROM files WHERE book=?1", [id], |r| r.get(0))?)
    }
    pub fn library_locations(&self) -> Result<Vec<PathBuf>> {
        let raw: String = self.0.query_row(
            "SELECT coalesce((SELECT value FROM settings WHERE key='library_locations'),'[]')",
            [], |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn keep_current_location(&self, keep: bool) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let root = self.folder()?;
        let mut locations = self.library_locations()?;
        locations.retain(|p| p != &root);
        if keep {
            Self::import_path(&root)?;
            ensure!(self.0.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key='scan_folder')",
                [], |r| r.get::<_, bool>(0))?, "Scan this folder first");
            locations.push(root);
        }
        tx.execute("INSERT OR REPLACE INTO settings VALUES('library_locations',?1)",
            [serde_json::to_string(&locations)?])?;
        tx.commit()?;
        Ok(())
    }

    // File operations and publisher rules belong to the current import folder.
    pub fn inactive_books(&self) -> Result<std::collections::HashSet<i64>> {
        let root = self.folder()?;
        let mut ids = std::collections::HashSet::new();
        if self.library_locations()?.iter().any(|p| p != &root) {
            let mut stmt = self.0.prepare("SELECT book,path FROM files WHERE visible IN (1,2)")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                if !Path::new(&row.get::<_, String>(1)?).starts_with(&root) {
                    ids.insert(row.get(0)?);
                }
            }
        }
        Ok(ids)
    }

    pub fn scan(&self, choice: Option<&Path>, report: &Progress) -> Result<Value> {
        let root = approved(choice.unwrap_or(&self.folder()?))?;
        self.scan_root(root, false, report)
    }

    // Only the explicit library picker uses this route. Never set the import
    // folder to an external path or grant file operations on a library.
    pub fn scan_library(&self, root: &Path, report: &Progress) -> Result<Value> {
        validate_library(root)?;
        let inbox = self.folder()?;
        ensure!(!overlap(root, &data()?.join("Inbox")) || self.library_locations()?.contains(&root.to_owned()),
            "For Inbox folders use Choose Folder and Keep import folder in Library");
        ensure!(!overlap(root, &inbox), "Choose a folder separate from the import folder");
        self.scan_root(root.to_owned(), true, report)
    }

    fn scan_root(&self, root: PathBuf, library: bool, report: &Progress) -> Result<Value> {
        let start = Instant::now();
        let locations = self.library_locations()?;
        let previous = self.folder()?;

        for other in locations.iter().filter(|p| *p != &root) {

            ensure!(!overlap(&root, other),
                "This folder overlaps a saved location. Unpin {} first.", other.display());
        }
        let paths = self.import_files(&root)?;
        let mut known = HashMap::new();
        let mut hide = Vec::new();
        {
            let mut stmt = self.0.prepare(
                "SELECT f.path,f.book,f.stamp,length(f.cover),f.visible,json_extract(b.data,'$.relative'),i.book IS NOT NULL
                 FROM files f JOIN books b ON b.id=f.book LEFT JOIN archive_identity i ON i.book=f.book AND i.stamp=f.stamp")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let key: String = row.get(0)?;
                let id: i64 = row.get(1)?;
                let path = Path::new(&key);
                let visible = matches!(row.get::<_, i64>(4)?, 1 | 2);
                if let Ok(relative) = path.strip_prefix(&root) {
                    if visible && paths.binary_search_by(|p| p.as_path().cmp(path)).is_err() {
                        ensure!(!locations.contains(&root), "Saved library files are missing. Reconnect or relink the folder before rescanning. No changes saved.");
                        hide.push(id);
                    }
                    let reusable = row.get::<_, i64>(3)? > 0
                        && row.get::<_, Option<String>>(5)?.as_deref().map(Path::new) == Some(relative);
                    known.insert(key, (id, row.get::<_, String>(2)?, reusable, row.get::<_, bool>(6)?));
                } else if !library && visible && !locations.iter().any(|p| path.starts_with(p)) {
                    hide.push(id);
                }
            }
        }
        let done = std::sync::atomic::AtomicUsize::new(0);
        let mut errors = vec![];
        let mut cached = 0;
        let mut indexed = 0;
        let tx = self.0.unchecked_transaction()?;
        ensure!(locations == self.library_locations()? && previous == self.folder()?,
            "Locations changed during scan. Please scan again.");
        {
            let mut clear = tx.prepare("UPDATE files SET visible=0 WHERE book=?1")?;
            for id in hide {
                clear.execute([id])?;
            }
        }
        let workers = pool(4)?;
        for batch in paths.chunks(128) {
            let items = workers.install(|| {
                batch
                    .par_iter()
                    .map(|p| {
                        let result = (|| -> Result<_> {
                            let stamp = fingerprint(p)?;
                            if known
                                    .get(p.to_str().context("Non-Unicode path")?)
                                    .is_some_and(|(_, s, reusable, _)| *reusable && s == &stamp)
                            {
                                return Ok(None);
                            }
                            let (book, thumb) = archive::inspect(p, p.strip_prefix(&root)?)?;
                            let digest = archive_digest(p)?;
                            ensure!(fingerprint(p)? == stamp, "Changed during scan");
                            let hash = crate::vine::bits(&thumb)?;
                            Ok(Some((book, thumb, stamp, hash, digest)))
                        })();
                        report(
                            done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
                            paths.len(),
                            &p.file_name().unwrap().to_string_lossy(),
                        );
                        result
                    })
                    .collect::<Vec<_>>()
            });
            for (path, result) in batch.iter().zip(items) {
                let key = path.to_string_lossy();
                match result {
                    Ok(None) => {
                        // Backfill identities without replacing organized or edited book data.
                        if let Some((id, stamp, _, false)) = known.get(key.as_ref()) {
                            let digest = archive_digest(path)?;
                            ensure!(fingerprint(path)? == *stamp, "Changed during scan");
                            tx.execute("INSERT OR REPLACE INTO archive_identity VALUES(?1,?2,?3)", params![id,stamp,digest])?;
                        }
                        cached += 1;
                        ensure!(
                            tx.execute("UPDATE files SET visible=1 WHERE path=?1", [key.as_ref()])?
                                == 1,
                            "Concurrent scan"
                        );
                    }
                    Ok(Some((book, thumb, stamp, hash, digest))) => {
                        let value = book.to_string();
                        let id = if let Some((id, _, _, _)) = known.get(key.as_ref()) {
                            tx.execute("UPDATE books SET data=?1 WHERE id=?2", params![value, id])?;
                            *id
                        } else {
                            tx.execute("INSERT INTO books(data) VALUES(?1)", [value])?;
                            tx.last_insert_rowid()
                        };
                        tx.execute("INSERT INTO files(path,book,stamp,cover,visible) VALUES(?1,?2,?3,?4,1) ON CONFLICT(path) DO UPDATE SET stamp=excluded.stamp,cover=excluded.cover,visible=1",params![key,id,stamp,thumb])?;
                        tx.execute(
                            "INSERT OR REPLACE INTO cover_hash VALUES(?1,?2)",
                            params![format!("local:{id}:{stamp}"), hash],
                        )?;
                        tx.execute("INSERT OR REPLACE INTO archive_identity VALUES(?1,?2,?3)", params![id,stamp,digest])?;
                        indexed += 1;
                    }
                    Err(e) => errors.push(format!("{}: {e:#}", path.display())),
                }
            }
        }
        ensure!(root.is_dir(), "Folder disconnected during scan");
        ensure!(!locations.contains(&root) || errors.is_empty(), "Saved location scan failed. No changes saved. {}", errors.first().cloned().unwrap_or_default());
        ensure!(
            paths.is_empty() || indexed + cached > 0,
            "Nothing readable: {}",
            errors.join(", ")
        );
        let skipped = if library {
            ensure!(indexed + cached > 0, "No readable comics in this location");
            let mut roots = locations;
            if !roots.contains(&root) {
                roots.push(root.clone());
                tx.execute("INSERT OR REPLACE INTO settings VALUES('library_locations',?1)",
                    [serde_json::to_string(&roots)?])?;
            }
            tx.execute("INSERT OR IGNORE INTO settings VALUES('scan_folder',?1)",
                [previous.to_string_lossy().as_ref()])?;
            tx.execute("UPDATE files SET visible=0 WHERE visible=1 AND EXISTS(SELECT 1 FROM removed_books r WHERE r.book=files.book AND r.stamp=files.stamp)",[])?
        } else {
            tx.execute("INSERT OR REPLACE INTO settings VALUES('scan_folder',?1)",
                [root.to_string_lossy().as_ref()])?;
            let removed = tx.execute("UPDATE files SET visible=0 WHERE visible=1 AND EXISTS(SELECT 1 FROM removed_books r WHERE r.book=files.book AND r.stamp=files.stamp)",[])?;
            self.filter_scan()? + removed
        };
        tx.commit()?;
        Ok(
            json!({"excluded":skipped,"indexed":indexed,"cached":cached,"errors":errors,"books":indexed+cached-skipped,"folder":root,"ms":start.elapsed().as_millis()}),
        )
    }
    pub fn detach_library(&self, root: &Path) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let mut roots = self.library_locations()?;
        ensure!(roots.contains(&root.to_owned()) && root != self.folder()?, "Unpin the active import folder instead");
        roots.retain(|r| r != root);
        let mut stmt = tx.prepare("SELECT book,path FROM files WHERE visible IN (1,2)")?;
        let ids = stmt.query_map([], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        for (id, path) in ids {
            if Path::new(&path).starts_with(root) {
                tx.execute("UPDATE files SET visible=0 WHERE book=?1", [id])?;
            }
        }
        tx.execute("INSERT OR REPLACE INTO settings VALUES('library_locations',?1)",
            [serde_json::to_string(&roots)?])?;
        tx.commit()?;
        Ok(())
    }

    pub fn relink_library(&self, old: &Path, new: &Path, report: &Progress) -> Result<Value> {
        validate_library(new)?;
        let mut roots = self.library_locations()?;
        let slot = roots.iter().position(|r| r == old).context("Location no longer saved")?;
        let active = self.folder()?;
        ensure!(!overlap(new, &active) && !roots.iter().any(|p| overlap(p,new)),
            "Pick a separate replacement folder");
        ensure!(!overlap(new, &data()?.join("Inbox")) || old.starts_with(data()?.join("Inbox")),
            "A read-only library cannot be moved into the working Inbox");
        ensure!(old != active || Self::import_path(new).is_ok(),
            "Switch to a separate import folder before relinking outside the Inbox");
        let mut stmt = self.0.prepare("SELECT f.book,f.path,f.stamp,i.digest FROM files f
            LEFT JOIN archive_identity i ON i.book=f.book AND i.stamp=f.stamp WHERE f.visible IN (1,2)")?;
        let mut rows = stmt.query([])?;
        let mut plan = Vec::new();
        while let Some(row) = rows.next()? {
            let src = PathBuf::from(row.get::<_,String>(1)?);
            let Ok(rel) = src.strip_prefix(old) else { continue };
            ensure!(rel.components().all(|c| matches!(c,std::path::Component::Normal(_))), "Invalid relative path");
            let dst = new.join(rel);
            plan.push((row.get::<_,i64>(0)?,src,dst,row.get::<_,String>(2)?,
                row.get::<_,Option<Vec<u8>>>(3)?.context("Rescan the original location to establish file identities")?));
        }
        drop(rows);
        drop(stmt);
        ensure!(!plan.is_empty(), "No active files to relink");
        for (n,(_,_,dst,stamp,digest)) in plan.iter().enumerate() {
            validate_library(dst.parent().context("Missing parent")?)?;
            ensure!(is_private_path(dst)? && fingerprint(dst)? == *stamp && archive_digest(dst)? == *digest,
                "Replacement differs at {}. No files relinked.", dst.display());
            report(n+1,plan.len(),&dst.file_name().unwrap().to_string_lossy());
        }
        let tx = self.0.unchecked_transaction()?;
        ensure!(self.library_locations()? == roots && self.folder()? == active, "Locations changed");
        for (id,src,dst,stamp,_) in &plan {
            ensure!(fingerprint(dst)? == *stamp && tx.execute("UPDATE files SET path=?1 WHERE book=?2 AND path=?3 AND stamp=?4 AND visible IN (1,2)",
                params![dst.to_string_lossy(),id,src.to_string_lossy(),stamp])? == 1, "File changed while relinking");
        }
        roots[slot] = new.to_owned();
        tx.execute("INSERT OR REPLACE INTO settings VALUES('library_locations',?1)",[serde_json::to_string(&roots)?])?;
        if old == active {
            tx.execute("UPDATE settings SET value=?1 WHERE key='scan_folder'", [new.to_string_lossy().as_ref()])?;
        }
        tx.commit()?;
        Ok(json!({"relinked":plan.len()}))
    }

    pub fn export(&self, ids: &[i64], workers: usize, report: &Progress) -> Result<Value> {
        self.export_mode(ids, workers, report, true)
    }
    pub fn export_mode(
        &self,
        ids: &[i64],
        workers: usize,
        report: &Progress,
        embed: bool,
    ) -> Result<Value> {
        let start = Instant::now();
        let root = approved(&self.folder()?)?;
        let dest = data()?.join("Exports");
        directory(&dest)?;
        let rows = self
            .0
            .prepare("SELECT book,path,stamp,(SELECT fields FROM legacy WHERE legacy.book=files.book ORDER BY rowid DESC LIMIT 1),json_patch(coalesce((SELECT fields FROM cv_links l WHERE l.book=files.book AND l.stamp=files.stamp),'{}'),coalesce((SELECT fields FROM metadata_edits e WHERE e.book=files.book AND e.stamp=files.stamp),'{}')) FROM files WHERE visible=1 ORDER BY book")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    PathBuf::from(r.get::<_, String>(1)?),
                    r.get::<_, String>(2)?, r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let rows = rows
            .into_iter()
            .filter(|(id, _, _, _, _)| ids.is_empty() || ids.contains(id))
            .collect::<Vec<_>>();
        ensure!(
            !rows.is_empty() && (ids.is_empty() || ids.len() == rows.len()),
            "Scan first or select existing books"
        );
        let done = std::sync::atomic::AtomicUsize::new(0);
        let workers = workers.clamp(1, 6);
        let requested = self.call("transfer", &[])?;
        let mode = transfer::plan(
            requested.as_str().unwrap(),
            &root,
            &dest,
            workers.min(rows.len()),
            rows.iter()
                .filter_map(|r| r.2.split(':').next()?.parse::<u64>().ok())
                .max()
                .unwrap_or(0),
        )?;
        let tasks = rows
            .iter()
            .map(
                |(_, path, stamp, fields, edits)| -> Result<transfer::Task> {
                    let rel = path.strip_prefix(&root)?;
                    approved(path.parent().unwrap())?;
                    ensure!(
                        is_private_path(path)? && fingerprint(path)? == *stamp,
                        "Source changed, scan again"
                    );
                    let mut dir = dest.clone();
                    for c in rel.parent().unwrap().components() {
                        ensure!(matches!(c, std::path::Component::Normal(_)), "Invalid path");
                        dir.push(c);
                        directory(&dir)?;
                    }
                    let output = dir.join(rel.file_name().unwrap()).with_extension("cbz");
                    ensure!(!output.exists(), "Already exists, kept existing file");
                    let fields = if embed {
                        let mut values: Value =
                            serde_json::from_str(fields.as_deref().unwrap_or("{}"))?;
                        if let Some(changes) = edits {
                            values["overrides"] = serde_json::from_str(changes)?;
                        }
                        Some(values)
                    } else {
                        None
                    };
                    Ok(transfer::Task {
                        input: path.clone(),
                        output,
                        fields,
                    })
                },
            )
            .collect::<Vec<_>>();
        let destinations = tasks
            .iter()
            .map(|t| t.as_ref().ok().map(|t| t.output.clone()))
            .collect::<Vec<_>>();
        let result = pool(workers)?.install(|| {
            transfer::execute(tasks, mode, workers, |i| {
                report(
                    done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
                    rows.len(),
                    &rows[i].1.file_name().unwrap().to_string_lossy(),
                )
            })
        });
        let mut errors = vec![];
        let mut pages = 0;
        let mut bytes = 0;
        for (((_, path, _, _, _), r), output) in rows.iter().zip(result).zip(destinations) {
            match r {
                Ok(n) => {
                    pages += n;
                    bytes += output.unwrap().metadata()?.len();
                }
                Err(e) => errors.push(format!("{}: {e:#}", path.display())),
            }
        }
        Ok(
            json!({"requested":requested,"method":mode,"comic_info":embed,"converted":rows.len()-errors.len(),"pages":pages,"bytes":bytes,"workers":workers,"errors":errors,"folder":dest,"ms":start.elapsed().as_millis()}),
        )
    }
}
