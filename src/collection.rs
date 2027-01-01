use super::*;
use anyhow::{Context as _, Result, ensure};
use reforged::smart::{FACETS, PERCENT_FACET, Query, Rule};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub fn special(s: &str) -> bool {
    matches!(s, "Series" | "Dashboard" | "Duplicates")
}
const TABS: [&str; 6] = [
    "All",
    "Owned",
    "Missing",
    "Needs Review",
    "Extra Covers",
    "Excluded",
];

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct FilterGroup {
    pub(super) excluded: BTreeSet<usize>,
    pub(super) any: bool,
    pub(super) filters: BTreeMap<usize, BTreeSet<String>>,
    pub children: Vec<Self>,
    pub negate: bool,
}
impl FilterGroup {
    pub fn count(&self) -> usize {
        self.filters.values().map(|v| v.len()).sum::<usize>()
            + self.children.iter().map(Self::count).sum::<usize>()
    }
    pub fn complete(&self) -> bool {
        (!self.filters.is_empty() || !self.children.is_empty())
            && self.children.iter().all(Self::complete)
    }
    pub fn summary(&self, tags: &reforged::virtual_tags::Tags) -> String {
        let mut parts: Vec<_> = self
            .filters
            .iter()
            .map(|(&i, vs)| {
                format!(
                    "{}{} · {}",
                    if self.excluded.contains(&i) {
                        "Exclude "
                    } else {
                        ""
                    },
                    FACETS[i],
                    vs.iter()
                        .map(|v| tags.display(i, v))
                        .collect::<Vec<_>>()
                        .join(" or ")
                )
            })
            .collect();
        parts.extend(self.children.iter().map(|child| child.summary(tags)));
        format!(
            "{}{} ({})",
            if self.negate { "Exclude " } else { "" },
            if self.any { "Any" } else { "All" },
            parts.join(", ")
        )
    }
    pub fn unpack(q: &Query) -> Option<Self> {
        if !q.rules.is_empty() || q.groups.is_empty() {
            return None;
        }
        let mut out = Self {
            any: q.any,
            negate: q.negate,
            ..Self::default()
        };
        for g in &q.groups {
            if g.rules.is_empty() {
                out.children.push(Self::unpack(g)?);
                continue;
            }
            if !g.any || !g.groups.is_empty() {
                return None;
            }
            let i = FACETS.iter().position(|&f| f == g.rules[0].field)?;
            if out.filters.contains_key(&i) {
                return None;
            }
            let mut values = BTreeSet::new();
            for r in &g.rules {
                if r.field != FACETS[i] {
                    return None;
                }
                values.insert(if i == PERCENT_FACET && g.rules.len() == 1 {
                    format!("{} {}%", r.op, r.value)
                } else if r.op == "Has value" {
                    r.value.clone()
                } else {
                    return None;
                });
            }
            out.filters.insert(i, values);
            if g.negate {
                out.excluded.insert(i);
            }
        }
        Some(out)
    }
    pub fn query(&self) -> Query {
        Query {
            any: self.any,
            negate: self.negate,
            groups: self
                .filters
                .iter()
                .map(|(&i, values)| Query {
                    any: true,
                    negate: self.excluded.contains(&i),
                    rules: values
                        .iter()
                        .map(|v| {
                            // Drawer chips store the comparison with its value so Back/Forward
                            // restores both. Persist normal numeric rules in Smart Lists.
                            let (op, value) = if i == PERCENT_FACET {
                                v.trim_end_matches('%')
                                    .rsplit_once(' ')
                                    .expect("percentage chip")
                            } else {
                                ("Has value", v.as_str())
                            };
                            Rule {
                                field: FACETS[i].into(),
                                op: op.into(),
                                value: value.into(),
                            }
                        })
                        .collect(),
                    ..Query::default()
                })
                .chain(
                    self.children
                        .iter()
                        .filter(|c| c.count() > 0)
                        .map(Self::query),
                )
                .collect(),
            ..Query::default()
        }
    }
    pub(super) fn toggle_filter(&mut self, i: usize, value: &str) {
        let selected = self.filters.entry(i).or_default();
        if !selected.remove(value) {
            selected.insert(value.to_owned());
        } else if selected.is_empty() {
            self.filters.remove(&i);
            self.excluded.remove(&i);
        }
    }
}

#[derive(Default)]
pub(super) struct Collection {
    dashboard: std::cell::RefCell<Option<Dashboard>>,
    pub data: Value,
    pub comparison: Value,
    pub key: String,
    pub runs: Vec<Run>,
    pub copies: Vec<Vec<usize>>,
    pub(super) gaps_only: bool,
    artwork: bool,
    keep: HashSet<usize>,
    review: Option<usize>,
    pub root: FilterGroup,
    pub path: Vec<usize>,
    tab: usize,
    viewport: (f32, f32),
    duplicate_limit: usize,
    pub(super) shelf_start: [usize; 2],
    pub(super) slides: [Option<ShelfSlide>; 2],
}

#[derive(Clone, Copy)]
pub(super) struct ShelfSlide {
    from: f32,
    started: std::time::Instant,
}

impl ShelfSlide {
    fn position(self, target: usize, now: std::time::Instant) -> Option<f32> {
        let t = now.duration_since(self.started).as_secs_f32() / 0.30;
        if t >= 1. {
            return None;
        }
        let eased = t * t * (3. - 2. * t);
        Some(self.from + (target as f32 - self.from) * eased)
    }
}

// Cache only indices and totals. Layout, artwork and theme still follow the window.
struct Dashboard {
    order: Vec<usize>,
    read: usize,
    runs: usize,
    checked: usize,
    gaps: usize,
    spotlight: Option<usize>,
    active: usize,
    queue: Vec<usize>,
    recent: Vec<usize>,
    released: Vec<usize>,
    released_count: usize,
}

pub(super) fn release_order(a: &Value, b: &Value) -> std::cmp::Ordering {
    text(b, "store_date")
        .cmp(text(a, "store_date"))
        .then_with(|| text(a, "series").cmp(text(b, "series")))
        .then_with(|| text(a, "issue").cmp(text(b, "issue")))
        .then_with(|| a["id"].as_i64().cmp(&b["id"].as_i64()))
}

pub(super) fn release_caption(b: &Value) -> String {
    let date = text(b, "store_date");
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let Some(month) = date
        .get(5..7)
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| months.get(n))
    else {
        return date.into();
    };
    format!(
        "#{}   ·   {month} {}, {}",
        issue(b),
        date.get(8..).unwrap_or("").trim_start_matches('0'),
        &date[..4]
    )
}

impl Dashboard {
    // Keep a usable click target on each exposed edge, even on narrow windows.
    fn stack_layout(total: usize, room: f32) -> (usize, f32) {
        let travel = (room - 112.).max(0.);
        let slots = total.min(16).min(1 + (travel / 24.).floor() as usize);
        let step = (travel / slots.saturating_sub(1).max(1) as f32).min(44.);
        (slots, step)
    }

    fn reading_ring(&self, accent: u32) -> impl IntoElement + use<> {
        let total = self.order.len().max(1);
        let active = self.active;
        let done = self.read;
        let accent = if appearance::luminance(accent) < 0.2 {
            appearance::mix(accent, 0xffffff, 42)
        } else {
            accent
        };
        let slices = [
            (done, accent, "Finished"),
            (active, 0xf5bd69, "In progress"),
            (total - done - active, 0x56647b, "Not started"),
        ];
        let ring = div()
            .relative()
            .size(px(136.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let center = bounds.center();
                        let mut from = -std::f32::consts::FRAC_PI_2;
                        for (n, color, _) in slices {
                            if n == 0 {
                                continue;
                            }
                            let sweep = std::f32::consts::TAU * n as f32 / total as f32;
                            let steps = (sweep * 18.).ceil() as usize;
                            let mut path = PathBuilder::stroke(px(13.));
                            for step in 0..=steps {
                                let angle = from + sweep * step as f32 / steps as f32;
                                let pt =
                                    center + point(px(59. * angle.cos()), px(59. * angle.sin()));
                                if step == 0 {
                                    path.move_to(pt);
                                } else {
                                    path.line_to(pt);
                                }
                            }
                            if let Ok(path) = path.build() {
                                w.paint_path(path, rgb(color));
                            }
                            from += sweep;
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                col()
                    .items_center()
                    .child(title(
                        format!("{:.0}%", 100. * done as f32 / total as f32),
                        27.,
                        0xffffff,
                    ))
                    .child(label("read", 14., 0xc7cedd)),
            );
        let mut legend = col()
            .gap_2()
            .child(title("READING PROGRESS", 14., 0xc7cedd));
        for (n, color, caption) in slices {
            legend = legend.child(
                row()
                    .child(div().size(px(11.)).rounded_full().bg(rgb(color)))
                    .child(label(caption, 15., 0xe5eaf2))
                    .child(div().flex_1())
                    .child(title(n.to_string(), 16., 0xffffff)),
            );
        }
        row()
            .id("reading-ring")
            .test_support()
            .gap_4()
            .flex_shrink_0()
            .child(ring)
            .child(legend.w(rems(11.75)))
    }

    fn build(visible: &[usize], books: &[Value], c: &Collection) -> Self {
        let mut included = vec![false; books.len()];
        let (mut read, mut partial, mut deck, mut first) = (0, Vec::new(), Vec::new(), None);
        for &i in visible {
            included[i] = true;
            let b = &books[i];
            read += usize::from(b["read"] == true);
            if shelves::partial(b) {
                partial.push(i);
            } else if b["on_deck"] == true && b["read"] != true {
                deck.push(i);
            }
            if first.is_none() && b["read"] == false && issue(b).parse::<u64>() == Ok(1) {
                first = Some(i);
            }
        }
        let (mut runs, mut checked, mut gaps) = (0, 0, 0);
        for run in &c.runs {
            if !run.books.iter().any(|&i| included[i]) {
                continue;
            }
            runs += 1;
            if run.listing(c).is_some() {
                checked += 1;
                gaps += run.stats(c)[2];
            }
        }
        let mut recent = visible.to_vec();
        let newest = |&i: &usize| std::cmp::Reverse(books[i]["id"].as_i64());
        if recent.len() > 20 {
            recent.select_nth_unstable_by_key(20, newest);
            recent.truncate(20);
        }
        recent.sort_by_key(newest);
        let mut released: Vec<_> = visible
            .iter()
            .copied()
            .filter(|&i| books[i]["store_date"].is_string())
            .collect();
        let released_count = released.len();
        let newest_release = |&i: &usize, &j: &usize| release_order(&books[i], &books[j]);
        if released_count > 20 {
            released.select_nth_unstable_by(20, newest_release);
            released.truncate(20);
        }
        released.sort_by(newest_release);
        let active = partial.len();
        partial.extend(deck);
        // The first Next Up cover must become the feature when the current issue finishes.
        let mut reading = partial.into_iter();
        let spotlight = reading.next().or(first);
        Self {
            order: visible.to_vec(),
            read,
            runs,
            checked,
            gaps,
            spotlight,
            active,
            queue: reading.collect(),
            recent,
            released,
            released_count,
        }
    }
}

impl Collection {
    pub(super) fn invalidate_dashboard(&mut self) {
        self.dashboard.get_mut().take();
    }
}

// The header and covers share one scroll surface. Keep the full shelf height
// in layout, but build only the rows near the viewport, plus two on each side.
struct Shelf {
    across: usize,
    height: f32,
    tile: f32,
    gap: f32,
    first: usize,
    end: usize,
    rows: Vec<AnyElement>,
}
impl Shelf {
    fn new(c: &Collection, width: f32, tile: f32, height: f32) -> Self {
        let gap = 12.;
        let across = ((width + gap) / (tile + gap)).floor().max(1.) as usize;
        let (top, viewport) = c.viewport;
        let first = ((top / height) as usize).saturating_sub(2);
        let end = ((top + viewport.max(900.)) / height).ceil() as usize + 2;
        Self {
            across,
            height,
            tile,
            gap,
            first: first * across,
            end: end * across,
            rows: Vec::new(),
        }
    }
    fn contains(&self, index: usize) -> bool {
        (self.first..self.end).contains(&index)
    }
    fn push(&mut self, index: usize, child: impl IntoElement) {
        let column = index % self.across;
        let y = (index / self.across) as f32 * self.height;
        self.rows.push(
            div()
                .absolute()
                .left(px(column as f32 * (self.tile + self.gap)))
                .top(px(y))
                .w(px(self.tile))
                .child(child)
                .into_any_element(),
        );
    }
    fn finish(self, total: usize, cx: &Context<Library>) -> Div {
        let owner = cx.weak_entity();
        let height = self.height;
        let full = total.div_ceil(self.across) as f32 * height;
        col()
            .w_full()
            .flex_shrink_0()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(full))
                    .flex_shrink_0()
                    .children(self.rows),
            )
            .on_children_prepainted(move |rects, w, cx| {
                let Some(rect) = rects.first() else { return };
                let top = (-f32::from(rect.origin.y)).max(0.);
                let viewport = f32::from(w.viewport_size().height);
                let owner = owner.clone();
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| {
                        let (old, h) = s.collection.viewport;
                        if (old / height).floor() != (top / height).floor() || h != viewport {
                            s.collection.viewport = (top, viewport);
                            cx.notify();
                        }
                    });
                });
            })
    }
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
impl Collection {
    pub(super) fn select_run(&mut self, i: usize) {
        self.key = self
            .runs
            .iter()
            .find(|r| r.books.contains(&i))
            .map(|r| r.key.clone())
            .unwrap_or_default();
        self.tab = 0;
        self.viewport = Default::default();
        self.duplicate_limit = 48;
        self.artwork = false;
    }
    pub fn reset(&mut self) {
        self.keep.clear();
        self.review = None;
        self.key.clear();
        self.gaps_only = false;
        self.tab = 0;
        self.root = FilterGroup::default();
        self.path.clear();
        self.viewport = Default::default();
        self.duplicate_limit = 48;
    }
    pub fn active_group(&self) -> &FilterGroup {
        self.path.iter().fold(&self.root, |g, &i| &g.children[i])
    }
    pub fn active_group_mut(&mut self) -> &mut FilterGroup {
        self.path
            .iter()
            .fold(&mut self.root, |g, &i| &mut g.children[i])
    }
    pub fn filter_query(&self) -> Query {
        self.root.query()
    }
    pub fn toggle_filter(&mut self, i: usize, value: &str) {
        self.active_group_mut().toggle_filter(i, value)
    }
    pub fn index(&mut self, books: &[Value], data: Value) {
        self.keep.clear();
        self.review = None;
        self.invalidate_dashboard();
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
                c.viewport = Default::default();
                self.scope = "Series".into();
            }
            "ci-run" => {
                if self.scope == "Search Results" {
                    self.scope = "All Comics".into();
                }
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
                let stay_in_series = self.ui.info
                    && self.ui.issue.tab == 4
                    && c.current().is_some_and(|r| r.books.contains(&i));
                if !stay_in_series && !self.smart.order.contains(&i) {
                    self.search
                        .update(cx, |input, cx| input.set_value("", w, cx));
                }
                self.smart.select(&self.books, i, false, false);
                self.selected = Some(i);
                let pane = self.ui.issue.pane.clone();
                self.ui.issue = Default::default();
                if stay_in_series {
                    self.ui.issue.pane = pane;
                    self.ui.issue.tab = 4;
                }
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
                c.invalidate_dashboard();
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
                c.viewport = Default::default();
            }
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
        img(self.cover_image(i))
            .w(px(width))
            .h(px(width * 1.53))
            .object_fit(ObjectFit::Contain)
            .rounded_md()
            .flex_shrink_0()
    }
    fn ci_card(&self, i: usize, tag: &str, w: f32, cx: &Context<Self>) -> impl IntoElement {
        let b = &self.books[i];
        let p = self.palette();
        let sub = if tag == "released" {
            release_caption(b)
        } else if shelves::partial(b) {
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
        window: &Window,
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
        let scale = self.look.font as f32 / 16.;
        let show: HashSet<_> = if self.scope == "Dashboard" {
            HashSet::new()
        } else {
            visible.iter().copied().collect()
        };
        let matches_group = |g: &[usize]| g.iter().any(|i| show.contains(i));
        match self.scope.as_str() {
            "Dashboard" => {
                let mut cache = c.dashboard.borrow_mut();
                if cache.as_ref().is_none_or(|d| d.order != visible) {
                    *cache = Some(Dashboard::build(visible, &self.books, c));
                }
                let dashboard = cache.as_ref().unwrap();
                let Dashboard {
                    read,
                    runs,
                    checked,
                    gaps,
                    spotlight,
                    ..
                } = *dashboard;
                body = body.child(head(
                    "Dashboard",
                    format!("{checked} of {runs} volumes checked"),
                ));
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
                        ("START A SERIES", "Read issue #1".into())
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
                    let total = dashboard.queue.len();
                    let wide = width >= (if total == 0 { 900. } else { 1200. }) * scale.max(1.);
                    let cover = 108.;
                    let extras_width = if wide {
                        (width - 44.) * 0.59
                    } else {
                        width - 44.
                    };
                    let room = (extras_width - 136. - 230. * scale).max(190.);
                    let (slots, step) = Dashboard::stack_layout(total, room);
                    let queue = &dashboard.queue[..slots];
                    let span = cover + 4. + step * queue.len().saturating_sub(1) as f32;
                    let stack_width = span.max(190.);
                    let mut extras = row().flex_wrap().gap_5().justify_between();
                    if let Some(&front) = queue.first() {
                        let mut pile = div().relative().w(px(span)).h(px(cover * 1.53 + 4.));
                        // Paint the back first so the exposed edges remain clickable.
                        for (depth, &index) in queue.iter().enumerate().rev() {
                            let d = depth as f32;
                            pile = pile.child(
                                div()
                                    .id(SharedString::from(format!("next-up-{index}")))
                                    .test_support()
                                    .absolute()
                                    .left(px(step * d))
                                    .top_0()
                                    .rounded_md()
                                    .shadow_lg()
                                    .overflow_hidden()
                                    .occlude()
                                    .cursor_pointer()
                                    .border_2()
                                    .border_color(rgb(0x454d5b))
                                    .hover(|card| card.border_color(rgb(0xffffff)))
                                    .child(self.ci_cover(index, cover))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        let _ =
                                            s.collection_action(&format!("ci-show:{index}"), w, cx);
                                        cx.notify();
                                    })),
                            );
                        }
                        let stack = col()
                            .gap_1()
                            .w(px(stack_width))
                            .flex_shrink_0()
                            .child(title("NEXT UP", 14., 0xc7cedd))
                            .child(pile)
                            .child(title(name(&self.books[front]), 15., 0xffffff).truncate());
                        extras = extras.child(stack);
                    }
                    extras = extras.child(dashboard.reading_ring(p.accent));
                    if wide {
                        // Share wide-screen space between the featured issue and Next Up.
                        banner = banner.child(if queue.is_empty() {
                            extras.flex_shrink_0()
                        } else {
                            extras
                                .w(relative(0.59))
                                .min_w(px(stack_width + 136.) + px(230. * scale))
                                .flex_shrink_0()
                        });
                        body = body.child(banner);
                    } else {
                        body = body.child(
                            col()
                                .bg(rgb(0x191c24))
                                .rounded_xl()
                                .child(banner)
                                .child(extras.px_4().pb_4()),
                        );
                    }
                } else if !visible.is_empty() {
                    body = body.child(
                        row()
                            .p_4()
                            .rounded_xl()
                            .bg(rgb(0x191c24))
                            .child(dashboard.reading_ring(p.accent)),
                    );
                }
                let mut stats = row().flex_wrap().gap_3();
                for (key, caption, n) in [
                    ("All Comics", "Comics", visible.len()),
                    ("Series", "Series & volumes", runs),
                    ("Unread", "Unread", visible.len() - read),
                    (
                        if checked == 0 { "Series" } else { "ci-gaps" },
                        if checked == 0 {
                            "No volumes checked"
                        } else {
                            "Missing in checked runs"
                        },
                        gaps,
                    ),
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
                            .child(title(
                                if caption == "No volumes checked" {
                                    "—".into()
                                } else {
                                    n.to_string()
                                },
                                24.,
                                p.accent,
                            ))
                            .child(label(caption, 13., p.muted))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let _ = s.act(key, w, cx);
                                cx.notify();
                            })),
                    );
                }
                body = body.child(stats);
                for (shelf, ids, tag, heading) in [
                    (0, &dashboard.recent, "recent", "Recently Added"),
                    (1, &dashboard.released, "released", "Recently Released"),
                ] {
                    if ids.is_empty() {
                        continue;
                    }
                    let mut header = row()
                        .child(div().w(px(4.)).h(px(20.)).rounded_full().bg(rgb(p.accent)))
                        .child(title(heading, 18., p.ink));
                    header = header.child(div().flex_1());
                    if tag == "released" {
                        header = header.child(self.button(
                            "all-releases",
                            heading,
                            format!("View all  ›  {}", dashboard.released_count),
                            None,
                            false,
                            cx,
                        ));
                    }
                    let available = width - 32. * (scale - 1.).max(0.);
                    let across = (available / 155.).floor().max(1.) as usize;
                    let card_width = (available + 12.) / across as f32 - 12.;
                    let last = ids.len().saturating_sub(across);
                    let start = c.shelf_start[shelf].min(last);
                    // The final page may overlap. Back up to the preceding page boundary.
                    let previous = start.saturating_sub(1) / across * across;
                    for (name, glyph, target) in [
                        ("prev", "‹", previous),
                        ("next", "›", (start + across).min(last)),
                    ] {
                        let enabled = target != start;
                        let mut arrow = row()
                            .justify_center()
                            .size(px(32.))
                            .rounded_full()
                            .id(SharedString::from(format!("{tag}-{name}")))
                            .test_support()
                            .child(title(glyph, 23., if enabled { p.ink } else { p.muted }));
                        if enabled {
                            arrow = arrow
                                .cursor_pointer()
                                .hover(move |d| d.bg(rgb(p.tint)))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    let now = std::time::Instant::now();
                                    let from = s.collection.slides[shelf]
                                        .and_then(|slide| slide.position(start, now))
                                        .unwrap_or(start as f32)
                                        .min(last as f32);
                                    s.collection.slides[shelf] =
                                        Some(ShelfSlide { from, started: now });
                                    s.collection.shelf_start[shelf] = target;
                                    cx.notify();
                                }));
                        } else {
                            arrow = arrow.opacity(0.4);
                        }
                        header = header.child(arrow);
                    }
                    body = body.child(header);
                    let moving = c.slides[shelf]
                        .and_then(|slide| slide.position(start, std::time::Instant::now()));
                    if moving.is_some() {
                        window.request_animation_frame();
                    }
                    // Render only the covers crossing the viewport, plus the incoming edge.
                    let position = moving.unwrap_or(start as f32).min(last as f32);
                    let first = position.floor() as usize;
                    let offset = position.fract() * (card_width + 12.);
                    let mut cards = row()
                        .items_start()
                        .gap(px(12.))
                        .relative()
                        .left(px(-offset));
                    for &i in ids
                        .iter()
                        .skip(first)
                        .take(across + usize::from(moving.is_some()))
                    {
                        cards =
                            cards.child(self.ci_card(i, tag, card_width, cx).into_any_element());
                    }
                    body = body.child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .overflow_hidden()
                            .child(cards),
                    );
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
                let mut grid = Shelf::new(c, width, tile + 40., tile * 1.53 + 20. + 124. * scale);
                for (slot, (idx, r)) in runs.iter().enumerate().take(grid.end).skip(grid.first) {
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
                    grid.push(
                        slot,
                        card.on_click(cx.listener(move |s, _, w, cx| {
                            let _ = s.collection_action(&format!("ci-run:{idx}"), w, cx);
                            cx.notify();
                        })),
                    );
                }
                body.child(grid.finish(runs.len(), cx))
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
                let limit = c.duplicate_limit.max(48);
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
                if groups.len() > limit {
                    let owner = cx.weak_entity();
                    body = body.child(div().child(div().h(px(1.))).on_children_prepainted(
                        move |rects, w, cx| {
                            if rects
                                .first()
                                .is_some_and(|r| r.origin.y < w.viewport_size().height + px(500.))
                            {
                                let owner = owner.clone();
                                cx.defer(move |cx| {
                                    let _ = owner.update(cx, |s, cx| {
                                        if s.scope == "Duplicates"
                                            && s.collection.duplicate_limit.max(48) == limit
                                        {
                                            s.collection.duplicate_limit = limit + 48;
                                            cx.notify();
                                        }
                                    });
                                });
                            }
                        },
                    ));
                }
                body
            }
            _ => unreachable!("only special collections have a dedicated panel"),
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
    pub(super) fn run_panel(&self, r: &Run, width: f32, compact: bool, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let c = &self.collection;

        let stats = r.stats(c);
        let checked = r.listing(c).is_some();
        let read = r
            .books
            .iter()
            .filter(|&&i| self.books[i]["read"] == true)
            .count();
        let summary = if checked {
            format!(
                "{} of {} owned · {} missing · {read} read",
                stats[1], stats[0], stats[2]
            )
        } else {
            let unit = if r.books.len() == 1 { "file" } else { "files" };
            format!("{} {unit} · {read} read", r.books.len())
        };
        let mut head = row()
            .flex_wrap()
            .child(title("In this volume", 18., p.ink))
            .child(label(summary, 13., p.muted));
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
        let mut panel = col().flex_shrink_0().gap_1();
        let scale = self.look.font as f32 / 16.;
        // Checklist cards put status and actions beside the cover.
        let horizontal = checked || compact;
        let tile = (if horizontal { 190. } else { 96. }) * scale;
        let height = (if horizontal { 136. } else { 200. }) * scale;
        let mut rows = Shelf::new(c, width, tile, height);
        let mut shown = 0;
        let mut covered = HashSet::new();
        if let Some(list) = r.listing(c) {
            let volume = r.vid.unwrap();
            let at = c.data["lists"][volume.to_string()]["at"]
                .as_i64()
                .unwrap_or_default();
            let age = (reforged::now() - at).max(0) / 86400;
            let mut tabs = row().flex_wrap().gap_1();
            for (i, name) in TABS.iter().enumerate() {
                tabs = tabs.child(
                    self.ci_button(
                        &format!("ci-tab:{i}"),
                        format!("{name}  {}", stats[i]),
                        c.tab == i,
                        cx,
                    )
                    .px_1()
                    .py_1(),
                );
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
            let freshness = if age == 0 {
                "Today".to_owned()
            } else {
                format!("{age}d ago")
            };
            panel = panel
                .child(head.child(label(freshness, 13., p.muted)))
                .child(meter(p, stats[1], stats[0]))
                .child(tabs.gap_1());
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
                let num = text(item, "number");
                if let Some(ids) = r.owned.get(&id) {
                    for &i in ids {
                        if rows.contains(shown) {
                            rows.push(
                                shown,
                                self.local_item(i, &format!("owned-{id}"), tile, horizontal, cx),
                            );
                        }
                        shown += 1;
                    }
                    continue;
                }
                if rows.contains(shown) {
                    let mut line = col().gap_1().min_w_0().flex_1();
                    let mut slot = col()
                        .w(px(80. * scale))
                        .flex_shrink_0()
                        .h(px(124. * scale))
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
                        .child(
                            title(format!("#{num}  ·  {}", TABS[status]), 13., p.accent).truncate(),
                        )
                        .child(label(text(item, "date").to_owned(), 12., p.muted));
                    if !text(item, "title").is_empty() {
                        line = line
                            .child(label(text(item, "title").to_owned(), 12., p.ink).truncate());
                    }
                    let (action, name) = if status == 5 {
                        ("restore", "Include")
                    } else {
                        ("exclude", "Exclude")
                    };
                    rows.push(
                        shown,
                        row().w(px(tile)).child(slot).child(
                            line.child(
                                self.ci_button(&format!("ci-{action}:{id}"), name, false, cx)
                                    .py_1(),
                            ),
                        ),
                    );
                }
                shown += 1;
                if status == 3 {
                    for &i in &r.possible[&number(num)] {
                        if rows.contains(shown) {
                            rows.push(
                                shown,
                                self.local_item(i, &format!("possible-{id}"), tile, horizontal, cx),
                            );
                        }
                        shown += 1;
                    }
                }
            }
        } else {
            let note = if r.vid.is_none() {
                "Match an issue to Comic Vine to check this volume. Only local files are shown."
            } else {
                "No verified checklist yet. Check Comic Vine to find missing issues. Cached results are reused."
            };
            panel = panel
                .child(head)
                .child(label(note, 13., p.muted).whitespace_normal());
        }
        if c.tab == 0 {
            for &i in &r.books {
                let b = &self.books[i];
                if iid(b).is_some_and(|id| covered.contains(&id)) {
                    continue;
                }
                if rows.contains(shown) {
                    rows.push(shown, self.local_item(i, "local", tile, horizontal, cx));
                }
                shown += 1;
            }
        }
        if shown == 0 {
            return panel.child(label("No issues in this group.", 14., p.muted));
        }
        panel.child(rows.finish(shown, cx))
    }
    fn local_item(
        &self,
        i: usize,
        tag: &str,
        tile: f32,
        horizontal: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let b = &self.books[i];
        let state = if shelves::partial(b) {
            shelves::position(b)
        } else if b["read"] == true {
            "Read".into()
        } else {
            "Unread".into()
        };
        let p = self.palette();
        let caption = if tag.starts_with("possible-") {
            "Possible match"
        } else if tag.starts_with("owned-")
            && self
                .collection
                .current()
                .and_then(|r| r.owned.get(&iid(b)?))
                .is_some_and(|v| v.len() > 1)
        {
            text(b, "folder")
        } else {
            text(b, "title")
        };
        let number = title(format!("#{}", issue(b)), 14., p.ink).truncate();
        let badge = label(state, 12., p.accent)
            .px_1()
            .rounded_md()
            .bg(rgb(p.tint))
            .truncate();
        let subtitle = label(caption.to_owned(), 12., p.muted).truncate();
        let cover = div()
            .rounded_md()
            .p(px(2.))
            .border_2()
            .flex_shrink_0()
            .border_color(rgb(if self.selected == Some(i) {
                p.accent
            } else {
                p.panel
            }))
            .child(self.ci_cover(i, if horizontal { tile * 0.4 } else { tile - 8. }));
        let card = if horizontal {
            row().child(cover).child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(number)
                    .child(subtitle)
                    .child(badge),
            )
        } else {
            col()
                .gap_1()
                .child(cover)
                .child(row().gap_1().justify_between().child(number).child(badge))
                .child(subtitle)
        };
        card.id(SharedString::from(format!("ci-file-{tag}-{i}")))
            .test_support()
            .cursor_pointer()
            .w(px(tile))
            .flex_shrink_0()
            .rounded_md()
            .hover(move |d| d.bg(rgb(p.tint)))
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
    fn quick_filters_and_group_exclusion() {
        let mut c = Collection::default();
        let books = [
            serde_json::json!({"pub":"DC Comics"}),
            serde_json::json!({"pub":"Image"}),
            serde_json::json!({"pub":"Marvel","series":"Alien"}),
            serde_json::json!({"pub":"Marvel","progress":3}),
        ];
        let hits = |q: super::Query| books.each_ref().map(|b| q.test(b));
        assert_eq!(hits(c.filter_query()), [true; 4]);
        c.toggle_filter(0, "DC Comics");
        c.toggle_filter(0, "Image");
        c.toggle_filter(6, "Not started");
        let mut q = c.filter_query();
        assert!(q.valid());
        assert_eq!(hits(q.clone()), [true, true, false, false]);
        q.groups[0].negate = true;
        assert_eq!(hits(q), [false, false, true, false]);
        c.toggle_filter(0, "Image");
        assert_eq!(hits(c.filter_query()), [true, false, false, false]);
        c.toggle_filter(0, "DC Comics");
        assert_eq!(hits(c.filter_query()), [true, true, true, false]);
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
            c.toggle_filter(idx, name);
        }
        assert!(c.filter_query().test(&books[0]));
        books[0]["read"] = true.into();
        assert!(!c.filter_query().test(&books[0]));
    }
}

#[cfg(test)]
mod reading_queue_tests {
    use super::{Collection, Dashboard};

    #[test]
    fn slide_reverses_without_jumping_and_stops() {
        use std::time::{Duration, Instant};
        let started = Instant::now();
        let slide = super::ShelfSlide { from: 0., started };
        let mid = started + Duration::from_millis(150);
        let from = slide.position(8, mid).unwrap();
        assert_eq!(from, 4.);
        let reverse = super::ShelfSlide { from, started: mid };
        assert_eq!(reverse.position(0, mid), Some(from));
        assert_eq!(
            reverse.position(0, mid + Duration::from_millis(150)),
            Some(2.)
        );
        assert!(
            reverse
                .position(0, mid + Duration::from_millis(300))
                .is_none()
        );
    }

    #[test]
    fn stack_tightens_then_refills_from_unfinished_before_on_deck() {
        let mut books: Vec<_> = (0..27)
            .map(|i| {
                serde_json::json!({
                    "id":i, "read":false, "progress":if i < 26 {1} else {0}, "on_deck":i == 26
                })
            })
            .collect();
        let visible: Vec<_> = (0..books.len()).collect();
        let build =
            |books: &[serde_json::Value]| Dashboard::build(&visible, books, &Collection::default());
        let d = build(&books);
        assert_eq!(d.spotlight, Some(0));
        assert_eq!(d.queue.len(), 26);
        assert_eq!(d.queue.last(), Some(&26));
        let (slots, _) = Dashboard::stack_layout(d.queue.len(), 530.);
        assert_eq!(slots, 16);
        assert!(Dashboard::stack_layout(12, 530.).1 < Dashboard::stack_layout(5, 530.).1);
        assert_eq!(d.queue[slots - 1], 16);
        books[0]["read"] = true.into();
        let refreshed = build(&books);
        assert_eq!(refreshed.spotlight, Some(d.queue[0]));
        assert_eq!(refreshed.queue, d.queue[1..]);
        assert_eq!(refreshed.queue[slots - 1], 17);
        assert_eq!((refreshed.read, refreshed.active), (1, 25));
        assert!(!refreshed.queue.contains(&0));
        for b in &mut books[..26] {
            b["read"] = true.into();
        }
        let last = build(&books);
        assert_eq!(last.spotlight, Some(26));
        assert!(last.queue.is_empty());
    }
}
