use super::*;

pub(super) fn art_url(i: &Value) -> &str {
    ["small_url", "medium_url", "thumb_url", "original_url"]
        .iter()
        .map(|k| text(&i["image"], k))
        .find(|s| !s.is_empty())
        .unwrap_or("")
}
pub(super) fn best_art(r: &Value) -> &str {
    r["best_art"]
        .as_str()
        .unwrap_or_else(|| art_url(&r["issue"]))
}
impl Library {
    pub(super) fn needs_lookup(&self, b: &Value) -> bool {
        matches!(
            self.vine["jobs"][b["id"].to_string()]["state"].as_str(),
            None | Some("waiting")
        )
    }
    pub(super) fn next_review_id(&self) -> Option<i64> {
        let q = self.queue();
        let pos = q.iter().position(|i| Some(*i) == self.selected)?;
        self.books[*q.get(pos + 1)?]["id"].as_i64()
    }
    pub(super) fn advance_review(&mut self, next: Option<i64>) {
        self.chooser.reset();
        self.show_related = false;
        self.apply_run = false;
        self.candidate_page = 0;
        self.selected = next.and_then(|id| self.books.iter().position(|b| b["id"] == id));
        self.move_review(0);
    }

    pub(super) fn review_count(&self) -> usize {
        self.vine["jobs"]
            .as_object()
            .into_iter()
            .flat_map(|j| j.values())
            .filter(|j| j["state"] == "review")
            .count()
    }
    pub(super) fn queue(&self) -> Vec<usize> {
        let mut queue: Vec<_> = self
            .books
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                (self.vine["jobs"][b["id"].to_string()]["state"] == "review"
                    && (!self.reviewing || self.pass.includes(b)))
                .then_some(i)
            })
            .collect();
        queue.sort_by_cached_key(|i| {
            self.vine["jobs"][self.books[*i]["id"].to_string()]["rows"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["issue"]["id"].is_number())
                .map(|r| r["distance"].as_u64().unwrap_or(64))
                .min()
                .unwrap_or(65)
        });
        queue
    }
    pub(super) fn move_review(&mut self, delta: isize) {
        let q = self.queue();
        let pos = self.selected.and_then(|i| q.iter().position(|&n| n == i));
        let next = if q.is_empty() {
            None
        } else if let Some(j) = pos {
            Some(q[j.saturating_add_signed(delta).min(q.len() - 1)])
        } else {
            q.first().copied()
        };
        if next != self.selected {
            self.show_related = false;
            self.candidate_page = 0;
            self.apply_run = false;
        }
        self.selected = next;
    }
    pub(super) fn cache_visible_art(&mut self) {
        if self.demo {
            return;
        }
        let Some(i) = self.selected else { return };
        let v = &self.vine["jobs"][self.books[i]["id"].to_string()];
        for (_, r) in candidates_page(v, self.candidate_page) {
            let url = best_art(r);
            if !url.is_empty()
                && !self.art.contains_key(url)
                && let Ok(Some(bytes)) = self.db.cached_art(url)
            {
                self.art.insert(
                    url.into(),
                    Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
                );
            }
        }
    }

    pub(super) fn vine_action(
        &mut self,
        k: &str,
        search: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let during = self.running.as_deref() == Some("Comic Vine")
            && self.reviewing
            && k.starts_with("cv-use-");
        anyhow::ensure!(
            self.running.is_none() || during,
            "Finish the active task first. Saved review candidates can be accepted during matching."
        );
        let id = self
            .selected
            .and_then(|i| self.books[i]["id"].as_i64())
            .ok_or_else(|| anyhow::anyhow!("Select a book"))?;
        let profile = if self.demo { "demo" } else { "live" }.to_string();
        match k {
            "cv-mode" => {
                self.demo = !self.demo;
                self.reviewing = false;
                self.reload()?;
            }
            "cv-resume" => self.start(Job::Scrape(self.demo, vec![], None), cx),
            "cv-one" => self.start(Job::Scrape(self.demo, vec![id], None), cx),
            "cv-all" | "cv-selected" => {
                let ids = self
                    .books
                    .iter()
                    .filter(|b| {
                        self.in_view(b)
                            && (k != "cv-selected" || self.smart.contains(b))
                            && matches(b, search)
                            && self.needs_lookup(b)
                    })
                    .filter_map(|b| b["id"].as_i64())
                    .collect::<Vec<_>>();
                anyhow::ensure!(
                    !ids.is_empty(),
                    "No new issues in view · resume or review saved results"
                );
                self.start(Job::Scrape(self.demo, ids, None), cx)
            }
            "cv-previous" => {
                self.chooser.reset();
                self.db.call(k, &[profile, id.to_string()])?;
                self.reload()?;
            }
            "cv-clear" => {
                self.db.call(k, &[profile, id.to_string()])?;
                self.reload()?;
                self.status = "Match cleared · manual edits kept".into();
            }
            _ => {
                let n = k
                    .strip_prefix("cv-use-")
                    .ok_or_else(|| anyhow::anyhow!("Unknown action"))?;
                let mut a = vec![profile, id.to_string(), n.to_string()];
                if self.apply_run {
                    a.push("series".into())
                }
                if self.reviewing {
                    let next = self.next_review_id();
                    let row = n.parse::<usize>()?;
                    let expected = self.vine["jobs"][id.to_string()]["rows"][row]["issue"]["id"]
                        .as_i64()
                        .ok_or_else(|| anyhow::anyhow!("Review changed"))?;
                    let mut saved =
                        self.db
                            .accept_review(self.demo, id, row, self.apply_run, expected)?;
                    saved["state"] = "matched".into();
                    self.vine["jobs"][id.to_string()] = saved;
                    self.record_review(self.selected.unwrap(), Outcome::Matched);
                    self.advance_review(next);
                } else {
                    self.db.call("cv-use", &a)?;
                }
                self.inspect_match = None;
                self.show_related = false;
                if !during {
                    self.reload()?;
                }
                self.status = "Match saved".into();
            }
        }
        self.apply_run = false;
        self.candidate_page = 0;
        Ok(())
    }
    pub(super) fn vine_panel(&self, i: usize, width: f32, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let b = self.books.get(i).unwrap_or(&Value::Null);
        let jobs = &self.vine["jobs"];
        let fixing = self.inspect_match == Some(i);
        let count = |state: &str| {
            jobs.as_object()
                .into_iter()
                .flat_map(|map| map.values())
                .filter(|v| v["state"] == state)
                .count()
        };
        let pending = count("pending");
        let q = self.queue();
        let mut panel = col().flex_shrink_0().gap_3().mb_4();
        let mut heading = row().flex_wrap().justify_between().child(
            row()
                .flex_wrap()
                .child(title(
                    if fixing {
                        "Fix Match"
                    } else if self.matched_only {
                        "Matched Issues"
                    } else if self.reviewing {
                        if self.pass.shelf {
                            "Saved for Later"
                        } else if self.pass.archive.is_some() {
                            "Review History"
                        } else {
                            "Manual Matching"
                        }
                    } else {
                        "Scrape Metadata"
                    },
                    23.,
                    p.ink,
                ))
                .child(
                    title(
                        if self.demo { "Offline Samples" } else { "Live" },
                        13.,
                        p.accent,
                    )
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(p.tint)),
                ),
        );
        if fixing {
            panel = panel.child(heading.child(self.button(
                "cancel-fix",
                "cancel-fix",
                "Cancel",
                None,
                true,
                cx,
            )));
            let old = &jobs[b["id"].to_string()];
            let r = &old["rows"][old["chosen"].as_u64().unwrap_or_default() as usize];
            panel = panel.child(label(
                format!(
                    "Current Match   ·   {} ({}) #{}   ·   Saved until you choose Replace Match",
                    text(&r["volume"], "name"),
                    text(&r["volume"], "start_year"),
                    text(&r["issue"], "issue_number")
                ),
                13.,
                p.muted,
            ));
        } else if self.matched_only {
            panel = panel
                .child(heading.child(self.button(
                    "back-matches",
                    "vine",
                    "Back to Scrape Metadata",
                    None,
                    true,
                    cx,
                )))
                .child(label(
                    format!(
                        "{} matched   ·   Select an issue to check or change its match.",
                        count("matched")
                    ),
                    13.,
                    p.muted,
                ));
        } else if self.reviewing {
            panel = panel.child(heading);
            if q.is_empty() {
                return panel.child(self.recap_panel(cx));
            }
            let pos = q.iter().position(|&n| n == i).unwrap_or(0);
            let mut nav = row().flex_wrap().child(title(
                format!("Issue {} of {}", pos + 1, q.len()),
                14.,
                p.accent,
            ));
            if q.len() > 1 {
                nav = nav
                    .child(self.button("queue-prev", "queue-prev", "Previous", None, false, cx))
                    .child(self.button("queue-next", "queue-next", "Next", None, false, cx));
            }
            panel = panel.child(nav);
        } else {
            let query = self.search.read(cx).value();
            let new_count = self
                .books
                .iter()
                .filter(|book| {
                    self.in_view(book) && matches(book, &query) && self.needs_lookup(book)
                })
                .count();
            let selected_new = self
                .books
                .iter()
                .filter(|b| self.smart.contains(b) && self.needs_lookup(b))
                .count();
            let live = !self.demo;
            let ready = self.vine["ready"] == true;
            let running = self.running.is_some();
            let review = q.len();
            let matched = count("matched");
            let (headline, guide, action, caption) = if self.running.as_deref()
                == Some("Comic Vine")
                && review > 0
            {
                (
                    format!("{review} ready for review"),
                    "Accept saved matches while the rest of the batch runs.",
                    "queue-open",
                    format!("Review {review}"),
                )
            } else if self.running.as_deref() == Some("Comic Vine") {
                (
                    "Matching in Progress".into(),
                    "See Activity for progress and time remaining.",
                    "activity",
                    "View Progress".into(),
                )
            } else if selected_new > 0 && ready && !running && pending == 0 {
                (
                    format!("{selected_new} issues selected for lookup"),
                    "Check new issues and retry saved series for the selection.",
                    "cv-selected",
                    format!("Start Scraping ({selected_new})"),
                )
            } else if pending > 0 && ready && !running {
                (
                    format!("{pending} issues still waiting"),
                    "Continue where matching stopped. Saved results will be reused.",
                    "cv-resume",
                    format!("Resume {pending}"),
                )
            } else if review > 0 {
                (
                    format!(
                        "{review} {} your review",
                        if review == 1 {
                            "issue needs"
                        } else {
                            "issues need"
                        }
                    ),
                    "Compare saved results, confirm the right issue or skip it for later.",
                    "queue-open",
                    if review == 1 {
                        "Review 1 Issue".into()
                    } else {
                        format!("Review {review} Issues")
                    },
                )
            } else if self.books.is_empty() {
                (
                    "Add Comics to Get Started".into(),
                    "Choose a folder and scan it before matching.",
                    "sources",
                    "Choose Import Folder".into(),
                )
            } else if !ready {
                (
                    "Connect Comic Vine".into(),
                    "Enter your API key to look up issues, or try the offline samples.",
                    "",
                    "".into(),
                )
            } else if new_count > 0 && !running {
                (
                    format!("{new_count} to check in this view"),
                    "Look up these issues and save matches to your catalog. The original files stay unchanged.",
                    "cv-all",
                    format!("Start Scraping ({new_count})"),
                )
            } else if running {
                (
                    "Another Task Is Running".into(),
                    "Finish the current task before starting a new lookup.",
                    "activity",
                    "View Progress".into(),
                )
            } else if self.selected.is_none() {
                (
                    "No Issues in View".into(),
                    "Clear the search to see your comics.",
                    "",
                    "".into(),
                )
            } else {
                (
                    "All Issues in View Matched".into(),
                    "Select an issue below to check its match, or export copies with the saved metadata.",
                    "exports",
                    "Export CBZ".into(),
                )
            };
            heading = heading.child(
                self.button(
                    "match-settings",
                    "match-settings",
                    "Matching Settings",
                    Some(IconName::ChevronDown),
                    self.match_settings,
                    cx,
                )
                .border_1()
                .border_color(rgb(p.line)),
            );
            let mut next = row().flex_wrap().gap_3().child(
                col()
                    .flex_1()
                    .min_w(px(260.))
                    .gap_1()
                    .child(title(headline, 20., p.ink))
                    .child(label(guide, 14., p.muted)),
            );
            if !action.is_empty() {
                next = next.child(
                    self.button("next-match", action, caption, None, false, cx)
                        .bg(rgb(p.accent))
                        .text_color(rgb(p.panel)),
                );
            }
            let mut summary = row()
                .flex_wrap()
                .gap_3()
                .child(self.button(
                    "matched-summary",
                    "matched-summary",
                    format!("{matched} Matched"),
                    None,
                    true,
                    cx,
                ))
                .child(label(format!("{review} to Review"), 13., p.muted))
                .child(label(format!("{pending} Pending"), 13., p.muted));
            if count("waiting") > 0 {
                summary = summary.child(label(
                    format!("{} waiting for issues", count("waiting")),
                    13.,
                    p.muted,
                ));
            }
            if new_count > 0 && action != "cv-all" && action != "cv-selected" && ready && !running {
                summary = summary.child(
                    self.button(
                        "cv-all",
                        "cv-all",
                        format!("Scrape {new_count} in View"),
                        None,
                        false,
                        cx,
                    )
                    .border_1()
                    .border_color(rgb(p.line)),
                );
            }
            if self.running.as_deref() == Some("Comic Vine") && live {
                summary =
                    summary.child(self.button("vine-pause", "vine-pause", "Pause", None, true, cx));
            }
            panel = panel.child(heading).child(
                col()
                    .gap_3()
                    .rounded_lg()
                    .p_4()
                    .bg(rgb(p.panel))
                    .child(next)
                    .child(summary),
            );
            if self.demo {
                panel=panel.child(label("Offline samples use simulated results. No network requests or library changes.",13.,p.muted));
            }
            if self.match_settings || !ready {
                let mut tools = row().flex_wrap().child(self.button(
                    "cv-mode",
                    "cv-mode",
                    if self.demo {
                        "Switch to Live"
                    } else {
                        "Try Offline Samples"
                    },
                    None,
                    false,
                    cx,
                ));
                if live && ready {
                    tools = tools.child(self.button(
                        "vine-key",
                        "vine-key",
                        "Change API Key",
                        None,
                        false,
                        cx,
                    ));
                }
                panel = panel.child(tools);
                if live && (!ready || self.show_key) {
                    panel = panel.child(
                        row()
                            .flex_wrap()
                            .child(div().w(px(285.)).child(
                                Input::new(&self.key_entry).id("cv-key-value").content_type(
                                    gpui_kit::component::input::InputContentType::Password,
                                ),
                            ))
                            .child(self.button(
                                "vine-save",
                                "vine-save",
                                "Save API Key",
                                None,
                                true,
                                cx,
                            )),
                    );
                }
            }
            if live && self.match_settings {
                panel = panel.child(label(
                    "Select a setting to cycle through its values.",
                    13.,
                    p.muted,
                ));
                let cfg = &self.vine["options"];
                let mut bar = row().flex_wrap().gap_1();
                for (k, t) in [
                    ("mode", "Matching"),
                    ("limit", "Cover Cap"),
                    ("delay", "API Delay (s)"),
                    ("days", "Cache Days"),
                ] {
                    if (cfg["mode"] == "Metadata" && matches!(k, "limit" | "distance"))
                        || (cfg["mode"] == "Exhaustive" && k == "limit")
                    {
                        continue;
                    }
                    let key = format!("opt:{k}");
                    bar = bar.child(self.button(
                        &key,
                        &key,
                        format!(
                                "{t} · {}",
                                cfg[k]
                                    .as_str()
                                    .map(String::from)
                                    .unwrap_or_else(|| cfg[k].to_string())
                            ),
                        None,
                        k == "mode",
                        cx,
                    ));
                }
                panel = panel.child(bar);
                if cfg["mode"] != "Metadata" {
                    panel = panel.child(self.tolerance_panel(true, cx));
                }
                if cfg["mode"] == "Exhaustive" {
                    panel=panel.child(label("All returned covers for ambiguous matches. One second per uncached cover or more. Total unknown until metadata arrives.",13.,p.muted));
                }
            }
        }
        if self.selected.is_none() {
            return panel.child(label(
                "Select a comic or clear the library search.",
                14.,
                p.muted,
            ));
        }
        let saved = &jobs[b["id"].to_string()];
        let v = saved;
        if !self.reviewing && !fixing {
            let mut selected = row()
                .flex_wrap()
                .child(title(name(b), 15., p.ink).min_w_0().flex_1().truncate());
            if v["state"] == "waiting" {
                selected = selected.child(title(
                    format!("Waiting · {}", text(&v["waiting_volume"], "name")),
                    13.,
                    p.accent,
                ));
                if self.running.is_none() {
                    selected = selected.child(self.button(
                        "change-series",
                        "change-series",
                        "Change Series",
                        None,
                        false,
                        cx,
                    ));
                }
            }
            if v["state"] == "review" {
                selected = selected.child(self.button(
                    "queue-selected",
                    "queue-open",
                    "Review This Issue",
                    None,
                    true,
                    cx,
                ));
            } else if v["state"] == "matched" {
                selected = selected.child(title("Matched", 13., p.accent)).child(
                    self.button(
                        "fix-match",
                        "fix-match",
                        "Fix Match",
                        Some(IconName::Search),
                        true,
                        cx,
                    )
                    .border_1()
                    .border_color(rgb(p.line)),
                );
            }
            if self.matched_only && v["state"] == "matched" {
                let confirm = self.clear_target.is_some() && self.clear_target == b["id"].as_i64();
                selected = selected.child(self.button(
                    "remove-saved",
                    if confirm { "cv-clear" } else { "clear-saved" },
                    if confirm {
                        "Confirm Clear Match"
                    } else {
                        "Clear Match"
                    },
                    None,
                    false,
                    cx,
                ));
            }
            if self.running.is_none() && self.smart.chosen.len() > 1 && self.vine["ready"] == true {
                let n = self
                    .books
                    .iter()
                    .filter(|b| self.smart.contains(b) && self.needs_lookup(b))
                    .count();
                selected = if n > 0 {
                    selected.child(self.button(
                        "cv-selected",
                        "cv-selected",
                        format!("Scrape {n} in Selection"),
                        None,
                        true,
                        cx,
                    ))
                } else {
                    selected.child(label("No issues selected for lookup", 13., p.muted))
                };
            } else if self.running.is_none() && self.needs_lookup(b) && self.vine["ready"] == true {
                selected = selected.child(self.button(
                    "cv-one",
                    "cv-one",
                    "Match This Issue",
                    None,
                    false,
                    cx,
                ));
            }
            panel = panel.child(selected);
            return panel.child(title("Issues in View", 16., p.ink));
        }
        let explanation = review_reason(v);
        let reason = explanation.as_str();
        let head = row()
            .flex_wrap()
            .child(title(name(b), 19., p.ink))
            .child(label(
                if reason.is_empty() {
                    "Ready to Scrape"
                } else {
                    reason
                }
                .to_owned(),
                14.,
                p.muted,
            ));
        let mut head = head;
        if self.reviewing
            && self.running.is_none()
            && self.vine["options"]["mode"] != "Metadata"
            && v["run"].is_null()
            && v["art_warning"].is_null()
            && v["reason"] == "Partial results · check manually"
            && v["rows"].as_array().is_some_and(|rows| {
                rows.iter().filter(|r| r["issue"].is_object()).count() == 1
                    && rows.iter().any(|r| {
                        r["distance"].as_u64().is_some_and(|d| {
                            d <= reforged::structure::limits(
                                self.vine["options"]["tolerance"].as_u64().unwrap_or(1),
                            )
                            .1
                        }) && r["reason"] == "Exact series and issue"
                    })
            })
        {
            head = head.child(self.button(
                "verify-issue",
                "cv-one",
                "Recheck with Comic Vine",
                None,
                true,
                cx,
            ));
        }
        panel = panel.child(head);
        if self.chooser.open {
            panel = panel.child(self.choose_panel(i, cx));
        } else if let Some(rows) = v["rows"].as_array() {
            let candidate_count = rows.iter().filter(|r| r["issue"]["id"].is_number()).count();
            let side = width >= if candidate_count > 1 { 1590. } else { 1120. };
            let h = if side { 266. } else { 220. };
            let mut cards = div().flex().items_stretch().gap_3().w_full();
            let card = || {
                (if side {
                    row().gap_3()
                } else {
                    col().items_center().gap_1()
                })
                .flex_1()
                .min_w_0()
                .rounded_lg()
                .p_3()
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.line))
            };
            let cover = |im: Arc<Image>| {
                img(im)
                    .w(px(h * 0.69))
                    .h(px(h))
                    .object_fit(ObjectFit::Contain)
            };
            let mut controls = row().flex_wrap().child(title(
                match candidate_count {
                    0 => format!("No issue found for “{}”", text(v, "query")),
                    1 => "Compare your cover and issue number before confirming.".to_string(),
                    n => format!("{n} possible issues for “{}”", text(v, "query")),
                },
                14.,
                p.muted,
            ));
            if self.candidate_page > 0 {
                controls = controls.child(self.button(
                    "vine-prev",
                    "vine-prev",
                    "Previous Results",
                    None,
                    false,
                    cx,
                ));
            }
            if (self.candidate_page + 1) * 2 < candidate_count {
                controls = controls.child(self.button(
                    "vine-more",
                    "vine-more",
                    "More Results",
                    None,
                    false,
                    cx,
                ));
            }
            let info = || col().min_w_0().w_full().gap_1().items_start();
            let art = || {
                col()
                    .w(px(h * 0.69))
                    .h(px(h))
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
            };
            cards = cards.child(
                card()
                    .bg(rgb(p.tint))
                    .child(art().child(cover(self.images[i].clone())))
                    .child(
                        info()
                            .child(title("YOUR FILE", 12., p.accent))
                            .child(title(name(b), 15., p.ink))
                            .child(label(
                                format!("{}   ·   {} pages", text(b, "year"), text(b, "pages")),
                                13.,
                                p.muted,
                            ))
                            .child(label(text(b, "file").to_owned(), 12., p.muted).w_full()),
                    ),
            );
            for (n, r) in candidates_page(v, self.candidate_page) {
                let vol = &r["volume"];
                let issue = &r["issue"];
                let url = best_art(r);
                let mut media = art();
                let mut tile = if side {
                    info().h_full().justify_center()
                } else {
                    info().flex_1()
                };
                {
                    tile = tile.child(title(
                        format!(
                            "{}   ·   {}",
                            if self.demo { "SAMPLE" } else { "COMIC VINE" },
                            n + 1
                        ),
                        12.,
                        p.accent,
                    ));
                    if self.demo && issue.is_object() {
                        if n == 0 {
                            media = media.child(cover(self.images[i].clone()));
                        } else {
                            media = media.child(label("No sample cover", 13., p.muted).h(px(h)));
                        }
                    } else if let Some(image) = self.art.get(url) {
                        media = media.child(cover(image.clone()));
                    } else if self.running.is_some() && !url.is_empty() {
                        media = media.child(label("Cover not cached", 12., p.muted));
                    } else if !url.is_empty() && !self.demo {
                        let key = format!("art:{n}");
                        media = media.child(
                            col()
                                .h(px(h))
                                .justify_center()
                                .child(self.button(&key, &key, "Load Cover", None, true, cx))
                                .child(label("1 network request", 12., p.muted)),
                        );
                    } else {
                        media = media.child(label("Cover unavailable", 13., p.muted).h(px(h)));
                    }
                }
                tile = tile
                    .child(title(
                        format!("{}   ({})", text(vol, "name"), text(vol, "start_year")),
                        15.,
                        p.ink,
                    ))
                    .child(label(
                        format!(
                            "{}   ·   Volume ID {}",
                            text(&vol["publisher"], "name"),
                            vol["id"]
                        ),
                        13.,
                        p.muted,
                    ))
                    .child(label(text(r, "reason").to_owned(), 13., p.muted));
                if let Some(d) = r["distance"].as_u64() {
                    tile = tile.child(title(
                        if let Some(score) = r["structure"].as_f64() {
                            format!("Artwork Similarity {score:.2} · {d} bits different")
                        } else {
                            format!("Cover Difference · {d} of 63 bits")
                        },
                        13.,
                        p.accent,
                    ));
                }
                if issue["id"].is_number() {
                    let key = format!("cv-use-{n}");
                    tile = tile.child(label(
                        format!(
                            "#{}   ·   {}   ·   ID {}",
                            text(issue, "issue_number"),
                            text(issue, "cover_date"),
                            issue["id"]
                        ),
                        12.,
                        p.muted,
                    ));
                    if fixing
                        && saved["rows"][saved["chosen"].as_u64().unwrap_or_default() as usize]["issue"]
                            ["id"]
                            == issue["id"]
                    {
                        tile = tile.child(title("Current Match", 14., p.accent));
                    } else {
                        let actions = row().flex_wrap().w_full().justify_end();
                        tile = tile.child(div().flex_1()).child(actions.child(self.button(
                            &key,
                            &key,
                            if fixing {
                                "Replace Match"
                            } else {
                                "Accept This Match"
                            },
                            None,
                            true,
                            cx,
                        )));
                    }
                }
                cards = cards.child(card().child(media).child(tile));
            }
            panel = panel.child(controls).child(cards);
            if self.demo && self.reviewing {
                panel = panel.child(label(
                    "Offline simulation. The first sample repeats your cover for comparison.",
                    13.,
                    p.muted,
                ));
            }
        }
        let mut actions = row().flex_wrap().justify_end();
        if !self.chooser.open {
            actions = actions.child(self.button(
                "raw-open",
                "raw-open",
                "See More Options",
                None,
                true,
                cx,
            ));
        } else if self.reviewing
            && self.chooser.can_wait()
            && !matches!(issue(b).as_str(), "" | "?" | "null")
        {
            actions = actions.child(self.button(
                "raw-wait",
                "raw-wait",
                "Save Series for Later",
                None,
                true,
                cx,
            ));
        }
        if self.reviewing {
            actions = actions
                .child(
                    self.button(
                        "review-delete",
                        "review-delete",
                        "Delete",
                        Some(IconName::Delete),
                        false,
                        cx,
                    )
                    .border_1()
                    .border_color(rgb(p.line)),
                )
                .child(self.button("skip-issue", "skip-issue", "Skip", None, true, cx));
        }
        panel = panel.child(actions);
        let mut options = col().gap_1().flex_1().min_w(px(240.));
        if !fixing
            && (self.chooser.issues.is_some()
                || v["rows"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["issue"].is_object())))
        {
            let scope = &self.scopes[b["id"].to_string()];
            let related = self
                .books
                .iter()
                .filter(|other| {
                    let key = other["id"].to_string();
                    let state = &jobs[&key]["state"];
                    scope.is_string()
                        && other["id"] != b["id"]
                        && self.scopes[&key] == *scope
                        && (state.is_null() || state == "pending")
                })
                .collect::<Vec<_>>();
            let mut actions = row().flex_wrap().child(
                div().id("vine-run").test_support().child(
                    gpui_kit::component::checkbox::Checkbox::new("remember-volume")
                        .label("Remember Volume")
                        .checked(self.apply_run)
                        .on_change(cx.listener(|s, checked: &bool, _, cx| {
                            s.apply_run = *checked;
                            cx.notify();
                        })),
                ),
            );
            if related.is_empty() {
                actions = actions.child(label("0 other issues", 12., p.muted));
            } else {
                actions = actions.child(self.button(
                    "show-related",
                    "show-related",
                    format!(
                        "{} {} other issue{}",
                        if self.show_related { "Hide" } else { "Review" },
                        related.len(),
                        if related.len() == 1 { "" } else { "s" }
                    ),
                    None,
                    true,
                    cx,
                ));
            }
            options=options.child(actions).child(label("Guides future matches in this folder for the same series, volume and publisher. Each issue is checked separately.",12.,p.muted).line_height(px(16.)));
            if self.show_related {
                for other in related {
                    options = options.child(label(
                        format!("{}   ·   {}", name(other), text(other, "file")),
                        12.,
                        p.ink,
                    ));
                }
            }
        }
        let mut search = row()
            .flex_wrap()
            .gap_2()
            .child(
                div().w(px(252.)).child(
                    Input::new(&self.vine_query)
                        .id("vine-search")
                        .cleanable(true),
                ),
            )
            .child(self.button(
                "cv-search",
                "cv-search",
                "Search",
                Some(IconName::Search),
                true,
                cx,
            ));
        if !fixing && v["previous"] == true {
            search = search.child(self.button(
                "cv-previous",
                "cv-previous",
                "Previous Search",
                None,
                false,
                cx,
            ));
        }
        let find = {
            col()
                .gap_1()
                .p_3()
                .rounded_lg()
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.line))
                .child(title("Search Again", 14., p.ink))
                .child(search)
        };
        panel.child(
            row()
                .items_start()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .child(options)
                .child(find),
        )
    }
}
fn candidates_page(v: &Value, page: usize) -> Vec<(usize, &Value)> {
    let mut order: Vec<_> = v["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, r)| r["issue"]["id"].is_number())
        .collect();
    order.sort_by_key(|(i, r)| {
        (
            v["chosen"] != *i,
            r["issue"].is_null(),
            r["distance"].as_u64().unwrap_or(64),
        )
    });
    order.into_iter().skip(page * 2).take(2).collect()
}

#[cfg(test)]
mod review_tests {
    use super::candidates_page;
    #[test]
    fn strongest_cover_first_keeps_original_index() {
        let v = serde_json::json!({"rows":[{},{"issue":{"id":1},"distance":14},{"issue":{"id":2},"distance":0}]});
        assert_eq!(candidates_page(&v, 0)[0].0, 2);
        assert!(candidates_page(&v, 1).is_empty());
    }
}

fn review_reason(job: &Value) -> String {
    let reason = text(job, "reason");
    if job["state"] != "review"
        || !matches!(
            reason,
            "Partial results · check manually" | "No unique compatible issue"
        )
    {
        return reason.into();
    }
    let rows = job["rows"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let issues: Vec<_> = rows
        .iter()
        .filter(|r| r["issue"]["id"].is_number())
        .collect();
    if issues.is_empty() {
        if rows.iter().any(|r| {
            r["reason"] == "Excluded publisher"
                && text(&r["volume"], "name").eq_ignore_ascii_case(text(job, "query"))
        }) {
            return "Publisher filter skipped issue lookups. Choose a series to check it manually."
                .into();
        }
        return if rows
            .iter()
            .any(|r| r["reason"] == "No verified issue in this volume")
        {
            "Series found. No verified issue with this number in the checked volumes."
        } else {
            "No exact series title in the saved results. Try another title."
        }
        .into();
    }
    if issues
        .iter()
        .all(|r| r["reason"] == "No local issue year or volume")
    {
        return format!(
            "{} possible issues. Check the edition and year.",
            issues.len()
        );
    }
    if issues.len() == 1 {
        let r = issues[0];
        let date = text(&r["issue"], "store_date");
        let hint = if date.is_empty() {
            String::new()
        } else {
            format!(" · Released {date}")
        };
        if r["reason"] == "Issue predates volume" {
            return format!("Local year precedes the volume start{hint}");
        }
        if r["reason"] == "Exact series and issue" && reason.starts_with("Partial") {
            return format!("One compatible issue in an incomplete search{hint}");
        }
        if !text(r, "reason").is_empty() {
            return format!("{}{hint}", text(r, "reason"));
        }
    }
    reason.into()
}

#[cfg(test)]
mod reason_tests {
    use super::review_reason;
    use serde_json::json;
    #[test]
    fn distinguish_incomplete_results() {
        let mut job =
            json!({"state":"review","reason":"Partial results · check manually","rows":[]});
        assert!(review_reason(&job).contains("title"));
        job["rows"] = json!([{"reason":"No verified issue in this volume"}]);
        assert!(review_reason(&job).contains("number"));
        job["rows"] =
            json!([{"reason":"Exact series and issue","issue":{"id":1,"store_date":"2026-12-16"}}]);
        assert!(review_reason(&job).contains("2026-12-16"));
    }
}
