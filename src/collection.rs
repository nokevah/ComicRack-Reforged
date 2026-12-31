use super::*;
use anyhow::{Context as _, Result, ensure};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub fn special(s: &str) -> bool {
    matches!(s, "Series" | "Dashboard" | "Duplicates" | "Filters")
}
const FACETS: [(&str, &str); 7] = [
    ("Publisher", "pub"),
    ("Series", "series"),
    ("Year", "year"),
    ("Creator", "creator"),
    ("Character", "characters"),
    ("Story Arc", "story_arc"),
    ("Reading", "reading"),
];
const CREDITS: [&str; 7] = [
    "writer",
    "penciller",
    "inker",
    "colorist",
    "cover_artist",
    "letterer",
    "editor",
];
const TABS: [&str; 6] = [
    "All",
    "Owned",
    "Missing",
    "Needs Review",
    "Extra Covers",
    "Excluded",
];

#[derive(Default)]
pub(super) struct Collection {
    pub data: Value,
    pub comparison: Value,
    pub key: String,
    pub runs: Vec<Run>,
    pub copies: Vec<Vec<usize>>,
    gaps_only: bool,
    artwork: bool,
    keep: HashSet<usize>,
    review: Option<usize>,
    facet: usize,
    filters: BTreeMap<usize, String>,
    tab: usize,
    limit: usize,
}
pub(super) struct Run {
    key: String,
    vid: Option<i64>,
    pub(super) books: Vec<usize>,
    owned: HashMap<i64, Vec<usize>>,
    possible: HashMap<String, Vec<usize>>,
}
fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn number(s: &str) -> String {
    let s = s.trim().trim_start_matches('#').to_lowercase();
    if let Ok(v) = s.parse::<i64>() {
        return v.to_string();
    }
    s
}
fn numeric(s: &str) -> f64 {
    if s == "½" {
        return 0.5;
    }
    if let Some((a, b)) = s.split_once('/')
        && let (Ok(n), Ok(d)) = (a.parse::<f64>(), b.parse::<f64>())
        && d > 0.
    {
        return n / d;
    }
    s.parse::<f64>().unwrap_or(f64::MAX)
}
fn vid(b: &Value) -> Option<i64> {
    b["comicvine"]["volume"].as_i64().filter(|&n| n > 0)
}
fn iid(b: &Value) -> Option<i64> {
    b["comicvine"]["issue"].as_i64().filter(|&n| n > 0)
}
fn values(b: &Value, field: &str) -> Vec<String> {
    if field == "reading" {
        return vec![
            if b["read"] == true {
                "Read"
            } else if shelves::partial(b) {
                "In progress"
            } else {
                "Unread"
            }
            .into(),
        ];
    }
    if field == "creator" {
        return CREDITS.iter().flat_map(|k| values(b, k)).collect();
    }
    let s = text(b, field);
    if matches!(field, "pub" | "series" | "year") {
        return if s.is_empty() {
            vec![]
        } else {
            vec![s.to_string()]
        };
    }
    s.split([',', ';'])
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .collect()
}
impl Collection {
    pub(super) fn select_run(&mut self, i: usize) {
        self.key = self
            .runs
            .iter()
            .find(|r| r.books.contains(&i))
            .map(|r| r.key.clone())
            .unwrap_or_default();
        self.tab = 0;
        self.limit = 48;
        self.artwork = false;
    }
    pub fn reset(&mut self) {
        self.keep.clear();
        self.review = None;
        self.key.clear();
        self.gaps_only = false;
        self.tab = 0;
        self.facet = 0;
        self.limit = 48;
        self.filters.clear();
    }
    pub fn accepts(&self, b: &Value) -> bool {
        self.filters
            .iter()
            .all(|(&f, value)| values(b, FACETS[f].1).contains(value))
    }
    pub fn index(&mut self, books: &[Value], data: Value) {
        self.keep.clear();
        self.review = None;
        self.data = data;
        let mut groups = BTreeMap::<String, Vec<usize>>::new();
        let mut copies = BTreeMap::<String, Vec<usize>>::new();
        let mut unlinked = HashMap::<String, Vec<usize>>::new();
        for (i, b) in books.iter().enumerate() {
            let name = norm(text(b, "series"));
            let key = if let Some(v) = vid(b) {
                format!("cv-{v}")
            } else {
                unlinked.entry(name.clone()).or_default().push(i);
                format!("local-{name}|{}|{}", norm(text(b, "pub")), b["vol"])
            };
            let n = number(&issue(b));
            if !matches!(n.as_str(), "" | "?" | "null") {
                copies.entry(format!("{key}|{n}")).or_default().push(i);
            }
            groups.entry(key).or_default().push(i);
        }
        self.copies = copies.into_values().filter(|v| v.len() > 1).collect();
        self.runs = groups
            .into_iter()
            .map(|(key, mut ids)| {
                ids.sort_by(|&a, &b| {
                    numeric(&issue(&books[a]))
                        .total_cmp(&numeric(&issue(&books[b])))
                        .then_with(|| issue(&books[a]).cmp(&issue(&books[b])))
                });
                let first = &books[ids[0]];
                let mut run = Run {
                    key,
                    vid: vid(first),
                    books: ids,
                    owned: HashMap::new(),
                    possible: HashMap::new(),
                };
                for &i in &run.books {
                    if let Some(id) = iid(&books[i]) {
                        run.owned.entry(id).or_default().push(i);
                    }
                }
                if run.vid.is_some() {
                    for &i in unlinked
                        .get(&norm(text(first, "series")))
                        .into_iter()
                        .flatten()
                    {
                        let b = &books[i];
                        if text(b, "vol").is_empty()
                            || text(first, "vol").is_empty()
                            || b["vol"] == first["vol"]
                        {
                            run.possible.entry(number(&issue(b))).or_default().push(i);
                        }
                    }
                }
                run
            })
            .collect();
        self.runs.sort_by_cached_key(|r| {
            let b = &books[r.books[0]];
            (text(b, "series").to_lowercase(), text(b, "vol").to_owned())
        });
        if !self.runs.iter().any(|r| r.key == self.key) {
            self.key.clear();
        }
    }
    pub(super) fn current(&self) -> Option<&Run> {
        self.runs.iter().find(|r| r.key == self.key)
    }
}
impl Run {
    fn listing<'a>(&self, c: &'a Collection) -> Option<&'a Vec<Value>> {
        c.data["lists"][self.vid?.to_string()]["items"]
            .as_array()
            .filter(|x| !x.is_empty())
    }
    fn status(&self, c: &Collection, item: &Value) -> usize {
        let id = item["id"].as_i64().unwrap_or_default();
        if self.owned.contains_key(&id) {
            1
        } else if c.data["excluded"][format!("{}:{id}", self.vid.unwrap_or_default())] == true {
            5
        } else if self.possible.contains_key(&number(text(item, "number"))) {
            3
        } else {
            2
        }
    }
    fn stats(&self, c: &Collection) -> [usize; 6] {
        let mut counts = [0; 6];
        if let Some(items) = self.listing(c) {
            counts[0] = items.len();
            for item in items {
                counts[self.status(c, item)] += 1;
                if self.extra(item) {
                    counts[4] += 1;
                }
            }
        }
        counts
    }
    fn extra(&self, item: &Value) -> bool {
        item["extras"].as_u64().unwrap_or(0) > 0
            || self
                .owned
                .get(&item["id"].as_i64().unwrap_or_default())
                .is_some_and(|x| x.len() > 1)
    }
}
impl Library {
    pub(super) fn collection_action(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let c = &mut self.collection;
        let (action, arg) = k.split_once(':').unwrap_or((k, ""));
        match action {
            "ci-gaps" => {
                c.gaps_only = !c.gaps_only;
                c.limit = 48;
                self.scope = "Series".into();
            }
            "ci-run" => {
                let run = &c.runs[arg.parse::<usize>()?];
                let i = run.books[0];
                c.select_run(i);
                self.smart.select(&self.books, i, false, false);
                self.selected = Some(i);
                self.ui.info = true;
                self.ui.issue = Default::default();
                self.ui.issue.tab = 4;
                self.search
                    .update(cx, |input, cx| input.set_value("", w, cx));
                w.focus(&self.grid_focus, cx);
            }
            "ci-art" | "ci-load" => {
                if action == "ci-art" {
                    c.artwork = !c.artwork;
                }
                if c.artwork && !self.demo {
                    let r = c.current().context("Volume unavailable")?;
                    let urls = r
                        .listing(c)
                        .into_iter()
                        .flatten()
                        .filter(|item| r.status(c, item) == 2)
                        .map(|item| text(item, "cover"))
                        .filter(|url| !url.is_empty() && !self.art.contains_key(*url))
                        .take(12)
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    if !urls.is_empty() {
                        self.start(Job::MissingArt(urls), cx);
                    }
                }
            }
            "ci-resume" => {
                let i = arg.parse::<usize>()?;
                ensure!(self.books.get(i).is_some(), "Refresh the collection");
                self.smart.select(&self.books, i, false, false);
                self.selected = Some(i);
                self.ui.issue = Default::default();
                self.ui.info = true;
                self.issue_action("issue-read", w, cx)?;
            }
            "ci-show" => {
                let i = arg.parse::<usize>()?;
                ensure!(self.books.get(i).is_some(), "Refresh the collection");
                if !self.smart.order.contains(&i) {
                    self.search
                        .update(cx, |input, cx| input.set_value("", w, cx));
                }
                self.smart.select(&self.books, i, false, false);
                self.selected = Some(i);
                self.ui.issue = Default::default();
                self.ui.info = true;
                w.focus(&self.grid_focus, cx);
            }
            "ci-check" => {
                ensure!(!self.demo, "Volume checks require the live library");
                let v = c
                    .current()
                    .and_then(|r| r.vid)
                    .context("Match an issue first")?;
                self.start(Job::Checklist(v), cx);
            }
            "ci-exclude" | "ci-restore" => {
                let v = c
                    .current()
                    .and_then(|r| r.vid)
                    .context("Volume unavailable")?;
                self.db
                    .exclude_issue(v, arg.parse()?, action == "ci-exclude")?;
                c.data = self.db.checklists()?;
            }
            "ci-keep" => {
                let i = arg.parse::<usize>()?;
                ensure!(
                    c.copies.iter().any(|g| g.contains(&i)),
                    "Refresh duplicates"
                );
                c.review = None;
                if !c.keep.insert(i) {
                    c.keep.remove(&i);
                }
            }
            "ci-cancel" => {
                c.review = None;
            }
            "ci-review" | "ci-recycle" => {
                let g = arg.parse::<usize>()?;
                let group = c.copies.get(g).context("Refresh duplicates")?;
                let (keep, remove): (Vec<_>, Vec<_>) =
                    group.iter().partition(|i| c.keep.contains(*i));
                ensure!(
                    !keep.is_empty() && !remove.is_empty(),
                    "Choose copies to keep and recycle"
                );
                if action == "ci-review" {
                    c.review = Some(g);
                    return Ok(());
                }
                ensure!(c.review == Some(g), "Review this group first");
                ensure!(self.running.is_none(), "Wait for the current task first");
                let snapshot = |ids: Vec<&usize>| {
                    ids.into_iter()
                        .map(|&i| {
                            let b = &self.books[i];
                            (b["id"].as_i64().unwrap(), text(b, "stamp").to_owned())
                        })
                        .collect::<Vec<_>>()
                };
                let retained = snapshot(c.keep.iter().filter(|i| !group.contains(i)).collect())
                    .into_iter()
                    .collect::<HashSet<_>>();
                c.review = None;
                let result = self
                    .db
                    .recycle_duplicates(&snapshot(keep), &snapshot(remove));
                self.smart.clear();
                self.selected = None;
                self.reload()?;
                for (i, b) in self.books.iter().enumerate() {
                    if retained.contains(&(b["id"].as_i64().unwrap(), text(b, "stamp").to_owned()))
                    {
                        self.collection.keep.insert(i);
                    }
                }
                self.status = format!("Moved {} to Recycle Bin", result?);
            }
            "ci-compare" => {
                let group = &c.copies[arg.parse::<usize>()?];
                let ids = group
                    .iter()
                    .map(|&i| &self.books[i])
                    .map(|b| (b["id"].as_i64().unwrap(), text(b, "stamp").to_owned()))
                    .collect();
                self.start(Job::Compare(ids), cx);
            }
            "ci-tab" => {
                c.tab = arg.parse()?;
                c.limit = 100;
            }
            "ci-more" => c.limit = c.limit.max(48) + 48,
            "ci-facet" => {
                c.facet = arg.parse()?;
                c.limit = 48;
            }
            "ci-set" => {
                c.filters.insert(c.facet, arg.to_owned());
                c.limit = 48;
            }
            "ci-clear" => {
                c.filters.remove(&arg.parse::<usize>()?);
            }
            "ci-reset" => c.reset(),
            _ => anyhow::bail!("Invalid collection command"),
        }
        Ok(())
    }
    fn ci_button(
        &self,
        id: &str,
        caption: impl Into<SharedString>,
        on: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + Styled {
        self.button(id, id, caption, None, on, cx)
    }
    fn ci_cover(&self, i: usize, width: f32) -> impl IntoElement + Styled {
        img(self.images[i].clone())
            .w(px(width))
            .h(px(width * 1.53))
            .object_fit(ObjectFit::Contain)
            .rounded_md()
            .flex_shrink_0()
    }
    fn ci_card(&self, i: usize, tag: &str, w: f32, cx: &Context<Self>) -> impl IntoElement {
        let b = &self.books[i];
        let p = self.palette();
        let sub = if shelves::partial(b) {
            format!("Page {}", shelves::position(b))
        } else {
            format!("#{}   ·   {}", issue(b), text(b, "year"))
        };
        col()
            .flex_shrink_0()
            .id(SharedString::from(format!("card-{tag}-{i}")))
            .test_support()
            .gap_1()
            .w(px(w))
            .cursor_pointer()
            .rounded_lg()
            .hover(move |d| d.bg(rgb(p.tint)))
            .child(self.ci_cover(i, w))
            .child(title(text(b, "series").to_owned(), 14., p.ink).truncate())
            .child(
                label(
                    sub,
                    12.,
                    if shelves::partial(b) {
                        p.accent
                    } else {
                        p.muted
                    },
                )
                .truncate(),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                let _ = s.collection_action(&format!("ci-show:{i}"), w, cx);
                cx.notify();
            }))
    }
    pub(super) fn collection_panel(
        &self,
        visible: &[usize],
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let c = &self.collection;
        let p = self.palette();
        let mut body = col().gap_4().w_full().flex_shrink_0();
        let head = |s: &str, sub: String| {
            row()
                .flex_wrap()
                .child(title(s.to_string(), 24., p.ink))
                .child(label(sub, 14., p.muted))
        };
        let tile = (width / ((width / 155.).floor().max(1.)) - 18.).clamp(112., 190.);
        let limit = c.limit.max(48);
        let more = |body: Div, n: usize| {
            if n > limit {
                body.child(row().justify_center().child(self.ci_button(
                    "ci-more",
                    format!("Show more  ·  {} remaining", n - limit),
                    false,
                    cx,
                )))
            } else {
                body
            }
        };
        let show: HashSet<_> = visible.iter().copied().collect();
        let matches_group = |g: &[usize]| g.iter().any(|i| show.contains(i));
        match self.scope.as_str() {
            "Dashboard" => {
                let read = visible
                    .iter()
                    .filter(|&&i| self.books[i]["read"] == true)
                    .count();
                let runs = c.runs.iter().filter(|r| matches_group(&r.books)).count();
                let checked = c
                    .runs
                    .iter()
                    .filter(|r| matches_group(&r.books) && r.listing(c).is_some())
                    .count();
                let gaps = c
                    .runs
                    .iter()
                    .filter(|r| matches_group(&r.books))
                    .map(|r| r.stats(c)[2])
                    .sum::<usize>();
                body = body.child(head(
                    "Dashboard",
                    format!("{checked} of {runs} volumes checked"),
                ));
                let spotlight = visible
                    .iter()
                    .copied()
                    .filter(|&i| shelves::partial(&self.books[i]))
                    .max_by_key(|&i| self.books[i]["id"].as_i64())
                    .or_else(|| {
                        visible
                            .iter()
                            .copied()
                            .find(|&i| self.books[i]["on_deck"] == true)
                    })
                    .or_else(|| {
                        visible
                            .iter()
                            .copied()
                            .max_by_key(|&i| self.books[i]["id"].as_i64())
                    });
                if let Some(i) = spotlight {
                    let b = &self.books[i];
                    let (tag, action) = if shelves::partial(b) {
                        (
                            "KEEP READING",
                            format!("Resume on page {}", shelves::position(b)),
                        )
                    } else if b["on_deck"] == true {
                        ("ON DECK", "Read next".into())
                    } else {
                        ("RECENTLY ADDED", "Read".into())
                    };
                    let mut banner = row()
                        .gap_5()
                        .p_4()
                        .rounded_xl()
                        .bg(rgb(0x191c24))
                        .overflow_hidden()
                        .child(self.ci_cover(i, 116.).shadow_lg())
                        .child(
                            col()
                                .flex_1()
                                .gap_2()
                                .min_w_0()
                                .child(title(tag, 12., 0xc7cedd))
                                .child(title(name(b), 25., 0xffffff).truncate())
                                .child(
                                    label(
                                        ["pub", "writer", "year"]
                                            .map(|k| text(b, k))
                                            .into_iter()
                                            .filter(|s| !s.is_empty())
                                            .collect::<Vec<_>>()
                                            .join("   ·   "),
                                        14.,
                                        0xc7cedd,
                                    )
                                    .truncate(),
                                )
                                .child(
                                    row()
                                        .flex_wrap()
                                        .child(self.ci_button(
                                            &format!("ci-resume:{i}"),
                                            action,
                                            true,
                                            cx,
                                        ))
                                        .child(self.ci_button(
                                            &format!("ci-show:{i}"),
                                            "Issue Details",
                                            false,
                                            cx,
                                        )),
                                ),
                        );
                    if width > 820. {
                        let mut art = row().gap_2();
                        for &j in visible
                            .iter()
                            .rev()
                            .filter(|&&j| j != i)
                            .take(((width - 600.) / 94.).min(6.) as usize)
                        {
                            art = art.child(
                                div()
                                    .id(SharedString::from(format!("spotlight-{j}")))
                                    .cursor_pointer()
                                    .hover(|d| d.opacity(0.8))
                                    .child(self.ci_cover(j, 84.))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        let _ = s.collection_action(&format!("ci-show:{j}"), w, cx);
                                        cx.notify();
                                    })),
                            );
                        }
                        banner = banner.child(art);
                    }
                    body = body.child(banner);
                }
                let mut stats = row().flex_wrap().gap_3();
                for (key, caption, n) in [
                    ("All Comics", "Comics", visible.len()),
                    ("Series", "Series & volumes", runs),
                    ("Unread", "Unread", visible.len() - read),
                    ("ci-gaps", "Missing in checked runs", gaps),
                ] {
                    stats = stats.child(
                        col()
                            .id(SharedString::from(format!("stat-{caption}")))
                            .test_support()
                            .cursor_pointer()
                            .flex_1()
                            .min_w(px(158.))
                            .p_3()
                            .gap_1()
                            .rounded_lg()
                            .bg(rgb(p.panel))
                            .border_1()
                            .border_color(rgb(p.line))
                            .hover(move |d| d.bg(rgb(p.tint)))
                            .child(title(n.to_string(), 24., p.accent))
                            .child(label(caption, 13., p.muted))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let _ = s.act(key, w, cx);
                                cx.notify();
                            })),
                    );
                }
                body = body.child(stats);
                for (tag, caption) in [
                    ("Keep Reading", "Keep Reading"),
                    ("On Deck", "On Deck"),
                    ("recent", "Recently Added"),
                ] {
                    let mut ids: Vec<_> = visible
                        .iter()
                        .copied()
                        .filter(|&i| tag == "recent" || Self::matches_scope(tag, &self.books[i]))
                        .collect();
                    if tag == "recent" {
                        ids.sort_by_key(|&i| std::cmp::Reverse(self.books[i]["id"].as_i64()));
                    }
                    if ids.is_empty() && tag != "recent" {
                        continue;
                    }
                    let mut line = row()
                        .child(div().w(px(4.)).h(px(20.)).rounded_full().bg(rgb(p.accent)))
                        .child(title(caption, 18., p.ink))
                        .child(div().flex_1());
                    if tag != "recent" {
                        line = line.child(self.button(
                            &format!("shelf-{tag}"),
                            tag,
                            format!("View all  ›  {}", ids.len()),
                            None,
                            false,
                            cx,
                        ));
                    }
                    body = body.child(line);
                    if ids.is_empty() {
                        body = body.child(label(
                            match tag {
                                "Keep Reading" => {
                                    "Open a comic and turn a page to pick it up here."
                                }
                                "On Deck" => "Finish an issue to see the next one in your library.",
                                _ => "No matching comics.",
                            },
                            14.,
                            p.muted,
                        ));
                        continue;
                    }
                    let mut cards = row()
                        .items_start()
                        .gap_3()
                        .id(SharedString::from(format!("shelf-row-{tag}")))
                        .overflow_x_scroll();
                    for i in ids.into_iter().take(20) {
                        cards = cards.child(self.ci_card(i, tag, tile, cx).into_any_element());
                    }
                    body = body.child(cards);
                }
                body
            }
            "Series" => {
                let runs: Vec<_> = c
                    .runs
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches_group(&r.books) && (!c.gaps_only || r.stats(c)[2] > 0))
                    .collect();
                body = body.child(head(
                    "Series",
                    format!(
                        "{} volumes  ·  Select a cover to explore the run",
                        runs.len()
                    ),
                ));
                body = body.child(
                    row()
                        .flex_wrap()
                        .child(self.ci_button(
                            "ci-gaps",
                            if c.gaps_only {
                                "Show All Volumes"
                            } else {
                                "Missing Issues"
                            },
                            c.gaps_only,
                            cx,
                        ))
                        .child(label(
                            if c.gaps_only {
                                "Only volumes with confirmed gaps"
                            } else {
                                "Check a linked volume to verify missing issues."
                            },
                            13.,
                            p.muted,
                        )),
                );
                if runs.is_empty() {
                    body = body.child(label(
                        if c.gaps_only {
                            "No confirmed gaps in the checked volumes."
                        } else {
                            "No matching volumes."
                        },
                        14.,
                        p.muted,
                    ));
                }
                let mut grid = row().items_start().gap_3().flex_wrap();
                for (idx, r) in runs.iter().take(limit) {
                    let first = &self.books[r.books[0]];
                    let stats = r.stats(c);
                    let caption = if stats[0] > 0 {
                        format!(
                            "{} of {} owned  ·  {} missing",
                            stats[1], stats[0], stats[2]
                        )
                    } else if let Some(n) = self.listed(r) {
                        format!("{} owned · Comic Vine lists {n}", r.owned.len())
                    } else {
                        format!(
                            "{} local  ·  {}",
                            r.books.len(),
                            if r.vid.is_some() {
                                "Unchecked"
                            } else {
                                "Unlinked"
                            }
                        )
                    };
                    let w = tile + 40.;
                    let mut stack = div().relative().w_full().h(px(tile * 1.53 + 10.));
                    for (j, &i) in r.books.iter().take(3).enumerate().rev() {
                        stack = stack.child(
                            div()
                                .absolute()
                                .left(px(j as f32 * 7.))
                                .top(px((2 - j) as f32 * 5.))
                                .rounded_md()
                                .shadow_md()
                                .bg(rgb(p.panel))
                                .child(self.ci_cover(i, tile)),
                        );
                    }
                    let idx = *idx;
                    let mut card = col()
                        .id(SharedString::from(format!("run-{idx}")))
                        .test_support()
                        .cursor_pointer()
                        .gap_1()
                        .p_2()
                        .w(px(w))
                        .rounded_lg()
                        .bg(rgb(p.panel))
                        .border_1()
                        .border_color(rgb(p.line))
                        .hover(move |d| d.border_color(rgb(p.accent)).bg(rgb(p.tint)))
                        .child(stack)
                        .child(title(text(first, "series").to_string(), 15., p.ink).truncate())
                        .child(
                            label(
                                format!("{}   {}", text(first, "pub"), text(first, "vol")),
                                12.,
                                p.muted,
                            )
                            .truncate(),
                        )
                        .child(label(caption, 12., p.accent).whitespace_normal());
                    if stats[0] > 0 {
                        card = card.child(meter(p, stats[1], stats[0]));
                    }
                    grid = grid.child(card.on_click(cx.listener(move |s, _, w, cx| {
                        let _ = s.collection_action(&format!("ci-run:{idx}"), w, cx);
                        cx.notify();
                    })));
                }
                more(body.child(grid), runs.len())
            }
            "Duplicates" => {
                let groups: Vec<_> = c
                    .copies
                    .iter()
                    .enumerate()
                    .filter(|(_, g)| matches_group(g))
                    .collect();
                body = body.child(head(
                    "Duplicates",
                    format!(
                        "{} groups  ·  Select the copies to keep, then review the rest.",
                        groups.len()
                    ),
                ));
                let mut grid = row().items_start().flex_wrap().gap_3();
                let columns = (width / 720.).floor().max(1.);
                let group_width = ((width - 24.) / columns - 14.).max(270.);
                for (g, ids) in groups.iter().take(limit) {
                    let mut hashes = HashSet::new();
                    let mut checked = 0;
                    let kept = ids.iter().filter(|i| c.keep.contains(i)).count();
                    let reviewing = c.review == Some(*g);
                    let mut cards = row().items_start().flex_wrap().gap_2();
                    let across = if group_width >= 640. { 2. } else { 1. };
                    for &i in ids.iter() {
                        let b = &self.books[i];
                        let f = &c.comparison[b["id"].to_string()];
                        let keep = c.keep.contains(&i);
                        let mut details = col()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(
                                title(text(b, "folder").to_owned(), 14., p.ink).whitespace_normal(),
                            )
                            .child(
                                label(
                                    format!(
                                        "{}  ·  {} MB  ·  {} pages",
                                        text(b, "format"),
                                        b["mb"],
                                        text(b, "pages")
                                    ),
                                    12.,
                                    p.muted,
                                )
                                .whitespace_normal(),
                            )
                            .child(
                                label(text(b, "relative").to_owned(), 12., p.muted)
                                    .whitespace_normal(),
                            );
                        if f["stamp"].is_string() && f["stamp"] == b["stamp"] {
                            checked += 1;
                            hashes.insert(text(f, "digest"));
                            details = details.child(
                                label(
                                    format!(
                                        "{} px   ·   SHA-256 {}",
                                        text(f, "resolution"),
                                        text(f, "digest").chars().take(12).collect::<String>()
                                    ),
                                    12.,
                                    p.muted,
                                )
                                .whitespace_normal(),
                            );
                        }
                        let state = if shelves::partial(b) {
                            format!("Page {}", shelves::position(b))
                        } else if b["read"] == true {
                            "Read".into()
                        } else {
                            "Unread".into()
                        };
                        details = details.child(label(
                            format!(
                                "{state}{}",
                                if b["favorite"] == true {
                                    "  ·  ★ Favourite"
                                } else {
                                    ""
                                }
                            ),
                            12.,
                            p.ink,
                        ));
                        let thumb = col()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .id(SharedString::from(format!("duplicate-{i}")))
                                    .cursor_pointer()
                                    .child(self.ci_cover(i, 86.))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        let _ = s.collection_action(&format!("ci-show:{i}"), w, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(self.ci_button(
                                &format!("ci-keep:{i}"),
                                if keep { "✓ Keep" } else { "Keep" },
                                keep,
                                cx,
                            ));
                        if reviewing && !keep {
                            details = details.child(title("Move to Recycle Bin", 13., p.accent));
                        }
                        cards = cards.child(
                            row()
                                .items_start()
                                .gap_3()
                                .p_2()
                                .w(px((group_width - 40.) / across))
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(if keep { p.accent } else { p.line }))
                                .bg(rgb(if keep { p.tint } else { p.bg }))
                                .child(thumb)
                                .child(details),
                        );
                    }
                    let note = if checked != ids.len() {
                        "Files not compared"
                    } else if hashes.len() == 1 {
                        "Identical archives"
                    } else {
                        "Different files · Check for variants"
                    };
                    let mut block = col()
                        .gap_2()
                        .w(px(group_width))
                        .rounded_lg()
                        .bg(rgb(p.panel))
                        .p_3()
                        .child(
                            row()
                                .flex_wrap()
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w(px(130.))
                                        .child(
                                            title(name(&self.books[ids[0]]), 17., p.ink)
                                                .whitespace_normal(),
                                        )
                                        .child(label(note, 13., p.muted)),
                                )
                                .child(self.ci_button(
                                    &format!("ci-compare:{g}"),
                                    "Compare Files",
                                    false,
                                    cx,
                                )),
                        )
                        .child(cards);
                    if kept > 0 && kept < ids.len() {
                        let n = ids.len() - kept;
                        block=block.child(if reviewing{
                            row().flex_wrap().child(label(format!("Keep {kept} and move {n} to the Recycle Bin? Reading history stays with each file."),13.,p.ink).flex_1().min_w(px(160.)).whitespace_normal())
                            .child(self.ci_button(&format!("ci-cancel:{g}"),"Cancel",false,cx)).child(self.ci_button(&format!("ci-recycle:{g}"),"Move to Recycle Bin",true,cx))
                        }else{row().flex_wrap().child(label(format!("{kept} to keep  ·  {n} to recycle"),13.,p.ink)).child(self.ci_button(&format!("ci-review:{g}"),"Review Cleanup",true,cx))});
                    }
                    grid = grid.child(block);
                }
                body = body.child(grid);
                more(body, groups.len())
            }
            _ => {
                let mut facets = row().flex_wrap();
                for (i, (label, _)) in FACETS.iter().enumerate() {
                    facets = facets.child(self.ci_button(
                        &format!("ci-facet:{i}"),
                        *label,
                        c.facet == i,
                        cx,
                    ));
                }
                let mut selected = row().flex_wrap();
                for (&i, value) in &c.filters {
                    selected = selected.child(self.ci_button(
                        &format!("ci-clear:{i}"),
                        format!("{} · {value}  ×", FACETS[i].0),
                        true,
                        cx,
                    ));
                }
                let mut options = BTreeSet::new();
                for b in &self.books {
                    options.extend(values(b, FACETS[c.facet].1));
                }
                let mut choices = row()
                    .flex_wrap()
                    .gap_1()
                    .id("filter-values")
                    .max_h(px(154.))
                    .overflow_y_scroll();
                if options.is_empty() {
                    choices =
                        choices.child(label("No values in your local metadata.", 14., p.muted));
                }
                for (i, value) in options.iter().enumerate() {
                    choices = choices.child(self.button(
                        &format!("ci-option-{i}"),
                        &format!("ci-set:{value}"),
                        value.clone(),
                        None,
                        c.filters.get(&c.facet) == Some(value),
                        cx,
                    ));
                }
                body = body
                    .child(
                        head("Filters", format!("{} matching comics", visible.len()))
                            .child(div().flex_1())
                            .child(self.ci_button("ci-reset", "Clear Filters", false, cx)),
                    )
                    .child(
                        col()
                            .gap_3()
                            .p_3()
                            .bg(rgb(p.panel))
                            .rounded_lg()
                            .child(facets)
                            .child(choices),
                    )
                    .child(selected);
                let mut grid = row().flex_wrap().items_start().gap_3();
                for &i in visible.iter().take(limit) {
                    grid = grid.child(self.ci_card(i, "filter", tile, cx));
                }
                more(body.child(grid), visible.len())
            }
        }
    }
    fn listed(&self, r: &Run) -> Option<u64> {
        let vid = r.vid?;
        if self.demo {
            return None;
        }
        r.books.iter().find_map(|&i| {
            let job = &self.vine["jobs"][self.books[i]["id"].to_string()];
            let v = &job["rows"][job["chosen"].as_u64()? as usize]["volume"];
            if v["id"] != vid {
                return None;
            }
            v["count_of_issues"].as_u64().filter(|&n| n > 0)
        })
    }
    pub(super) fn run_panel(&self, r: &Run, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let c = &self.collection;
        let limit = c.limit.max(48);
        let stats = r.stats(c);
        let mut head = row()
            .flex_wrap()
            .child(title("In this volume", 18., p.ink))
            .child(label(
                format!(
                    "{} files   ·   {} read",
                    r.books.len(),
                    r.books
                        .iter()
                        .filter(|&&i| self.books[i]["read"] == true)
                        .count()
                ),
                14.,
                p.muted,
            ));
        if r.vid.is_some() && !self.demo {
            head = head.child(self.ci_button(
                "ci-check",
                if stats[0] == 0 {
                    "Check Comic Vine"
                } else {
                    "Check Again"
                },
                true,
                cx,
            ));
        }
        head = head.child(div().flex_1());
        if let Some(&i) = r
            .books
            .iter()
            .find(|&&i| shelves::partial(&self.books[i]))
            .or_else(|| r.books.iter().find(|&&i| self.books[i]["on_deck"] == true))
        {
            let b = &self.books[i];
            let next = if shelves::partial(b) {
                format!("Continue #{}   ·   Page {}", issue(b), shelves::position(b))
            } else {
                format!("On Deck   ·   #{}", issue(b))
            };
            head =
                head.child(row().child(self.ci_button(&format!("ci-resume:{i}"), next, true, cx)));
        }
        let mut panel = col().flex_shrink_0().gap_3().child(head);
        let mut rows = row().items_start().flex_wrap().gap_3();
        let mut shown = 0;
        let mut covered = HashSet::new();
        if let Some(list) = r.listing(c) {
            let volume = r.vid.unwrap();
            let at = c.data["lists"][volume.to_string()]["at"]
                .as_i64()
                .unwrap_or_default();
            let age = (reforged::now() - at).max(0) / 86400;
            let mut tabs = row().flex_wrap();
            for (i, name) in TABS.iter().enumerate() {
                tabs = tabs.child(self.ci_button(
                    &format!("ci-tab:{i}"),
                    format!("{name}  {}", stats[i]),
                    c.tab == i,
                    cx,
                ));
            }
            if stats[2] > 0
                && !self.demo
                && matches!(c.tab, 0 | 2)
                && list
                    .iter()
                    .any(|it| r.status(c, it) == 2 && !text(it, "cover").is_empty())
            {
                tabs = tabs.child(self.ci_button("ci-art", "Missing Covers", c.artwork, cx));
                if c.artwork
                    && list.iter().any(|it| {
                        r.status(c, it) == 2
                            && !text(it, "cover").is_empty()
                            && !self.art.contains_key(text(it, "cover"))
                    })
                {
                    tabs = tabs.child(self.ci_button("ci-load", "Load More / Retry", false, cx));
                }
            }
            panel = panel.child(
                col()
                    .gap_2()
                    .p_3()
                    .bg(rgb(p.panel))
                    .rounded_lg()
                    .child(
                        row()
                            .flex_wrap()
                            .child(title(
                                format!("{} of {} owned", stats[1], stats[0]),
                                21.,
                                p.ink,
                            ))
                            .child(title(format!("{} missing", stats[2]), 16., p.accent))
                            .child(div().flex_1())
                            .child(label(
                                if age == 0 {
                                    "Comic Vine · Today".to_owned()
                                } else {
                                    format!("Comic Vine · {age}d ago")
                                },
                                13.,
                                p.muted,
                            )),
                    )
                    .child(meter(p, stats[1], stats[0]))
                    .child(tabs),
            );
            let mut sorted = list.iter().collect::<Vec<_>>();
            sorted.sort_by(|x, y| {
                numeric(text(x, "number"))
                    .total_cmp(&numeric(text(y, "number")))
                    .then_with(|| text(x, "number").cmp(text(y, "number")))
            });
            for item in sorted {
                let id = item["id"].as_i64().unwrap_or_default();
                covered.insert(id);
                let status = r.status(c, item);
                if c.tab != 0 && c.tab != status && !(c.tab == 4 && r.extra(item)) {
                    continue;
                }
                shown += 1;
                if shown > limit {
                    continue;
                }
                let num = text(item, "number");
                if let Some(ids) = r.owned.get(&id) {
                    for &i in ids {
                        rows = rows.child(self.local_item(i, &format!("owned-{id}"), cx));
                    }
                    continue;
                }
                let mut line = col().gap_1().w(px(126.)).flex_shrink_0();
                let mut slot = col()
                    .w_full()
                    .h(px(189.))
                    .rounded_md()
                    .items_center()
                    .justify_center()
                    .bg(rgb(p.tint));
                if status == 2
                    && c.artwork
                    && let Some(image) = self.art.get(text(item, "cover"))
                {
                    slot = slot.child(
                        img(image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain)
                            .opacity(0.48),
                    );
                } else {
                    slot = slot
                        .child(title(format!("#{num}"), 24., p.accent))
                        .child(label(TABS[status], 13., p.muted));
                }
                line = line
                    .child(slot)
                    .child(title(format!("#{num}  ·  {}", TABS[status]), 13., p.accent).truncate())
                    .child(label(text(item, "date").to_owned(), 12., p.muted));
                if !text(item, "title").is_empty() {
                    line = line.child(label(text(item, "title").to_owned(), 12., p.ink).truncate());
                }
                let (action, name) = if status == 5 {
                    ("restore", "Include")
                } else {
                    ("exclude", "Exclude")
                };
                rows = rows.child(line.child(self.ci_button(
                    &format!("ci-{action}:{id}"),
                    name,
                    false,
                    cx,
                )));
                if status == 3 {
                    for &i in &r.possible[&number(num)] {
                        rows = rows.child(self.local_item(i, &format!("possible-{id}"), cx));
                    }
                }
            }
        } else {
            let note = if r.vid.is_none() {
                "Match an issue to Comic Vine to check this volume. Only local files are shown."
            } else {
                "No verified checklist yet. Check Comic Vine to find missing issues. Cached results are reused."
            };
            panel = panel.child(label(note, 14., p.muted).whitespace_normal());
        }
        if c.tab == 0 {
            for &i in &r.books {
                let b = &self.books[i];
                if iid(b).is_some_and(|id| covered.contains(&id)) {
                    continue;
                }
                shown += 1;
                if shown > limit {
                    continue;
                }
                rows = rows.child(self.local_item(i, "local", cx));
            }
        }
        if shown == 0 {
            rows = rows.child(label("No issues in this group.", 14., p.muted));
        }
        if shown > limit {
            rows = rows.child(row().child(self.ci_button(
                "ci-more",
                format!("Show more  ·  {} remaining", shown - limit),
                false,
                cx,
            )));
        }
        panel.child(rows)
    }
    fn local_item(&self, i: usize, tag: &str, cx: &Context<Self>) -> impl IntoElement {
        let b = &self.books[i];
        let state = if shelves::partial(b) {
            shelves::position(b)
        } else if b["read"] == true {
            "Read".into()
        } else {
            "Unread".into()
        };
        let p = self.palette();
        col()
            .id(SharedString::from(format!("ci-file-{tag}-{i}")))
            .test_support()
            .cursor_pointer()
            .gap_1()
            .w(px(126.))
            .flex_shrink_0()
            .rounded_md()
            .hover(move |d| d.bg(rgb(p.tint)))
            .child(
                div()
                    .rounded_md()
                    .p(px(2.))
                    .border_2()
                    .border_color(rgb(if self.selected == Some(i) {
                        p.accent
                    } else {
                        p.panel
                    }))
                    .child(self.ci_cover(i, 118.)),
            )
            .child(
                row()
                    .justify_between()
                    .child(title(format!("#{}", issue(b)), 14., p.ink).truncate())
                    .child(
                        label(state, 12., p.accent)
                            .w(px(78.))
                            .text_center()
                            .rounded_md()
                            .bg(rgb(p.tint))
                            .truncate(),
                    ),
            )
            .child(
                label(
                    if tag.starts_with("possible-") {
                        "Possible match".to_owned()
                    } else if tag.starts_with("owned-")
                        && self
                            .collection
                            .current()
                            .and_then(|r| r.owned.get(&iid(b)?))
                            .is_some_and(|v| v.len() > 1)
                    {
                        text(b, "folder").to_owned()
                    } else {
                        text(b, "title").to_owned()
                    },
                    12.,
                    p.muted,
                )
                .truncate(),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                let _ = s.collection_action(&format!("ci-show:{i}"), w, cx);
                cx.notify();
            }))
            .into_any_element()
    }
}
fn meter(p: Palette, owned: usize, total: usize) -> Div {
    div()
        .h(px(6.))
        .w_full()
        .rounded_full()
        .bg(rgb(p.line))
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(rgb(p.accent))
                .w(relative(owned as f32 / total.max(1) as f32)),
        )
}

#[cfg(test)]
mod tests {
    use super::{Collection, Value};
    use serde_json::json;
    #[test]
    fn same_title_same_number_different_volumes() {
        let mut c = Collection::default();
        let mut books = vec![];
        for (vol, id) in [("1991", 7), ("2026", 8)] {
            for issue in 1..=2 {
                books.push(json!({"series":"Test Run","issue":issue,"vol":vol,"comicvine":{"volume":id,"issue":id*100+issue}}));
            }
        }
        c.index(&books, Value::Null);
        assert_eq!(c.runs.len(), 2);
        assert!(c.copies.is_empty());
        c.select_run(2);
        assert_eq!(c.current().unwrap().books, vec![2, 3]);
        for b in &mut books {
            b["comicvine"] = Value::Null;
        }
        c.index(&books, Value::Null);
        assert_eq!(c.runs.len(), 2);
        assert!(c.copies.is_empty());
    }
    #[test]
    fn forty_seven_of_fifty_two() {
        let mut books:Vec<Value>=(1..=47).map(|i|json!({"series":"Example","vol":"2025","issue":i,"comicvine":{"volume":7,"issue":i},"read":false})).collect();
        books.push(books[0].clone());
        books.push(json!({"series":"Example","vol":"2022","issue":48,"comicvine":{"volume":9,"issue":200}}));
        let items: Vec<_> = (1..=52)
            .map(|i| json!({"id":i,"number":i.to_string(),"extras":if i==4{2}else{0}}))
            .collect();
        let mut c = Collection::default();
        let data = json!({"lists":{"7":{"items":items}}});
        c.index(&books, data.clone());
        let run = c.runs.iter().find(|r| r.vid == Some(7)).unwrap();
        assert_eq!(run.stats(&c), [52, 47, 5, 0, 2, 0]);
        assert_eq!(c.copies.len(), 1);
        let missing: Vec<_> = run
            .listing(&c)
            .unwrap()
            .iter()
            .filter(|v| run.status(&c, v) == 2)
            .map(|v| v["id"].as_i64().unwrap())
            .collect();
        assert_eq!(missing, vec![48, 49, 50, 51, 52]);
        books.push(json!({"series":"Example","vol":"2025","issue":"048"}));
        c.index(&books, data);
        c.data["excluded"]["7:49"] = true.into();
        let run = c.runs.iter().find(|r| r.vid == Some(7)).unwrap();
        assert_eq!(run.stats(&c), [52, 47, 3, 1, 2, 1]);
    }
    #[test]
    fn mixed_numbering_and_filters() {
        let mut c = Collection::default();
        let mut books = vec![];
        for n in ["1/2", "0", "12", "Annual 1", "1", "2"] {
            books.push(json!({"series":"Sample","issue":n,"writer":"Jane Doe, Alex","characters":"Sam","story_arc":"Part One","pub":"Studio","year":"2000","read":false,"progress":2}));
        }
        c.index(&books, Value::Null);
        assert_eq!(c.runs[0].books, [1, 0, 4, 5, 2, 3]);
        assert!(c.runs[0].listing(&c).is_none());
        for (idx, name) in [
            "Studio",
            "Sample",
            "2000",
            "Alex",
            "Sam",
            "Part One",
            "In progress",
        ]
        .iter()
        .enumerate()
        {
            c.filters.insert(idx, name.to_string());
        }
        assert!(c.accepts(&books[0]));
        books[0]["read"] = true.into();
        assert!(!c.accepts(&books[0]));
    }
}
