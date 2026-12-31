use super::*;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Listing {
    pub total: usize,
    pub items: Vec<Value>,
    seen: HashSet<i64>,
    at: i64,
}
impl Listing {
    pub fn append(&mut self, vid: i64, page: usize, at: i64, data: &Value) -> Result<bool> {
        let total = data["number_of_total_results"].as_u64().unwrap_or_default() as usize;
        ensure!(
            (1..=5000).contains(&total),
            "No usable checklist or more than 5,000 issues"
        );
        if page == 0 {
            self.total = total;
            self.at = at;
        }
        let offset = page * 100;
        ensure!(
            total == self.total
                && offset == self.items.len()
                && offset < total
                && data["offset"].as_u64().is_none_or(|n| n == offset as u64),
            "Checklist changed during lookup"
        );
        let rows = data["results"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("No issue list"))?;
        ensure!(
            rows.len() == (total - offset).min(100),
            "Incomplete volume listing"
        );
        self.at = self.at.min(at);
        for row in rows {
            let id = row["id"].as_i64().unwrap_or(0);
            ensure!(
                id > 0 && self.seen.insert(id) && row["volume"]["id"] == vid,
                "Unexpected or repeated issue in checklist"
            );
            let number = match &row["issue_number"] {
                Value::Number(n) => n.to_string(),
                x => x.as_str().unwrap_or("").trim().to_string(),
            };
            ensure!(!number.is_empty(), "Checklist contains an unnumbered entry");
            self.items.push(
                json!({"id":id,"number":number,"title":row["name"],"date":row["cover_date"],
              "cover":row["image"]["small_url"].as_str().or_else(||row["image"]["thumb_url"].as_str()),
              "extras":row["associated_images"].as_array().map_or(0,Vec::len)}),
            );
        }
        Ok(self.items.len() == total)
    }
}
impl Store {
    pub(crate) fn store_listing(&self, vid: i64, list: &Listing) -> Result<()> {
        ensure!(
            list.total > 0 && list.total == list.items.len(),
            "Incomplete checklist"
        );
        self.0.execute(
            "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)",
            params![
                format!("checklist:{vid}"),
                json!({"at":list.at,"items":list.items}).to_string()
            ],
        )?;
        Ok(())
    }
    pub fn checklists(&self) -> Result<Value> {
        let mut out = json!({"lists":{},"excluded":{}});
        let mut stmt=self.0.prepare("SELECT key,value FROM settings WHERE key GLOB 'checklist:*' OR key GLOB 'exclude-issue:*'")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let k: String = row.get(0)?;
            if let Some(id) = k.strip_prefix("checklist:") {
                if let Ok(list) = serde_json::from_str::<Value>(&row.get::<_, String>(1)?) {
                    out["lists"][id] = list;
                }
            } else if let Some(id) = k.strip_prefix("exclude-issue:") {
                out["excluded"][id] = true.into();
            }
        }
        // Manual matching may already have fetched an entire volume. Never infer
        // ownership gaps from a search count or an issue-number-only lookup.
        let mut cached=self.0.prepare("SELECT DISTINCT l.volume,c.at,c.data FROM cv_links l JOIN files f ON f.book=l.book AND f.stamp=l.stamp JOIN cv_cache c ON c.k='live|issues|volume:'||l.volume WHERE f.visible=1")?;
        let mut rows = cached.query([])?;
        while let Some(row) = rows.next()? {
            let vid: i64 = row.get(0)?;
            let key = vid.to_string();
            let at: i64 = row.get(1)?;
            if out["lists"][&key]["at"]
                .as_i64()
                .is_some_and(|saved| saved > at)
            {
                continue;
            }
            let Ok(page) = serde_json::from_str::<Value>(&row.get::<_, String>(2)?) else {
                continue;
            };
            let mut listing = Listing::default();
            if listing.append(vid, 0, at, &page).unwrap_or(false) {
                out["lists"][key] = json!({"at":at,"items":listing.items});
            }
        }
        Ok(out)
    }
    pub fn exclude_issue(&self, vid: i64, id: i64, exclude: bool) -> Result<()> {
        let key = format!("exclude-issue:{vid}:{id}");
        if exclude {
            self.0.execute(
                "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,'1')",
                [key],
            )?;
        } else {
            self.0.execute("DELETE FROM settings WHERE key=?1", [key])?;
        }
        Ok(())
    }
    pub fn compare_copies(
        &self,
        items: &[(i64, String)],
        progress: &catalog::Progress,
    ) -> Result<Value> {
        let mut result = json!({});
        for (n, (id, stamp)) in items.iter().enumerate() {
            progress(n, items.len(), "Comparing archives");
            let file: String = self.0.query_row(
                "SELECT path FROM files WHERE book=?1 AND stamp=?2 AND visible=1",
                params![id, stamp],
                |r| r.get(0),
            )?;
            let path = std::path::Path::new(&file);
            Self::verify(path, stamp)?;
            let (width, height) = archive::cover_resolution(path)?;
            let mut hash = Sha256::new();
            let mut input = std::fs::File::open(path)?;
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = std::io::Read::read(&mut input, &mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
            }
            Self::verify(path, stamp)?;
            result[id.to_string()] = json!({"stamp":stamp,"resolution":format!("{width} × {height}"),"digest":hash.finalize().iter().map(|n|format!("{n:02x}")).collect::<String>()});
        }
        Ok(json!({"comparison":result}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linked_volume_reuses_complete_cache() -> Result<()> {
        let db = Store::fixture();
        db.0.execute("INSERT INTO files VALUES('sample',1,'stamp',x'00',1)", [])?;
        db.0.execute("INSERT INTO cv_links VALUES(1,'stamp',7,101,'{}')", [])?;
        db.0.execute("INSERT INTO cv_cache VALUES('live|issues|volume:7',?1,?2)",params![now(),json!({"number_of_total_results":2,"results":[{"volume":{"id":7},"id":101,"issue_number":"1"},{"volume":{"id":7},"id":102,"issue_number":"2","image":{"small_url":"sample-cover"}}]}).to_string()])?;
        assert_eq!(
            db.checklists()?["lists"]["7"]["items"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            db.checklists()?["lists"]["7"]["items"][1]["cover"],
            "sample-cover"
        );
        let result = db.check_volume(7, &|_, _, _| {})?;
        assert_eq!(result["requests"], 0);
        assert_eq!(result["issues"], 2);
        Ok(())
    }
    #[test]
    fn complete_pages_only() -> Result<()> {
        let db = Store::fixture();
        let mut list = Listing::default();
        let mut page = json!({"number_of_total_results":101,"results":(1..=100).map(|i|json!({"id":i,"issue_number":i,"volume":{"id":7}})).collect::<Vec<_>>()});
        assert!(!list.append(7, 0, 100, &page)?);
        assert!(db.store_listing(7, &list).is_err());
        let tail = json!({"number_of_total_results":101,"results":[{"id":101,"issue_number":"½","volume":{"id":7}}]});
        assert!(list.append(7, 1, 120, &tail)?);
        db.store_listing(7, &list)?;
        db.exclude_issue(7, 101, true)?;
        let data = db.checklists()?;
        assert_eq!(data["lists"]["7"]["items"][100]["number"], "½");
        assert_eq!(data["excluded"]["7:101"], true);
        db.exclude_issue(7, 101, false)?;
        assert!(db.checklists()?["excluded"]["7:101"].is_null());
        page["results"][2]["id"] = 1.into();
        assert!(Listing::default().append(7, 0, 100, &page).is_err());
        assert!(Listing::default().append(9, 0, 100, &page).is_err());
        Ok(())
    }
}
