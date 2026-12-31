use super::*;
use crate::catalog::Progress;
use anyhow::Context;
use rusqlite::OptionalExtension;
use std::{collections::HashSet, io::Read, time::Duration};
pub(super) const SCHEMA:&str="
CREATE TABLE cv_cache(k TEXT PRIMARY KEY,at INTEGER NOT NULL,data TEXT NOT NULL);
CREATE TABLE cv_attempt(at INTEGER NOT NULL);
CREATE TABLE cv_jobs(profile TEXT,book INTEGER REFERENCES books(id),stamp TEXT,query TEXT,state TEXT,result TEXT DEFAULT '{}',PRIMARY KEY(profile,book));
CREATE TABLE cv_runs(profile TEXT,scope TEXT,volume INTEGER,PRIMARY KEY(profile,scope));
CREATE TABLE cv_links(book INTEGER PRIMARY KEY REFERENCES books(id),stamp TEXT,volume INTEGER,issue INTEGER,fields TEXT);
CREATE TABLE cv_history(profile TEXT,book INTEGER,stamp TEXT,at INTEGER,result TEXT);
PRAGMA user_version=5;";
fn credential() -> Option<String> {
    use windows_sys::Win32::Security::Credentials::*;
    let name: Vec<u16> = "ComicRackReforged/ComicVine"
        .encode_utf16()
        .chain([0])
        .collect();
    let mut ptr = std::ptr::null_mut();
    // Read only this generic credential. Copy UTF-16 before freeing Windows' buffer.
    unsafe {
        if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
            return None;
        }
        let c = &*ptr;
        let mut key = None;
        if !c.CredentialBlob.is_null() && c.CredentialBlobSize > 0 && c.CredentialBlobSize % 2 == 0
        {
            let raw = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let wide: Vec<_> = raw
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect();
            key = String::from_utf16(&wide).ok();
        }
        CredFree(ptr.cast());
        key.map(|k| k.trim_matches('\0').trim().to_owned())
            .filter(|k| !k.is_empty())
    }
}
fn string(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().into(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn norm(s: &str) -> String {
    let s = s.trim().to_lowercase().replace('&', " and ");
    s.strip_prefix("the ")
        .unwrap_or(&s)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn number(s: &str) -> String {
    let v = s.trim().trim_start_matches('#').to_lowercase();
    let n = v.chars().take_while(char::is_ascii_digit).count();
    if n == 0 {
        return v;
    }
    let lead = v[..n].trim_start_matches('0');
    format!("{}{}", if lead.is_empty() { "0" } else { lead }, &v[n..])
}
fn profile(demo: bool) -> &'static str {
    if demo { "demo" } else { "live" }
}
fn prefs(db: &Connection) -> Result<Value> {
    let data:String=db.query_row(r#"SELECT coalesce((SELECT value FROM settings WHERE key='cv_options'),'{"mode":"Intelligent","limit":2,"delay":3,"days":7,"tolerance":1}')"#,[],|r|r.get(0))?;
    let mut v: Value = serde_json::from_str(&data)?;
    if v["tolerance"].is_null() {
        v["tolerance"] = json!(if v["distance"].as_u64().is_some_and(|d| d < 6) {
            0
        } else {
            1
        });
    }
    if let Some(obj) = v.as_object_mut() {
        obj.remove("distance");
    }
    Ok(v)
}
fn ttl(db: &Connection) -> Result<i64> {
    Ok(prefs(db)?["days"].as_i64().unwrap_or(7) * 86400)
}
const RESOURCE_LIMIT: i64 = 180;
fn usage(db: &Connection) -> Result<Value> {
    let at = now();
    let until: i64 = db.query_row(
        "SELECT coalesce((SELECT cast(value AS INTEGER) FROM settings WHERE key='cv_until'),0)",
        [],
        |r| r.get(0),
    )?;
    let mut out = json!({"limit":RESOURCE_LIMIT,"wait_seconds":(until-at).max(0),"recent":{}});
    for path in ["search", "issues", "issue", "cover"] {
        let (n,recent):(i64,i64)=db.query_row("SELECT count(*),count(CASE WHEN at>?3 THEN 1 END) FROM cv_attempt WHERE at>?1 AND (resource=?2 OR resource='legacy')",params![at-3601,path,at-300],|r|Ok((r.get(0)?,r.get(1)?)))?;
        out[path] = json!(n);
        out["recent"][path] = json!(recent);
    }
    Ok(out)
}
fn cooldown(db: &Connection, ms: i64, path: &str) -> Result<i64> {
    let until: i64 = db.query_row(
        "SELECT coalesce((SELECT cast(value AS INTEGER) FROM settings WHERE key='cv_until'),0)",
        [],
        |r| r.get(0),
    )?;
    let last:i64=db.query_row("SELECT coalesce(max(max(at*1000,millis)),0) FROM cv_attempt WHERE (resource='cover')=(?1='cover')",[path],|r|r.get(0))?;
    let window: i64 = if path == "cover" {
        0
    } else {
        db.query_row("SELECT coalesce((SELECT at+3601 FROM cv_attempt WHERE resource=?1 OR resource='legacy' ORDER BY at DESC LIMIT 1 OFFSET ?2),0)",params![path,RESOURCE_LIMIT-1],|r|r.get(0))?
    };
    let gap = if path == "cover" {
        1000
    } else {
        prefs(db)?["delay"].as_i64().unwrap_or(3) * 1000
    };
    Ok((until
        .max(window)
        .saturating_mul(1000)
        .max(last + gap)
        .saturating_sub(ms))
    .max(0))
}
fn pause(db: &Connection, seconds: i64) -> Result<()> {
    db.execute("INSERT INTO settings(key,value) VALUES('cv_until',?1) ON CONFLICT(key) DO UPDATE SET value=max(cast(value AS INTEGER),?1)",[now().saturating_add(seconds)])?;
    Ok(())
}
fn status(v: &Value, code: u16) -> Result<()> {
    let api = v["status_code"].as_i64().unwrap_or_default();
    ensure!(
        code != 401 && api != 100,
        "Comic Vine rejected the key. Check Windows Credential Manager."
    );
    ensure!(code != 429 && api != 107, "Rate limit reached");
    ensure!(
        code == 200 && api == 1 && !v["results"].is_null(),
        "Comic Vine unavailable or unexpected response (HTTP {code}, API {api})"
    );
    Ok(())
}
struct Provider<'a> {
    db: &'a Connection,
    demo: bool,
    sent: usize,
    hits: usize,
    covers: usize,
    progress: &'a Progress<'a>,
    done: usize,
    total: usize,
    limit: usize,
}
impl Provider<'_> {
    fn get(&mut self, path: &str, query: &str) -> Result<Value> {
        self.page(path, query, 0, false)
    }
    fn page(&mut self, path: &str, query: &str, page: usize, manual: bool) -> Result<Value> {
        let mut k = format!("{}|{path}|{query}", profile(self.demo));
        if page > 0 || (manual && path == "search" && !self.demo) {
            k = format!("page:{page}|{k}");
        }
        if path == "cover"
            && self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM cv_cache WHERE k=?1 AND at>?2)",
                params![k, now() - ttl(self.db)?],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Ok(json!({"cover_saved":true}));
        }
        if let Some(data) = self
            .db
            .query_row(
                "SELECT data FROM cv_cache WHERE k=?1 AND at>?2",
                params![k, now() - ttl(self.db)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            self.hits += 1;
            return Ok(serde_json::from_str(&data)?);
        }
        let v = if self.demo {
            fixture(path, query)?
        } else {
            ensure!(
                self.sent < self.limit,
                "Request budget reached. Resume to continue."
            );
            let key = credential()
                .context("Add a Windows generic credential named ComicRackReforged/ComicVine")?;
            let client = reqwest::blocking::Client::builder()
                .user_agent(concat!(
                    "ComicRackReforged/",
                    env!("CARGO_PKG_VERSION"),
                    " (personal comic library)"
                ))
                .retry(reqwest::retry::never())
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|_| anyhow::anyhow!("HTTPS setup failed"))?;
            let cover = path == "cover";
            let url = if cover {
                cover_url(query)?
            } else {
                let mut url =
                    reqwest::Url::parse(&format!("https://comicvine.gamespot.com/api/{path}/"))?;
                {
                    let mut q = url.query_pairs_mut();
                    q.append_pair("format", "json").append_pair("api_key", &key);
                    if path == "search" {
                        q.append_pair("page", &(page + 1).to_string())
                            .append_pair("resources", "volume")
                            .append_pair("query", query)
                            .append_pair("limit", "100")
                            .append_pair(
                                "field_list",
                                "id,name,start_year,publisher,count_of_issues,image",
                            );
                    } else if path == "issues" {
                        q.append_pair("offset",&(page*100).to_string()).append_pair("filter", query)
                        .append_pair("limit", "100")
                        .append_pair(
                            "field_list",
                            "id,name,volume,issue_number,cover_date,store_date,image,associated_images,site_detail_url",
                        );
                    } else {
                        q.append_pair("field_list","id,name,volume,issue_number,cover_date,store_date,image,associated_images,site_detail_url,person_credits,character_credits,team_credits,location_credits,story_arc_credits,deck");
                    }
                }
                url
            };
            loop {
                let tx = rusqlite::Transaction::new_unchecked(
                    self.db,
                    rusqlite::TransactionBehavior::Immediate,
                )?;
                ensure!(manual || !halted(&tx)?, "Paused · resume when ready");
                if path != "cover"
                    && let Some(data) = tx
                        .query_row(
                            "SELECT data FROM cv_cache WHERE k=?1 AND at>?2",
                            params![k, now() - ttl(self.db)?],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()?
                {
                    self.hits += 1;
                    return Ok(serde_json::from_str(&data)?);
                }
                let ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
                let t = ms / 1000;
                let resource = path.split('/').next().unwrap();
                let wait = cooldown(&tx, ms, resource)?;
                if wait == 0 {
                    tx.execute("DELETE FROM cv_attempt WHERE at<=?1", [t - 3601])?;
                    tx.execute(
                        "INSERT INTO cv_attempt VALUES(?1,?2,?3)",
                        params![t, resource, ms],
                    )?;
                    tx.commit()?;
                    break;
                }
                drop(tx);
                let seconds = (wait + 999) / 1000;
                ensure!(
                    wait <= 38000,
                    "Comic Vine cooldown · try again in {seconds} seconds"
                );
                (self.progress)(
                    self.done,
                    self.total,
                    &format!(
                        "Next request in {seconds}s · {} API requests · {} cache hits",
                        self.sent, self.hits
                    ),
                );
                std::thread::sleep(Duration::from_millis(wait.min(1000) as u64));
            }
            if cover {
                self.covers += 1;
            } else {
                self.sent += 1;
            }
            let r = client
                .get(url)
                .send()
                .map_err(|_| anyhow::anyhow!("Comic Vine connection failed. Resume later."))?;
            let code = r.status().as_u16();
            let retry = r
                .headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| {
                    s.parse::<i64>().ok().or_else(|| {
                        httpdate::parse_http_date(s)
                            .ok()?
                            .duration_since(SystemTime::now())
                            .ok()
                            .map(|d| d.as_secs() as i64 + 1)
                    })
                });
            let mut bytes = Vec::new();
            r.take(4_194_305)
                .read_to_end(&mut bytes)
                .map_err(|_| anyhow::anyhow!("Interrupted response"))?;
            if cover && code == 200 {
                ensure!(bytes.len() <= 4194304, "Cover too large");
                let png = thumbnail(&bytes)?;
                let tx = self.db.unchecked_transaction()?;
                tx.execute(
                    "INSERT OR REPLACE INTO cover_hash VALUES(?1,?2)",
                    params![k, bits(&png)?],
                )?;
                tx.execute(
                    "INSERT OR REPLACE INTO cv_cache(k,at,data) VALUES(?1,?2,?3)",
                    params![k, now(), png],
                )?;
                tx.commit()?;
                return Ok(json!({"cover_saved":true}));
            }
            let data: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            if code == 429 || data["status_code"] == 107 {
                pause(self.db, retry.unwrap_or(3600).max(60))?;
            } else if let Some(delay) = retry {
                pause(self.db, delay.max(37))?;
            }
            status(&data, code)?;
            ensure!(
                bytes.len() <= 4194304 && !String::from_utf8_lossy(&bytes).contains(&key),
                "Unexpected API payload"
            );
            data
        };
        self.db.execute(
            "INSERT OR REPLACE INTO cv_cache VALUES(?1,?2,?3)",
            params![k, now(), v.to_string()],
        )?;
        Ok(v)
    }
}

impl Store {
    pub fn save_vine_key(&self, key: &str) -> Result<()> {
        use windows_sys::Win32::Security::Credentials::*;
        let key = key.trim();
        ensure!(
            (16..=512).contains(&key.len()) && key.chars().all(|c| c.is_ascii_graphic()),
            "Enter the API key only"
        );
        let mut name: Vec<u16> = "ComicRackReforged/ComicVine"
            .encode_utf16()
            .chain([0])
            .collect();
        let mut user: Vec<u16> = "ComicVine".encode_utf16().chain([0]).collect();
        let mut blob: Vec<u16> = key.encode_utf16().collect();
        let record = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            UserName: user.as_mut_ptr(),
            CredentialBlobSize: (blob.len() * 2) as u32,
            CredentialBlob: blob.as_mut_ptr().cast(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // All buffers live until the synchronous CredWriteW returns.
        let ok = unsafe { CredWriteW(&record, 0) };
        blob.fill(0);
        ensure!(ok != 0, "Windows could not save the API key");
        Ok(())
    }
}

fn halted(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM settings WHERE key='cv_paused')",
        [],
        |r| r.get(0),
    )?)
}

fn cover_url(raw: &str) -> Result<reqwest::Url> {
    let u = reqwest::Url::parse(raw)?;
    ensure!(
        u.scheme() == "https"
            && matches!(
                u.host_str(),
                Some(
                    "comicvine.gamespot.com"
                        | "comicvine1.cbsistatic.com"
                        | "comicvine.gamespotcdn.com"
                )
            )
            && u.path().starts_with("/a/uploads/")
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none(),
        "Unsupported cover address"
    );
    Ok(u)
}
fn thumbnail(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 << 20);
    reader.limits(limits);
    let mut dest = std::io::Cursor::new(Vec::new());
    reader
        .decode()?
        .thumbnail(320, 480)
        .write_to(&mut dest, image::ImageFormat::Png)?;
    Ok(dest.into_inner())
}
impl Store {
    pub fn cached_art(&self, url: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .0
            .query_row(
                "SELECT data FROM cv_cache WHERE k=?1 AND at>?2",
                params![format!("live|cover|{url}"), now() - ttl(&self.0)?],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn load_art(&self, url: &str, progress: &Progress) -> Result<Value> {
        cover_url(url)?;
        Provider {
            db: &self.0,
            demo: false,
            sent: 0,
            hits: 0,
            covers: 0,
            progress,
            done: 0,
            total: 1,
            limit: 1,
        }
        .page("cover", url, 0, true)
    }
}
#[test]
fn cover_validation() {
    assert!(cover_url("https://comicvine.gamespot.com/a/uploads/scale_small/1/2.jpg").is_ok());
    assert!(cover_url("https://example.com/a/uploads/x").is_err());
    assert!(thumbnail(b"invalid").is_err());
    assert!(
        thumbnail(include_bytes!("../assets/icon.png"))
            .unwrap()
            .starts_with(b"\x89PNG")
    );
}
