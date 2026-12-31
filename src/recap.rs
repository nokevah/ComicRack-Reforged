use super::*;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct ReviewPass {
    filter: Option<Outcome>,
    run: Option<i64>,
    pub archive: Option<usize>,
    runs: Vec<(i64, String)>,
    pub shelf: bool,
    entries: Vec<Entry>,
    pub(super) covers: HashMap<i64, Arc<Image>>,
    skipped: HashSet<i64>,
    scope: Option<HashSet<i64>>,
    error: Option<String>,
}
impl ReviewPass {
    pub fn browsing(&self) -> bool {
        self.archive.is_some() || self.shelf
    }
    pub fn includes(&self, b: &Value) -> bool {
        !self.browsing()
            && b["id"].as_i64().is_some_and(|id| {
                !self.skipped.contains(&id)
                    && self.scope.as_ref().is_none_or(|set| set.contains(&id))
            })
    }
    pub fn count(&self, kind: Outcome) -> usize {
        self.entries.iter().filter(|e| e.outcome == kind).count()
    }
}
impl Library {
    fn review_entry(&self, i: usize, outcome: Outcome) -> Entry {
        let b = &self.books[i];
        let book = b["id"].as_i64().unwrap();
        let job = &self.vine["jobs"][book.to_string()];
        let detail = match outcome {
            Outcome::Matched => {
                let selected = &job["rows"][job["chosen"].as_u64().unwrap_or_default() as usize];
                format!(
                    "{}  #{}  ·  {}",
                    text(&selected["volume"], "name"),
                    text(&selected["issue"], "issue_number"),
                    text(&selected["volume"], "start_year")
                )
            }
            Outcome::Waiting => text(&job["waiting_volume"], "name").to_owned(),
            Outcome::Skipped => text(job, "reason").to_owned(),
            Outcome::Deleted => if self.ui.disk {
                "Moved to Recycle Bin"
            } else {
                "Removed from library"
            }
            .into(),
        };
        Entry {
            book,
            stamp: text(b, "stamp").to_owned(),
            caption: name(b),
            outcome,
            detail,
        }
    }
    pub(super) fn record_review(&mut self, i: usize, outcome: Outcome) {
        let entry = self.review_entry(i, outcome);
        if outcome == Outcome::Skipped {
            self.pass.skipped.insert(entry.book);
        }
        match self.db.log_review(self.demo, self.pass.run, &entry) {
            Ok(run) => self.pass.run = Some(run),
            Err(err) => self.pass.error = Some(format!("Could not save review history. {err}")),
        }
        self.pass.covers.insert(entry.book, self.images[i].clone());
        self.pass.entries.push(entry);
    }
    // The catalogue loads books in ID order. Sorting the grid only changes visible indices.
    fn current_entry(&self, e: &Entry) -> Option<usize> {
        self.books
            .binary_search_by_key(&e.book, |b| b["id"].as_i64().unwrap_or_default())
            .ok()
            .filter(|&i| text(&self.books[i], "stamp") == e.stamp)
    }
    fn actionable(&self, e: &Entry) -> bool {
        self.vine["jobs"][e.book.to_string()]["state"]
            == match e.outcome {
                Outcome::Skipped => "review",
                Outcome::Matched => "matched",
                Outcome::Waiting => "waiting",
                Outcome::Deleted => return false,
            }
    }
    pub(super) fn recap_action(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if let Some(group) = k.strip_prefix("recap-filter-") {
            self.pass.filter = Outcome::ALL.into_iter().find(|o| o.label() == group);
            return Ok(());
        }
        if k == "recap-waiting" || k == "recap-history" || k.starts_with("recap-run:") {
            let mut pass = ReviewPass::default();
            if k == "recap-waiting" {
                pass.shelf = true;
                for (i, b) in self.books.iter().enumerate() {
                    if self.vine["jobs"][b["id"].to_string()]["state"] == "waiting" {
                        pass.entries.push(self.review_entry(i, Outcome::Waiting));
                    }
                }
            } else {
                let pos = k
                    .strip_prefix("recap-run:")
                    .unwrap_or("0")
                    .parse::<usize>()?;
                pass.runs = self.db.review_runs(self.demo)?;
                pass.archive = Some(pos);
                if let Some((id, _)) = pass.runs.get(pos) {
                    pass.entries = self.db.review_entries(self.demo, *id)?;
                }
            }
            for e in &pass.entries {
                if let Some(i) = self.current_entry(e) {
                    pass.covers.insert(e.book, self.images[i].clone());
                } else if let Ok(bytes) = self.db.review_cover(e) {
                    let kind = if bytes.starts_with(&[137, 80]) {
                        ImageFormat::Png
                    } else {
                        ImageFormat::Jpeg
                    };
                    pass.covers
                        .insert(e.book, Arc::new(Image::from_bytes(kind, bytes)));
                }
            }
            self.act("queue-open", w, cx)?;
            self.pass = pass;
            self.selected = None;
            return Ok(());
        }
        if k == "recap-skips" || k == "recap-check" {
            let kind = if k == "recap-skips" {
                Outcome::Skipped
            } else {
                Outcome::Waiting
            };
            let ids: Vec<_> = self
                .pass
                .entries
                .iter()
                .filter(|e| {
                    e.outcome == kind && self.current_entry(e).is_some() && self.actionable(e)
                })
                .map(|e| e.book)
                .collect();
            anyhow::ensure!(!ids.is_empty(), "These comics have already been handled");
            if kind == Outcome::Skipped {
                self.act("queue-open", w, cx)?;
                self.pass.scope = Some(ids.into_iter().collect());
                self.move_review(0);
            } else {
                anyhow::ensure!(
                    self.running.is_none() && self.vine["ready"] == true,
                    "Connect Comic Vine and finish the current task first"
                );
                self.act("vine", w, cx)?;
                self.start(Job::Scrape(self.demo, ids, None), cx);
            }
            return Ok(());
        }
        let n = k
            .strip_prefix("recap-item:")
            .unwrap_or("")
            .parse::<usize>()?;
        let e = self
            .pass
            .entries
            .get(n)
            .ok_or_else(|| anyhow::anyhow!("Review changed"))?;
        anyhow::ensure!(self.actionable(e), "This issue has changed");
        let i = self
            .current_entry(e)
            .ok_or_else(|| anyhow::anyhow!("This issue has changed"))?;
        let outcome = e.outcome;
        self.selected = Some(i);
        match outcome {
            Outcome::Matched => self.act("fix-match", w, cx),
            Outcome::Waiting => self.act("change-series", w, cx),
            Outcome::Skipped => self.act("recap-skips", w, cx),
            Outcome::Deleted => unreachable!(),
        }
    }
    pub(super) fn recap_panel(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let pass = &self.pass;
        let total = pass.entries.len();
        let mut body = col().gap_3().flex_shrink_0();
        let mut top = row().flex_wrap();
        let caption = if let Some(pos) = pass.archive {
            if let Some((_, date)) = pass.runs.get(pos) {
                format!("{date}   ·   {total} reviewed")
            } else {
                "No review history yet".into()
            }
        } else if pass.shelf {
            format!("{total} waiting for Comic Vine issues")
        } else if self.running.as_deref() == Some("Comic Vine") {
            format!("Caught up   ·   {total} reviewed so far")
        } else if total == 0 {
            "No issues to review".into()
        } else {
            format!("Review Queue Complete   ·   {total} reviewed")
        };
        top = top.child(title(caption, 18., p.ink)).child(div().flex_1());
        if let Some(pos) = pass.archive {
            if pos + 1 < pass.runs.len() {
                top = top.child(self.button(
                    "recap-older",
                    &format!("recap-run:{}", pos + 1),
                    "Older",
                    None,
                    false,
                    cx,
                ));
            }
            if pos > 0 {
                top = top.child(self.button(
                    "recap-newer",
                    &format!("recap-run:{}", pos - 1),
                    "Newer",
                    None,
                    false,
                    cx,
                ));
            }
        }
        body = body.child(top.child(self.button("finish-review", "vine", "Done", None, true, cx)));
        if let Some(error) = &pass.error {
            body = body.child(label(error.clone(), 14., p.accent));
        }
        if total == 0 {
            return body.child(label(if pass.shelf{"Choose Save Series for Later when Comic Vine lists a series but its issue is missing."}else{"Your next manual review will appear here."},14.,p.muted));
        }
        let mut summary = row().flex_wrap().child(self.button(
            "recap-filter-all",
            "recap-filter-all",
            format!("All  {total}"),
            None,
            pass.filter.is_none(),
            cx,
        ));
        for kind in Outcome::ALL {
            let n = pass.count(kind);
            if n > 0 {
                let k = format!("recap-filter-{}", kind.label());
                summary = summary.child(self.button(
                    &k,
                    &k,
                    format!("{}  {n}", kind.label()),
                    None,
                    pass.filter == Some(kind),
                    cx,
                ));
            }
        }
        if !pass.shelf {
            body = body.child(summary);
        }
        for kind in Outcome::ALL {
            let count = pass.count(kind);
            if count == 0 || pass.filter.is_some_and(|f| f != kind) {
                continue;
            }
            let mut head = row()
                .child(title(format!("{}  ·  {count}", kind.label()), 16., p.ink))
                .child(div().flex_1());
            let mut cards = row().flex_wrap().gap_2();
            let mut available = 0;
            for (n, e) in pass
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.outcome == kind)
            {
                let present = self.current_entry(e).is_some();
                let active = present && self.actionable(e);
                if active {
                    available += 1;
                }
                let mut card = row()
                    .p_2()
                    .w(px(294.))
                    .max_w_full()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.panel));
                if let Some(im) = pass.covers.get(&e.book) {
                    card = card.child(
                        img(im.clone())
                            .w(px(72.))
                            .h(px(110.))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain),
                    );
                } else {
                    card = card.child(label("No cover", 12., p.muted).w(px(72.)).h(px(110.)));
                }
                let mut info = col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(title(e.caption.clone(), 14., p.ink))
                    .child(label(e.detail.clone(), 12., p.muted).truncate());
                if active {
                    let action = match kind {
                        Outcome::Matched => "Check Match",
                        Outcome::Waiting => "Change Series",
                        Outcome::Skipped => "Review",
                        Outcome::Deleted => unreachable!(),
                    };
                    let key = format!("recap-item:{n}");
                    if kind != Outcome::Waiting || self.running.is_none() {
                        info = info.child(
                            row().child(
                                self.button(&key, &key, action, None, false, cx)
                                    .py_1()
                                    .px_2(),
                            ),
                        );
                    }
                } else if kind == Outcome::Deleted {
                    info = info.child(label(
                        if present {
                            "Back in library"
                        } else if self.ui.removed.iter().any(|r| r.0 == e.book) {
                            "Available to restore"
                        } else {
                            "No longer in bin"
                        },
                        12.,
                        p.accent,
                    ));
                } else {
                    info = info.child(label("Status changed", 12., p.muted));
                }
                cards = cards.child(card.child(info));
            }
            if kind == Outcome::Skipped && available > 0 {
                head = head.child(self.button(
                    "review-skipped",
                    "recap-skips",
                    "Review Skipped",
                    None,
                    false,
                    cx,
                ));
            }
            if kind == Outcome::Waiting && available > 0 && self.running.is_none() {
                head = if self.vine["ready"] == true {
                    head.child(self.button(
                        "recap-check",
                        "recap-check",
                        format!("Check Saved Issues ({available})"),
                        None,
                        true,
                        cx,
                    ))
                } else {
                    head.child(self.button(
                        "recap-connect",
                        "vine",
                        "Connect Comic Vine",
                        None,
                        false,
                        cx,
                    ))
                };
            }
            if kind == Outcome::Deleted {
                head = head.child(self.button(
                    "recap-bin",
                    "Recycle Bin",
                    "Open Recycle Bin",
                    None,
                    false,
                    cx,
                ));
            }
            body = body.child(col().gap_2().flex_shrink_0().child(head).child(cards));
        }
        body
    }
}
