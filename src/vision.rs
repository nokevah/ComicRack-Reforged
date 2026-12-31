include!("dct.rs");
fn search_title(name: &str) -> String {
    let clean = name
        .replace([':', '–', '—'], " ")
        .replace(" -", " ")
        .replace("- ", " ");
    let q = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if q.to_lowercase().starts_with("the ") {
        q[4..].into()
    } else {
        q
    }
}
pub(super) fn bits(data: &[u8]) -> Result<i64> {
    let basis = std::array::from_fn(|u| {
        std::array::from_fn(|x| ((x as f32 + 0.5) * u as f32 * std::f32::consts::PI / 32.).cos())
    });
    Ok(fingerprint(data, &basis)? as i64)
}
fn urls(issue: &Value) -> Vec<String> {
    let mut out = vec![];
    for im in std::iter::once(&issue["image"])
        .chain(issue["associated_images"].as_array().into_iter().flatten())
    {
        if let Some(url) = [
            "small_url",
            "medium_url",
            "thumb_url",
            "original_url",
            "original",
            "url",
        ]
        .iter()
        .filter_map(|k| im[k].as_str())
        .find(|s| cover_url(s).is_ok())
        {
            if !out.iter().any(|s| s == url) {
                out.push(url.to_string());
            }
        }
    }
    out
}
fn compare(p: &mut Provider, id: i64, stamp: &str, b: &Value, result: &mut Value) -> Result<()> {
    let cfg = prefs(p.db)?;
    if cfg["mode"] == "Metadata" {
        return Ok(());
    }
    let original = result["pick"].as_u64().map(|x| x as usize);
    let cap = if original.is_some() || p.limit == 0 {
        0
    } else if cfg["mode"] == "Exhaustive" {
        usize::MAX
    } else {
        cfg["limit"].as_u64().unwrap_or(2) as usize
    };
    let allow = result["reason"] == "Multiple plausible volumes or issues";
    let partial = result["reason"] == "Partial results · check manually" && result["run"].is_null();
    let rows = result["rows"]
        .as_array_mut()
        .context("Missing candidates")?;
    for r in rows.iter_mut() {
        if let Some(m) = r.as_object_mut() {
            for k in ["structure", "best_art", "distance"] {
                m.remove(k);
            }
        }
    }
    let mut tasks = vec![];
    let mut eligible = 0;
    for (n, r) in rows.iter().enumerate() {
        if original.is_some_and(|index| index != n)
            || r["issue"]["id"].is_null()
            || compatible(b, &r["volume"], &r["issue"]).is_some()
        {
            continue;
        }
        eligible += 1;
        for (j, url) in urls(&r["issue"]).into_iter().enumerate() {
            tasks.push((j, n, url))
        }
    }
    if original.is_some() {
        let mut cached = vec![];
        for task in tasks {
            if p.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM cv_cache WHERE k=?1 AND at>?2)",
                params![format!("live|cover|{}", task.2), now() - ttl(p.db)?],
                |r| r.get::<_, bool>(0),
            )? {
                cached.push(task)
            }
        }
        tasks = cached;
    }
    if tasks.is_empty() {
        return Ok(());
    }
    tasks.sort();
    let key = format!("local:{id}:{stamp}");
    let local: Option<i64> =
        p.db.query_row("SELECT bits FROM cover_hash WHERE k=?1", [&key], |r| {
            r.get(0)
        })
        .optional()?;
    let local = if let Some(x) = local {
        x
    } else {
        let data: Vec<u8> =
            p.db.query_row("SELECT cover FROM files WHERE book=?1", [id], |r| r.get(0))?;
        let Ok(x) = bits(&data) else { return Ok(()) };
        p.db.execute(
            "INSERT OR REPLACE INTO cover_hash VALUES(?1,?2)",
            params![key, x],
        )?;
        x
    };
    let local_edges =
        p.db.query_row("SELECT cover FROM files WHERE book=?1", [id], |r| {
            r.get::<_, Vec<u8>>(0)
        })
        .optional()?
        .and_then(|v| crate::structure::Edges::decode(&v).ok());
    let before = p.covers;
    let mut failed = false;
    for (_, n, url) in tasks {
        if halted(p.db)? {
            bail!("Paused · resume when ready")
        }
        let key = format!("live|cover|{url}");
        let cached: Option<i64> =
            p.db.query_row(
                "SELECT bits FROM cover_hash JOIN cv_cache USING(k) WHERE k=?1 AND at>?2",
                params![key, now() - ttl(p.db)?],
                |r| r.get(0),
            )
            .optional()?;
        let remote = if let Some(x) = cached {
            p.hits += 1;
            x
        } else {
            let data: Option<Vec<u8>> =
                p.db.query_row(
                    "SELECT data FROM cv_cache WHERE k=?1 AND at>?2",
                    params![key, now() - ttl(p.db)?],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(bytes) = data {
                p.hits += 1;
                let Ok(x) = bits(&bytes) else { continue };
                p.db.execute(
                    "INSERT OR REPLACE INTO cover_hash VALUES(?1,?2)",
                    params![key, x],
                )?;
                x
            } else {
                if p.covers - before >= cap || failed {
                    continue;
                }
                if let Err(err) = p.get("cover", &url) {
                    if halted(p.db)? || cooldown(p.db, now() * 1000, "cover")? > 38000 {
                        return Err(err);
                    }
                    failed = true;
                    continue;
                }
                p.db.query_row("SELECT bits FROM cover_hash WHERE k=?1", [&key], |r| {
                    r.get(0)
                })?
            }
        };
        let d = (remote ^ local).count_ones() as u64;
        let score = if let Some(local) = &local_edges {
            let data: Vec<u8> =
                p.db.query_row("SELECT data FROM cv_cache WHERE k=?1", [&key], |r| r.get(0))?;
            crate::structure::Edges::decode(&data)
                .ok()
                .map(|im| local.score(&im) as f64)
        } else {
            None
        };
        if score > rows[n]["structure"].as_f64()
            || (score == rows[n]["structure"].as_f64()
                && d < rows[n]["distance"].as_u64().unwrap_or(64))
        {
            rows[n]["distance"] = json!(d);
            rows[n]["structure"] = json!(score);
            rows[n]["best_art"] = json!(url);
        }
    }
    if let Some(n) = original {
        if rows[n]["structure"].as_f64().is_some_and(|s| s < 0.35)
            && rows[n]["distance"].as_u64().is_some_and(|d| d > 16)
        {
            result["pick"] = Value::Null;
            result["reason"] = json!("Cached artwork differs · check for a variant");
        }
        return Ok(());
    }
    let (minimum, max_bits, gap) = crate::structure::limits(cfg["tolerance"].as_u64().unwrap_or(1));
    let mut scores: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(n, r)| {
            if compatible(b, &r["volume"], &r["issue"]).is_some() {
                return None;
            }
            Some((r["structure"].as_f64()?, r["distance"].as_u64()?, n))
        })
        .collect();
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    if !failed
        && scores.len() == eligible
        && let Some(&(score, d, n)) = scores.first()
        && score >= minimum
        && d <= max_bits
        && ((partial
            && eligible == 1
            && rows.iter().filter(|r| r["issue"].is_object()).count() == 1)
            || (allow && eligible >= 2 && score - scores[1].0 >= gap && scores[1].1 >= d + 8))
    {
        result["pick"] = json!(n);
        result["visual"] = json!(true);
    }
    if failed {
        result["art_warning"] = json!("Cover unavailable");
    }
    Ok(())
}
impl Store {
    fn cached_review(&self) -> Result<Value> {
        let mut p = Provider {
            db: &self.0,
            demo: false,
            sent: 0,
            hits: 0,
            covers: 0,
            progress: &|_, _, _| {},
            done: 0,
            total: 0,
            limit: 0,
        };
        let mut out = vec![];
        let mut stmt=self.0.prepare("SELECT j.book,j.result FROM cv_jobs j JOIN files f USING(book,stamp) WHERE j.profile='live' AND j.state='review' AND f.visible=1 ORDER BY j.book")?;
        let records = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, raw) in records {
            let (stamp, b) = self.source(id)?;
            let mut result: Value = serde_json::from_str(&raw)?;
            result["pick"] = Value::Null;
            if result["run"].is_null() && result["rows"].is_array() {
                compare(&mut p, id, &stamp, &b, &mut result)?;
            }
            out.push(json!({"book":id,"series":b["series"],"verify":result["pick"].is_number()}));
        }
        Ok(json!({"reviews":out,"requests":p.sent,"downloads":p.covers}))
    }
}
#[test]
fn normalized_titles() {
    for s in [
        "Star Wars - Book of Boba Fett",
        "Star Wars: Book of Boba Fett",
        "Star Wars — Book of Boba Fett",
    ] {
        assert_eq!(search_title(s), "Star Wars Book of Boba Fett");
    }
    assert_eq!(search_title("The Amazing Spider-Man"), "Amazing Spider-Man");
    assert_eq!(search_title("X-Men - Red"), "X-Men Red");
}
