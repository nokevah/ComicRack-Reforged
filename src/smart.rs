use super::*;
use serde::{Deserialize, Serialize};

pub const FIELDS: &[&str] = &[
    "Format",
    "Series",
    "Publisher",
    "Year",
    "Volume",
    "Issue",
    "Title",
    "Writer",
    "File Name",
    "File Path",
    "Folder",
    "Comic Vine ID",
    "Matching Status",
    "Organized",
    "Read",
    "Favorite",
    "ComicInfo.xml",
    "Search",
    "Page Count",
    "File Size (MB)",
    "Relative Path",
    "Comic Vine Volume ID",
    "Penciller",
    "Inker",
    "Colorist",
    "Letterer",
    "Cover Artist",
    "Editor",
    "Summary",
    "Story Arc",
    "Web",
    "Month",
    "Day",
    "Genre",
    "Characters",
    "Teams",
    "Locations",
    "Imprint",
    "Issue Count",
];
pub fn operators(field: &str) -> &'static [&'static str] {
    match field {
        "Matching Status" => &["Is","Is Not"],
        "Search" => &["Matches"],
        "Read" | "Favorite" | "ComicInfo.xml" | "Organized" => &["Is", "Is Not"],
        "Year" | "Page Count" | "File Size (MB)" | "Month" | "Day" | "Issue Count" | "Issue" => &[
            "Is",
            "Is Not",
            "Greater Than",
            "Less Than",
            "Contains",
            "Does Not Contain",
            "Starts With",
            "Ends With",
            "Is Empty",
            "Is Not Empty",
        ],
        _ => &[
            "Is",
            "Is Not",
            "Contains",
            "Does Not Contain",
            "Starts With",
            "Ends With",
            "Is Empty",
            "Is Not Empty",
        ],
    }
}
pub fn choices(field: &str) -> &'static [&'static str] {
    match field {
        "Matching Status" => &["New","Pending","Needs Review","Saved for Later","Matched"],
        "Format" => &["CBR", "CBZ", "PDF"],
        "Read" | "Favorite" | "ComicInfo.xml" | "Organized" => &["Yes", "No"],
        _ => &[],
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Rule {
    pub field: String,
    pub op: String,
    pub value: String,
}
impl Rule {
    pub fn new(field: &str, value: &str) -> Self {
        Self {
            field: field.into(),
            op: operators(field)[0].into(),
            value: value.into(),
        }
    }
    pub fn test(&self, b: &Value) -> bool {
        let f = self.field.as_str();
        let v = match f {
            "Search" => return matches(b, &self.value),
            "Page Count" => &b["pages"],
            "File Size (MB)" => &b["mb"],
            "Relative Path" => &b["relative"],
            "Comic Vine Volume ID" => &b["comicvine"]["volume"],
            "Cover Artist" => &b["cover_artist"],
            "Story Arc" => &b["story_arc"],
            "Issue Count" => &b["count"],
            "Format" => &b["format"],
            "Series" => &b["series"],
            "Publisher" => &b["pub"],
            "Year" => &b["year"],
            "Volume" => &b["vol"],
            "Issue" => &b["issue"],
            "Title" => &b["title"],
            "Writer" => &b["writer"],
            "File Name" => &b["file"],
            "File Path" => &b["path"],
            "Folder" => &b["folder"],
            "Matching Status"=>&b["matching_status"],
            "Comic Vine ID" => &b["comicvine"]["issue"],
            "Organized"=>&b["organized"],
            "Read" => &b["read"],
            "Favorite" => &b["favorite"],
            "ComicInfo.xml" => &b["metadata"],
            _ if FIELDS.contains(&f) => &b[f.to_ascii_lowercase()],
            _ => return false,
        };
        let val = match v {
            Value::Bool(x) => if *x { "yes" } else { "no" }.to_owned(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.trim().to_lowercase(),
            _ if f == "Format" => b["file"]
                .as_str()
                .and_then(|s| s.rsplit_once('.'))
                .map_or(String::new(), |(_, ext)| ext.to_lowercase()),
            _ => String::new(),
        };
        let needle = self.value.trim().to_lowercase();
        match self.op.as_str() {
            "Greater Than" | "Less Than" => match (val.parse::<f64>(), needle.parse::<f64>()) {
                (Ok(a), Ok(b)) => {
                    if self.op == "Greater Than" {
                        a > b
                    } else {
                        a < b
                    }
                }
                _ => false,
            },
            "Is" => val == needle,
            "Is Not" => val != needle,
            "Contains" => val.contains(&needle),
            "Does Not Contain" => !val.contains(&needle),
            "Starts With" => val.starts_with(&needle),
            "Ends With" => val.ends_with(&needle),
            "Is Empty" => val.is_empty(),
            "Is Not Empty" => !val.is_empty(),
            _ => false,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Query {
    pub any: bool,
    pub rules: Vec<Rule>,
}
impl Query {
    pub fn from_list(l: &Value) -> Result<Self> {
        if let Some(def) = l["definition"].as_str() {
            return Ok(serde_json::from_str(def)?);
        }
        Ok(Self {
            any: false,
            rules: vec![Rule::new("Search", l["term"].as_str().unwrap_or_default())],
        })
    }
    pub fn valid(&self) -> bool {
        (1..=32).contains(&self.rules.len())
            && self.rules.iter().all(|r| {
                let opts = choices(&r.field);
                FIELDS.contains(&r.field.as_str())
                    && operators(&r.field).contains(&r.op.as_str())
                    && (r.field == "Format" || opts.is_empty() || opts.contains(&r.value.as_str()))
                    && match r.op.as_str() {
                        "Is" | "Is Not" => true,
                        "Greater Than" | "Less Than" => {
                            r.value.trim().parse::<f64>().is_ok_and(f64::is_finite)
                        }
                        _ => r.op.ends_with("Empty") || !r.value.trim().is_empty(),
                    }
            })
    }
    pub fn test(&self, b: &Value) -> bool {
        if self.any {
            self.rules.iter().any(|r| r.test(b))
        } else {
            self.rules.iter().all(|r| r.test(b))
        }
    }
}
impl Store {
    pub fn save_rules(&self, id: Option<i64>, name: &str, q: &Query) -> Result<i64> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.len() <= 240,
            "Enter a list name up to 240 bytes"
        );
        ensure!(q.valid(), "Complete each rule");
        let tx = self.0.unchecked_transaction()?;
        let id = if let Some(id) = id {
            ensure!(
                tx.execute(
                    "UPDATE lists SET name=?1,term='' WHERE id=?2 AND deleted IS NULL",
                    params![name, id]
                )? == 1,
                "List no longer exists"
            );
            id
        } else {
            tx.execute("INSERT INTO lists(name,term) VALUES(?1,'')", [name])?;
            tx.last_insert_rowid()
        };
        tx.execute(
            "INSERT OR REPLACE INTO smart_rules VALUES(?1,?2)",
            params![id, serde_json::to_string(q)?],
        )?;
        tx.commit()?;
        Ok(id)
    }
    pub fn verify_selection(&self, items: &[(i64, String)]) -> Result<()> {
        let mut check = self
            .0
            .prepare("SELECT stamp FROM files WHERE book=?1 AND visible=1")?;
        for (id, stamp) in items {
            if !stamp.is_empty() {
                ensure!(
                    check.query_row([id], |r| r.get::<_, String>(0))? == *stamp,
                    "The catalogue changed. Refresh your selection."
                );
            }
        }
        Ok(())
    }
    pub fn mark_books(&self, items: &[(i64, String)], favorite: bool, value: bool) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let column = if favorite { "fav" } else { "finished" };
        let sql = format!(
            "UPDATE books SET {column}=?1 WHERE id=?2 AND coalesce((SELECT stamp FROM files WHERE book=?2 AND visible=1),'')=?3"
        );
        for (id, stamp) in items {
            ensure!(
                tx.execute(&sql, params![value, id, stamp])? == 1,
                "Selection changed. Refresh and try again."
            );
            if !favorite && !value {
                tx.execute("UPDATE settings SET value=json_set(value,'$.page',0) WHERE key=?1",[format!("reading:{id}")])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_and_batch() -> Result<()> {
        let db = Store::fixture();
        let b = db.call("books", &[])?[0].clone();
        let mut q = Query {
            any: false,
            rules: vec![Rule::new("Format", "CBZ"), Rule::new("Read", "No")],
        };
        assert!(q.test(&b));
        let id = db.save_rules(None, "Unread archives", &q)?;
        assert!(db.save_rules(None, "UNREAD ARCHIVES", &q).is_err());
        let key = [id.to_string()];
        db.call("trash", &key)?;
        db.call("restore", &key)?;
        let restored = Query::from_list(&db.call("lists", &[])?[2])?;
        assert!(restored.test(&b));
        assert!(
            db.mark_books(&[(1, String::new()), (999, String::new())], false, true)
                .is_err()
        );
        assert_eq!(db.call("books", &[])?[0]["read"], false);
        db.mark_books(&[(1, String::new())], false, true)?;
        let read = db.call("books", &[])?[0].clone();
        assert!(!restored.test(&read));
        q.any = true;
        assert!(q.test(&read));
        assert!(
            !Rule {
                field: "File Path".into(),
                op: "Does Not Contain".into(),
                value: "cbr".into()
            }
            .test(&json!({"path":"CBR/Issue.cbz"}))
        );
        Ok(())
    }
}

#[test]
fn custom_formats_and_numeric_comparisons() {
    let book = json!({"file":"Demo.CB7","pages":"42"});
    assert!(Rule::new("Format", "cb7").test(&book));
    let mut rule = Rule::new("Page Count", "9");
    rule.op = "Greater Than".into();
    assert!(rule.test(&book));
    assert!(!rule.test(&json!({})));
}
