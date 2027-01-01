use super::*;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Recipe {
    pub base: String,
    pub patterns: [String; 2],
    pub convert: bool,
    pub scrape: bool,
    pub write: bool,
    pub organize: bool,
}
impl Default for Recipe {
    fn default() -> Self {
        Self {
            base: "Organized".into(),
            patterns: organize::DEFAULTS.map(String::from),
            convert: false,
            scrape: false,
            write: false,
            organize: true,
        }
    }
}
impl Recipe {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.convert || self.scrape || self.write || self.organize,
            "Choose at least one action"
        );
        if self.organize {
            ensure!(
                !self.patterns[1].trim().is_empty()
                    && self.patterns.iter().map(String::len).sum::<usize>() < 512,
                "Check naming patterns"
            );
            ensure!(
                !self.base.is_empty() && !self.base.contains(['{', '}']) && self.base.len() < 160,
                "Choose a relative destination folder"
            );
            let test = json!({"file":"example.cbz","series":"Example","pub":"Publisher","vol":2026,"issue":1,"title":"Title","writer":"Writer","year":2026});
            let row = self.plan(&[test]).pop().unwrap();
            ensure!(
                row["warnings"] == json!([]),
                "Invalid destination or pattern · {}",
                row["warnings"]
            );
        }
        Ok(())
    }
    pub fn plan(&self, books: &[Value]) -> Vec<Value> {
        let folder = if self.patterns[0].is_empty() {
            self.base.clone()
        } else {
            format!("{}/{}", self.base, self.patterns[0])
        };
        organize::plan(books, &folder, &self.patterns[1])
    }
}
#[derive(Clone)]
pub struct Batch {
    pub recipe: Recipe,
    pub books: Vec<Value>,
    pub root: PathBuf,
    pub preview: Vec<Value>,
}
fn fields(book: &Value) -> Result<Value> {
    let mut patch = json!({});
    for (tag, _) in archive::EDITABLE {
        for source in [&book["comicvine"]["fields"], &book["overrides"]] {
            if let Some(value) = source.get(*tag) {
                patch[*tag] = value.clone();
            }
        }
    }
    let mut values = book["ce"].as_object().cloned().unwrap_or_default();
    ensure!(
        !patch.as_object().unwrap().is_empty() || !values.is_empty(),
        "No saved metadata"
    );
    if patch != json!({}) {
        archive::validate_metadata(&patch)?;
        values.insert("overrides".into(), patch);
    }
    Ok(Value::Object(values))
}
fn safe_parent(root: &Path, path: &Path, create: bool) -> Result<()> {
    let mut folder = root.to_path_buf();
    for part in path
        .parent()
        .context("Missing parent")?
        .strip_prefix(root)?
        .components()
    {
        ensure!(matches!(part, Component::Normal(_)), "Unsafe folder");
        folder.push(part);
        if create {
            catalog::directory(&folder)?;
        } else if folder.try_exists()? {
            ensure!(
                is_private_path(&folder)? && folder.is_dir(),
                "Linked or invalid folder"
            );
        } else {
            ensure!(folder.symlink_metadata().is_err(), "Linked folder");
            break;
        }
    }
    Ok(())
}
fn path_of(b: &Value) -> Result<&Path> {
    Ok(Path::new(b["path"].as_str().context("Missing file path")?))
}
fn check(book: &Value, plan: &Value, r: &Recipe, root: &Path) -> Result<PathBuf> {
    let src = path_of(book)?;
    ensure!(
        matches!(book["format"].as_str(), Some("CBZ" | "CBR")),
        "Unsupported format"
    );
    ensure!(
        src.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(book["format"].as_str().unwrap())),
        "Unexpected extension"
    );
    safe_parent(root, src, false)?;
    Store::verify(src, book["stamp"].as_str().context("Missing file stamp")?)?;
    if r.write {
        ensure!(book["format"] == "CBZ", "Convert to CBZ before writing");
        fields(book)?;
    }
    if !r.organize {
        return Ok(src.into());
    }
    if let Some(warnings) = plan["warnings"].as_array() {
        let mut labels = warnings
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        labels.sort_unstable();
        labels.dedup();
        ensure!(labels.is_empty(), "{}", labels.join(" · "));
    }
    let dst = root.join(plan["to"].as_str().context("Missing destination")?);
    safe_parent(root, &dst, false)?;
    ensure!(dst.as_os_str().len() < 260, "Destination path too long");
    if src != dst {
        ensure!(
            !dst.try_exists()? && dst.symlink_metadata().is_err(),
            "Destination exists"
        );
    }
    Ok(dst)
}
impl Store {
    pub fn recipes(&self) -> Result<BTreeMap<String, Recipe>> {
        let raw: String = self.0.query_row(
            "SELECT coalesce((SELECT value FROM settings WHERE key='workflows'),'{}')",
            [],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&raw)?)
    }
    pub fn save_recipe(&self, key: &str, recipe: Option<&Recipe>) -> Result<()> {
        ensure!(
            key.len() <= 100 && (key.starts_with("profile:") || key.starts_with("list:")),
            "Invalid profile"
        );
        let mut all = self.recipes()?;
        if let Some(r) = recipe {
            r.validate()?;
            all.insert(key.into(), r.clone());
        } else {
            all.remove(key);
        }
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES('workflows',?1)",
            [serde_json::to_string(&all)?],
        )?;
        Ok(())
    }
    pub fn batch(&self, recipe: Recipe, books: Vec<Value>) -> Result<Batch> {
        recipe.validate()?;
        ensure!(!books.is_empty(), "No comics in this selection");
        let root = Self::import_path(&self.folder()?)?;
        let mut batch = Batch {
            recipe,
            books,
            root,
            preview: vec![],
        };
        batch.preview = self.preview_batch(&batch);
        Ok(batch)
    }
    pub fn preview_batch(&self, batch: &Batch) -> Vec<Value> {
        let r = &batch.recipe;
        let plan = r.plan(&batch.books);
        batch.books.iter().zip(plan).map(|(b,p)|{
            let mut steps=vec![];
            let convert=r.convert && b["format"]=="CBR";
            let lookup=r.scrape && matches!(b["matching_status"].as_str(),Some("New"|"Saved for Later"));
            if convert {steps.push("Convert to CBZ");}
            if lookup {steps.push("Scrape");}
            let mut to=String::new();
            let result=(||->Result<()>{
                if r.scrape && !lookup && b["matching_status"]!="Matched" {ensure!(convert,"Requires manual review or resume");return Ok(())}
                if r.write||r.organize{
                    if !lookup&&!convert{
                        let destination=check(b,&p,r,&batch.root)?;
                        if r.organize{to=p["to"].as_str().unwrap().into();}
                        if destination==path_of(b)? && !r.write{anyhow::bail!("Already organized");}
                    }else if r.organize {to="Path checked after conversion or matching".into();}
                    if r.write{steps.push("Write ComicInfo.xml");}
                    if r.organize{steps.push("Organize");}
                }
                ensure!(!steps.is_empty(),"No applicable steps");
                Ok(())
            })();
            json!({"file":b["relative"],"to":to,"steps":steps.join("  →  "),"warning":result.err().map(|e|e.to_string())})
        }).collect()
    }
    pub fn run_batch(&self, batch: Batch, report: &catalog::Progress) -> Result<Value> {
        ensure!(
            self.preview_batch(&batch) == batch.preview,
            "Files changed. Preview again."
        );
        let Batch {
            preview,
            recipe: r,
            books,
            root,
        } = batch;
        r.validate()?;
        ensure!(
            Self::import_path(&self.folder()?)? == root,
            "Import folder changed"
        );
        let mut ids = HashSet::new();
        let current = self.call("books", &[])?;
        let by_id: BTreeMap<_, _> = current
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|b| Some((b["id"].as_i64()?, b)))
            .collect();
        for b in &books {
            let id = b["id"].as_i64().context("Missing book ID")?;
            ensure!(
                ids.insert(id) && by_id.get(&id) == Some(&b),
                "Selection changed. Preview again."
            );
        }
        ensure!(!ids.is_empty(), "No selection");
        let mut errors = vec![];
        let mut converted = 0;
        let mut matched = 0;
        let mut written = 0;
        let mut moved = 0;
        let mut skipped = 0;
        let mut retry = vec![];
        for (book, row) in books.iter().zip(preview) {
            if !row["warning"].is_null() {
                ids.remove(&book["id"].as_i64().unwrap());
                retry.push(book["id"].clone());
                skipped += 1;
            }
        }
        let mut paused = String::new();
        if r.convert {
            for b in books.iter().filter(|b| b["format"] == "CBR") {
                let id = b["id"].as_i64().unwrap();
                if !ids.contains(&id) {
                    continue;
                }
                let res = self.convert_in_place(&[id], report)?;
                if res["converted"] == 1 {
                    converted += 1;
                } else {
                    ids.remove(&id);
                    errors.extend(res["errors"].as_array().unwrap().iter().cloned());
                }
            }
        }
        if r.scrape {
            let todo: Vec<_> = books
                .iter()
                .filter(|b| {
                    matches!(
                        b["matching_status"].as_str(),
                        Some("New" | "Saved for Later")
                    )
                })
                .filter_map(|b| b["id"].as_i64())
                .filter(|id| ids.contains(id))
                .collect();
            if !todo.is_empty() {
                let res = self.scrape(false, &todo, None, 540, report)?;
                matched = res["matched"].as_u64().unwrap_or_default();
                paused = res["paused"].as_str().unwrap_or_default().to_owned();
            }
        }
        let fresh = self.call("books", &[])?;
        let mut ready = vec![];
        for b in fresh.as_array().unwrap() {
            if !b["id"].as_i64().is_some_and(|id| ids.contains(&id)) {
                continue;
            }
            if r.scrape && b["matching_status"] != "Matched" {
                skipped += 1;
                continue;
            }
            ready.push(b.clone());
        }
        if r.write || r.organize {
            let plan = r.plan(&ready);
            for (i, (b, p)) in ready.iter().zip(plan).enumerate() {
                report(i, ready.len(), b["file"].as_str().unwrap_or_default());
                let result = (|| -> Result<()> {
                    let dst = check(b, &p, &r, &root)?;
                    let moving = path_of(b)? != dst;
                    if !moving && !r.write {
                        skipped += 1;
                        return Ok(());
                    }
                    self.apply_file(b, &root, &dst, r.write, None)?;
                    written += usize::from(r.write);
                    moved += usize::from(moving);
                    Ok(())
                })();
                if let Err(err) = result {
                    errors.push(json!(format!("{} · {err:#}", b["file"])));
                }
            }
            report(ready.len(), ready.len(), "Finished");
        }
        let failed = errors.len();
        let summary = format!(
            "{converted} converted · {matched} matched · {written} written · {moved} organized · {skipped} skipped · {failed} failed  {paused}"
        );
        Ok(
            json!({"workflow":summary,"retry":retry,"converted":converted,"matched":matched,"written":written,"moved":moved,"skipped":skipped,"errors":errors,"paused":paused}),
        )
    }

    pub(crate) fn write_queued(&self, b: &Value, ticket: i64) -> Result<()> {
        let root = Self::import_path(&self.folder()?)?;
        let recipe = Recipe { write: true, organize: false, ..Default::default() };
        let dst = check(b, &Value::Null, &recipe, &root)?;
        ensure!(!dst.metadata()?.permissions().readonly(), "Read-only archive");
        self.apply_file(b, &root, &dst, true, Some(ticket))
    }

    fn apply_file(&self, b: &Value, root: &Path, dst: &Path, write: bool, ticket: Option<i64>) -> Result<()> {
        let id = b["id"].as_i64().unwrap();
        let src = path_of(b)?;
        let old = b["stamp"].as_str().unwrap();
        let busy:bool=self.0.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE path=?1 COLLATE NOCASE AND book!=?2) OR EXISTS(SELECT 1 FROM book_bin WHERE path=?1 COLLATE NOCASE)",params![dst.to_string_lossy(),id],|r|r.get(0))?;
        ensure!(!busy, "Destination reserved by another library item");
        safe_parent(root, dst, true)?;
        let data = catalog::data()?;
        let tmp = tempfile::Builder::new().prefix("work-").tempdir_in(&data)?;
        let out = tmp.path().join("verified.cbz");
        let backup = data.join(format!("before-{id}.backup"));
        ensure!(!backup.try_exists()?, "Recover previous write first");
        let next = if write {
            archive::publish(src, &out, &fields(b)?)?;
            catalog::fingerprint(&out)?
        } else {
            old.to_owned()
        };
        Self::verify(src, old)?;
        if let Some(t) = ticket {
            self.verify_ticket(t)?;
        }
        let journal =
            json!({"book":id,"src":src,"dst":dst,"old":old,"next":next,"write":write,"stage":out});
        self.0.execute(
            "INSERT INTO settings VALUES('file_change',?1)",
            [journal.to_string()],
        )?;
        let result = (|| -> Result<()> {
            if write {
                publishers::move_new(src, &backup)?;
                publishers::move_new(&out, dst)?;
            } else {
                publishers::move_new(src, dst)?;
            }
            Self::verify(dst, &next)?;
            let tx = self.0.unchecked_transaction()?;
            if let Some(t) = ticket {
                self.verify_ticket(t)?;
            }
            ensure!(tx.execute("UPDATE files SET path=?1,stamp=?2 WHERE book=?3 AND path=?4 AND stamp=?5 AND visible=1",params![dst.to_string_lossy(),next,id,src.to_string_lossy(),old])?==1,"File changed during operation");
            tx.execute("UPDATE books SET data=json_set(data,'$.file',?1,'$.relative',?2,'$.folder',?3,'$.mb',?4) WHERE id=?5",params![dst.file_name().unwrap().to_string_lossy(),dst.strip_prefix(root)?.to_string_lossy(),dst.parent().unwrap().file_name().unwrap().to_string_lossy(),(dst.metadata()?.len() as f64/10485.76).round()/100.,id])?;
            if write {
                tx.execute("DELETE FROM metadata_queue WHERE book=?1 AND stamp=?2", params![id,old])?;
                tx.execute(
                    "UPDATE books SET data=json_set(data,'$.metadata',json('true')) WHERE id=?1",
                    [id],
                )?;
                for table in [
                    "custom_fields", "metadata_edits",
                    "cv_links",
                    "cv_jobs",
                    "cv_history",
                    "review_log",
                ] {
                    tx.execute(
                        &format!("UPDATE {table} SET stamp=?1 WHERE book=?2 AND stamp=?3"),
                        params![next, id, old],
                    )?;
                }
                tx.execute(
                    "INSERT OR IGNORE INTO cover_hash SELECT ?1,bits FROM cover_hash WHERE k=?2",
                    params![format!("local:{id}:{next}"), format!("local:{id}:{old}")],
                )?;
            }
            if src != dst {
                tx.execute(
                    "UPDATE books SET data=json_set(data,'$.organized',json('true')) WHERE id=?1",
                    [id],
                )?;
            }
            tx.execute(
                "UPDATE settings SET value=json_set(value,'$.committed',1) WHERE key='file_change'",
                [],
            )?;
            tx.commit()?;
            Ok(())
        })();
        self.recover_workflow()?;
        result
    }
    pub fn recover_workflow(&self) -> Result<()> {
        let raw: String = self.0.query_row(
            "SELECT coalesce((SELECT value FROM settings WHERE key='file_change'),'')",
            [],
            |r| r.get(0),
        )?;
        if raw.is_empty() {
            return Ok(());
        }
        let j: Value = serde_json::from_str(&raw)?;
        let id = j["book"].as_i64().context("Invalid file journal")?;
        let root = Self::import_path(&self.folder()?)?;
        let src = Path::new(j["src"].as_str().context("Missing source")?);
        let dst = Path::new(j["dst"].as_str().context("Missing destination")?);
        for path in [src, dst] {
            safe_parent(&root, path, false)?;
            ensure!(path.extension().is_some_and(|v|v.eq_ignore_ascii_case("cbz")||v.eq_ignore_ascii_case("cbr")),"Invalid comic path");
        }
        let old = j["old"].as_str().context("Missing fingerprint")?;
        let next = j["next"]
            .as_str()
            .context("Missing replacement fingerprint")?;
        let backup = catalog::data()?.join(format!("before-{id}.backup"));
        if j["committed"] == 1 {
            Self::verify(dst, next)?;
            if j["write"] == true && backup.try_exists()? {
                Self::verify(&backup, old)?;
                fs::remove_file(backup)?;
            }
        } else if j["write"] == true && backup.try_exists()? {
            Self::verify(&backup, old)?;
            let staged = Path::new(j["stage"].as_str().context("Missing staged path")?);
            if !staged.try_exists()? && dst.try_exists()? && Self::verify(dst, next).is_ok() {
                // Keep conflicting external changes untouched. Only discard our verified staged copy.
                let held = tempfile::tempdir_in(catalog::data()?)?;
                publishers::move_new(dst, &held.path().join("replacement"))?;
                publishers::move_new(&backup, src)?;
            } else {
                publishers::move_new(&backup, src)?;
            }
        } else if !src.try_exists()? && j["write"] == false {
            Self::verify(dst, old)?;
            publishers::move_new(dst, src)?;
        } else {
            Self::verify(src, old)?;
        }
        self.0
            .execute("DELETE FROM settings WHERE key='file_change'", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_and_bounds() -> Result<()> {
        let db = Store::fixture();
        let mut r = Recipe::default();
        for base in ["../Outside", "C:/Other", "NUL", "{series}", ""] {
            r.base = base.into();
            assert!(db.save_recipe("profile:Unsafe", Some(&r)).is_err());
        }
        r.base = "Collection".into();
        db.save_recipe("profile:Custom", Some(&r))?;
        r.write = true;
        db.save_recipe("list:5", Some(&r))?;
        db.save_recipe("profile:Custom", None)?;
        assert_eq!(db.recipes()?, BTreeMap::from([("list:5".into(), r)]));
        Ok(())
    }
    #[test]
    fn rollback_conflict_and_rescan() -> Result<()> {
        use std::io::Write;
        let db = Store::fixture();
        let root = catalog::data()?;
        catalog::directory(&root)?;
        let inbox = root.join("Inbox");
        catalog::directory(&inbox)?;
        let temp = tempfile::tempdir_in(&inbox)?;
        let file = temp.path().join("Sample 001.cbz");
        let mut z = zip::ZipWriter::new(fs::File::create(&file)?);
        z.start_file("cover.png", zip::write::SimpleFileOptions::default())?;
        z.write_all(include_bytes!("../assets/icon.png"))?;
        drop(z.finish()?);
        let bytes = fs::read(&file)?;
        let report = |_: usize, _: usize, _: &str| {};
        db.scan(Some(temp.path()), &report)?;
        let books =
            || -> Result<Vec<Value>> { Ok(db.call("books", &[])?.as_array().unwrap().clone()) };
        let id = books()?[0]["id"].as_i64().unwrap();
        db.call(
            "metadata",
            &[
                id.to_string(),
                json!({"Series":"Saved Name","Number":"1"}).to_string(),
            ],
        )?;
        let mut r = Recipe {
            patterns: ["".into(), "{series}".into()],
            write: true,
            ..Default::default()
        };
        let batch = db.batch(r.clone(), books()?)?;
        let dest = temp.path().join("Organized/Saved Name.cbz");
        fs::create_dir(dest.parent().unwrap())?;
        fs::write(&dest, b"existing")?;
        assert!(db.run_batch(batch.clone(), &report).is_err());
        assert_eq!(fs::read(&dest)?, b"existing");
        fs::rename(&dest, temp.path().join("existing.txt"))?;
        db.0.execute_batch("CREATE TRIGGER block BEFORE UPDATE ON files BEGIN SELECT RAISE(ABORT,'forced failure'); END;")?;
        let result = db.run_batch(batch, &report)?;
        assert!(
            result["errors"][0]
                .as_str()
                .unwrap()
                .contains("forced failure"),
            "{result}"
        );
        assert_eq!(fs::read(&file)?, bytes);
        assert!(!dest.exists());
        db.0.execute_batch("DROP TRIGGER block")?;
        r.organize = false;
        assert_eq!(
            db.run_batch(db.batch(r.clone(), books()?)?, &report)?["written"],
            1
        );
        let written = fs::read(&file)?;
        assert_ne!(written, bytes);
        r.write = false;
        r.organize = true;
        assert_eq!(db.run_batch(db.batch(r, books()?)?, &report)?["moved"], 1);
        assert_eq!(fs::read(dest)?, written);
        db.scan(None, &report)?;
        assert_eq!(books()?[0]["id"], id);
        assert_eq!(books()?[0]["organized"], true);
        assert!(db.removed()?.is_empty());
        Ok(())
    }
}
