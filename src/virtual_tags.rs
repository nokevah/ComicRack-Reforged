//! Catalogue-local templates. Only literal text and named substitutions are evaluated.
use crate::{ISSUE_FIELDS, Store, smart};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::params;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub format: String,
    pub enabled: bool,
}
#[derive(Clone, Default)]
pub struct Tags {
    pub defs: BTreeMap<i64, Tag>,
    order: Vec<i64>,
    parts: BTreeMap<i64, Vec<Part>>,
}
#[derive(Clone)]
enum Part {
    Text(String),
    Field(&'static str),
    Custom(String),
    Ref(i64),
    Reading,
    Percent,
}

fn parse(mut text: &str) -> Result<Vec<Part>> {
    ensure!(
        text.len() <= 512 && !text.chars().any(char::is_control),
        "Use a single line up to 512 bytes."
    );
    let mut parts = vec![];
    while let Some((prefix, tail)) = text.split_once('{') {
        ensure!(!prefix.contains('}'), "Unexpected closing brace.");
        if !prefix.is_empty() {
            parts.push(Part::Text(prefix.into()));
        }
        let (raw, rest) = tail
            .split_once('}')
            .context("Close the field with a right brace.")?;
        let key = raw.trim();
        ensure!(!key.contains('{'), "Nested braces are invalid.");
        let part = if let Some(id) = key.strip_prefix("Tag:") {
            Part::Ref(
                id.trim()
                    .parse()
                    .context("Use a tag number, such as {Tag:1}.")?,
            )
        } else if let Some(name) = key.strip_prefix("Custom:") {
            ensure!(!name.trim().is_empty(), "Enter a custom field name.");
            Part::Custom(name.trim().into())
        } else {
            match key {
                "Issue" => Part::Field("issue"),
                "Format" => Part::Field("format"),
                "Pages" => Part::Field("pages"),
                "Reading" => Part::Reading,
                "Read Percentage" => Part::Percent,
                _ => Part::Field(
                    ISSUE_FIELDS
                        .iter()
                        .find(|(label, _)| label.eq_ignore_ascii_case(key))
                        .map(|p| p.1)
                        .with_context(|| format!("Unknown field {{{key}}}."))?,
                ),
            }
        };
        parts.push(part);
        text = rest;
    }
    ensure!(!text.contains('}'), "Unexpected closing brace.");
    ensure!(
        parts.iter().any(|p| !matches!(p, Part::Text(_))),
        "Include a field such as {{Series}}."
    );
    if !text.is_empty() {
        parts.push(Part::Text(text.into()));
    }
    Ok(parts)
}

impl Tags {
    pub fn dependencies(&self, id: i64) -> impl Iterator<Item = i64> + '_ {
        self.parts
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|p| if let Part::Ref(n) = p { Some(*n) } else { None })
    }
    fn compile(&mut self) -> Result<()> {
        self.parts.clear();
        self.order.clear();
        for (&id, tag) in &self.defs {
            self.parts.insert(id, parse(&tag.format)?);
        }
        let mut pending: BTreeSet<_> = self.defs.keys().copied().collect();
        while !pending.is_empty() {
            let before = pending.len();
            for id in pending.clone() {
                let mut ready = true;
                for dep in self.dependencies(id) {
                    let parent = self
                        .defs
                        .get(&dep)
                        .with_context(|| format!("Tag {dep} does not exist."))?;
                    ensure!(
                        !self.defs[&id].enabled || parent.enabled,
                        "{} needs {} enabled.",
                        self.defs[&id].name,
                        parent.name
                    );
                    ready &= !pending.contains(&dep);
                }
                if ready {
                    self.order.push(id);
                    pending.remove(&id);
                }
            }
            ensure!(
                before != pending.len(),
                "Circular tag reference. Check the linked tags."
            );
        }
        Ok(())
    }
    pub fn with_tag(&self, tag: Tag) -> Result<Self> {
        ensure!(
            !tag.name.trim().is_empty()
                && tag.name.chars().count() <= 64
                && !tag.name.chars().any(char::is_control),
            "Enter a name up to 64 characters."
        );
        ensure!(
            !self
                .defs
                .values()
                .any(|t| t.id != tag.id && t.name.to_lowercase() == tag.name.to_lowercase()),
            "That tag name is in use."
        );
        let mut tags = self.clone();
        tags.defs.insert(tag.id, tag);
        tags.compile()?;
        Ok(tags)
    }
    pub fn values(&self, b: &Value) -> BTreeMap<i64, String> {
        let mut result: BTreeMap<i64, String> = BTreeMap::new();
        'tag: for &id in &self.order {
            if !self.defs[&id].enabled {
                continue;
            }
            let mut text = String::new();
            for part in &self.parts[&id] {
                let start = text.len();
                match part {
                    Part::Text(s) => text.push_str(s),
                    Part::Field(key) => match &b[*key] {
                        Value::String(s) if s.trim() != "?" => text.push_str(s.trim()),
                        Value::Number(n) => text.push_str(&n.to_string()),
                        _ => continue 'tag,
                    },
                    Part::Custom(key) => {
                        text.push_str(b["custom"][key.as_str()].as_str().unwrap_or_default())
                    }
                    Part::Ref(n) => {
                        if let Some(s) = result.get(n) {
                            text.push_str(s)
                        }
                    }
                    Part::Reading => smart::visit_facet(b, "Reading", |v| text.push_str(v)),
                    Part::Percent => text.push_str(&smart::read_percentage(b).to_string()),
                }
                if start == text.len() || text.len() > 1024 {
                    continue 'tag;
                }
            }
            result.insert(id, text);
        }
        result
    }
    pub fn apply(&self, b: &mut Value) {
        if self.defs.is_empty() {
            return;
        }
        let values = self.values(b);
        b["virtual_tags"] = serde_json::json!(values);
    }
    pub fn display(&self, i: usize, v: &str) -> String {
        if i == smart::TAG_FACET {
            self.label(v)
        } else {
            v.to_owned()
        }
    }
    pub fn label(&self, token: &str) -> String {
        if let Some((id, value)) = token.split_once(':')
            && let Ok(id) = id.parse::<i64>()
            && let Some(tag) = self.defs.get(&id)
        {
            format!(
                "{}{} = {value}",
                tag.name,
                if tag.enabled { "" } else { " (disabled)" }
            )
        } else {
            format!("Missing tag · {token}")
        }
    }
}

impl Store {
    pub fn virtual_tags(&self) -> Result<Tags> {
        let mut tags = Tags::default();
        let mut stmt = self
            .0
            .prepare("SELECT id,name,caption,enabled FROM virtual_tags")?;
        for row in stmt.query_map([], |r| {
            Ok(Tag {
                id: r.get(0)?,
                name: r.get(1)?,
                format: r.get(2)?,
                enabled: r.get(3)?,
            })
        })? {
            let tag = row?;
            tags.defs.insert(tag.id, tag);
        }
        tags.compile()?;
        Ok(tags)
    }
    pub fn save_tag(&self, mut tag: Tag) -> Result<i64> {
        let tx = self.0.unchecked_transaction()?;
        let tags = self.virtual_tags()?;
        let new = tag.id == 0;
        if new {
            tag.id = tags.defs.keys().next_back().copied().unwrap_or(0) + 1;
        } else if !tags.defs.contains_key(&tag.id) {
            bail!("Tag no longer exists.")
        }
        tag.name = tag.name.trim().into();
        tag.format = tag.format.trim().into();
        tags.with_tag(tag.clone())?;
        tx.execute("INSERT INTO virtual_tags(id,name,caption,enabled) VALUES(?1,?2,?3,?4)
            ON CONFLICT(id) DO UPDATE SET name=excluded.name,caption=excluded.caption,enabled=excluded.enabled",
            params![tag.id,tag.name,tag.format,tag.enabled])?;
        tx.commit()?;
        Ok(tag.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn tag(id: i64, name: &str, format: &str) -> Tag {
        Tag {
            id,
            name: name.into(),
            format: format.into(),
            enabled: true,
        }
    }
    #[test]
    fn reopen_tags() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("tags.sqlite3");
        let db = Store::init(rusqlite::Connection::open(&path)?, r#"[{"series":"Demo"}]"#)?;
        db.save_tag(tag(0, "Series label", "{Series}"))?;
        drop(db);
        let db = Store::init(rusqlite::Connection::open(&path)?, "[]")?;
        assert_eq!(db.call("books", &[])?[0]["virtual_tags"]["1"], "Demo");
        Ok(())
    }
    #[test]
    fn saved_tag_identity_and_dependencies() -> Result<()> {
        let db = Store::fixture();
        let id = db.save_tag(tag(0, "Edition", "{Publisher} · {Year}"))?;
        assert_eq!(id, 1);
        let nested = db.save_tag(tag(0, "Label", "{Tag:1} / {Series} #{Issue}"))?;
        let q = smart::Query {
            rules: vec![smart::Rule {
                field: "Virtual Tags".into(),
                op: "Has value".into(),
                value: "1:Example · 2025".into(),
            }],
            ..Default::default()
        };
        let list = db.save_rules(None, "Test", &q)?.to_string();
        let hits = || db.call("smart-results", std::slice::from_ref(&list));
        assert_eq!(hits()?, json!([1]));
        db.save_tag(tag(id, "Release", "{Publisher} · {Year}"))?;
        assert_eq!(hits()?, json!([1]));
        assert_eq!(
            db.call("books", &[])?[0]["virtual_tags"]["2"],
            "Example · 2025 / Demo #1"
        );
        assert!(db.save_tag(tag(id, "Circular", "{Tag:2}")).is_err());
        assert!(db.save_tag(tag(0, "Bad", "{Tag:27}")).is_err());
        assert!(db.save_tag(tag(0, "Bad", "{NoSuchField}")).is_err());
        assert!(db.save_tag(tag(0, "release", "{Series}")).is_err());
        let mut off = db.virtual_tags()?.defs[&id].clone();
        off.enabled = false;
        assert!(db.save_tag(off.clone()).is_err());
        let mut child = db.virtual_tags()?.defs[&nested].clone();
        child.enabled = false;
        db.save_tag(child)?;
        db.save_tag(off)?;
        assert_eq!(hits()?, json!([]));
        assert!(db.save_tag(tag(nested, "Child", "{Tag:1}")).is_err());
        Ok(())
    }
    #[test]
    fn custom_and_reading_are_computed() -> Result<()> {
        let tags = Tags::default().with_tag(tag(
            1,
            "Progress",
            "{Custom:Box} · {Reading} {Read Percentage}%",
        ))?;
        let mut b = json!({"pages":"20","progress":9});
        assert!(tags.values(&b).is_empty());
        b["custom"] = json!({"Box":"{Title}"});
        assert_eq!(tags.values(&b)[&1], "{Title} · In progress 50%");
        b["read"] = true.into();
        assert_eq!(tags.values(&b)[&1], "{Title} · Finished 100%");
        Ok(())
    }
}
