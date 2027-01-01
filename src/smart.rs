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
    READ_PERCENTAGE,
];

pub const READ_PERCENTAGE: &str = "Read Percentage";

// CE stores a zero-based page. Page zero is also the untouched sentinel.
// Explicit completion (including Mark Read) wins over a stale bookmark.
pub fn read_percentage(book: &Value) -> u8 {
    if book["read"] == true {
        return 100;
    }
    let pages = book["pages"]
        .as_u64()
        .or_else(|| book["pages"].as_str()?.parse().ok())
        .unwrap_or(0);
    let page = book["progress"].as_u64().unwrap_or(0);
    if pages == 0 || page == 0 {
        return 0;
    }
    (((u128::from(page) + 1) * 100 / u128::from(pages)).clamp(1, 100)) as u8
}

pub fn threshold(value: &str) -> Option<u8> {
    let n = value.trim();
    if !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse::<u8>().ok().filter(|&v| v <= 100)
}

pub fn operators(field: &str) -> &'static [&'static str] {
    match field {
        "Matching Status" => &["Is", "Is Not"],
        "Search" => &["Matches"],
        READ_PERCENTAGE => &[
            "Less Than",
            "At Most",
            "Is",
            "Is Not",
            "At Least",
            "Greater Than",
        ],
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
        "Matching Status" => &[
            "New",
            "Pending",
            "Needs Review",
            "Saved for Later",
            "Matched",
        ],
        "Format" => &["CBR", "CBZ", "PDF"],
        "Read" | "Favorite" | "ComicInfo.xml" | "Organized" => &["Yes", "No"],
        _ => &[],
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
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
    pub fn matches_percentage(&self, actual: u8) -> bool {
        let Some(n) = threshold(&self.value) else {
            return false;
        };
        match self.op.as_str() {
            "Less Than" => actual < n,
            "At Most" => actual <= n,
            "Is" => actual == n,
            "Is Not" => actual != n,
            "At Least" => actual >= n,
            "Greater Than" => actual > n,
            _ => false,
        }
    }

    pub fn test(&self, b: &Value) -> bool {
        if self.field == READ_PERCENTAGE {
            return self.matches_percentage(read_percentage(b));
        }
        let f = self.field.as_str();
        if f == "Search category" {
            return Search::new(&self.value)
                .explain(b)
                .is_some_and(|(_, info)| {
                    Category::ALL
                        .into_iter()
                        .any(|c| c.label() == self.op && info.has(c))
                });
        }
        if f == "Library scope" {
            return match self.value.as_str() {
                "Recently Released" => b["store_date"].is_string(),
                "On Deck" => b["on_deck"] == true,
                "Keep Reading" => b["read"] == false && b["progress"].as_u64().unwrap_or(0) > 0,
                "Unread" => b["read"] == false,
                "Favorites" => b["favorite"] == true,
                s if s.starts_with("pub:") => b["pub"] == &s[4..],
                s if s.starts_with("folder:") => b["folder"] == &s[7..],
                _ => false,
            };
        }
        if self.op == "Has value" {
            let mut found = false;
            visit_facet(b, f, |v| found |= v == self.value);
            return found;
        }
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
            "Matching Status" => &b["matching_status"],
            "Comic Vine ID" => &b["comicvine"]["issue"],
            "Organized" => &b["organized"],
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
pub const FACETS: &[&str] = &[
    "Publisher",
    "Series",
    "Year",
    "Creator",
    "Character",
    "Story Arc",
    "Reading",
    "Writer",
    READ_PERCENTAGE,
    "Custom Fields",
    "Virtual Tags",
];
pub const TAG_FACET: usize = 10;
pub const PERCENT_FACET: usize = 8;

// Offer exactly the same tokens that a saved filter will match.
// The callback may see the same credit in several roles. The caller can
// deduplicate while building its index without allocating strings per comic.
pub fn visit_facet(book: &Value, field: &str, mut visit: impl FnMut(&str)) {
    let keys: &[&str] = match field {
        "Virtual Tags" => {
            if let Some(tags) = book["virtual_tags"].as_object() {
                for (id, value) in tags {
                    if let Some(s) = value.as_str() {
                        visit(&format!("{id}:{s}"));
                    }
                }
            }
            return;
        }
        "Custom Fields" => {
            if let Some(fields) = book["custom"].as_object() {
                for (key, value) in fields {
                    if let Some(value) = value.as_str() {
                        visit(&format!("{key} = {value}"));
                    }
                }
            }
            return;
        }
        READ_PERCENTAGE => return visit(&read_percentage(book).to_string()),
        "Reading" => {
            return visit(if book["read"] == true {
                "Finished"
            } else if book["progress"].as_u64().unwrap_or(0) > 0 {
                "In progress"
            } else {
                "Not started"
            });
        }
        "Creator" => &[
            "writer",
            "penciller",
            "inker",
            "colorist",
            "cover_artist",
            "letterer",
            "editor",
        ],
        "Writer" => &["writer"],
        "Character" => &["characters"],
        "Story Arc" => &["story_arc"],
        "Publisher" => &["pub"],
        "Series" => &["series"],
        "Year" => &["year"],
        _ => return,
    };
    for &key in keys {
        let Some(value) = book.get(key) else { continue };
        if field == "Year" && value.is_number() {
            visit(&value.to_string());
            continue;
        }
        let Some(raw) = value.as_str() else { continue };
        if matches!(field, "Publisher" | "Series" | "Year") {
            if !raw.trim().is_empty() {
                visit(raw.trim());
            }
        } else {
            for name in raw
                .split([',', ';'])
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                visit(name);
            }
        }
    }
}

pub fn facet_values(book: &Value, field: &str) -> Vec<String> {
    let mut values = Vec::new();
    visit_facet(book, field, |v| {
        if !values.iter().any(|s| s == v) {
            values.push(v.to_owned());
        }
    });
    values
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub any: bool,
    pub rules: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Query>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub negate: bool,
}

impl Rule {
    fn valid(&self) -> bool {
        if self.field == READ_PERCENTAGE {
            return operators(READ_PERCENTAGE).contains(&self.op.as_str())
                && threshold(&self.value).is_some();
        }
        if self.field == "Library scope" {
            return self.op == "Is"
                && (matches!(
                    self.value.as_str(),
                    "Recently Released" | "On Deck" | "Keep Reading" | "Unread" | "Favorites"
                ) || self.value.starts_with("pub:")
                    || self.value.starts_with("folder:"));
        }
        if self.field == "Search category" {
            return !self.value.trim().is_empty()
                && Category::ALL.into_iter().any(|c| c.label() == self.op);
        }
        if self.op == "Has value" {
            return FACETS.contains(&self.field.as_str())
                && !self.value.trim().is_empty()
                && (self.field != "Reading"
                    || matches!(
                        self.value.as_str(),
                        "Not started" | "In progress" | "Finished"
                    ));
        }
        let opts = choices(&self.field);
        FIELDS.contains(&self.field.as_str())
            && operators(&self.field).contains(&self.op.as_str())
            && (self.field == "Format" || opts.is_empty() || opts.contains(&self.value.as_str()))
            && match self.op.as_str() {
                "Is" | "Is Not" => true,
                "Greater Than" | "Less Than" => {
                    self.value.trim().parse::<f64>().is_ok_and(f64::is_finite)
                }
                _ => self.op.ends_with("Empty") || !self.value.trim().is_empty(),
            }
    }
}

impl Query {
    pub fn from_list(l: &Value) -> Result<Self> {
        if let Some(def) = l["definition"].as_str() {
            let q: Self = serde_json::from_str(def)?;
            ensure!(q.valid(), "Unsupported or incomplete Smart List rules");
            return Ok(q);
        }
        Ok(Self {
            rules: vec![Rule::new("Search", l["term"].as_str().unwrap_or_default())],
            ..Self::default()
        })
    }

    pub fn flat_editor_supported(&self) -> bool {
        !self.negate
            && self.groups.is_empty()
            && self.rules.len() <= 32
            && self
                .rules
                .iter()
                .all(|r| r.op != "Has value" && FIELDS.contains(&r.field.as_str()))
    }

    pub fn valid(&self) -> bool {
        self.check(0, &mut 256)
    }

    fn check(&self, depth: usize, remaining: &mut usize) -> bool {
        let size = self.rules.len() + self.groups.len();
        if depth > 8 || size == 0 || size > *remaining {
            return false;
        }
        *remaining -= size;
        self.rules.iter().all(Rule::valid)
            && self.groups.iter().all(|q| q.check(depth + 1, remaining))
    }

    // Empty quick filters match everything, but cannot be saved as a rule group.
    pub fn test(&self, book: &Value) -> bool {
        let mut hits = self
            .rules
            .iter()
            .map(|r| r.test(book))
            .chain(self.groups.iter().map(|g| g.test(book)));
        let matched = if self.any {
            hits.any(|hit| hit)
        } else {
            hits.all(|hit| hit)
        };
        matched != self.negate
    }

    pub fn depends_on_deck(&self) -> bool {
        self.rules
            .iter()
            .any(|r| r.field == "Library scope" && r.value == "On Deck")
            || self.groups.iter().any(Self::depends_on_deck)
    }
    pub fn depends_on_reading(&self) -> bool {
        self.rules.iter().any(|r| {
            matches!(
                r.field.as_str(),
                "Reading" | "Read" | READ_PERCENTAGE | "Library scope" | "Virtual Tags"
            )
        }) || self.groups.iter().any(Self::depends_on_reading)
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
                tx.execute(
                    "UPDATE settings SET value=json_set(value,'$.page',0) WHERE key=?1",
                    [format!("reading:{id}")],
                )?;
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
            groups: vec![],
            negate: false,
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

#[cfg(test)]
mod grouped_tests {
    use super::*;

    fn group(field: &str, values: &[&str]) -> Query {
        Query {
            any: true,
            rules: values
                .iter()
                .map(|v| Rule {
                    field: field.into(),
                    op: "Has value".into(),
                    value: (*v).into(),
                })
                .collect(),
            ..Query::default()
        }
    }

    #[test]
    fn legacy_json_and_exact_credit_tokens() -> Result<()> {
        let old = json!({"any":false,"rules":[{"field":"Read","op":"Is","value":"No"}]});
        let q = Query::from_list(&json!({"definition":old.to_string()}))?;
        assert!(q.flat_editor_supported());
        assert_eq!(serde_json::to_value(q)?, old);
        let b = json!({"writer":"Sam Lee; Jo, Kim","inker":"Jo","year":2027});
        assert_eq!(facet_values(&b, "Creator"), ["Sam Lee", "Jo", "Kim"]);
        assert!(!group("Writer", &["Sam"]).test(&b));
        assert!(group("Creator", &["Jo"]).test(&b));
        assert!(group("Year", &["2027"]).test(&b));
        Ok(())
    }

    #[test]
    fn nested_lists_round_trip_and_follow_read_status() -> Result<()> {
        let db = Store::fixture();
        let mut excluded = group("Publisher", &["DC Comics", "Image"]);
        excluded.negate = true;
        let q = Query {
            groups: vec![group("Reading", &["Not started"]), excluded],
            ..Query::default()
        };
        assert!(q.depends_on_reading() && !q.flat_editor_supported());
        let id = db.call(
            "smart-create",
            &["Grouped".into(), serde_json::to_string(&q)?],
        )?["id"]
            .to_string();
        let key = [id];
        db.call("trash", &key)?;
        db.call("restore", &key)?;
        assert_eq!(db.call("smart-results", &key)?, json!([1]));
        db.mark_books(&[(1, String::new())], false, true)?;
        assert_eq!(db.call("smart-results", &key)?, json!([]));
        Ok(())
    }

    #[test]
    fn reject_invalid_or_excessive_groups() {
        assert!(!group("Reading", &["Unread"]).valid());
        assert!(!group("Bogus", &["Yes"]).valid());
        let mut q = group("Writer", &["Sam"]);
        q.groups.push(Query::default());
        assert!(!q.valid());
        let mut q = group("Writer", &["Sam"]);
        for _ in 0..8 {
            q = Query {
                groups: vec![q],
                ..Query::default()
            };
        }
        assert!(q.valid());
        assert!(
            !Query {
                groups: vec![q],
                ..Query::default()
            }
            .valid()
        );
        assert!(!group("Year", &["2027"; 257]).valid());
    }
}

// An exact provider run wins. Keep unlinked runs separate from known volumes.
pub fn update_on_deck(books: &mut [Value]) {
    fn text<'a>(b: &'a Value, key: &str) -> &'a str {
        b[key].as_str().unwrap_or("")
    }
    fn issue(b: &Value) -> String {
        b["issue"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| b["issue"].to_string())
    }
    let mut runs = std::collections::HashMap::new();
    for (i, b) in books.iter_mut().enumerate() {
        b["on_deck"] = false.into();
        let Ok(n) = issue(b).trim().parse::<f64>() else {
            continue;
        };
        if !n.is_finite() {
            continue;
        }
        let key = if let Some(id) = b["comicvine"]["volume"].as_i64() {
            format!("cv/{id}")
        } else {
            let series = text(b, "series").trim();
            if series.is_empty() {
                continue;
            }
            format!("{series}|{}|{}", text(b, "pub"), b["vol"]).to_lowercase()
        };
        runs.entry(key).or_insert_with(Vec::new).push((n, i));
    }
    for run in runs.values_mut() {
        if run.iter().any(|&(_, i)| {
            books[i]["read"] == false && books[i]["progress"].as_u64().unwrap_or(0) > 0
        }) {
            continue;
        }
        run.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(&(last, _)) = run.iter().rev().find(|&&(_, i)| books[i]["read"] == true)
            && let Some(&(_, next)) = run.iter().find(|&&(n, _)| n > last)
        {
            books[next]["on_deck"] = true.into();
        }
    }
}

#[cfg(test)]
mod ce072 {
    use super::*;

    #[test]
    fn exported_list_membership_after_database_reopen() -> Result<()> {
        let fixture: Value = serde_json::from_str(include_str!("../tools/ce072.json"))?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("synthetic.sqlite3");
        let db = Store::init(Connection::open(&path)?, &fixture["books"].to_string())?;
        for (index, b) in fixture["books"].as_array().unwrap().iter().enumerate() {
            let id = index as i64 + 1;
            db.0.execute(
                "INSERT INTO files(path,book,stamp,cover,visible) VALUES(?1,?2,'test',X'01',1)",
                params![b["path"].as_str().unwrap(), id],
            )?;
            // Compare the mapped provider field. Missing and empty CE values map to no link.
            if let Some(issue) = b["provider"].as_i64() {
                db.0.execute(
                    "INSERT INTO cv_links VALUES(?1,'test',10,?2,'{}')",
                    params![id, issue],
                )?;
            }
        }
        let rule = |field: &str, op: &str, value: &str| Rule {
            field: field.into(),
            op: op.into(),
            value: value.into(),
        };
        let not_cbr = rule("File Path", "Does Not Contain", "cbr");
        let has_id = rule("Comic Vine ID", "Is Not Empty", "");
        let no_id = rule("Comic Vine ID", "Is Empty", "");
        let import = r"M:\Comics - To Be Imported";
        let pending = rule("Modified Info", "Is", "Yes");
        let lists = [
            (
                "Never Read",
                vec![rule("Read Percentage", "Less Than", "10")],
            ),
            (
                "Convert to CBZ",
                vec![rule("File Path", "Ends With", ".cbr")],
            ),
            (
                "Organized",
                vec![
                    rule("File Path", "Does Not Contain", import),
                    not_cbr.clone(),
                    has_id.clone(),
                ],
            ),
            ("Unscraped", vec![not_cbr.clone(), no_id]),
        ];
        let mut saved = Vec::new();
        for (name, rules) in lists {
            let id = db.save_rules(
                None,
                name,
                &Query {
                    rules,
                    ..Query::default()
                },
            )?;
            saved.push((name, id.to_string()));
        }
        // Reject unsupported conditions rather than accidentally broadening a list.
        for (name, rules) in [
            (
                "Files to update",
                vec![pending, has_id.clone(), not_cbr.clone()],
            ),
            ("Recently Added", vec![rule("Added", "In Last Days", "14")]),
            (
                "To Be Imported",
                vec![
                    rule("File Path", "Contains", import),
                    not_cbr,
                    has_id,
                    rule("Modified Info", "Is", "No"),
                ],
            ),
        ] {
            assert!(
                db.save_rules(
                    None,
                    name,
                    &Query {
                        rules,
                        ..Query::default()
                    }
                )
                .is_err(),
                "{name}"
            );
        }
        drop(db);
        let reopened = Store::init(Connection::open(&path)?, "[]")?;
        assert_eq!(reopened.call("lists", &[])?.as_array().unwrap().len(), 6);
        for (name, id) in saved {
            assert_eq!(
                reopened.call("smart-results", &[id])?,
                fixture["expected"][name],
                "{name}"
            );
        }
        Ok(())
    }
}

#[test]
fn percentage_boundaries() {
    assert_eq!(read_percentage(&json!({"pages":0,"progress":13})), 0);
    assert_eq!(read_percentage(&json!({"pages":"20","progress":0})), 0);
    assert_eq!(read_percentage(&json!({"pages":500,"progress":1})), 1);
    assert_eq!(read_percentage(&json!({"pages":"23","progress":2})), 13);
    assert_eq!(read_percentage(&json!({"pages":23,"progress":99})), 100);
    assert_eq!(read_percentage(&json!({"pages":"23","read":true})), 100);
    for (op, expected) in [
        ("Is", [false, true, false]),
        ("Is Not", [true, false, true]),
        ("At Least", [false, true, true]),
        ("Greater Than", [false, false, true]),
        ("At Most", [true, true, false]),
        ("Less Than", [true, false, false]),
    ] {
        let r = Rule {
            field: READ_PERCENTAGE.into(),
            op: op.into(),
            value: "95".into(),
        };
        assert!(r.valid());
        assert_eq!(
            [93, 94, 95].map(|page| r.test(&json!({"pages":100,"progress":page,"read":false}))),
            expected
        );
    }
    for invalid in ["", "-1", "101", "9.5", "NaN", "10%"] {
        assert!(!Rule::new(READ_PERCENTAGE, invalid).valid());
    }
}
