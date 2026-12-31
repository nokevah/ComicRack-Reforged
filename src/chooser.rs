use super::vine_panel::{art_url, best_art};
use super::*;
#[derive(Default)]
pub(super) struct Chooser {
    book: Option<i64>,
    pub(super) open: bool,
    series: Value,
    pub(super) issues: Option<Value>,
    sort: String,
    descending: bool,
    volume: usize,
    issue: usize,
    token: u64,
    busy: bool,
    hint: String,
    cover: String,
    variant: usize,
}
impl Chooser {
    pub(super) fn reset(&mut self) {
        *self = Self {
            token: self.token + 1,
            ..Default::default()
        };
    }
    fn volume_row(&self) -> &Value {
        &self.series["draft"]["rows"][self.volume]["volume"]
    }
    pub(super) fn can_wait(&self) -> bool {
        !self.busy && self.volume_row()["id"].is_i64()
    }
    fn current(&self) -> &Value {
        self.issues.as_ref().unwrap_or(&self.series)
    }
    pub(super) fn selected(&self) -> &Value {
        &self.current()["draft"]["rows"][if self.issues.is_some() {
            self.issue
        } else {
            self.volume
        }]
    }
    fn covers(&self) -> Vec<&str> {
        let r = self.selected();
        let first = best_art(r);
        let mut urls = vec![];
        if !first.is_empty() {
            urls.push(first);
        }
        for image in std::iter::once(&r["issue"]["image"]).chain(
            r["issue"]["associated_images"]
                .as_array()
                .into_iter()
                .flatten(),
        ) {
            if let Some(url) = [
                "small_url",
                "medium_url",
                "thumb_url",
                "original_url",
                "original",
                "url",
            ]
            .iter()
            .filter_map(|k| image[*k].as_str())
            .find(|u| !u.is_empty())
                && !urls.contains(&url)
            {
                urls.push(url);
            }
        }
        urls
    }
    fn url(&self) -> &str {
        let r = self.selected();
        let url = self.covers().get(self.variant).copied().unwrap_or_default();
        if url.is_empty() && self.issues.is_none() {
            art_url(&r["volume"])
        } else {
            url
        }
    }
}
impl Library {
    pub(super) fn sync_chooser(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self
            .selected
            .filter(|_| self.reviewing || self.inspect_match.is_some())
        else {
            self.chooser.reset();
            return;
        };
        let b = &self.books[i];
        let Some(id) = b["id"].as_i64() else {
            return;
        };
        let c = &mut self.chooser;
        if c.book != Some(id) {
            c.reset();
            c.book = Some(id);
            let saved = &self.vine["jobs"][id.to_string()];
            let query = if text(saved, "query").is_empty() {
                text(b, "series")
            } else {
                text(saved, "query")
            }
            .to_string();
            self.vine_query
                .update(cx, |q, cx| q.set_value(query.clone(), w, cx));
            let mut seen = std::collections::HashSet::new();
            let rows = saved["rows"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["volume"]["id"].as_i64().is_some_and(|n| seen.insert(n)))
                .collect::<Vec<_>>();
            c.open = self.reviewing
                && !saved["rows"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["issue"]["id"].is_number()));
            c.series = serde_json::json!({"draft":{"query":query,"rows":rows},"page":0,"more":seen.len()>=100});
        }
        if !c.open || self.demo || cfg!(test) {
            return;
        }
        let url = c.url().to_owned();
        if url.is_empty() || self.art.contains_key(&url) {
            return;
        }
        if let Ok(Some(bytes)) = self.db.cached_art(&url) {
            self.art
                .insert(url, Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
            return;
        }
        if c.cover == url || c.busy {
            return;
        }
        c.cover = url.clone();
        let token = c.token;
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            if !view
                .update(cx, |s, _| {
                    s.chooser.open && s.chooser.token == token && s.chooser.url() == url
                })
                .unwrap_or(false)
            {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move {
                    Store::open()
                        .and_then(|db| db.load_art(&url, &|_, _, _| {}))
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                if s.chooser.token == token {
                    if let Err(e) = result {
                        s.chooser.hint = format!("Cover unavailable · {e}");
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn choose_action(&mut self, k: &str, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let i = self
            .selected
            .ok_or_else(|| anyhow::anyhow!("Choose a comic"))?;
        let b = &self.books[i];
        let id = b["id"].as_i64().unwrap();
        let demo = self.demo;
        let next = self.next_review_id();
        let c = &mut self.chooser;
        if let Some(key) = k.strip_prefix("raw-sort-") {
            c.descending = c.sort == key && !c.descending;
            c.sort = key.to_owned();
            return Ok(());
        }
        if k == "raw-wait" {
            anyhow::ensure!(
                self.reviewing && c.book == Some(id) && c.can_wait(),
                "Choose a series"
            );
            self.db
                .wait_for_issue(demo, id, text(b, "stamp"), c.volume_row())?;
            self.record_review(i, Outcome::Waiting);
            self.reload()?;
            self.advance_review(next);
            self.status = "Series saved · scrape again to check for this issue".into();
            return Ok(());
        }
        anyhow::ensure!(c.book == Some(id), "Reopen this comic");
        c.open = true;
        c.token += 1;
        c.busy = false;
        c.hint.clear();
        c.cover.clear();
        if k == "raw-cover" {
            c.variant = (c.variant + 1) % c.covers().len().max(1);
            return Ok(());
        }
        c.variant = 0;
        if let Some(n) = k.strip_prefix("raw-row-") {
            let n = n.parse::<usize>()?;
            if c.issues.is_some() {
                c.issue = n;
            } else {
                c.volume = n;
            }
            return Ok(());
        }
        match k {
            "raw-close" => {
                c.open = false;
                return Ok(());
            }
            "raw-open" => return Ok(()),
            "raw-back" => {
                c.issues = None;
                return Ok(());
            }
            "raw-accept" => {
                let preview = c
                    .issues
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Select an issue"))?;
                let mut saved = self
                    .db
                    .choose_issue(demo, id, c.issue, preview, self.apply_run)?;
                saved["state"] = "matched".into();
                self.vine["jobs"][id.to_string()] = saved;
                c.reset();
                self.apply_run = false;
                self.show_related = false;
                self.inspect_match = None;
                if self.running.is_none() {
                    self.reload()?;
                }
                if self.reviewing {
                    self.record_review(i, Outcome::Matched);
                    self.advance_review(next);
                }
                self.status = "Match saved".into();
                return Ok(());
            }
            _ => {}
        }
        let mut query = text(&c.series["draft"], "query").to_string();
        let mut page = c.current()["page"].as_u64().unwrap_or(0) as usize;
        let mut issues = c.issues.is_some();
        match k {
            "cv-search" => {
                query = self.vine_query.read(cx).value().trim().to_string();
                page = 0;
                issues = false;
            }
            "raw-issues" => {
                page = 0;
                issues = true;
            }
            "raw-prev" => page = page.saturating_sub(1),
            "raw-next" => page += 1,
            _ => anyhow::bail!("Unknown search action"),
        }
        let volume = issues.then(|| c.series["draft"]["rows"][c.volume]["volume"].clone());
        let token = c.token;
        let wanted = issue(b);
        c.busy = true;
        self.apply_run = false;

        cx.spawn(async move |view, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    Store::open()
                        .and_then(|db| db.lookup(demo, id, &query, volume.as_ref(), page))
                        .map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                let c = &mut s.chooser;
                if c.token != token || c.book != Some(id) || s.demo != demo {
                    return;
                }
                c.busy = false;
                c.cover.clear();
                match res {
                    Ok(v) if issues => {
                        c.issue = v["draft"]["rows"]
                            .as_array()
                            .and_then(|rows| {
                                rows.iter().position(|r| {
                                    text(&r["issue"], "issue_number").trim_start_matches('0')
                                        == wanted.trim_start_matches('0')
                                })
                            })
                            .unwrap_or(0);
                        c.issues = Some(v);
                    }
                    Ok(v) => {
                        c.series = v;
                        c.volume = 0;
                        c.issues = None;
                    }
                    Err(e) => c.hint = e,
                }
                if let Ok(u) = s.db.call("cv-usage", &["live".into()]) {
                    s.vine["usage"] = u;
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    pub(super) fn choose_panel(&self, i: usize, cx: &Context<Self>) -> Div {
        let c = &self.chooser;
        let p = self.palette();
        let b = &self.books[i];
        let issues = c.issues.is_some();
        let data = c.current();
        let rows = data["draft"]["rows"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let page = data["page"].as_u64().unwrap_or_default();
        let r = c.selected();
        let v = &r["volume"];
        let iss = &r["issue"];
        let q = text(&data["draft"], "query");
        let mut top = row()
            .flex_wrap()
            .child(title(
                if issues {
                    "Choose an Issue"
                } else {
                    "Choose a Comic Book Series"
                },
                16.,
                p.ink,
            ))
            .child(label(
                format!("“{q}”  ·  {} results on page {}", rows.len(), page + 1),
                13.,
                p.muted,
            ))
            .child(div().flex_1());
        for (show, key, caption) in [
            (page > 0, "raw-prev", "Previous Page"),
            (data["more"] == true, "raw-next", "Next Page"),
            (issues, "raw-back", "Back to Series"),
            (true, "raw-close", "Saved Results"),
        ] {
            if show {
                top = top.child(self.button(key, key, caption, None, false, cx));
            }
        }
        let mut list = col()
            .id(SharedString::from(format!(
                "results-{}-{}-{page}-{q}-{}",
                b["id"],
                issues,
                c.volume * (issues as usize)
            )))
            .h(px(254.))
            .overflow_y_scroll();
        let mut ordered: Vec<_> = rows.iter().enumerate().collect();
        if !issues && !c.sort.is_empty() {
            ordered.sort_by_cached_key(|(_, item)| {
                let v = &item["volume"];
                match c.sort.as_str() {
                    "year" => format!(
                        "{:08}",
                        text(v, "start_year").parse::<u32>().unwrap_or_default()
                    ),
                    "publisher" => text(&v["publisher"], "name").to_lowercase(),
                    _ => text(v, "name").to_lowercase(),
                }
            });
            if c.descending {
                ordered.reverse();
            }
        }
        for (n, item) in ordered {
            let key = format!("raw-row-{n}");
            let active = if issues { c.issue == n } else { c.volume == n };
            let volume = &item["volume"];
            let issue = &item["issue"];
            let color = if active { 0xffffff } else { p.ink };
            let mut line = self
                .button(&key, &key, "", None, active, cx)
                .w_full()
                .flex_shrink_0()
                .py_1()
                .px_2();
            if issues {
                line = line
                    .child(
                        title(format!("#{}", text(issue, "issue_number")), 13., color).w(px(66.)),
                    )
                    .child(
                        label(text(issue, "name").to_owned(), 13., color)
                            .flex_1()
                            .truncate(),
                    )
                    .child(label(text(issue, "cover_date").to_owned(), 12., color));
            } else {
                line = line
                    .child(
                        label(text(volume, "name").to_owned(), 13., color)
                            .flex_1()
                            .truncate(),
                    )
                    .child(label(text(volume, "start_year").to_owned(), 13., color).w(px(60.)))
                    .child(
                        label(
                            volume["count_of_issues"]
                                .as_u64()
                                .map(|n| n.to_string())
                                .unwrap_or_default(),
                            13.,
                            color,
                        )
                        .w(px(48.)),
                    )
                    .child(
                        label(text(&volume["publisher"], "name").to_owned(), 13., color)
                            .w(px(116.))
                            .truncate(),
                    );
            }
            list = list.child(line);
        }
        if rows.is_empty() {
            list = list.child(
                label(
                    if issues {
                        "No issues returned. Save the series for later or choose another series."
                    } else {
                        "No saved series. Use Search Again below to look up this comic."
                    },
                    14.,
                    p.muted,
                )
                .p_3(),
            );
        }
        let sort = |key: &str, caption: &str| {
            let id = match key {
                "series" => "raw-sort-series",
                "year" => "raw-sort-year",
                _ => "raw-sort-publisher",
            };
            let suffix = if c.sort != key {
                ""
            } else if c.descending {
                " ↓"
            } else {
                " ↑"
            };
            self.button(
                id,
                id,
                format!("{caption}{suffix}"),
                None,
                c.sort == key,
                cx,
            )
            .py_1()
            .px_1()
            .text_size(px(12.))
        };
        let heading = if issues {
            row()
                .child(title("Number", 12., p.muted).w(px(66.)))
                .child(title("Title", 12., p.muted).flex_1())
                .child(title("Cover Date", 12., p.muted))
        } else {
            row()
                .child(sort("series", "Series").flex_1())
                .child(sort("year", "Year").w(px(60.)))
                .child(title("Issues", 12., p.muted).w(px(48.)))
                .child(sort("publisher", "Publisher").w(px(116.)))
        };
        let cover = |im: Arc<Image>| {
            img(im)
                .w(px(150.))
                .h(px(230.))
                .object_fit(ObjectFit::Contain)
        };
        let local = col()
            .gap_1()
            .items_center()
            .child(title("Your File", 13., p.accent))
            .child(cover(self.images[i].clone()));
        let mut preview = col().gap_1().items_center().w(px(155.)).child(title(
            if iss.is_object() {
                format!("Issue #{}", text(iss, "issue_number"))
            } else {
                "Series Cover".into()
            },
            13.,
            p.accent,
        ));
        if let Some(im) = self.art.get(c.url()) {
            preview = preview.child(cover(im.clone()));
        } else {
            preview = preview.child(
                label(
                    if c.url().is_empty() && !issues {
                        "Show Issues to check covers"
                    } else if c.url().is_empty() || !c.hint.is_empty() {
                        "Cover unavailable"
                    } else {
                        "Loading cover…"
                    },
                    13.,
                    p.muted,
                )
                .mt_4(),
            );
        }
        let covers = c.covers().len();
        if covers > 1 {
            preview = preview.child(self.button(
                "raw-cover",
                "raw-cover",
                format!("Cover {} of {} ›", c.variant + 1, covers),
                None,
                false,
                cx,
            ));
        }
        let mut foot = row().flex_wrap();
        if c.busy {
            foot = foot.child(title("Searching Comic Vine…", 14., p.accent));
        } else if !rows.is_empty() {
            foot = foot.child(label(
                format!(
                    "{} ({}) · {} · Volume {}",
                    text(v, "name"),
                    text(v, "start_year"),
                    text(&v["publisher"], "name"),
                    v["id"]
                ),
                13.,
                p.ink,
            ));
            if issues {
                if issue(b).trim_start_matches('0')
                    != text(iss, "issue_number").trim_start_matches('0')
                {
                    foot = foot.child(title(
                        format!(
                            "Check number · file #{} → selected #{}",
                            issue(b),
                            text(iss, "issue_number")
                        ),
                        13.,
                        p.accent,
                    ));
                }
                foot = foot.child(div().flex_1()).child(self.button(
                    "raw-accept",
                    "raw-accept",
                    if self.reviewing {
                        "Accept This Match"
                    } else {
                        "Replace Match"
                    },
                    None,
                    true,
                    cx,
                ));
            } else {
                foot = foot.child(div().flex_1()).child(self.button(
                    "raw-issues",
                    "raw-issues",
                    "Show Issues",
                    None,
                    true,
                    cx,
                ));
            }
        }
        let mut panel = col()
            .gap_2()
            .rounded_lg()
            .p_3()
            .bg(rgb(p.panel))
            .child(top)
            .child(
                row()
                    .items_start()
                    .flex_wrap()
                    .child(local)
                    .child(
                        col()
                            .flex_1()
                            .min_w(px(330.))
                            .gap_1()
                            .child(heading.px_2())
                            .child(list),
                    )
                    .child(preview),
            )
            .child(foot);
        if !c.hint.is_empty() {
            panel = panel.child(label(c.hint.clone(), 13., p.accent));
        }
        panel
    }
}
