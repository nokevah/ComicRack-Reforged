use super::*;
use gpui_kit::prelude::FluentBuilder;
use std::time::Instant;

pub(super) struct Meter {
    start: Instant,
    pub(super) done: usize,
    total: usize,
    item: String,
    wait: String,
}
impl Default for Meter {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            done: 0,
            total: 0,
            item: String::new(),
            wait: String::new(),
        }
    }
}
fn duration(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3600, seconds % 3600 / 60),
    }
}
fn eta(done: usize, total: usize, elapsed: f64) -> String {
    if total == 0 {
        return "Starting…".into();
    }
    if done >= total {
        return "Finishing…".into();
    }
    if done == 0 || elapsed < 0.5 {
        return "Estimating…".into();
    }
    format!(
        "~{} left",
        duration((elapsed * (total - done) as f64 / done as f64).ceil() as u64)
    )
}
const RESOURCES: [(&str, &str); 3] = [
    ("search", "Series Searches"),
    ("issues", "Issue Lists"),
    ("issue", "Issue Details"),
];
fn level(u: &Value, key: &str) -> u8 {
    let cap = u["limit"].as_u64().unwrap_or(180).max(1);
    let n = u[key].as_u64().unwrap_or(0);
    if n >= cap {
        3
    } else if n * 100 >= 95 * cap {
        2
    } else if n * 100 >= 80 * cap || u["recent"][key].as_u64().unwrap_or(0) * 12 > cap {
        1
    } else {
        0
    }
}
fn traffic(dark: bool, n: u8) -> u32 {
    match (dark, n) {
        (true, 0) => 0x54d8a3,
        (false, 0) => 0x148356,
        (true, 1) => 0xf4dc57,
        (false, 1) => 0xd2b300,
        (true, _) => 0xff7586,
        (false, _) => 0xc62643,
    }
}
pub(super) fn warning(u: &Value) -> Option<String> {
    if u["wait_seconds"].as_u64().unwrap_or(0) > 0 {
        return Some(format!(
            "Comic Vine cooldown · {}s remaining",
            u["wait_seconds"]
        ));
    }
    let (key, name) = RESOURCES.into_iter().max_by_key(|(k, _)| level(u, k))?;
    let cap = u["limit"].as_u64()?;
    let used = u[key].as_u64()?;
    let kind = match level(u, key) {
        0 => return None,
        3 => "limit reached",
        2 => "nearly at limit",
        _ if u["recent"][key].as_u64().unwrap_or(0) * 12 > cap => "high 5-minute rate",
        _ => "approaching limit",
    };
    Some(format!("{name} · {kind} ({used}/{cap})"))
}
fn bar(p: Palette, fraction: f32) -> Div {
    div()
        .flex_1()
        .min_w(px(50.))
        .h(px(6.))
        .rounded_md()
        .bg(rgb(p.line))
        .child(
            div()
                .rounded_md()
                .bg(rgb(p.accent))
                .h_full()
                .w(relative(fraction.clamp(0., 1.))),
        )
}
impl Meter {
    pub(super) fn update(&mut self, n: usize, total: usize, item: &str) {
        self.done = self.done.max(n.min(total));
        self.total = total;
        if item.starts_with("Next request in ") {
            self.wait = item.into()
        } else {
            self.item = item.into();
            self.wait.clear()
        }
    }
    pub(super) fn summary(&self, p: Palette, expanded: bool) -> Div {
        let elapsed = self.start.elapsed().as_secs_f64();
        let mut line = row().gap_3();
        if self.total > 0 {
            let f = self.done as f32 / self.total as f32;
            line = line
                .child(label(format!("{} / {}", self.done, self.total), 13., p.ink))
                .child(bar(p, f))
                .child(title(
                    format!("{}%", (100. * f).floor() as usize),
                    13.,
                    p.accent,
                ));
        }
        if expanded {
            line = line.child(label(
                format!("{} elapsed", duration(elapsed as u64)),
                13.,
                p.muted,
            ))
        }
        line.child(title(eta(self.done, self.total, elapsed), 13., p.ink))
    }
}
impl Library {
    pub(super) fn activity_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let mut panel = col().id("session");
        if !self.activity {
            return panel;
        }
        panel = panel
            .flex_shrink_0()
            .max_h(px(320.))
            .overflow_y_scroll()
            .bg(rgb(p.panel))
            .border_t_1()
            .border_color(rgb(p.line))
            .px_4()
            .py_2()
            .gap_2()
            .child(
                row()
                    .flex_shrink_0()
                    .child(title("Activity Centre", 17., p.ink))
                    .child(label(
                        if self.running.is_some() {
                            "1 running"
                        } else {
                            "Idle"
                        },
                        13.,
                        p.muted,
                    ))
                    .when(
                        self.review_count() > 0 && self.wizard == 0 && !self.reviewing,
                        |line| {
                            line.child(self.button(
                                "activity-review",
                                "queue-open",
                                format!("{} to review", self.review_count()),
                                None,
                                true,
                                cx,
                            ))
                        },
                    )
                    .child(div().flex_1())
                    .child(self.button("dismiss", "activity", "", Some(IconName::X), false, cx)),
            );
        let failures = self.db.metadata_failures();
        if failures > 0 {
            panel = panel.child(row().flex_shrink_0()
                .child(label(format!("{failures} CBZ writes failed"), 13., p.ink))
                .child(self.button("retry-metadata", "retry-metadata", "Retry writes", None, false, cx)));
        }
        if let Some(task) = &self.running {
            let mut live = col().gap_1().flex_shrink_0().child(
                row()
                    .child(title(task.clone(), 15., p.accent))
                    .child(
                        label(self.meter.item.clone(), 13., p.ink)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    )
                    .child(label(self.meter.wait.clone(), 12., p.muted)),
            );
            live = live.child(self.meter.summary(p, true));
            panel = panel.child(live);
        }
        let u = &self.vine["usage"];
        let warn = warning(u);
        let status = warn.clone().unwrap_or_else(|| {
            if u["limit"].is_number() {
                "Within limits".into()
            } else {
                "Usage unavailable".into()
            }
        });
        let mut api = col()
            .gap_1()
            .border_t_1()
            .border_color(rgb(p.line))
            .flex_shrink_0()
            .child(
                row()
                    .flex_wrap()
                    .child(self.button(
                        "usage",
                        "usage",
                        "Comic Vine API Usage",
                        Some(if self.show_usage {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        }),
                        self.show_usage,
                        cx,
                    ))
                    .child(title(
                        status,
                        13.,
                        if warn.is_some() {
                            traffic(self.dark, 2)
                        } else {
                            p.ink
                        },
                    ))
                    .child(div().flex_1())
                    .child(label("Reforged only · rolling hour", 12., p.muted)),
            );
        if self.show_usage && u["limit"].is_number() {
            let cap = u["limit"].as_u64().unwrap_or(180).max(1);
            let mut meters = row().flex_wrap().gap_3();
            for (key, caption) in RESOURCES {
                let n = u[key].as_u64().unwrap_or_default();
                let recent = u["recent"][key].as_u64().unwrap_or_default();
                let remaining = if n > cap {
                    format!("{} over", n - cap)
                } else {
                    format!("{} left", cap - n)
                };
                let mut tint = p;
                tint.accent = traffic(self.dark, level(u, key));
                meters = meters.child(
                    col()
                        .flex_1()
                        .min_w(px(200.))
                        .gap_1()
                        .child(
                            row()
                                .flex_wrap()
                                .child(title(caption, 13., p.ink))
                                .child(div().flex_1())
                                .child(label(format!("{n} / {cap}"), 13., p.ink)),
                        )
                        .child(row().child(bar(tint, n as f32 / cap as f32)))
                        .child(label(
                            format!("{remaining}   ·   {recent} in the last 5 min"),
                            12.,
                            p.muted,
                        )),
                );
            }
            api = api.child(meters).child(label(
                format!(
                    "Cover downloads tracked separately   ·   {} this hour",
                    u["cover"]
                ),
                12.,
                p.muted,
            ));
        }
        panel = panel.child(api);
        if self.history.is_empty() {
            if self.running.is_none() {
                panel = panel.child(label(
                    "Scans, matches and exports will appear here.",
                    13.,
                    p.muted,
                ))
            }
        } else {
            panel = panel.child(
                row()
                    .flex_shrink_0()
                    .child(title("Session History", 14., p.ink))
                    .child(self.button(
                        "history-details",
                        "history-details",
                        if self.history_details {
                            "Hide Details"
                        } else {
                            "Show Details"
                        },
                        None,
                        self.history_details,
                        cx,
                    )),
            );
            for event in &self.history {
                let ok = matches!(event.state, "Complete" | "Saved");
                let color = if ok {
                    if self.dark { 0x70d6b2 } else { 0x116847 }
                } else if event.state == "Failed" {
                    if self.dark { 0xff99aa } else { 0xb82240 }
                } else {
                    p.accent
                };
                let state = row()
                    .w(px(108.))
                    .gap_1()
                    .text_color(rgb(color))
                    .child(Icon::new(if ok {
                        IconName::Check
                    } else {
                        IconName::Activity
                    }))
                    .child(title(event.state, 13., color));
                let mut entry = col()
                    .flex_shrink_0()
                    .gap_1()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .pt_2()
                    .child(
                        row()
                            .child(state)
                            .child(title(event.name.clone(), 13., p.ink).min_w(px(108.)))
                            .child(
                                label(event.summary.clone(), 13., p.ink)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(title(event.elapsed.clone(), 13., p.muted)),
                    );
                if self.history_details && !event.details.is_empty() {
                    entry = entry.child(label(event.details.clone(), 12., p.muted));
                }
                panel = panel.child(entry);
            }
        }
        panel
    }
}
#[cfg(test)]
mod tests {
    use super::{Meter, eta};
    #[test]
    fn progress_and_pacing() {
        assert_eq!(eta(0, 0, 0.), "Starting…");
        assert_eq!(eta(0, 20, 10.), "Estimating…");
        assert_eq!(eta(5, 20, 23.), "~1m 9s left");
        assert_eq!(eta(20, 20, 23.), "Finishing…");
        let mut m = Meter::default();
        m.update(5, 20, "Batman");
        m.update(4, 20, "Next request in 2s");
        assert_eq!(m.done, 5);
        assert_eq!(m.item, "Batman");
    }
}

pub(super) struct Entry {
    name: String,
    state: &'static str,
    summary: String,
    elapsed: String,
    details: String,
}
impl From<String> for Entry {
    fn from(event: String) -> Self {
        Self {
            name: "Library".into(),
            state: "Saved",
            summary: event,
            elapsed: String::new(),
            details: String::new(),
        }
    }
}
impl Entry {
    pub(super) fn notification(&self) -> String {
        let action = match self.state {
            "Review" | "Complete" => "finished",
            "Paused" => "paused",
            "Check" => "needs attention",
            "Failed" => "failed",
            _ => self.state,
        };
        format!("{} {action}", self.name)
    }
    pub(super) fn short(&self) -> String {
        format!("{} · {} · {}", self.name, self.summary, self.elapsed)
    }
    pub(super) fn finished(
        task: &str,
        result: Option<&Value>,
        message: &str,
        meter: &Meter,
    ) -> Self {
        let v = result.unwrap_or(&Value::Null);
        let errors = v["errors"].as_array().map_or(0, Vec::len);
        let mut state = "Complete";
        let (name, summary) = if result.is_none() {
            state = "Failed";
            (task, message.to_owned())
        } else if let Some(summary) = v["workflow"].as_str() {
            if v["paused"].as_str().is_some_and(|reason| !reason.is_empty()) {
                state = "Paused";
            }
            (task, summary.to_owned())
        } else if v["converted"].is_number() {
            (
                if v["in_place"] == true {
                    "Convert to CBZ"
                } else {
                    "CBZ Export"
                },
                format!("{} books  ·  {} pages", v["converted"], v["pages"]),
            )
        } else if v["books"].is_number() {
            (
                "Folder Scan",
                format!("{} indexed  ·  {} cached", v["indexed"], v["cached"]),
            )
        } else if v["profile"].is_string() {
            if v["pending"].as_u64().unwrap_or(0) > 0 {
                state = "Paused"
            } else if v["review"].as_u64().unwrap_or(0) > 0 {
                state = "Review"
            }
            (
                "Comic Vine",
                format!(
                    "{} matched  ·  {} to review  ·  {} waiting for issues  ·  {} pending{}",
                    v["matched"],
                    v["review"],
                    v["waiting"].as_u64().unwrap_or(0),
                    v["pending"],
                    v["excluded"]
                        .as_u64()
                        .filter(|n| *n > 0)
                        .map(|n| format!("  ·  {n} skipped by publisher"))
                        .unwrap_or_default()
                ),
            )
        } else {
            (task, message.to_owned())
        };
        let mut details = if v["profile"].is_string() {
            let mut lines = if v["profile"] == "demo" {
                "Offline samples · No Comic Vine requests".to_string()
            } else {
                format!(
                    "API requests   {}      •      Cover downloads   {}      •      Lookups served from cache   {}",
                    v["requests"], v["covers"], v["cached"]
                )
            };
            if let Some(reason) = v["paused"].as_str().filter(|s| !s.is_empty()) {
                lines.push_str(&format!("\n{reason}"));
            }
            lines
        } else {
            message.to_owned()
        };
        let summary = if errors > 0 {
            state = "Check";
            for e in v["errors"].as_array().into_iter().flatten().take(20) {
                details.push_str("\n");
                details.push_str(e.as_str().unwrap_or_default());
            }
            format!("{summary}  ·  {errors} skipped or failed")
        } else {
            summary
        };
        let ms = v["ms"]
            .as_u64()
            .unwrap_or_else(|| meter.start.elapsed().as_millis() as u64);
        let elapsed = if ms < 1000 {
            format!("{ms} ms")
        } else if ms < 60000 {
            format!("{:.2} s", ms as f64 / 1000.)
        } else {
            duration(ms / 1000)
        };
        Self {
            name: name.into(),
            state,
            summary,
            elapsed,
            details,
        }
    }
}

#[cfg(test)]
mod outcome_tests {
    use super::{Entry, Meter};
    use serde_json::json;
    #[test]
    fn rate_warning_thresholds() {
        use super::{level, warning};
        let mut u = json!({"limit":180,"search":0,"issues":0,"issue":0,"recent":{"search":15}});
        assert!(warning(&u).is_none());
        u["recent"]["search"] = json!(16);
        assert!(warning(&u).unwrap().contains("high"));
        u["recent"]["search"] = json!(0);
        for (used, severity) in [(143, 0), (144, 1), (171, 2), (180, 3), (181, 3)] {
            u["search"] = json!(used);
            assert_eq!(level(&u, "search"), severity);
        }
        u["wait_seconds"] = json!(60);
        assert!(warning(&u).unwrap().contains("cooldown"));
    }
    #[test]
    fn outcomes_and_errors_stay_together() {
        let m = Meter::default();
        let mut v = json!({"converted":73,"pages":2855,"ms":7408,"errors":[]});
        let e = Entry::finished("Exporting CBZ", Some(&v), "path", &m);
        assert_eq!((e.state, e.elapsed.as_str()), ("Complete", "7.41 s"));
        v["errors"] = json!(["file failed"]);
        let e = Entry::finished("Exporting CBZ", Some(&v), "path", &m);
        assert_eq!(e.state, "Check");
        assert!(e.details.contains("file failed"));
        assert_eq!(Entry::finished("Scan", None, "error", &m).state, "Failed");
    }
}

impl Library {
    pub(super) fn scrape_card(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let mut panel = col()
            .id("scrape-progress")
            .occlude()
            .absolute()
            .right(px(18.))
            .bottom(px(50.))
            .w(px(370.))
            .p_3()
            .gap_2()
            .bg(rgb(p.panel))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.line))
            .shadow_lg()
            .child(
                row()
                    .justify_between()
                    .child(title("Scraping Metadata", 16., p.ink))
                    .child(self.button("hide-scrape", "hide-scrape", "Hide", None, false, cx)),
            );
        if let Some(id) = self.scrape_ids.get(self.meter.done)
            && let Some(i) = self.books.iter().position(|b| b["id"] == *id)
        {
            panel = panel.child(
                row()
                    .child(
                        img(self.cover_image(i))
                            .w(px(74.))
                            .h(px(112.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        col()
                            .gap_1()
                            .flex_1()
                            .child(title(name(&self.books[i]), 14., p.ink))
                            .child(label(
                                format!("{} remaining", self.scrape_ids.len() - self.meter.done),
                                13.,
                                p.muted,
                            ))
                            .child(label(self.meter.wait.clone(), 12., p.muted)),
                    ),
            );
        }
        let mut bar = row().justify_end();
        if !self.demo {
            bar = bar.child(self.button("popup-pause", "vine-pause", "Pause", None, false, cx));
        }
        if self.review_count() > 0 {
            bar = bar.child(self.button(
                "popup-review",
                "queue-open",
                format!("Review {}", self.review_count()),
                None,
                true,
                cx,
            ));
        }
        panel.child(self.meter.summary(p, false)).child(bar)
    }
}
