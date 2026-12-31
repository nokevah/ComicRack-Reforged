//! Import only a staged CE backup. File attributes in XML are inert strings.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
};
const LIMIT: u64 = 256 << 20;
pub fn staged() -> Result<String> {
    let dir = catalog::data()?.join("Migration");
    if !dir.exists() {
        fs::create_dir(&dir)?
    }
    ensure!(is_private_path(&dir)?, "Linked migration directory");
    let xml = dir.join("ComicDb.xml");
    let zip = dir.join("ComicDb.zip");
    ensure!(
        xml.exists() != zip.exists(),
        "Place exactly one copy of ComicDb.xml or ComicDb.zip in {}",
        dir.display()
    );
    let path = if xml.exists() { xml } else { zip };
    ensure!(is_private_path(&path)?, "Linked backup");
    let file = fs::File::open(&path)?;
    let mut buf = vec![];
    if path.extension().unwrap() == "zip" {
        let mut z = zip::ZipArchive::new(file)?;
        let files = z
            .file_names()
            .filter(|n| n.eq_ignore_ascii_case("ComicDb.xml"))
            .map(String::from)
            .collect::<Vec<_>>();
        ensure!(files.len() == 1, "Expected one ComicDb.xml in ZIP root");
        z.by_name(&files[0])?
            .take(LIMIT + 1)
            .read_to_end(&mut buf)?;
    } else {
        file.take(LIMIT + 1).read_to_end(&mut buf)?;
    }
    ensure!(buf.len() as u64 <= LIMIT, "CE XML exceeds 256 MiB");
    Ok(String::from_utf8(buf)?)
}
fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}
impl Store {
    pub fn migrate(&self, xml: &str, confirm: Option<&str>) -> Result<Value> {
        let doc = roxmltree::Document::parse(xml)?;
        let root = doc.root_element();
        ensure!(
            root.has_tag_name("ComicDatabase"),
            "Expected ComicDatabase XML"
        );
        let books = root
            .children()
            .find(|n| n.has_tag_name("Books"))
            .ok_or_else(|| anyhow::anyhow!("No Books element"))?;
        let tx = self.0.unchecked_transaction()?;
        let current = self.call("books", &[])?;
        let mut digest = Sha256::new();
        digest.update(xml.as_bytes());
        digest.update(current.to_string().as_bytes());
        let token = digest
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if let Some(c) = confirm {
            ensure!(c == token, "Backup or catalogue changed. Preview again.")
        }
        let mut by_file: HashMap<String, Vec<&Value>> = HashMap::new();
        for b in current.as_array().unwrap() {
            by_file
                .entry(norm(b["file"].as_str().unwrap_or("")))
                .or_default()
                .push(b);
        }
        let mut seen = HashSet::new();
        let mut names = HashMap::new();
        let mut items = vec![];
        for node in books.children().filter(|n| n.has_tag_name("Book")) {
            let get = |name: &str| {
                node.children()
                    .find(|c| c.has_tag_name(name))
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .trim()
            };
            let id = norm(node.attribute("Id").unwrap_or_else(|| get("Id")));
            ensure!(
                !id.is_empty() && seen.insert(id.clone()),
                "Missing or duplicate CE book ID"
            );
            let name = norm(
                node.attribute("File")
                    .unwrap_or("")
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(""),
            );
            *names.entry(name.clone()).or_insert(0usize) += 1;
            let mut fields = json!({});
            for (key, tag) in [
                ("series", "Series"),
                ("title", "Title"),
                ("writer", "Writer"),
                ("pub", "Publisher"),
                ("vol", "Volume"),
                ("year", "Year"),
                ("rating", "Rating"),
                ("notes", "Notes"),
                ("tags", "Tags"),
                ("last_page", "LastPageRead"),
                ("current_page", "CurrentPage"),
                ("issue", "Number"),
            ] {
                let v = get(tag);
                if !v.is_empty() && v != "-1" {
                    fields[key] = json!(v);
                }
            }
            let pages = get("PageCount").parse::<u32>().unwrap_or(0) as u64;
            let last = get("LastPageRead").parse::<u32>().unwrap_or(0) as u64;
            items.push((
                name,
                id,
                node.range(),
                fields,
                pages > 0 && last > 0 && (last + 1) * 100 >= pages * 95,
            ));
        }
        ensure!(!items.is_empty(), "No CE Book records found");
        let lists = root.children().find(|n| n.has_tag_name("ComicLists"));
        let list_count = lists
            .map(|l| l.descendants().filter(|n| n.has_tag_name("Item")).count())
            .unwrap_or(0);
        let mut matched = 0;
        let mut examples = vec![];
        for (name, id, range, fields, read) in &items {
            let candidate = by_file
                .get(name)
                .filter(|v| !name.is_empty() && v.len() == 1 && names[name] == 1)
                .map(|v| v[0])
                .filter(|b| {
                    ["vol", "series", "issue"].iter().all(|k| {
                        let incoming = fields[*k].as_str().unwrap_or("");
                        let existing = b[*k]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| b[*k].to_string());
                        incoming.is_empty()
                            || existing.is_empty()
                            || existing == "?"
                            || norm(incoming) == norm(&existing)
                            || (*k == "issue"
                                && incoming.parse::<u32>().is_ok()
                                && incoming.parse::<u32>().ok() == existing.parse::<u32>().ok())
                    })
                });
            let book = candidate.and_then(|b| b["id"].as_i64());
            if book.is_some() {
                matched += 1;
            } else if examples.len() < 10 {
                examples.push(name);
            }
            if confirm.is_some() {
                tx.execute("INSERT INTO legacy(source_id,book,xml,fields) VALUES(?1,?2,?3,?4) ON CONFLICT(source_id) DO UPDATE SET book=excluded.book,xml=excluded.xml,fields=excluded.fields",params![id,book,&xml[range.clone()],fields.to_string()])?;
                if *read {
                    tx.execute("UPDATE books SET finished=1 WHERE id=?1", [book])?;
                }
            }
        }
        if confirm.is_some() {
            if let Some(l) = lists {
                tx.execute(
                    "INSERT OR REPLACE INTO legacy_lists VALUES(1,?1)",
                    [&xml[l.range()]],
                )?;
            }
            tx.commit()?;
        }
        Ok(
            json!({"preview":confirm.is_none(),"token":token,"records":items.len(),"matched":matched,"unmatched":items.len()-matched,"unmatched_examples":examples,"list_items":list_count}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ce_preview_and_apply() -> Result<()> {
        let db = Store::fixture();
        let xml = r#"<ComicDatabase><Books><Book Id="a" File="Z:\NeverOpen\Demo 001.cbz"><Series>Demo</Series><Title>Imported</Title><PageCount>24</PageCount><LastPageRead>23</LastPageRead></Book><Book Id="b" File="Z:\NeverOpen\Other.cbr"/></Books><ComicLists><Item Name="Old"/></ComicLists></ComicDatabase>"#;
        let preview = db.migrate(xml, None)?;
        assert_eq!(preview["matched"], 1);
        assert_eq!(preview["unmatched"], 1);
        assert_eq!(db.call("books", &[])?[0]["read"], false);
        assert!(db.migrate(xml, Some("wrong")).is_err());
        db.migrate(xml, preview["token"].as_str())?;
        let book = &db.call("books", &[])?[0];
        assert_eq!(book["read"], true);
        assert_eq!(book["title"], "Imported");
        assert!(db.removed()?.is_empty());
        assert_eq!(db.call("bin",&[])?,json!([]));
        assert_eq!(
            db.migrate(
                &xml.replace("<Series>Demo", "<Volume>1950</Volume><Series>Demo"),
                None
            )?["matched"],
            0
        );
        assert_eq!(
            db.migrate(&xml.replace("Other.cbr", "Demo 001.cbz"), None)?["matched"],
            0
        );
        Ok(())
    }
}
