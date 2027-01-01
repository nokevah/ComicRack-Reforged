use super::*;
use std::{path::PathBuf, sync::mpsc, time::Duration};

pub(super) enum Job {
    AutoMetadata,
    Checklist(i64),
    MissingArt(Vec<String>),
    Compare(Vec<(i64, String)>),
    Workflow(reforged::workflow::Batch),
    Scan(Option<PathBuf>),
    Library(PathBuf),
    Relink(PathBuf, PathBuf),
    Export(Vec<i64>),
    Convert(Vec<i64>, reforged::Original),
    Scrape(bool, Vec<i64>, Option<String>),
    Art(String),
    Preview,
    Import(String),
}
enum Event {
    Issue(i64, Value),
    Progress(usize, usize, String),
    Done(anyhow::Result<Value>),
}
impl Library {
    pub(super) fn watch_import(cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            let mut previous = None;
            let mut processed = None;
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let Ok(folder) = view.update(cx, |s, cx| {
                    if s.idle_for_files() && s.db.metadata_due() {
                        s.start(Job::AutoMetadata, cx);
                        cx.notify();
                        return None;
                    }
                    s.watch_ready().then(|| s.folder.clone())
                })
                else {
                    break;
                };
                let Some(folder) = folder else {
                    previous = None;
                    continue;
                };
                let change = cx
                    .background_executor()
                    .spawn(async move { Store::open()?.import_changes() })
                    .await;
                let Ok(change) = change else {
                    previous = None;
                    continue;
                };
                if change.is_none() {
                    processed = None;
                }
                if change.is_some() && previous == change && processed != change {
                    let _ = view.update(cx, |s, cx| {
                        if s.watch_ready() && s.folder == folder {
                            s.start(Job::Scan(None), cx);
                            processed = change;
                            cx.notify();
                        }
                    });
                }
                previous = change;
            }
        })
        .detach();
    }
    fn watch_ready(&self) -> bool {
        self.idle_for_files() && self.db.watching()
    }
    fn idle_for_files(&self) -> bool {
        self.running.is_none()
            && self.setup.page == 0
            && self.wizard == 0
            && self.smart.editor.is_none()
            && !self.confirm
            && self.ui.pending.is_empty()
            && self.ui.convert.is_empty()
            && !self.organizing
            && !self.reviewing
            && self.reader.is_none()
            && self.ui.issue.editing.is_empty()
    }
    pub(super) fn choose_library(&mut self, old: Option<PathBuf>, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false, directories: true, multiple: false,
            prompt: Some(if old.is_some() { "Verify and Relink" } else { "Add Read-only Library" }.into()),
        });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(Some(mut paths))) = prompt.await
                && let Some(root) = paths.pop()
            {
                let _ = view.update(cx, |s,cx| {
                    let job = match old {
                        Some(path) => Job::Relink(path,root),
                        None => Job::Library(root),
                    };
                    s.start(job,cx);
                });
            }
        }).detach();
    }
    pub(super) fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let setup = self.setup.page == 1;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose Import Folder".into()),
        });
        cx.spawn(async move |view, cx| {
            let picked = prompt.await;
            let _ = view.update(cx, |s, cx| {
                match picked {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            match Store::import_path(&path) {
                                Ok(path) if setup && s.setup.page == 1 => s.setup.import = path,
                                Ok(path) if !setup => s.start(Job::Scan(Some(path)), cx),
                                Ok(_) => (),
                                Err(err) => s.status = err.to_string(),
                            }
                        }
                    }
                    Ok(Ok(None)) => (),
                    _ => s.status = "Folder picker unavailable".into(),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn start(&mut self, job: Job, cx: &mut Context<Self>) {
        if self.running.is_some() {
            self.activity = true;
            return;
        }
        let title = match &job {
            Job::AutoMetadata => "Writing CBZ Metadata",
            Job::MissingArt(_) => "Loading Missing Covers",
            Job::Checklist(_) => "Checking Volume",
            Job::Compare(_) => "Comparing Copies",
            Job::Workflow(_) => "Library Workflow",
            Job::Scrape(..) => "Comic Vine",
            Job::Scan(_) => "Scanning Folder",
            Job::Library(_) => "Indexing Library",
            Job::Relink(..) => "Verifying Replacement",
            Job::Convert(..) => "Converting to CBZ",
            Job::Export(_) => "Exporting CBZ",
            Job::Art(_) => "Loading Cover",
            Job::Preview => "Checking CE Backup",
            Job::Import(_) => "Importing CE Records",
        };
        if matches!(job, Job::Scan(_) | Job::Preview) {
            self.preview = None;
        }
        let snapshot: Vec<_> = match &job {
            Job::Convert(ids, _) | Job::Export(ids) | Job::Scrape(_, ids, _) if !ids.is_empty() => {
                let wanted: std::collections::HashSet<_> = ids.iter().copied().collect();
                self.books
                    .iter()
                    .filter_map(|b| {
                        let id = b["id"].as_i64()?;
                        wanted
                            .contains(&id)
                            .then(|| (id, text(b, "stamp").to_owned()))
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        self.scrape_popup = matches!(job, Job::Scrape(..));
        self.scrape_ids.clear();
        self.running = Some(title.into());
        self.meter = Default::default();
        self.status = title.into();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let report = |n, total, file: &str| {
                let _ = tx.send(Event::Progress(n, total, file.to_string()));
            };
            let result = Store::open()
                .and_then(|db| {
                    if !snapshot.is_empty() {
                        db.verify_selection(&snapshot)?;
                    }
                    Ok(db)
                })
                .and_then(|db| match job {
                    Job::AutoMetadata => db.flush_metadata(&report),
                    Job::Scrape(demo, ids, q) => {
                        db.scrape_stream(demo, &ids, q.as_deref(), 540, &report, &|id, v| {
                            let _ = tx.send(Event::Issue(id, v));
                        })
                    }
                    Job::MissingArt(urls) => {
                        let mut ok = vec![];
                        for (idx, url) in urls.iter().enumerate() {
                            report(idx, urls.len(), "Loading Missing Covers");
                            if db.load_art(url, &report).is_ok() {
                                ok.push(url);
                            } else {
                                break;
                            }
                        }
                        Ok(serde_json::json!({"missing_art":ok,"requested":urls.len()}))
                    }
                    Job::Checklist(id) => db.check_volume(id, &report),
                    Job::Compare(items) => db.compare_copies(&items, &report),
                    Job::Workflow(batch) => db.run_batch(batch, &report),
                    Job::Library(root) => db.scan_library(&root, &report),
                    Job::Relink(old,new) => db.relink_library(&old, &new, &report),
                    Job::Scan(path) => db.scan(path.as_deref(), &report),
                    Job::Convert(ids, policy) => db.convert_with_policy(&ids, policy, &report),
                    Job::Export(ids) => db.export(&ids, 6, &report),
                    Job::Art(url) => db.load_art(&url, &report),
                    Job::Preview => db.call("ce-preview", &[]),
                    Job::Import(token) => db.call("ce-import", &[token]),
                });
            let _ = tx.send(Event::Done(result));
        });
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let updated = view.update(cx, |s, cx| {
                    loop {
                        match rx.try_recv() {
                            Ok(Event::Issue(id, v)) => {
                                if v["state"] == "pending" {
                                    s.scrape_ids.push(id);
                                }
                                s.vine["jobs"][id.to_string()] = v;
                                cx.notify();
                            }
                            Ok(Event::Progress(n, total, file)) => {
                                s.meter.update(n, total, &file);
                                s.status = format!("{title}  ·  {n} of {total}  ·  {file}");
                                cx.notify();
                            }
                            Err(mpsc::TryRecvError::Empty) => return false,
                            end => {
                                s.running = None;
                                let result = match end {
                                    Ok(Event::Done(r)) => r,
                                    _ => Err(anyhow::anyhow!("Worker stopped")),
                                };
                                if let Err(e) = result
                                    .as_ref()
                                    .map_err(|e| anyhow::anyhow!("{e:#}"))
                                    .and_then(|v| s.finished(v))
                                {
                                    s.status = format!("{e:#}");
                                    let _ = s.reload();
                                    s.history.insert(
                                        0,
                                        activity::Entry::finished(title, None, &s.status, &s.meter),
                                    );
                                } else {
                                    let entry = activity::Entry::finished(
                                        title,
                                        result.as_ref().ok(),
                                        &s.status,
                                        &s.meter,
                                    );
                                    s.status = entry.short();
                                    s.history.insert(0, entry);
                                }
                                s.notice = Some(s.history[0].notification());
                                s.history.truncate(50);
                                cx.notify();
                                return true;
                            }
                        }
                    }
                });
                if !matches!(updated, Ok(false)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn finished(&mut self, v: &Value) -> anyhow::Result<()> {
        if let Ok(u) = self.db.call("cv-usage", &["live".into()]) {
            self.vine["usage"] = u;
        }
        let errors = v["errors"].as_array().map_or(0, Vec::len);

        if let Some(updates) = v["auto_metadata"].as_array() {
            let changed: std::collections::HashMap<_, _> = updates.iter()
                .filter_map(|u| Some((u["id"].as_i64()?, u))).collect();
            for b in &mut self.books {
                if let Some(u) = b["id"].as_i64().and_then(|id| changed.get(&id)) {
                    b["stamp"] = u["stamp"].clone();
                    b["mb"] = u["mb"].clone();
                    b["metadata"] = Value::Bool(true);
                }
            }
            self.drawer.invalidate();
            self.status = format!("{} CBZ files updated", updates.len());
            return Ok(());
        }
        if let Some(n) = v["relinked"].as_u64() {
            self.reload()?;
            self.status = format!("Relinked {n} verified files");
            return Ok(());
        }
        if let Some(urls) = v["missing_art"].as_array() {
            let mut loaded = 0;
            for url in urls.iter().filter_map(Value::as_str) {
                if let Some(bytes) = self.db.cached_art(url)? {
                    self.art.insert(
                        url.to_owned(),
                        Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
                    );
                    loaded += 1;
                }
            }
            self.status = format!("{loaded} of {} missing covers loaded", v["requested"]);
        } else if v["checked_volume"].is_number() {
            self.collection.data = self.db.checklists()?;
            self.collection.invalidate_dashboard();
            self.status = format!(
                "{} issues checked · {} requests · {} cached",
                v["issues"], v["requests"], v["hits"]
            );
        } else if v["comparison"].is_object() {
            for (id, details) in v["comparison"].as_object().unwrap() {
                self.collection.comparison[id] = details.clone();
            }
            self.status = "File comparison complete".into();
        } else if let Some(summary) = v["workflow"].as_str() {
            self.flow.preview = None;
            self.flow.result = Some(v.clone());
            self.smart.clear();
            self.selected = None;
            self.reload()?;
            self.status = summary.into();
        } else if v["cover_saved"] == true {
            self.reload()?;
            self.status = "Cover cached".into();
        } else if v["matched"].is_number() && v["profile"].is_string() {
            self.reload()?;
            self.status = format!(
                "{} · {} matched · {} review · {} waiting · {} pending · {} API · {} covers · {} cached  {}",
                text(v, "profile"),
                v["matched"],
                v["review"],
                v["waiting"],
                v["pending"],
                v["requests"],
                v["covers"],
                v["cached"],
                text(v, "paused")
            );
        } else if v["in_place"] == true {
            self.smart.clear();
            self.selected = None;
            self.reload()?;
            self.status = format!(
                "{} converted · {} · {} errors",
                v["converted"],
                match text(v, "original") {
                    "keep" => "Originals kept".to_string(),
                    "delete" => "Verified originals deleted".to_string(),
                    _ => format!("{} days to restore CBRs", self.db.retention()),
                },
                errors
            );
        } else if v["converted"].is_number() {
            self.status = format!(
                "{} CBZ exported  ·  {} pages  ·  {} ms  ·  {} skipped or failed",
                v["converted"], v["pages"], v["ms"], errors
            );
            self.status.push_str(&format!(
                " · {} → {} · {}",
                text(v, "requested"),
                text(v, "method"),
                text(v, "folder")
            ));
        } else if v["records"].is_number() {
            let preview = v["preview"] == true;
            if self.wizard > 0 {
                self.preview = Some(v.clone());
                self.wizard = if preview { 2 } else { 4 };
            }
            if !preview {
                self.reload()?;
            }
            self.status = format!(
                "CE {}  ·  {} matched  ·  {} unmatched  ·  {} list items",
                if preview { "preview" } else { "import" },
                v["matched"],
                v["unmatched"],
                v["list_items"]
            );
        } else {
            self.selected = None;
            self.detail = false;
            if self.tab == 1 {
                self.scope = "All Comics".into();
            }
            self.reload()?;
            self.status = format!(
                "{} books  ·  {} excluded  ·  {} indexed  ·  {} cached  ·  {} errors  ·  {} ms",
                v["books"], v["excluded"], v["indexed"], v["cached"], errors, v["ms"]
            );
        }
        Ok(())
    }
}
