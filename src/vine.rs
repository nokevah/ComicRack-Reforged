include!("provider.rs");
include!("vision.rs");
fn scope(b: &Value) -> String {
    json!([
        b["parent"],
        norm(&string(&b["series"])),
        string(&b["vol"]),
        norm(&string(&b["pub"]))
    ])
    .to_string()
}
fn pack_date(b: &Value) -> Option<String> {
    let dir = std::path::Path::new(b["parent"].as_str()?)
        .ancestors()
        .find_map(|p| p.file_name()?.to_str()?.strip_suffix(" Weekly Pack"))?;
    if dir.len() != 10
        || !dir.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'.'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return None;
    }
    Some(dir.replace('.', "-"))
}
fn compatible(b: &Value, v: &Value, i: &Value) -> Option<&'static str> {
    if norm(&string(&v["name"])) != norm(&string(&b["series"])) {
        return Some("Different series");
    }
    if number(&string(&i["issue_number"])) != number(&string(&b["issue"])) {
        return Some("Different issue");
    }
    if v["id"] != i["volume"]["id"] {
        return Some("Different volume ID");
    }
    let canonical = |s: String| match norm(&s).as_str() {
        "imagecomics" => "image".to_owned(),
        "marvelcomics" => "marvel".to_owned(),
        "dccomics" => "dc".to_owned(),
        "darkhorsecomics" => "darkhorse".to_owned(),
        "idwpublishing" => "idw".to_owned(),
        _ => norm(&s),
    };
    let publisher = canonical(string(&b["pub"]));
    if !publisher.is_empty()
        && publisher != "other"
        && publisher != canonical(string(&v["publisher"]["name"]))
    {
        return Some("Publisher differs");
    }
    let start = string(&v["start_year"]);
    let vol = string(&b["vol"]);
    if !vol.is_empty() && vol != start {
        return Some("Volume differs");
    }
    let date = string(&i["cover_date"]);
    let year = string(&b["year"]);
    if !year.is_empty()
        && !date.starts_with(&format!("{year}-"))
        && !string(&i["store_date"]).starts_with(&format!("{year}-"))
    {
        return Some("Check issue year");
    }
    if year.is_empty() && vol.is_empty() {
        return Some("No local issue year or volume");
    }
    if let (Ok(s), Ok(y)) = (start.parse::<i32>(), year.parse::<i32>())
        && s > y
    {
        return Some("Issue predates volume");
    }
    None
}
fn metadata(v: &Value, i: &Value) -> Result<Value> {
    let mut out = json!({});
    for (k, val) in [
        ("Series", &v["name"]),
        ("Number", &i["issue_number"]),
        ("Publisher", &v["publisher"]["name"]),
        ("Title", &i["name"]),
        ("Summary", &i["deck"]),
        ("Web", &i["site_detail_url"]),
    ] {
        let s = string(val);
        if !s.is_empty() && (k != "Web" || s.starts_with("https://comicvine.gamespot.com/")) {
            out[k] = json!(s);
        }
    }
    let vol = string(&v["start_year"]);
    if vol.parse::<u16>().is_ok_and(|y| y > 0) {
        out["Volume"] = json!(vol);
    }
    for (k, s) in ["Year", "Month", "Day"]
        .into_iter()
        .zip(string(&i["cover_date"]).split('-'))
    {
        if let Ok(n) = s.parse::<u16>()
            && n > 0
        {
            out[k] = json!(n.to_string());
        }
    }
    for (field, tag) in [
        ("character_credits", "Characters"),
        ("team_credits", "Teams"),
        ("location_credits", "Locations"),
        ("story_arc_credits", "StoryArc"),
    ] {
        let list = i[field]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| string(&x["name"]))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if !list.is_empty() {
            out[tag] = json!(list.join(", "));
        }
    }
    for p in i["person_credits"].as_array().into_iter().flatten() {
        let name = string(&p["name"]);
        if name.is_empty() {
            continue;
        }
        for role in string(&p["role"]).to_lowercase().split(',') {
            let tag = match role.trim() {
                "writer" => "Writer",
                "penciler" | "penciller" => "Penciller",
                "inker" => "Inker",
                "colorist" => "Colorist",
                "letterer" => "Letterer",
                "editor" => "Editor",
                "cover" | "cover artist" => "CoverArtist",
                _ => continue,
            };
            let old = string(&out[tag]);
            if !old.split(", ").any(|s| s == name) {
                out[tag] = json!(if old.is_empty() {
                    name.clone()
                } else {
                    format!("{old}, {name}")
                });
            }
        }
    }
    archive::validate_metadata(&out)?;
    Ok(out)
}
fn fixture(path: &str, query: &str) -> Result<Value> {
    // Synthetic IDs, never eligible for the live profile or XML.
    let mut volumes = vec![];
    let mut issues = vec![];
    for (id, name, year, pubname, nums, date) in [
        (1, "Absolute Superman", 2024, "DC Comics", "22", "2027"),
        (2, "Absolute Flash", 2025, "DC Comics", "1 2 22", "2027"),
        (3, "The Amazing Spider-Man", 2025, "Marvel", "1 2", "2026"),
        (
            4,
            "The Amazing Spider-Man",
            2025,
            "Marvel",
            "1005 1006",
            "2026",
        ),
        (5, "Batman", 2016, "DC Comics", "1", "2016"),
        (6, "Batman", 2025, "DC Comics", "1", "2025"),
        (7, "Capes", 2025, "Image Comics", "14", "2026"),
        (8, "Feral", 2024, "Image Comics", "29", "2026"),
        (9, "Ghost Pepper", 2025, "Image Comics", "18", "2026"),
        (10, "Hornsby & Halo", 2024, "Image Comics", "18", "2026"),
        (11, "Hyde Street", 2024, "Image Comics", "14", "2026"),
        (
            12,
            "If Destruction Be Our Lot",
            2026,
            "Image Comics",
            "7",
            "2026",
        ),
        (13, "Ofiusa", 2026, "Example", "4", "2026"),
        (14, "Radiant Black", 2021, "Image Comics", "45", "2026"),
        (15, "Terminal", 2026, "Example", "6", "2026"),
        (16, "The Eye Collector", 2026, "Example", "7", "2026"),
        (17, "Terminal", 2026, "Example", "6", "2026"),
    ] {
        if path == "search"
            && (norm(query) == norm(name) || (norm(query) == "absoluteflash" && id == 1))
        {
            volumes.push(json!({"id":id,"name":name,"start_year":year.to_string(),"publisher":{"name":pubname},"count_of_issues":if id==4{42}else{nums.split_whitespace().count()}}));
        }
        for n in nums.split_whitespace() {
            let iid = id * 10000 + n.parse::<i64>()?;
            let issue = json!({"id":iid,"volume":{"id":id},"issue_number":n,"name":"Offline sample","cover_date":format!("{date}-12-01"),"person_credits":[{"role":"writer","name":"Sample writer"}]});
            if path == format!("issue/4000-{iid}") {
                return Ok(json!({"results":issue}));
            }
            if path == "issues"
                && (query == format!("volume:{id},issue_number:{n}")
                    || query == format!("volume:{id}"))
            {
                issues.push(issue)
            }
        }
    }
    let rows = if path == "search" { volumes } else { issues };
    Ok(json!({"number_of_total_results":rows.len(),"results":rows}))
}
fn candidates(p: &mut Provider, b: &Value, query: &str) -> Result<Value> {
    filtered_candidates(p, b, query, None)
}
fn checked_issue(b: &Value) -> Result<String> {
    let issue = number(&string(&b["issue"]));
    ensure!(
        !issue.is_empty()
            && issue
                .chars()
                .all(|c| c.is_alphanumeric() || ".-/½".contains(c)),
        "Unsupported issue number"
    );
    Ok(issue)
}
fn filtered_candidates(
    p: &mut Provider,
    b: &Value,
    query: &str,
    filter: Option<(&publishers::Rules, i64)>,
) -> Result<Value> {
    let issue = checked_issue(b)?;
    let run: Option<i64> =
        p.db.query_row(
            "SELECT volume FROM cv_runs WHERE profile=?1 AND scope=?2",
            params![profile(p.demo), scope(b)],
            |r| r.get(0),
        )
        .optional()?;
    // A confirmed run can skip unrelated volumes only when the local volume is explicit.
    let pinned = run.is_some()
        && !string(&b["vol"]).is_empty()
        && norm(query) == norm(&string(&b["series"]));
    let search = p.get("search", &search_title(query))?;
    let all = search["results"].as_array().context("Missing volumes")?;
    let mut rows = vec![];
    let mut viable = vec![];
    let mut seen = HashSet::new();
    let mut incomplete = search["number_of_total_results"]
        .as_u64()
        .unwrap_or(u64::MAX)
        > all.len() as u64;
    let pinned = pinned && all.iter().any(|v| v["id"].as_i64() == run);
    if pinned {
        incomplete = false;
    }
    let weekly = pack_date(b);
    let mut ranked = all.iter().collect::<Vec<_>>();
    if weekly.is_some() {
        let num = issue.parse::<i64>().unwrap_or(0);
        ranked.sort_by_key(|v| {
            let yr = string(&v["start_year"]).parse::<i64>().unwrap_or(0);
            let total = v["count_of_issues"].as_i64().unwrap_or(0);
            let publisher = norm(&string(&b["pub"]));
            let mismatch = publisher != "other"
                && !publisher.is_empty()
                && publisher.trim_end_matches("comics")
                    != norm(&string(&v["publisher"]["name"])).trim_end_matches("comics");
            (
                norm(&string(&v["name"])) != norm(query),
                mismatch,
                total != num,
                std::cmp::Reverse(yr),
            )
        });
    }
    let mut checked = 0;
    let mut dated = vec![];
    for v in ranked {
        let Some(id) = v["id"].as_i64() else {
            incomplete = true;
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        if let Some((rules, book)) = filter
            && rules.excludes(
                &publishers::publisher(&string(&v["publisher"]["name"])),
                book,
            )
        {
            rows.push(json!({"volume":v,"reason":"Excluded publisher"}));
            continue;
        }
        if pinned && Some(id) != run {
            rows.push(json!({"volume":v,"reason":"Outside your confirmed volume"}));
            continue;
        }
        if norm(&string(&v["name"])) != norm(query) || checked >= 8 {
            if checked >= 8 && norm(&string(&v["name"])) == norm(query) {
                incomplete = true;
            }
            rows.push(json!({"volume":v,"reason":"Volume only · refine search"}));
            continue;
        }
        if weekly.is_some() && !dated.is_empty() {
            let yr = string(&v["start_year"]).parse::<i32>().unwrap_or_default();
            let year = string(&b["year"]).parse::<i32>().unwrap_or_default();
            let wanted = norm(&string(&b["pub"]));
            let foreign = wanted != "other"
                && !wanted.is_empty()
                && wanted.trim_end_matches("comics")
                    != norm(&string(&v["publisher"]["name"])).trim_end_matches("comics");
            if foreign
                || (yr > 0
                    && year - yr > 12
                    && v["count_of_issues"].as_i64() != issue.parse::<i64>().ok())
            {
                rows.push(json!({"volume":v,"reason":"Lower priority after exact release date"}));
                continue;
            }
        }
        checked += 1;
        let data = p.get("issues", &format!("volume:{id},issue_number:{issue}"))?;
        let items = data["results"].as_array().context("Missing issues")?;
        incomplete |=
            data["number_of_total_results"].as_u64().unwrap_or(u64::MAX) > items.len() as u64;
        let mut found = false;
        for i in items {
            if i["volume"]["id"] != id
                || number(&string(&i["issue_number"])) != issue
                || i["id"].as_i64().is_none()
            {
                continue;
            }
            found = true;
            let reason = compatible(b, v, i);
            if reason.is_none()
                && weekly
                    .as_deref()
                    .is_some_and(|date| i["store_date"] == date)
            {
                dated.push(rows.len());
            }
            if reason.is_none() || (reason == Some("Check issue year") && i["store_date"].is_null())
            {
                viable.push(rows.len());
            }
            rows.push(
                json!({"volume":v,"issue":i,"reason":reason.unwrap_or("Exact series and issue")}),
            );
        }
        if !found {
            rows.push(json!({"volume":v,"reason":"No verified issue in this volume"}));
        }
    }
    if let Some(saved) = run
        && !string(&b["vol"]).is_empty()
    {
        viable.retain(|n| rows[*n]["volume"]["id"] == saved);
    }
    let exact_date = dated.len() == 1 && run.is_none_or(|id| rows[dated[0]]["volume"]["id"] == id);
    let pick = if exact_date {
        Some(dated[0])
    } else if !incomplete
        && viable.len() == 1
        && run.is_none_or(|id| rows[viable[0]]["volume"]["id"] == id)
    {
        Some(viable[0])
    } else {
        None
    };
    let reason = if exact_date {
        "Exact issue and weekly release date"
    } else if incomplete {
        "Partial results · check manually"
    } else if viable.len() > 1 {
        "Multiple plausible volumes or issues"
    } else if pick.is_some() {
        "Verified issue"
    } else if run.is_some() {
        "Check saved volume"
    } else {
        "No unique compatible issue"
    };
    Ok(json!({"rows":rows,"query":query,"reason":reason,"pick":pick,"run":run,"dated":exact_date}))
}

impl Store {
    fn source(&self, id: i64) -> Result<(String, Value)> {
        let (stamp,data,path):(String,String,String)=self.0.query_row("SELECT stamp,data,path FROM files JOIN books ON files.book=books.id WHERE visible=1 AND book=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let mut b: Value = serde_json::from_str(&data)?;
        b["parent"] = json!(std::path::Path::new(&path).parent());
        Ok((stamp, b))
    }
    fn accept(&self, demo: bool, id: i64, row: usize, apply: bool, manual: bool) -> Result<Value> {
        self.accept_inner(demo, id, row, apply, manual, None, None)
    }
    pub fn match_scopes(&self) -> Result<Value> {
        let mut scopes = json!({});
        let mut stmt = self.0.prepare(
            "SELECT book,data,path FROM files JOIN books ON books.id=book WHERE visible=1",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let mut b: Value = serde_json::from_str(&r.get::<_, String>(1)?)?;
            b["parent"] = json!(std::path::Path::new(&r.get::<_, String>(2)?).parent());
            scopes[r.get::<_, i64>(0)?.to_string()] = json!(scope(&b));
        }
        Ok(scopes)
    }
    // A manual lookup is a preview. It never queues a scrape or replaces saved results.
    pub fn lookup(
        &self,
        demo: bool,
        id: i64,
        query: &str,
        volume: Option<&Value>,
        page: usize,
    ) -> Result<Value> {
        let query = query.trim();
        ensure!(
            !query.is_empty() && query.len() <= 200 && page < 10000,
            "Check the series name or page"
        );
        let (stamp, _) = self.source(id)?;
        let base:String=self.0.query_row("SELECT result FROM cv_jobs WHERE profile=?1 AND book=?2 AND stamp=?3 AND state IN ('review','matched')",params![profile(demo),id,stamp],|r|r.get(0))?;
        let mut p = Provider {
            db: &self.0,
            demo,
            sent: 0,
            hits: 0,
            covers: 0,
            progress: &|_, _, _| {},
            done: 0,
            total: 1,
            limit: 1,
        };
        let data = if let Some(v) = volume {
            let vid = v["id"].as_i64().context("Invalid series")?;
            p.page("issues", &format!("volume:{vid}"), page, true)?
        } else {
            p.page("search", query, page, true)?
        };
        let items = data["results"]
            .as_array()
            .context("Invalid Comic Vine response")?;
        let mut rows = vec![];
        for item in items {
            if !item["id"].is_i64() {
                continue;
            }
            if let Some(v) = volume {
                if item["volume"]["id"] == v["id"] {
                    rows.push(json!({"volume":v,"issue":item}));
                }
            } else {
                rows.push(json!({"volume":item}));
            }
        }
        let more = !items.is_empty()
            && data["number_of_total_results"].as_u64().unwrap_or_default()
                > (page * 100 + items.len()) as u64;
        Ok(
            json!({"preview_book":id,"demo":demo,"stamp":stamp,"base":base,"page":page,"more":more,"manual_lookup":true,"draft":{"query":query,"rows":rows}}),
        )
    }
    pub fn choose_issue(
        &self,
        demo: bool,
        id: i64,
        row: usize,
        preview: &Value,
        apply: bool,
    ) -> Result<Value> {
        ensure!(preview["manual_lookup"] == true, "Choose an issue first");
        self.accept_inner(demo, id, row, apply, true, Some(preview), None)
    }
    pub fn alternatives(&self, demo: bool, id: i64, q: &str, progress: &Progress) -> Result<Value> {
        let q = q.trim();
        ensure!(
            !q.is_empty() && q.len() <= 200,
            "Enter a series title up to 200 bytes"
        );
        let (stamp, mut b) = self.source(id)?;
        let base:String=self.0.query_row("SELECT result FROM cv_jobs WHERE profile=?1 AND book=?2 AND stamp=?3 AND state='matched'",params![profile(demo),id,stamp],|r|r.get(0))?;
        let mut p = Provider {
            db: &self.0,
            demo,
            sent: 0,
            hits: 0,
            covers: 0,
            progress,
            done: 0,
            total: 1,
            limit: 10,
        };
        // A correction must be able to look beyond a previously pinned volume.
        b["vol"] = Value::Null;
        let draft = candidates(&mut p, &b, q)?;
        Ok(json!({"preview_book":id,"demo":demo,"stamp":stamp,"base":base,"draft":draft}))
    }
    pub fn replace_match(&self, demo: bool, id: i64, row: usize, preview: &Value) -> Result<Value> {
        self.accept_inner(demo, id, row, false, true, Some(preview), None)
    }
    pub fn accept_review(
        &self,
        demo: bool,
        id: i64,
        row: usize,
        apply: bool,
        expected: i64,
    ) -> Result<Value> {
        self.accept_inner(demo, id, row, apply, true, None, Some(expected))
    }
    fn accept_inner(
        &self,
        demo: bool,
        id: i64,
        row: usize,
        apply: bool,
        manual: bool,
        preview: Option<&Value>,
        expected: Option<i64>,
    ) -> Result<Value> {
        let (stamp, b) = self.source(id)?;
        let name = profile(demo);
        let tx = rusqlite::Transaction::new_unchecked(
            &self.0,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let (raw, state): (String, String) = tx.query_row(
            "SELECT result,state FROM cv_jobs WHERE profile=?1 AND book=?2 AND stamp=?3",
            params![name, id, stamp],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut result: Value = serde_json::from_str(&raw)?;
        if let Some(iid) = expected {
            ensure!(
                state == "review" && result["rows"][row]["issue"]["id"] == iid,
                "Review changed. Check the current candidate."
            );
        }
        if !manual {
            ensure!(state == "pending", "Issue already handled");
        }

        if let Some(d) = preview {
            ensure!(
                d["preview_book"] == id
                    && d["stamp"] == stamp
                    && d["demo"] == demo
                    && d["base"] == raw
                    && ((state == "matched" && result["chosen"].is_number())
                        || (state == "review" && d["manual_lookup"] == true)),
                "Match changed. Reopen Fix Match."
            );
            tx.execute("INSERT INTO cv_history SELECT profile,book,stamp,?1,result FROM cv_jobs WHERE profile=?2 AND book=?3",params![now(),name,id])?;
            result = d["draft"].clone();
        }
        let item = &result["rows"][row];
        let v = &item["volume"];
        let i = &item["issue"];
        let vid = v["id"].as_i64().context("Unknown volume")?;
        let iid = i["id"]
            .as_i64()
            .context("Select an issue, not just a volume")?;
        ensure!(
            i["volume"]["id"] == vid
                && (number(&string(&i["issue_number"])) == number(&string(&b["issue"]))
                    || (!apply && preview.is_some_and(|d| d["manual_lookup"] == true))),
            "Issue mismatch"
        );
        let fields = metadata(v, i)?;
        if apply {
            ensure!(
                compatible(&b, v, i).is_none(),
                "Cannot extend a conflicting match"
            );
            tx.execute(
                "INSERT OR REPLACE INTO cv_runs VALUES(?1,?2,?3)",
                params![name, scope(&b), vid],
            )?;
        }
        if !demo {
            let unchanged: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM cv_links WHERE book=?1 AND stamp=?2 AND fields=?3)",
                params![id, stamp, fields.to_string()], |r| r.get(0))?;
            tx.execute(
                "INSERT OR REPLACE INTO cv_links VALUES(?1,?2,?3,?4,?5)",
                params![id, stamp, vid, iid, fields.to_string()],
            )?;
            if !unchanged { Self::queue_metadata(&tx, id)?; }
        }
        result.as_object_mut().unwrap().remove("waiting_volume");
        result["chosen"] = json!(row);
        result["fields"] = fields;
        result["manual"] = json!(manual);
        result["reason"] = json!(if manual {
            "Confirmed manually"
        } else {
            if result["dated"] == true {
                "Matched · exact weekly release date"
            } else if result["visual"] == true {
                "Matched · cover and metadata"
            } else {
                "Matched automatically"
            }
        });
        tx.execute(
            "UPDATE cv_jobs SET state='matched',query=json_extract(?1,'$.query'),result=?1 WHERE profile=?2 AND book=?3",
            params![result.to_string(), name, id],
        )?;
        tx.commit()?;
        Ok(result)
    }
    pub fn scrape(
        &self,
        demo: bool,
        ids: &[i64],
        query: Option<&str>,
        limit: usize,
        progress: &Progress,
    ) -> Result<Value> {
        self.scrape_stream(demo, ids, query, limit, progress, &|_, _| {})
    }
    pub fn reopen_waiting(&self, demo: bool, id: i64, stamp: &str) -> Result<()> {
        ensure!(self.0.execute("UPDATE cv_jobs SET state='review',result=json_set(json_remove(result,'$.waiting_volume'),'$.reason','Choose a series') WHERE profile=?1 AND book=?2 AND stamp=?3 AND state='waiting' AND EXISTS(SELECT 1 FROM files WHERE book=?2 AND visible=1 AND stamp=?3)",params![profile(demo),id,stamp])?==1,"Saved series changed");
        Ok(())
    }
    pub fn wait_for_issue(
        &self,
        demo: bool,
        id: i64,
        expected_stamp: &str,
        volume: &Value,
    ) -> Result<()> {
        let (stamp, b) = self.source(id)?;
        ensure!(
            stamp == expected_stamp && volume["id"].as_i64().is_some_and(|v| v > 0),
            "Selection changed. Reopen this comic."
        );
        let n = checked_issue(&b)?;
        let query = string(&volume["name"]);
        ensure!(!query.is_empty(), "Choose a series");
        let result = json!({"query":query,"waiting_volume":volume,"rows":[{"volume":volume}],"reason":format!("Waiting for issue #{n}")});
        ensure!(self.0.execute("UPDATE cv_jobs SET state='waiting',query=?1,result=?2 WHERE profile=?3 AND book=?4 AND stamp=?5 AND state='review' AND EXISTS(SELECT 1 FROM files WHERE book=?4 AND stamp=?5 AND visible=1)",params![query,result.to_string(),profile(demo),id,stamp])?==1,"Review changed. Reopen this comic.");
        Ok(())
    }
    pub fn scrape_stream(
        &self,
        demo: bool,
        ids: &[i64],
        query: Option<&str>,
        limit: usize,
        progress: &Progress,
        emit: &dyn Fn(i64, Value),
    ) -> Result<Value> {
        let name = profile(demo);
        let tx = self.0.unchecked_transaction()?;
        if !demo {
            tx.execute("DELETE FROM settings WHERE key='cv_paused'", [])?;
        }
        let rules = if !demo && query.is_none() {
            self.rules()?
        } else {
            publishers::Rules::default()
        };
        let mut excluded: HashSet<i64> = if rules.mode == publishers::Mode::All {
            HashSet::new()
        } else {
            self.publisher_preview(&rules)?
                .into_iter()
                .filter(|b| b.excluded)
                .map(|b| b.id)
                .collect()
        };
        // A specific series chosen by the reader overrides discovery filters only for this file.
        let mut saved = std::collections::HashMap::new();
        {
            let mut stmt=tx.prepare("SELECT j.book,j.result FROM cv_jobs j JOIN files f ON f.book=j.book AND f.stamp=j.stamp WHERE profile=?1 AND state IN ('waiting','pending') AND f.visible=1 AND json_type(result,'$.waiting_volume')='object'")?;
            let mut rows = stmt.query([name])?;
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                excluded.remove(&id);
                saved.insert(
                    id,
                    serde_json::from_str::<Value>(&row.get::<_, String>(1)?)?,
                );
            }
        }
        let mut skipped = HashSet::new();
        for &id in ids {
            if excluded.contains(&id) {
                skipped.insert(id);
                continue;
            }
            let (stamp, b) = self.source(id)?;
            let q = saved
                .get(&id)
                .and_then(|v| v["query"].as_str())
                .or(query)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| string(&b["series"]));
            ensure!(!q.is_empty() && q.len() <= 240, "Check series name");
            tx.execute("INSERT INTO cv_jobs(profile,book,stamp,query,state) VALUES(?1,?2,?3,?4,'pending') ON CONFLICT(profile,book) DO UPDATE SET stamp=excluded.stamp,query=excluded.query,state='pending',result=CASE WHEN stamp=excluded.stamp THEN result ELSE '{}' END",params![name,id,stamp,q])?;
        }
        tx.commit()?;
        let jobs=self.0.prepare("SELECT j.book,j.query,j.stamp FROM cv_jobs j JOIN files f ON f.book=j.book AND f.stamp=j.stamp WHERE j.profile=?1 AND j.state='pending' AND f.visible=1 ORDER BY j.book")?.query_map([name],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let jobs = jobs
            .into_iter()
            .filter(|j| ids.is_empty() || ids.contains(&j.0))
            .filter(|j| {
                if excluded.contains(&j.0) {
                    skipped.insert(j.0);
                    false
                } else {
                    true
                }
            })
            .collect::<Vec<_>>();
        for id in &skipped {
            self.0.execute("DELETE FROM cv_jobs WHERE book=?1 AND profile=?2 AND state='pending' AND result='{}'",params![id,name])?;
            self.0.execute("UPDATE cv_jobs SET state=CASE WHEN json_type(result,'$.chosen')='integer' THEN 'matched' ELSE 'review' END WHERE book=?1 AND profile=?2 AND state='pending'",params![id,name])?;
        }
        let mut p = Provider {
            db: &self.0,
            demo,
            sent: 0,
            hits: 0,
            covers: 0,
            progress,
            done: 0,
            total: jobs.len(),
            limit,
        };
        let mut completed = Vec::new();
        let publish = |id: i64| -> Result<()> {
            let (raw,state,previous):(String,String,bool)=self.0.query_row("SELECT result,state,EXISTS(SELECT 1 FROM cv_history h WHERE h.profile=j.profile AND h.book=j.book AND h.stamp=j.stamp) FROM cv_jobs j WHERE profile=?1 AND book=?2",params![name,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            let mut v: Value = serde_json::from_str(&raw)?;
            v["state"] = json!(state);
            v["previous"] = json!(previous);
            emit(id, v);
            Ok(())
        };
        for (id, _, _) in &jobs {
            emit(*id, json!({"state":"pending"}));
        }
        let mut paused = String::new();
        for (id, q, stamp) in jobs {
            if !demo && halted(&self.0)? {
                paused = "Paused · resume when ready".into();
                break;
            }
            let (_, b) = self.source(id)?;
            progress(p.done, p.total, &q);
            if string(&b["issue"]).is_empty() || string(&b["issue"]) == "?" {
                self.save_results(
                    name,
                    id,
                    &stamp,
                    &q,
                    &json!({"reason":"Missing issue number","query":q,"rows":[]}),
                    "review",
                )?;
                completed.push(id);
                publish(id)?;
                p.done += 1;
                progress(p.done, p.total, &q);
                continue;
            }
            let attempt = (|| -> Result<bool> {
                let mut result = if let Some(previous) = saved.get(&id) {
                    let volume = &previous["waiting_volume"];
                    let vid = volume["id"].as_i64().context("Invalid saved series")?;
                    let issue = checked_issue(&b)?;
                    let filter = format!("volume:{vid},issue_number:{issue}");
                    // A negative lookup can stay cached longer than the release delay.
                    self.0.execute(
                        "DELETE FROM cv_cache WHERE k=?1",
                        [format!("{name}|issues|{filter}")],
                    )?;
                    let data = p.get("issues", &filter)?;
                    let items = data["results"].as_array().context("Missing issues")?;
                    let rows=items.iter().filter(|i|i["volume"]["id"]==vid && i["id"].is_i64() && number(&string(&i["issue_number"]))==issue)
                        .map(|i|json!({"volume":volume,"issue":i,"reason":compatible(&b,volume,i).unwrap_or("Saved series and issue")})).collect::<Vec<_>>();
                    if rows.is_empty() {
                        self.save_results(name, id, &stamp, &q, previous, "waiting")?;
                        return Ok(false);
                    }
                    let safe = rows.len() == 1
                        && data["number_of_total_results"] == items.len()
                        && compatible(&b, volume, &rows[0]["issue"]).is_none();
                    json!({"rows":rows,"query":q,"reason":"Issue found in saved series","pick":safe.then_some(0)})
                } else {
                    filtered_candidates(&mut p, &b, &q, Some((&rules, id)))?
                };
                if !demo
                    && !saved.contains_key(&id)
                    && (result["pick"].is_number() || result["run"].is_null())
                {
                    compare(&mut p, id, &stamp, &b, &mut result)?;
                }
                let pick = result["pick"].as_u64().map(|n| n as usize);
                if let Some(previous) = saved.get(&id) {
                    result["waiting_volume"] = previous["waiting_volume"].clone();
                }
                self.save_results(name, id, &stamp, &q, &result, "pending")?;
                if let Some(n) = pick {
                    let issue = &result["rows"][n]["issue"];
                    let iid = issue["id"].as_i64().unwrap();
                    let details = p.get(&format!("issue/4000-{iid}"), "")?;
                    let detail = &details["results"];
                    ensure!(
                        detail["id"] == iid
                            && detail["volume"]["id"] == issue["volume"]["id"]
                            && number(&string(&detail["issue_number"]))
                                == number(&string(&issue["issue_number"])),
                        "Provider issue identity changed"
                    );
                    result["rows"][n]["issue"] = detail.clone();
                    result["rows"][n]["reason"] = json!(
                        compatible(&b, &result["rows"][n]["volume"], detail)
                            .unwrap_or("Series, issue and date verified")
                    );
                    if compatible(&b, &result["rows"][n]["volume"], detail).is_none()
                        && (result["dated"] != true
                            || pack_date(&b).is_some_and(|d| detail["store_date"] == d))
                    {
                        self.save_results(name, id, &stamp, &q, &result, "pending")?;
                        self.accept(demo, id, n, false, false)?;
                        return Ok(true);
                    }
                    result["reason"] = json!("Issue details conflict");
                }
                result.as_object_mut().unwrap().remove("waiting_volume");
                self.save_results(name, id, &stamp, &q, &result, "review")?;
                Ok(false)
            })();
            match attempt {
                Ok(_) => {
                    completed.push(id);
                    publish(id)?;
                }
                Err(e) => {
                    paused = e.to_string();
                    break;
                }
            }
            p.done += 1;
            progress(p.done, p.total, &q);
        }
        // Include reviews accepted while the worker was still running.
        let mut stmt = self
            .0
            .prepare("SELECT state FROM cv_jobs WHERE profile=?1 AND book=?2")?;
        let mut matched = 0usize;
        let mut waiting = 0usize;
        for id in completed {
            match stmt
                .query_row(params![name, id], |r| r.get::<_, String>(0))?
                .as_str()
            {
                "matched" => matched += 1,
                "waiting" => waiting += 1,
                _ => {}
            }
        }
        Ok(
            json!({"profile":name,"excluded":skipped.len(),"matched":matched,"waiting":waiting,"review":p.done-matched-waiting,"pending":p.total-p.done,"requests":p.sent,"covers":p.covers,"cached":p.hits,"paused":paused}),
        )
    }
    fn save_results(
        &self,
        name: &str,
        id: i64,
        stamp: &str,
        q: &str,
        v: &Value,
        state: &str,
    ) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("INSERT INTO cv_history SELECT profile,book,stamp,?1,result FROM cv_jobs WHERE profile=?2 AND book=?3 AND result!='{}' AND json_extract(result,'$.query')!=?4",params![now(),name,id,q])?;
        ensure!(tx.execute("UPDATE cv_jobs SET result=?1,state=?2 WHERE profile=?3 AND book=?4 AND stamp=?5 AND query=?6 AND state='pending' AND EXISTS(SELECT 1 FROM files WHERE book=?4 AND stamp=?5 AND visible=1)",params![v.to_string(),state,name,id,stamp,q])?==1,"Job changed during lookup");
        tx.commit()?;
        Ok(())
    }
    pub(super) fn vine(&self, op: &str, a: &[String]) -> Result<Value> {
        let demo = a.first().is_some_and(|s| s == "demo");
        ensure!(
            demo || a.first().is_some_and(|s| s == "live"),
            "Select demo or live"
        );
        let name = profile(demo);
        let id = || -> Result<i64> { Ok(a.get(1).context("Expected book ID")?.parse()?) };
        match op {
            "cv-usage" => usage(&self.0),
            "cv-review-preview" if !demo => self.cached_review(),
            "cv-tolerance" => {
                let level = a.get(1).context("Missing tolerance")?.parse::<u64>()?;
                ensure!(level <= 2, "Choose 0, 1 or 2");
                let mut settings = prefs(&self.0)?;
                settings["tolerance"] = json!(level);
                self.0.execute(
                    "INSERT OR REPLACE INTO settings VALUES('cv_options',?1)",
                    [settings.to_string()],
                )?;
                Ok(settings)
            }
            "cv-option" => {
                let mut settings = prefs(&self.0)?;
                let k = a.get(1).context("Option")?.as_str();
                let values = match k {
                    "mode" => json!(["Metadata", "Intelligent", "Enhanced", "Exhaustive"]),
                    "limit" => json!([1, 2, 3, 4, 6, 8, 12, 24]),
                    "delay" => json!([2, 3, 5, 10, 15, 20, 38]),
                    "days" => json!([1, 7, 14, 30]),

                    _ => bail!("Unknown option"),
                };
                let choices = values.as_array().unwrap();
                let next = choices
                    .iter()
                    .position(|x| x == &settings[k])
                    .unwrap_or_default()
                    + 1;
                settings[k] = choices[next % choices.len()].clone();
                if k == "mode" {
                    settings["limit"] = if settings[k] == "Enhanced" {
                        json!(6)
                    } else {
                        json!(2)
                    };
                }
                self.0.execute(
                    "INSERT OR REPLACE INTO settings VALUES('cv_options',?1)",
                    [settings.to_string()],
                )?;
                Ok(settings)
            }
            "cv-pause" => {
                ensure!(!demo, "Live profile only");
                self.0.execute(
                    "INSERT OR REPLACE INTO settings VALUES('cv_paused','1')",
                    [],
                )?;
                Ok(json!(true))
            }
            "cv-previous" => {
                let id = id()?;
                let (stamp, _) = self.source(id)?;
                let tx = self.0.unchecked_transaction()?;
                let (row,old):(i64,String)=tx.query_row("SELECT rowid,result FROM cv_history WHERE profile=?1 AND book=?2 AND stamp=?3 ORDER BY rowid DESC LIMIT 1",params![name,id,stamp],|r|Ok((r.get(0)?,r.get(1)?))).context("No previous search for this issue")?;
                tx.execute("INSERT INTO cv_history SELECT profile,book,stamp,?1,result FROM cv_jobs WHERE profile=?2 AND book=?3",params![now(),name,id])?;
                tx.execute("DELETE FROM cv_history WHERE rowid=?1", [row])?;
                tx.execute("UPDATE cv_jobs SET query=json_extract(?1,'$.query'), result=json_set(json_remove(?1,'$.chosen','$.fields'),'$.reason','Previous search · review cached issues'),state='review' WHERE profile=?2 AND book=?3",params![old,name,id])?;
                tx.commit()?;
                Ok(json!(true))
            }
            "cv-scrape" => {
                ensure!(a.len() > 1, "Provide book IDs");
                self.scrape(
                    demo,
                    &a[1..]
                        .iter()
                        .map(|s| s.parse())
                        .collect::<Result<Vec<_>, _>>()?,
                    None,
                    100,
                    &|_, _, _| {},
                )
            }
            "cv-resume" => self.scrape(demo, &[], None, 100, &|_, _, _| {}),
            "cv-search" => self.scrape(
                demo,
                &[id()?],
                Some(a.get(2).context("Enter series")?),
                10,
                &|_, _, _| {},
            ),
            "cv-use" => self.accept(
                demo,
                id()?,
                a.get(2).context("Expected candidate index")?.parse()?,
                a.get(3).is_some_and(|s| s == "series"),
                true,
            ),
            "cv-clear" => {
                let id = id()?;
                let (_, b) = self.source(id)?;
                let tx = self.0.unchecked_transaction()?;
                tx.execute(
                    "DELETE FROM cv_runs WHERE profile=?1 AND scope=?2",
                    params![name, scope(&b)],
                )?;
                if !demo {
                    tx.execute("DELETE FROM cv_links WHERE book=?1", [id])?;
                    tx.execute("DELETE FROM metadata_queue WHERE book=?1 AND NOT EXISTS(SELECT 1 FROM metadata_edits WHERE book=?1)", [id])?;
                }
                tx.execute("UPDATE cv_jobs SET state='review',result=json_set(json_remove(result,'$.fields','$.chosen','$.manual'),'$.reason','Cleared · review cached issues') WHERE profile=?1 AND book=?2",params![name,id])?;
                tx.commit()?;
                Ok(json!(true))
            }
            "cv-status" => {
                let mut jobs = json!({});
                let mut stmt=self.0.prepare("SELECT j.book,j.state,j.result, EXISTS(SELECT 1 FROM cv_history h WHERE h.profile=j.profile AND h.book=j.book AND h.stamp=j.stamp) FROM cv_jobs j JOIN files f ON j.book=f.book AND j.stamp=f.stamp WHERE j.profile=?1 AND f.visible=1")?;
                let mut rows = stmt.query([name])?;
                while let Some(r) = rows.next()? {
                    let mut v: Value = serde_json::from_str(&r.get::<_, String>(2)?)?;
                    v["state"] = json!(r.get::<_, String>(1)?);
                    v["previous"] = json!(r.get::<_, bool>(3)?);
                    jobs[r.get::<_, i64>(0)?.to_string()] = v;
                }
                Ok(
                    json!({"profile":name,"jobs":jobs,"ready":demo||credential().is_some(),"options":prefs(&self.0)?,"usage":usage(&self.0)?,"wait":cooldown(&self.0,now()*1000,"search")?/1000}),
                )
            }
            _ => bail!("Unknown Comic Vine command"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Result<Store> {
        let db = Store::init(Connection::open_in_memory()?, "[]")?;
        for (id, title, issue, year, vol) in [
            (1, "Amazing Spider-Man", "1005", "2026", "2025"),
            (2, "The Amazing Spider Man", "1006", "2026", "2025"),
            (3, "Absolute Flash", "022", "2027", "2025"),
            (4, "Batman", "001", "", ""),
            (5, "Terminal", "6", "2026", "2026"),
            (6, "Terminal", "6", "2026", "2014"),
        ] {
            db.0.execute(
                "INSERT INTO books(id,data) VALUES(?1,?2)",
                params![
                    id,
                    json!({"series":title,"issue":issue,"year":year,"vol":vol}).to_string()
                ],
            )?;
            db.0.execute(
                "INSERT INTO files VALUES(?1,?2,'stamp',x'00',1)",
                params![format!("demo/{id}.cbr"), id],
            )?;
        }
        Ok(db)
    }
    #[test]
    fn saved_series_rechecks_only_the_chosen_volume() -> Result<()> {
        let db = sample()?;
        db.scrape(true, &[4], None, 0, &|_, _, _| {})?;
        let volume = fixture("search", "Batman")?["results"][0].clone();
        db.wait_for_issue(true, 4, "stamp", &volume)?;
        db.reopen_waiting(true, 4, "stamp")?;
        assert_eq!(
            db.call("cv-status", &["demo".into()])?["jobs"]["4"]["state"],
            "review"
        );
        db.wait_for_issue(true, 4, "stamp", &volume)?;
        db.0.execute(
            "UPDATE books SET data=json_set(data,'$.issue','3') WHERE id=4",
            [],
        )?;
        let r = db.scrape(true, &[4], None, 0, &|_, _, _| {})?;
        assert_eq!(r["waiting"], 1);
        assert_eq!(r["review"], 0);
        db.0.execute(
            "UPDATE books SET data=json_set(data,'$.issue','1','$.year','2016') WHERE id=4",
            [],
        )?;
        db.0.execute(
            "INSERT OR REPLACE INTO cv_cache VALUES('demo|issues|volume:5,issue_number:1',?1,'{}')",
            [now()],
        )?;
        let r = db.scrape(true, &[4], None, 0, &|_, _, _| {})?;
        assert_eq!(r["matched"], 1, "{r}");
        assert_eq!(
            db.call("cv-status", &["demo".into()])?["jobs"]["4"]["rows"][0]["issue"]["id"],
            50001
        );
        Ok(())
    }
    #[test]
    fn raw_lookup_is_local_and_accepts_only_current_preview() -> Result<()> {
        let db = sample()?;
        db.0.execute(
            "UPDATE books SET data=json_set(data,'$.issue','?') WHERE id=4",
            [],
        )?;
        db.scrape(true, &[4, 5], None, 0, &|_, _, _| {})?;
        let jobs = || {
            db.call("cv-status", &["demo".into()])
                .map(|v| v["jobs"].clone())
        };
        let before = jobs()?;
        let series = db.lookup(true, 4, "Absolute Flash", None, 0)?;
        assert_eq!(series["draft"]["rows"].as_array().unwrap().len(), 2);
        let issues = db.lookup(
            true,
            4,
            "Absolute Flash",
            Some(&series["draft"]["rows"][1]["volume"]),
            0,
        )?;
        assert_eq!(issues["draft"]["rows"].as_array().unwrap().len(), 3);
        assert_eq!(before, jobs()?);
        assert!(db.choose_issue(true, 5, 0, &issues, false).is_err());
        assert!(db.choose_issue(true, 4, 0, &series, false).is_err());
        db.choose_issue(true, 4, 1, &issues, false)?;
        assert_eq!(jobs()?["4"]["state"], "matched");
        assert_eq!(jobs()?["5"], before["5"]);
        assert!(db.choose_issue(true, 4, 0, &issues, false).is_err());
        Ok(())
    }
    #[test]
    fn skip_publishers_before_network() -> Result<()> {
        let db = sample()?;
        db.save_publisher_rules(&publishers::Rules::five())?;
        db.0.execute(
            "UPDATE books SET data=json_set(data,'$.pub','Oni Press') WHERE id=4",
            [],
        )?;
        db.0.execute("INSERT INTO cv_cache VALUES('live|search|Terminal',?1,?2)",params![now(),json!({"number_of_total_results":1,"results":[{"id":13,"name":"Terminal","publisher":{"name":"Oni Press"}}]}).to_string()])?;
        let report = db.scrape(false, &[4, 5], None, 0, &|_, _, _| {})?;
        assert_eq!(report["excluded"], 1);
        assert_eq!(report["requests"], 0);
        assert_eq!(report["review"], 1);
        assert_eq!(report["pending"], 0);
        let v = db.call("cv-status", &["live".into()])?;
        assert!(v["jobs"]["4"].is_null());
        assert_eq!(v["jobs"]["5"]["rows"][0]["reason"], "Excluded publisher");
        Ok(())
    }
    #[test]
    fn correction_preview_is_non_destructive() -> Result<()> {
        let db = sample()?;
        let report = |_: usize, _: usize, _: &str| {};
        db.scrape(true, &[5], None, 0, &report)?;
        db.accept(true, 5, 0, false, true)?;
        let status = || db.call("cv-status", &["demo".into()]);
        let before = status()?["jobs"]["5"].clone();
        let d = db.alternatives(true, 5, "Terminal", &report)?;
        assert!(db.replace_match(true, 5, 99, &d).is_err());
        assert_eq!(status()?["jobs"]["5"], before);
        db.replace_match(true, 5, 1, &d)?;
        assert_eq!(status()?["jobs"]["5"]["chosen"], 1);
        assert!(db.replace_match(true, 5, 0, &d).is_err());
        let scopes = db.match_scopes()?;
        assert_ne!(scopes["5"], scopes["6"]);
        Ok(())
    }
    #[test]
    fn incomplete_search_needs_unique_store_date() -> Result<()> {
        let db = sample()?;
        let (_, mut b) = db.source(5)?;
        b["parent"] = json!("Inbox/2026.12.23 Weekly Pack/Indie");
        let mut p = Provider {
            db: &db.0,
            demo: true,
            sent: 0,
            hits: 0,
            covers: 0,
            progress: &|_, _, _| {},
            done: 0,
            total: 1,
            limit: 0,
        };
        let mut search = fixture("search", "Terminal")?;
        search["number_of_total_results"] = json!(110);
        db.0.execute(
            "INSERT INTO cv_cache VALUES('demo|search|Terminal',?1,?2)",
            params![now(), search.to_string()],
        )?;
        for (id, date) in [(15, "2026-12-22"), (17, "2026-12-23"), (15, "2026-12-23")] {
            let query = format!("volume:{id},issue_number:6");
            let mut data = fixture("issues", &query)?;
            data["results"][0]["store_date"] = json!(date);
            db.0.execute(
                "INSERT OR REPLACE INTO cv_cache VALUES(?1,?2,?3)",
                params![format!("demo|issues|{query}"), now(), data.to_string()],
            )?;
            let result = candidates(&mut p, &b, "Terminal")?;
            assert_eq!(result["dated"], id == 17);
            assert_eq!(result["pick"].is_number(), id == 17);
        }
        Ok(())
    }
    #[test]
    fn rolling_budget_is_per_resource() -> Result<()> {
        let db = sample()?;
        let t = now();
        for _ in 0..180 {
            db.0.execute(
                "INSERT INTO cv_attempt(at,resource,millis) VALUES(?1,'search',?2)",
                params![t - 10, (t - 10) * 1000],
            )?;
        }
        assert!(cooldown(&db.0, t * 1000, "search")? > 3500000);
        for k in ["issues", "issue", "cover"] {
            assert_eq!(cooldown(&db.0, t * 1000, k)?, 0);
        }
        assert_eq!(cooldown(&db.0, (t + 3602) * 1000, "search")?, 0);
        Ok(())
    }
    #[test]
    fn cached_art_requires_a_clear_lead() -> Result<()> {
        let db = sample()?;
        let (_, b) = db.source(5)?;
        let mut p = Provider {
            db: &db.0,
            demo: true,
            sent: 0,
            hits: 0,
            covers: 0,
            progress: &|_, _, _| {},
            done: 0,
            total: 1,
            limit: 0,
        };
        let mut data = candidates(&mut p, &b, "Terminal")?;
        assert_eq!(data["rows"].as_array().unwrap().len(), 2);
        let art = include_bytes!("../assets/icon.png");
        db.0.execute("UPDATE files SET cover=?1 WHERE book=5", [art.as_slice()])?;
        db.0.execute("INSERT INTO cover_hash VALUES('local:5:stamp',0)", [])?;
        for n in 0..2 {
            let url = format!("https://comicvine.gamespot.com/a/uploads/test/{n}.jpg");
            data["rows"][n]["issue"]["image"] = json!({"small_url":url});
            let k = format!("live|cover|{url}");
            db.0.execute(
                "INSERT INTO cv_cache VALUES(?1,?2,?3)",
                params![
                    k,
                    now(),
                    if n == 0 {
                        art.to_vec()
                    } else {
                        let mut out = std::io::Cursor::new(Vec::new());
                        image::load_from_memory(art)?
                            .rotate180()
                            .write_to(&mut out, image::ImageFormat::Png)?;
                        out.into_inner()
                    }
                ],
            )?;
            db.0.execute(
                "INSERT INTO cover_hash VALUES(?1,?2)",
                params![k, n as i64 * 65535],
            )?;
        }
        let mut partial = data.clone();
        partial["reason"] = json!("Partial results · check manually");
        compare(&mut p, 5, "stamp", &b, &mut partial)?;
        assert!(partial["pick"].is_null());
        partial["rows"].as_array_mut().unwrap().truncate(1);
        compare(&mut p, 5, "stamp", &b, &mut partial)?;
        assert_eq!(partial["pick"], 0);
        assert_eq!(prefs(&db.0)?["tolerance"], 1);
        for (bits, allowed) in [
            (3, true),
            (15, true),
            (63, true),
            (255, true),
            (131071, false),
        ] {
            partial["pick"] = Value::Null;
            partial["rows"][0]["distance"] = Value::Null;
            db.0.execute(
                "UPDATE cover_hash SET bits=?1 WHERE k='local:5:stamp'",
                [bits],
            )?;
            compare(&mut p, 5, "stamp", &b, &mut partial)?;
            assert_eq!(partial["pick"].is_number(), allowed);
        }
        db.0.execute("UPDATE cover_hash SET bits=0 WHERE k='local:5:stamp'", [])?;
        let mut result = data.clone();
        compare(&mut p, 5, "stamp", &b, &mut result)?;
        assert_eq!(result["pick"], 0);
        assert_eq!(result["visual"], true);
        let mut conflict = data.clone();
        conflict["pick"] = json!(1);
        db.0.execute("UPDATE cover_hash SET bits=1048575 WHERE bits=65535", [])?;
        compare(&mut p, 5, "stamp", &b, &mut conflict)?;
        assert!(conflict["pick"].is_null());
        db.0.execute("UPDATE cover_hash SET bits=65535 WHERE bits=1048575", [])?;
        db.0.execute("UPDATE cover_hash SET bits=1 WHERE bits=65535", [])?;
        compare(&mut p, 5, "stamp", &b, &mut data)?;
        assert!(data["pick"].is_null());
        assert_eq!(p.sent, 0);
        Ok(())
    }
    #[test]
    fn real_number_in_short_run() -> Result<()> {
        let db = sample()?;
        let result = db.scrape(true, &[1, 2, 3, 4, 5, 6], None, 0, &|_, _, _| {})?;
        assert_eq!(result["matched"], 3);
        assert_eq!(result["review"], 3);
        let repeated = db.scrape(true, &[3], None, 0, &|_, _, _| {})?;
        assert_eq!(repeated["cached"], 3);
        let v = db.call("cv-status", &["demo".into()])?;
        assert_eq!(v["jobs"]["1"]["chosen"], 1);
        assert_eq!(v["jobs"]["1"]["fields"]["Number"], "1005");
        assert_eq!(v["jobs"]["3"]["fields"]["Series"], "Absolute Flash");
        assert_eq!(v["jobs"]["4"]["state"], "review");
        db.accept(true, 1, 1, true, true)?;
        let res = db.scrape(true, &[2], None, 0, &|_, _, _| {})?;
        assert_eq!(res["requests"], 0);
        assert_eq!(
            db.call("cv-status", &["demo".into()])?["jobs"]["2"]["run"],
            4
        );
        assert!(db.accept(true, 1, 0, false, true).is_err());
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM cv_links", [], |r| r.get::<_, i64>(0))?,
            0
        );
        Ok(())
    }
    #[test]
    fn review_during_batch_guides_next_issue() -> Result<()> {
        let db = sample()?;
        let mut search = fixture("search", "Amazing Spider-Man")?;
        search["number_of_total_results"] = json!(300);
        db.0.execute(
            "INSERT INTO cv_cache VALUES('demo|search|Amazing Spider-Man',?1,?2)",
            params![now(), search.to_string()],
        )?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("stream.sqlite3");
        db.0.execute("VACUUM INTO ?1", [path.to_str().unwrap()])?;
        let ui = Store::init(Connection::open(&path)?, "[]")?;
        let worker = Store::init(Connection::open(&path)?, "[]")?;
        let (send, receive) = std::sync::mpsc::channel();
        let (resume, wait) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            worker.scrape_stream(true, &[1, 2], None, 0, &|_, _, _| {}, &|id, v| {
                if id == 1 && v["state"] == "review" {
                    send.send(v["rows"][1]["issue"]["id"].as_i64().unwrap())
                        .unwrap();
                    wait.recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
            })
        });
        let iid = receive.recv_timeout(std::time::Duration::from_secs(5))?;
        assert!(ui.accept_review(true, 1, 1, true, iid + 1).is_err());
        ui.accept_review(true, 1, 1, true, iid)?;
        assert!(ui.accept_review(true, 1, 1, true, iid).is_err());
        resume.send(())?;
        let result = thread.join().unwrap()?;
        assert_eq!(result["matched"], 2);
        assert_eq!(result["review"], 0);
        let status = ui.call("cv-status", &["demo".into()])?;
        assert_eq!(status["jobs"]["2"]["run"], 4);
        assert_eq!(status["jobs"]["2"]["fields"]["Number"], "1006");
        Ok(())
    }
    #[test]
    fn manual_resolution_and_recovery() -> Result<()> {
        let db = sample()?;
        db.scrape(true, &[5], None, 0, &|_, _, _| {})?;
        db.accept(true, 5, 1, true, true)?;
        db.scrape(true, &[5, 6], None, 0, &|_, _, _| {})?;
        let v = db.call("cv-status", &["demo".into()])?;
        assert_eq!(v["jobs"]["5"]["chosen"], 1);
        assert_eq!(v["jobs"]["6"]["state"], "review");
        db.call("cv-clear", &["demo".into(), "5".into()])?;
        let v = db.call("cv-status", &["demo".into()])?;
        assert!(v["jobs"]["5"]["chosen"].is_null());
        assert_eq!(v["jobs"]["5"]["rows"].as_array().unwrap().len(), 2);
        let res = db.scrape(false, &[1], None, 0, &|_, _, _| {})?;
        assert_eq!(res["pending"], 1);
        assert_eq!(res["requests"], 0);
        assert_eq!(db.scrape(false, &[], None, 0, &|_, _, _| {})?["pending"], 1);
        Ok(())
    }
    #[test]
    fn dates_aliases_and_variants() {
        let b = json!({"series":"Hornsby & Halo","year":"2026","issue":"018","pub":"Image Comics"});
        let v = json!({"name":"Hornsby and Halo","id":101,"start_year":"2024","publisher":{"name":"Image"}});
        let mut i = json!({"volume":{"id":101},"issue_number":"18","cover_date":"2027-02-01","store_date":"2026-12-23"});
        assert_eq!(compatible(&b, &v, &i), None);
        i["store_date"] = json!("2027-01-01");
        assert!(compatible(&b, &v, &i).is_some());
        assert_ne!(number("001A"), number("001"));
        assert_ne!(number("1.5"), number("15"));
    }
    #[test]
    fn offline_resume_and_cached_manual_match() -> Result<()> {
        let db = sample()?;
        let mut data = fixture("search", "Absolute Flash")?;
        data["number_of_total_results"] = json!(400);
        db.0.execute(
            "INSERT INTO cv_cache VALUES('live|search|Absolute Flash',?1,?2)",
            params![now(), data.to_string()],
        )?;
        let r = db.scrape(false, &[3], None, 0, &|_, _, _| {})?;
        assert_eq!(r["pending"], 1);
        let issues = fixture("issues", "volume:2,issue_number:22")?;
        db.0.execute(
            "INSERT INTO cv_cache VALUES('live|issues|volume:2,issue_number:22',?1,?2)",
            params![now(), issues.to_string()],
        )?;
        let r = db.scrape(false, &[], None, 0, &|_, _, _| {})?;
        assert_eq!(r["review"], 1);
        assert_eq!(r["requests"], 0);
        db.0.execute_batch("INSERT OR REPLACE INTO settings VALUES('scan_folder','demo');
            UPDATE files SET path='demo/3.cbz' WHERE book=3;
            UPDATE books SET data=json_set(data,'$.format','CBZ') WHERE id=3;")?;
        db.accept(false, 3, 1, true, true)?;
        assert_eq!(db.0.query_row("SELECT book FROM metadata_queue",[],|r|r.get::<_,i64>(0))?,3);
        assert_eq!(db.call("books", &[])?[2]["comicvine"]["volume"], 2);
        db.call("cv-pause", &["live".into()])?;
        assert!(halted(&db.0)?);
        Ok(())
    }
    #[test]
    fn rate_and_error_handling() -> Result<()> {
        let db = sample()?;
        db.0.execute(
            "INSERT INTO cv_attempt(at,resource) VALUES(5000,'search')",
            [],
        )?;
        assert_eq!(cooldown(&db.0, 5001000, "search")?, 2000);
        db.0.execute("INSERT INTO settings VALUES('cv_until','5500')", [])?;
        assert_eq!(cooldown(&db.0, 5010000, "search")?, 490000);
        for code in [401, 429, 503] {
            assert!(status(&json!({}), code).is_err());
        }
        assert!(status(&json!({"status_code":100,"results":[]}), 200).is_err());
        Ok(())
    }

    #[test]
    fn interrupted_54_book_queue_survives_restart() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let open = || Store::init(Connection::open(temp.path().join("queue.sqlite"))?, "[]");
        let db = open()?;
        for id in 1..=54 {
            let series = match id {
                1..=12 => "Capes",
                13 => "Unknown",
                _ => "Feral",
            };
            let num = if id <= 13 { "14" } else { "29" };
            db.0.execute(
                "INSERT INTO books(id,data) VALUES(?1,?2)",
                params![
                    id,
                    json!({"series":series,"year":"2026","issue":num}).to_string()
                ],
            )?;
            db.0.execute(
                "INSERT INTO files VALUES(?1,?2,'stamp',x'00',1)",
                params![format!("sample/{id}.cbr"), id],
            )?;
        }
        fn cache(db: &Store, path: &str, q: &str) -> Result<()> {
            db.0.execute(
                "INSERT INTO cv_cache VALUES(?1,?2,?3)",
                params![
                    format!("live|{path}|{q}"),
                    now(),
                    fixture(path, q)?.to_string()
                ],
            )?;
            Ok(())
        }
        cache(&db, "search", "Capes")?;
        cache(&db, "issues", "volume:7,issue_number:14")?;
        cache(&db, "issue/4000-70014", "")?;
        cache(&db, "search", "Unknown")?;
        cache(&db, "search", "Feral")?;
        // No network is permitted. Stop at the first unavailable response.
        let r = db.scrape(false, &(1..=54).collect::<Vec<_>>(), None, 0, &|_, _, _| {})?;
        assert_eq!(
            (
                r["matched"].as_u64(),
                r["review"].as_u64(),
                r["pending"].as_u64()
            ),
            (Some(12), Some(1), Some(41))
        );
        drop(db);
        let db = open()?;
        cache(&db, "issues", "volume:8,issue_number:29")?;
        cache(&db, "issue/4000-80029", "")?;
        let r = db.scrape(false, &[], None, 0, &|_, _, _| {})?;
        assert_eq!(r["matched"], 41);
        assert_eq!(r["pending"], 0);
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM cv_links", [], |r| r.get::<_, i64>(0))?,
            53
        );
        assert_eq!(
            db.0.query_row(
                "SELECT count(*) FROM cv_jobs WHERE state='review'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM cv_attempt", [], |r| r
                .get::<_, i64>(0))?,
            0
        );
        Ok(())
    }
}

impl Store {
    pub fn check_volume(&self,vid:i64,progress:&Progress)->Result<Value>{
        ensure!(vid>0 && self.0.query_row("SELECT EXISTS(SELECT 1 FROM cv_links l JOIN files f ON l.book=f.book AND l.stamp=f.stamp WHERE l.volume=?1 AND f.visible=1)",[vid],|r|r.get::<_,bool>(0))?, "Match an issue in this volume first");
        let mut p=Provider{db:&self.0,demo:false,sent:0,hits:0,covers:0,progress,done:0,total:1,limit:50};
        let mut list=crate::checklist::Listing::default();
        for page in 0..p.limit {
            p.done=page;
            progress(page,p.total,"Checking Comic Vine volume");
            let data=p.page("issues",&format!("volume:{vid}"),page,true)?;
            let key=format!("live|issues|volume:{vid}");
            let key=if page==0 {key} else {format!("page:{page}|{key}")};
            let at=self.0.query_row("SELECT at FROM cv_cache WHERE k=?1",[key],|r|r.get(0))?;
            if list.append(vid,page,at,&data)? {
                self.store_listing(vid,&list)?;
                return Ok(json!({"checked_volume":vid,"issues":list.items.len(),"requests":p.sent,"hits":p.hits}));
            }
            p.total=list.total.div_ceil(100);
        }
        bail!("Volume exceeds the 5,000 issue checklist limit")
    }
}
