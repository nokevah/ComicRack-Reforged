use super::*;
use reforged::smart::{
    FACETS, PERCENT_FACET, Query, READ_PERCENTAGE, Rule, operators, threshold, visit_facet,
};
use reforged::{smart::TAG_FACET, virtual_tags::Tags};
use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;

// Each field maps an exact token to positions in the current, unfiltered
// scope. Positions preserve search ranking and avoid copying book metadata.
type Postings = BTreeMap<String, Vec<usize>>;

#[derive(Default)]
struct FacetIndex {
    fields: BTreeMap<usize, Postings>,
    hits: Vec<u16>,
    active: u16,
    any: bool,
}

impl FacetIndex {
    fn prepare(&mut self, books: &[Value], base: &[usize], fields: impl Iterator<Item = usize>) {
        let missing: Vec<_> = fields.filter(|i| !self.fields.contains_key(i)).collect();
        if missing.is_empty() {
            return;
        }
        let build = |&i: &usize| {
            let mut postings = Postings::new();
            for (position, &id) in base.iter().enumerate() {
                visit_facet(&books[id], FACETS[i], |token| {
                    let ids = if let Some(ids) = postings.get_mut(token) {
                        ids
                    } else {
                        postings.entry(token.to_owned()).or_default()
                    };
                    if ids.last() != Some(&position) {
                        ids.push(position);
                    }
                });
            }
            (i, postings)
        };
        if base.len() >= 4096 && missing.len() > 1 {
            self.fields
                .extend(missing.par_iter().map(build).collect::<Vec<_>>());
        } else {
            self.fields.extend(missing.iter().map(build));
        }
    }

    // Combine children by position, reusing the same postings for repeated fields.
    fn branch(&mut self, q: &Query, len: usize) -> Vec<bool> {
        self.evaluate(q, len);
        let mut result: Vec<bool> = (0..len)
            .map(|pos| {
                if self.active == 0 {
                    !q.any
                } else {
                    self.matches(pos, 0)
                }
            })
            .collect();
        for child in q.groups.iter().filter(|g| g.rules.is_empty()) {
            let hits = self.branch(child, len);
            for (dst, hit) in result.iter_mut().zip(hits) {
                if q.any {
                    *dst |= hit;
                } else {
                    *dst &= hit;
                }
            }
        }
        if q.negate {
            for hit in &mut result {
                *hit = !*hit;
            }
        }
        result
    }

    // Compile the drawer query only. Each field is an OR of exact values,
    // with optional whole-group negation. General saved rules use Query::test.
    fn evaluate(&mut self, query: &Query, len: usize) {
        const {
            assert!(FACETS.len() <= u16::BITS as usize);
        }
        self.hits.clear();
        self.hits.resize(len, 0);
        self.active = 0;
        self.any = query.any;
        let mut negate = 0;
        for group in query.groups.iter().filter(|g| !g.rules.is_empty()) {
            let i = FACETS
                .iter()
                .position(|&field| field == group.rules[0].field)
                .unwrap();
            let bit = 1u16 << i;
            self.active |= bit;
            if group.negate {
                negate |= bit;
            }
            for rule in &group.rules {
                if i == PERCENT_FACET {
                    // Only 101 possible values. Compare once per bucket.
                    for (token, ids) in &self.fields[&i] {
                        if threshold(token).is_some_and(|n| rule.matches_percentage(n)) {
                            for &id in ids {
                                self.hits[id] |= bit;
                            }
                        }
                    }
                } else if let Some(ids) = self.fields[&i].get(&rule.value) {
                    for &id in ids {
                        self.hits[id] |= bit;
                    }
                }
            }
        }
        for mask in &mut self.hits {
            *mask ^= negate;
        }
    }

    fn matches(&self, pos: usize, skip: u16) -> bool {
        let mask = self.active & !skip;
        mask == 0
            || if self.any {
                self.hits[pos] & mask != 0
            } else {
                self.hits[pos] & mask == mask
            }
    }
}

pub(super) struct Drawer {
    pub tags: Tags,
    pub tag_editor: Option<tag_editor::Editor>,
    pub open: bool,
    pub editing: Option<(i64, Query)>,
    pub advanced: bool,
    pub tags_tab: bool,
    expanded: BTreeSet<usize>,
    limits: BTreeMap<usize, usize>,
    percent: Entity<InputState>,
    comparison: usize,
    invalid_percent: bool,
    find: Entity<InputState>,
    name: Entity<InputState>,
    pub saving: bool,
    error: String,
    base: Vec<usize>,
    matches: Vec<usize>,
    counts: BTreeMap<usize, BTreeMap<String, usize>>,
    index: FacetIndex,
    dirty: bool,
}

impl Drawer {
    pub fn new(w: &mut Window, cx: &mut Context<Library>) -> Self {
        let find = cx.new(|cx| InputState::new(w, cx).placeholder("Find a field or value…"));
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("Smart List name"));
        cx.subscribe(&find, |s, _, _: &InputEvent, cx| {
            s.drawer.limits.clear();
            cx.notify()
        })
        .detach();
        Self {
            tags: Tags::default(),
            tag_editor: None,
            open: false,
            editing: None,
            advanced: false,
            tags_tab: false,
            expanded: [6, 0].into(),
            limits: Default::default(),
            percent: cx.new(|cx| InputState::new(w, cx).default_value("10")),
            comparison: 0,
            invalid_percent: false,
            find,
            name,
            saving: false,
            error: String::new(),
            base: vec![],
            matches: vec![],
            counts: Default::default(),
            index: Default::default(),
            dirty: true,
        }
    }

    pub fn invalidate(&mut self) {
        self.index = FacetIndex::default();
        self.selection_changed();
    }

    pub(super) fn progress_changed(&mut self) {
        let tags = self.index.fields.remove(&TAG_FACET).is_some();
        if self.index.fields.remove(&PERCENT_FACET).is_some() || tags {
            self.selection_changed();
        }
    }

    pub(super) fn restore_percent(
        &mut self,
        c: &collection::Collection,
        w: &mut Window,
        cx: &mut Context<Library>,
    ) {
        let chip = c
            .active_group()
            .filters
            .get(&PERCENT_FACET)
            .and_then(|vs| vs.first());
        let (op, value) = chip
            .and_then(|v| v.trim_end_matches('%').rsplit_once(' '))
            .unwrap_or(("Less Than", "10"));
        self.comparison = operators(READ_PERCENTAGE)
            .iter()
            .position(|&s| s == op)
            .unwrap_or(0);
        self.invalid_percent = false;
        self.percent
            .update(cx, |input, cx| input.set_value(value.to_owned(), w, cx));
    }

    fn selection_changed(&mut self) {
        self.dirty = true;
        self.counts.clear();
    }

    pub fn filter(
        &mut self,
        books: &[Value],
        c: &collection::Collection,
        visible: &mut Vec<usize>,
    ) {
        if self.base != *visible {
            self.invalidate();
            self.base.clone_from(visible);
        }
        if self.dirty {
            let q = c.filter_query();
            let mut keys = BTreeSet::new();
            fn used(g: &collection::FilterGroup, keys: &mut BTreeSet<usize>) {
                keys.extend(g.filters.keys().copied());
                for child in &g.children {
                    used(child, keys);
                }
            }
            used(&c.root, &mut keys);
            self.index.prepare(books, &self.base, keys.into_iter());
            self.matches.clear();
            if !c.root.children.is_empty() || c.root.negate {
                let hits = self.index.branch(&q, visible.len());
                self.matches.extend(
                    visible
                        .iter()
                        .zip(hits)
                        .filter_map(|(&id, hit)| hit.then_some(id)),
                );
                // Option counts describe the fields in the open group.
                self.index
                    .evaluate(&c.active_group().query(), visible.len());
            } else {
                self.index.evaluate(&q, visible.len());
                if !c.root.filters.is_empty() {
                    self.matches.extend(
                        visible
                            .iter()
                            .enumerate()
                            .filter_map(|(pos, &id)| self.index.matches(pos, 0).then_some(id)),
                    );
                }
            }
            self.dirty = false;
        }
        if c.root.count() > 0 {
            visible.clone_from(&self.matches);
        }
    }

    fn prepare_options(&mut self, c: &collection::Collection, i: usize) {
        self.counts.entry(i).or_insert_with(|| {
            let skip = 1u16 << i;
            let mut counts = BTreeMap::new();
            for (token, positions) in &self.index.fields[&i] {
                let count = if self.index.active & !skip == 0 {
                    positions.len()
                } else {
                    positions
                        .iter()
                        .filter(|&&pos| self.index.matches(pos, skip))
                        .count()
                };
                counts.insert(token.clone(), count);
            }
            for v in c.active_group().filters.get(&i).into_iter().flatten() {
                counts.entry(v.clone()).or_default();
            }
            counts
        });
    }
}

// Skip single-child wrappers in the preview only. The editor preserves the tree.
fn group_preview(mut g: &collection::FilterGroup, p: &Palette, tags: &Tags) -> Div {
    while !g.negate && g.filters.is_empty() && g.children.len() == 1 {
        g = &g.children[0];
    }
    let mut body = col().gap_1().pt_2().border_t_1().border_color(rgb(p.line));
    if g.count() == 0 {
        return body.child(label("Empty group", 13., p.muted));
    }
    let mode = match (g.negate, g.any) {
        (true, true) => "Exclude any",
        (true, false) => "Exclude all",
        (false, true) => "Match any",
        (false, false) => "Match all",
    };
    body = body.child(title(mode, 12., p.accent));
    for (&i, values) in &g.filters {
        let field = if g.excluded.contains(&i) {
            format!("Exclude {}", FACETS[i])
        } else {
            FACETS[i].to_owned()
        };
        body = body.child(
            row()
                .items_start()
                .child(
                    label(field, 13., p.muted)
                        .w(px(104.))
                        .flex_shrink_0()
                        .whitespace_normal(),
                )
                .child(
                    title(
                        values
                            .iter()
                            .map(|v| tags.display(i, v))
                            .collect::<Vec<_>>()
                            .join(" or "),
                        14.,
                        p.ink,
                    )
                    .min_w_0()
                    .flex_1()
                    .whitespace_normal(),
                ),
        );
    }
    for child in &g.children {
        body = body.child(
            group_preview(child, p, tags)
                .pl_2()
                .border_l_2()
                .border_color(rgb(p.line)),
        );
    }
    body
}

impl Library {
    pub(super) fn clear_drawer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.drawer.tag_editor = None;
        self.collection.root = Default::default();
        self.collection.path.clear();
        self.drawer.limits.clear();
        self.drawer.restore_percent(&self.collection, w, cx);
        self.drawer.find.update(cx, |v, cx| v.set_value("", w, cx));
        self.drawer.invalidate();
    }

    // Only unpack the exact shape the drawer writes. A scoped source list
    // stays intact and is ANDed with the edited field groups on save.
    pub(super) fn edit_filters(
        &mut self,
        id: i64,
        mut source: Query,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let root = if let Some(root) = collection::FilterGroup::unpack(&source) {
            source = Query::default();
            root
        } else if !source.any
            && !source.negate
            && let Some(root) = source
                .groups
                .last()
                .and_then(collection::FilterGroup::unpack)
        {
            source.groups.pop();
            root
        } else {
            anyhow::bail!("This list contains unsupported rules. Its rules are unchanged.")
        };
        self.clear_drawer(w, cx);
        self.drawer.expanded = root.filters.keys().copied().collect();
        self.drawer.tags_tab = root.filters.len() == 1
            && root.filters.contains_key(&TAG_FACET)
            && root.children.is_empty();
        self.drawer.advanced =
            root.any || root.negate || !root.children.is_empty() || !root.excluded.is_empty();
        self.collection.root = root;
        self.drawer.restore_percent(&self.collection, w, cx);
        self.drawer.open = true;
        self.drawer.editing = Some((id, source));
        self.ui.info = false;
        self.detail = false;
        self.smart.editor = None;
        Ok(())
    }
    fn saved_filters(&self, cx: &App) -> Query {
        let filters = self.collection.filter_query();
        if let Some((_, source)) = &self.drawer.editing {
            if source.groups.is_empty() && source.rules.is_empty() {
                return filters;
            }
            let mut q = source.clone();
            q.groups.push(filters);
            return q;
        }
        let mut q = Query::default();
        if let Some(source) = self.smart.queries.get(&self.scope) {
            q.groups.push(source.clone());
        } else if self.scope == "Search Results" {
            let value = self.search.read(cx).value().trim().to_owned();
            q.rules.push(if let Some(category) = self.match_group {
                Rule {
                    field: "Search category".into(),
                    op: category.label().into(),
                    value,
                }
            } else {
                Rule::new("Search", &value)
            });
        } else if self.scope != "All Comics" {
            q.rules.push(Rule {
                field: "Library scope".into(),
                op: "Is".into(),
                value: self.scope.clone(),
            });
        } else {
            return filters;
        }
        q.groups.push(filters);
        q
    }
    pub(super) fn drawer_action(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let (action, arg) = k.split_once(':').unwrap_or((k, ""));
        if action.starts_with("fd-tag-") {
            return self.tag_action(action, arg, w, cx);
        }
        if action == "fd-discard" {
            self.drawer.editing = None;
            self.drawer.open = false;
            self.clear_drawer(w, cx);
            return Ok(());
        }
        let original = self
            .drawer
            .editing
            .as_ref()
            .and_then(|_| self.active())
            .map(|l| text(l, "name").to_owned())
            .unwrap_or_default();
        let d = &mut self.drawer;
        match action {
            "fd-toggle" => {
                d.open = !d.open;
                self.sort_open = false;
            }
            "fd-tags" => {
                d.tags_tab = true;
                d.limits.clear();
                d.find.update(cx, |v, cx| v.set_value("", w, cx));
                w.focus(&self.grid_focus, cx);
            }
            "fd-close" => {
                d.open = false;
                w.focus(&self.grid_focus, cx);
            }
            "fd-add" | "fd-enter" | "fd-up" | "fd-root" | "fd-remove" | "fd-invert"
            | "fd-quick" | "fd-advanced" => {
                let c = &mut self.collection;
                match action {
                    "fd-add" => {
                        anyhow::ensure!(c.path.len() < 7, "Maximum group depth reached");
                        let i = c.active_group().children.len();
                        c.active_group_mut().children.push(Default::default());
                        c.path.push(i);
                    }
                    "fd-enter" => {
                        let i = arg.parse::<usize>()?;
                        anyhow::ensure!(
                            i < c.active_group().children.len(),
                            "Group no longer exists"
                        );
                        c.path.push(i);
                    }
                    "fd-up" => {
                        c.path.pop();
                    }
                    "fd-root" => c.path.clear(),
                    "fd-remove" => {
                        let i = arg.parse::<usize>()?;
                        if i < c.active_group().children.len() {
                            c.active_group_mut().children.remove(i);
                        }
                    }
                    "fd-invert" => c.active_group_mut().negate = !c.active_group().negate,
                    "fd-quick" => c.path.clear(),
                    _ => {}
                }
                d.open = true;
                d.tags_tab = false;
                d.advanced = action != "fd-quick";
                d.expanded = c.active_group().filters.keys().copied().collect();
                d.expanded.extend([0, 6]);
                d.limits.clear();
                d.find.update(cx, |v, cx| v.set_value("", w, cx));
                d.restore_percent(c, w, cx);
                d.selection_changed();
                w.focus(&self.grid_focus, cx);
            }
            "fd-all" | "fd-any" => {
                self.collection.active_group_mut().any = action == "fd-any";
                d.selection_changed();
            }
            "fd-expand" => {
                let i = arg.parse()?;
                if !d.expanded.remove(&i) {
                    d.expanded.insert(i);
                }
            }
            "fd-more" => *d.limits.entry(arg.parse()?).or_insert(40) += 40,
            "fd-exclude" => {
                let i = arg.parse()?;
                if !self.collection.active_group_mut().excluded.remove(&i) {
                    self.collection.active_group_mut().excluded.insert(i);
                }
                d.selection_changed();
            }
            "fd-comparison" => d.comparison = arg.parse()?,
            "fd-under-ten" | "fd-at-least-95" | "fd-apply-percent" => {
                let ops = operators(READ_PERCENTAGE);
                let (op, n) = match action {
                    "fd-under-ten" => ("Less Than", 10),
                    "fd-at-least-95" => ("At Least", 95),
                    _ => {
                        let Some(n) = threshold(&d.percent.read(cx).value()) else {
                            d.invalid_percent = true;
                            return Ok(());
                        };
                        (ops[d.comparison], n)
                    }
                };
                self.collection
                    .active_group_mut()
                    .filters
                    .insert(PERCENT_FACET, [format!("{op} {n}%")].into());
                d.restore_percent(&self.collection, w, cx);
                d.selection_changed();
                w.focus(&self.grid_focus, cx);
            }
            "fd-pick" => {
                let (i, value) = arg.split_once(':').unwrap();
                let i = i.parse()?;
                self.collection.toggle_filter(i, value);
                d.expanded.insert(i);
                d.selection_changed();
            }
            "fd-clear" => self.clear_drawer(w, cx),
            "fd-save" => {
                d.error.clear();
                d.saving = true;
                d.name.update(cx, |v, cx| {
                    v.set_value(original, w, cx);
                    v.focus(w, cx);
                });
            }
            "fd-cancel" => {
                d.saving = false;
                w.focus(&self.grid_focus, cx);
            }
            "fd-confirm" => {
                let name = self.drawer.name.read(cx).value().trim().to_string();
                let q = self.saved_filters(cx);
                let id = match self.db.save_rules(
                    self.drawer.editing.as_ref().map(|(id, _)| *id),
                    &name,
                    &q,
                ) {
                    Ok(id) => id,
                    Err(e) => {
                        self.drawer.error = if e.to_string().contains("UNIQUE") {
                            "That name is already in use.".into()
                        } else if !q.valid() {
                            "Too many conditions. Simplify the filters before saving.".into()
                        } else {
                            e.to_string()
                        };
                        return Ok(());
                    }
                };
                self.drawer.editing = None;
                self.drawer.saving = false;
                self.drawer.open = false;
                self.clear_drawer(w, cx);
                self.search.update(cx, |v, cx| v.set_value("", w, cx));
                self.scope = format!("list:{id}");
                self.tab = 0;
                self.selected = None;
                self.smart.clear();
                self.reload()?;
                self.status = "Smart List saved".into();
                w.focus(&self.grid_focus, cx);
            }
            _ => anyhow::bail!("Unknown filter action"),
        }
        Ok(())
    }

    pub(super) fn chips(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let mut bar = row().flex_wrap().flex_shrink_0().mb_2().gap_1();
        if self.drawer.editing.is_some() {
            bar = bar
                .child(title("Editing list", 13., p.accent))
                .child(self.button(
                    "fd-discard",
                    "fd-discard",
                    "Discard changes",
                    None,
                    false,
                    cx,
                ));
        }
        if !self.collection.root.children.is_empty() || self.collection.root.negate {
            return bar
                .child(
                    self.button(
                        "fd-summary-chip",
                        "fd-root",
                        self.collection.root.summary(&self.drawer.tags),
                        None,
                        false,
                        cx,
                    )
                    .bg(rgb(p.tint))
                    .text_color(rgb(p.accent))
                    .rounded_full()
                    .max_w_full()
                    .overflow_hidden()
                    .py_1(),
                )
                .child(self.button(
                    "fd-clear-chips",
                    "fd-clear",
                    "Clear filters",
                    None,
                    false,
                    cx,
                ));
        }
        if self.collection.root.any && self.collection.root.filters.len() > 1 {
            bar = bar.child(title("Match any", 13., p.accent));
        }
        for (&i, values) in &self.collection.root.filters {
            let prefix = if self.collection.root.excluded.contains(&i) {
                "Exclude "
            } else {
                ""
            };
            for (j, v) in values.iter().enumerate() {
                bar = bar.child(
                    self.button(
                        &format!("fd-chip-{i}-{j}"),
                        &format!("fd-pick:{i}:{v}"),
                        format!(
                            "{prefix}{} · {}  ×",
                            FACETS[i],
                            self.drawer.tags.display(i, v)
                        ),
                        None,
                        false,
                        cx,
                    )
                    .bg(rgb(p.tint))
                    .rounded_full()
                    .text_color(rgb(p.accent))
                    .py_1()
                    .text_size(rems(0.8))
                    .max_w_full()
                    .overflow_hidden(),
                );
            }
        }
        bar.child(self.button(
            "fd-clear-chips",
            "fd-clear",
            "Clear filters",
            None,
            false,
            cx,
        ))
    }

    fn facet_option(
        &self,
        i: usize,
        j: usize,
        v: &str,
        caption: String,
        num: usize,
        on: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let check = div()
            .size(px(16.))
            .rounded_sm()
            .flex_shrink_0()
            .border_1()
            .border_color(rgb(if on { p.accent } else { p.muted }))
            .when(on, |b| {
                b.bg(rgb(p.accent))
                    .text_color(rgb(0xffffff))
                    .child(Icon::new(IconName::Check))
            });

        self.button(
            &format!("fd-option-{i}-{j}"),
            &format!("fd-pick:{i}:{v}"),
            "",
            None,
            false,
            cx,
        )
        .px_1()
        .py_1()
        .child(check)
        .child(
            label(caption, 14., if on { p.accent } else { p.ink })
                .flex_1()
                .min_w_0()
                .truncate()
                .when(on, |b| b.font_weight(FontWeight::SEMIBOLD)),
        )
        .child(label(num.to_string(), 13., p.muted))
        .into_any_element()
    }

    fn virtual_tag_cards(&self, find: &str, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let current = self.collection.active_group();
        let selected = current.filters.get(&TAG_FACET);
        let tags = &self.drawer.tags;
        let mut panel = col().flex_shrink_0().px_3().pb_3().gap_3();
        let mut actions = row().justify_between().child(self.button(
            "fd-tag-new",
            "fd-tag-new",
            "+ New tag",
            None,
            true,
            cx,
        ));
        if selected.is_some() {
            let key = format!("fd-exclude:{TAG_FACET}");
            let excluded = current.excluded.contains(&TAG_FACET);
            actions = actions.child(self.button(
                &key,
                &key,
                if excluded {
                    "Excluded"
                } else {
                    "Exclude selected"
                },
                None,
                excluded,
                cx,
            ));
        }
        panel = panel.child(actions);
        if !self.collection.path.is_empty() {
            let path = self
                .collection
                .path
                .iter()
                .map(|n| (n + 1).to_string())
                .collect::<Vec<_>>()
                .join(".");
            panel = panel.child(label(format!("Editing group {path}"), 13., p.accent));
        }
        if tags.defs.is_empty() {
            return panel.child(
                label(
                    "Create a tag from comic metadata, then filter by its values.",
                    14.,
                    p.muted,
                )
                .whitespace_normal(),
            );
        }
        let options = &self.drawer.counts[&TAG_FACET];
        let limit = self.drawer.limits.get(&TAG_FACET).copied().unwrap_or(40);
        let mut j = 0;
        let mut shown = 0;
        for (&id, t) in &tags.defs {
            let prefix = format!("{id}:");
            let matching = find.is_empty()
                || t.name.to_lowercase().contains(find)
                || t.format.to_lowercase().contains(find);
            let mut values = col().pt_1().border_t_1().border_color(rgb(p.line));
            let mut count = 0;
            let mut more = false;
            for (v, &num) in options.range(prefix.clone()..) {
                let Some(caption) = v.strip_prefix(&prefix) else {
                    break;
                };
                let on = selected.is_some_and(|vs| vs.contains(v));
                if !on && !matching && !caption.to_lowercase().contains(find) {
                    continue;
                }
                if !on && count >= limit {
                    more = true;
                    if selected.is_none() {
                        break;
                    }
                    continue;
                }
                values = values.child(self.facet_option(
                    TAG_FACET,
                    j,
                    v,
                    caption.to_owned(),
                    num,
                    on,
                    cx,
                ));
                j += 1;
                count += 1;
            }
            if !matching && count == 0 {
                continue;
            }
            shown += 1;
            let edit = format!("fd-tag-edit:{id}");
            let toggle = format!("fd-tag-toggle:{id}");
            let deps = tags
                .dependencies(id)
                .map(|n| tags.defs[&n].name.clone())
                .collect::<Vec<_>>()
                .join(", ");
            let mut card = col()
                .border_1()
                .border_color(rgb(p.line))
                .rounded_lg()
                .bg(rgb(p.bg))
                .p_3()
                .gap_2()
                .flex_shrink_0()
                .child(
                    row()
                        .justify_between()
                        .child(
                            title(t.name.clone(), 16., p.ink)
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal(),
                        )
                        .child(title(format!("#{id}"), 13., p.muted)),
                )
                .child(label(t.format.clone(), 13., p.muted).whitespace_normal())
                .when(!deps.is_empty(), |b| {
                    b.child(label(format!("Uses {deps}"), 13., p.muted).whitespace_normal())
                })
                .child(
                    row()
                        .justify_between()
                        .child(
                            self.button(&edit, &edit, "Edit", None, false, cx)
                                .bg(rgb(p.tint))
                                .text_color(rgb(p.accent))
                                .py_1(),
                        )
                        .child(
                            self.button(
                                &toggle,
                                &toggle,
                                if t.enabled { "Disable" } else { "Enable" },
                                None,
                                false,
                                cx,
                            )
                            .text_color(rgb(p.muted))
                            .py_1(),
                        ),
                );
            if !t.enabled {
                card = card.child(title("Disabled", 13., p.muted));
            }
            if count > 0 {
                card = card.child(values);
            } else if t.enabled {
                card = card.child(label("No matching values", 13., p.muted));
            }
            if more {
                card = card.child(self.button(
                    &format!("vt-more-{id}"),
                    &format!("fd-more:{TAG_FACET}"),
                    "Show more",
                    None,
                    false,
                    cx,
                ));
            }
            panel = panel.child(card);
        }
        if shown == 0 {
            panel = panel.child(label("No matching tags or values", 14., p.muted));
        }
        panel
    }

    pub(super) fn drawer_panel(&mut self, count: usize, width: f32, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let tags_tab = self.drawer.tags_tab;
        let advanced = self.drawer.advanced && !tags_tab;
        let mode = if self.collection.root.any {
            "Any groups"
        } else {
            "All groups"
        };
        if self.drawer.tag_editor.is_some() {
            return col()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .bg(rgb(p.panel))
                .border_l_1()
                .border_color(rgb(p.line))
                .child(
                    row()
                        .p_3()
                        .justify_between()
                        .child(title("Virtual Tags", 19., p.ink))
                        .child(self.button(
                            "fd-tag-back",
                            "fd-tag-cancel",
                            "‹ Filters",
                            None,
                            false,
                            cx,
                        )),
                )
                .child(
                    col()
                        .id("tag-form")
                        .px_3()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(self.tag_controls(cx)),
                );
        }
        let mut panel = col()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(p.panel))
            .border_l_1()
            .border_color(rgb(p.line))
            .child(
                col()
                    .p_3()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        row()
                            .child(title("Filters", 19., p.ink))
                            .child(div().flex_1())
                            .child(
                                self.button("fd-clear", "fd-clear", "Clear all", None, false, cx)
                                    .text_color(rgb(p.accent))
                                    .px_1(),
                            )
                            .child(
                                self.button(
                                    "fd-close",
                                    "fd-close",
                                    "",
                                    Some(IconName::X),
                                    false,
                                    cx,
                                )
                                .px_1(),
                            ),
                    )
                    .child(
                        [
                            ("fd-quick", "Quick filters", !advanced && !tags_tab),
                            ("fd-advanced", "Advanced rules", advanced),
                            ("fd-tags", "Virtual Tags", tags_tab),
                        ]
                        .into_iter()
                        .fold(
                            row().p_1().gap_0().rounded_md().bg(rgb(p.bg)),
                            |tabs, (id, name, on)| {
                                tabs.child(
                                    self.button(id, id, name, None, on, cx)
                                        .flex_1()
                                        .justify_center()
                                        .px_1()
                                        .text_size(rems(0.84))
                                        .when(on, |b| b.bg(rgb(p.panel)).shadow_sm()),
                                )
                            },
                        ),
                    )
                    .child(Input::new(&self.drawer.find).id("fd-find").cleanable(true)),
            );
        let mut fields = col()
            .id(if tags_tab { "vt-fields" } else { "fd-fields" })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let current = self.collection.active_group();
        if advanced {
            let mut controls = col().px_3().pb_3().gap_2().flex_shrink_0();
            if !self.collection.path.is_empty() {
                let path = self
                    .collection
                    .path
                    .iter()
                    .map(|i| (i + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(".");
                controls = controls.child(
                    row()
                        .justify_between()
                        .child(self.button("fd-up", "fd-up", "‹ Parent", None, false, cx))
                        .child(title(format!("Group {path}"), 14., p.ink))
                        .child(
                            self.button(
                                "fd-invert",
                                "fd-invert",
                                if current.negate {
                                    "Excluded"
                                } else {
                                    "Exclude"
                                },
                                None,
                                current.negate,
                                cx,
                            )
                            .px_2(),
                        ),
                );
            }
            controls = controls.child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(title("Match", 14., p.ink))
                    .child(self.button("fd-all", "fd-all", "All groups", None, !current.any, cx))
                    .child(self.button("fd-any", "fd-any", "Any groups", None, current.any, cx)),
            );
            for (i, child) in current.children.iter().enumerate() {
                let enter = format!("fd-enter:{i}");
                let remove = format!("fd-remove:{i}");
                controls = controls.child(
                    col()
                        .px_3()
                        .py_2()
                        .gap_1()
                        .border_1()
                        .border_color(rgb(p.line))
                        .rounded_lg()
                        .bg(rgb(p.bg))
                        .child(
                            row()
                                .justify_between()
                                .child(
                                    self.button(
                                        &enter,
                                        &enter,
                                        format!("Edit group {} ›", i + 1),
                                        None,
                                        false,
                                        cx,
                                    )
                                    .px_1()
                                    .py_1()
                                    .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    self.button(&remove, &remove, "Remove", None, false, cx)
                                        .px_1()
                                        .py_1()
                                        .text_size(rems(0.8))
                                        .text_color(rgb(p.muted)),
                                ),
                        )
                        .child(group_preview(child, &p, &self.drawer.tags)),
                );
            }
            if self.collection.path.len() < 7 {
                controls = controls.child(row().child(self.button(
                    "fd-add",
                    "fd-add",
                    "+ Add group",
                    None,
                    false,
                    cx,
                )));
            }
            fields = fields.child(controls.child(label(
                if self.collection.root.children.is_empty() {
                    "Any selected value matches within a field. Exclude reverses the whole group."
                } else {
                    "Field counts are local to this group. Results include all groups."
                },
                13.,
                p.muted,
            )));
        } else if !tags_tab && !self.collection.root.children.is_empty() {
            fields = fields.child(self.button(
                "fd-view-groups",
                "fd-root",
                "Edit nested groups ›",
                None,
                false,
                cx,
            ));
        }
        let find = self.drawer.find.read(cx).value().trim().to_lowercase();
        if tags_tab {
            self.drawer
                .index
                .prepare(&self.books, &self.drawer.base, std::iter::once(TAG_FACET));
            self.drawer.prepare_options(&self.collection, TAG_FACET);
            fields = fields.child(self.virtual_tag_cards(&find, cx));
        } else {
            self.drawer.index.prepare(
                &self.books,
                &self.drawer.base,
                (0..FACETS.len()).filter(|i| !find.is_empty() || self.drawer.expanded.contains(i)),
            );
            let mut shown = 0;
            for i in [6, PERCENT_FACET, 0, 1, 2, 7, 3, 4, 5, 9, TAG_FACET] {
                if i == TAG_FACET && find.is_empty() && !current.filters.contains_key(&i) {
                    continue;
                }
                let field = FACETS[i];
                let selected = self.collection.active_group().filters.get(&i);
                let n = selected.map_or(0, BTreeSet::len);
                let neg = self.collection.active_group().excluded.contains(&i);
                let open = self.drawer.expanded.contains(&i) || !find.is_empty();
                let mut group = col()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .px_3()
                    .py_1()
                    .flex_shrink_0();
                let suffix = if n == 0 {
                    String::new()
                } else {
                    format!(" · {n}")
                };
                let key = format!("fd-expand:{i}");
                group = group.child(
                    self.button(
                        &key,
                        &key,
                        format!("{field}{suffix}{}", if neg { " (excluded)" } else { "" }),
                        Some(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        }),
                        false,
                        cx,
                    )
                    .px_1()
                    .font_weight(FontWeight::SEMIBOLD),
                );
                if open {
                    let limit = self.drawer.limits.get(&i).copied().unwrap_or(40);
                    let by_field = field.to_lowercase().contains(&find);
                    self.drawer.prepare_options(&self.collection, i);
                    let options = &self.drawer.counts[&i];
                    // Bound the number of mounted controls even with thousands of series.
                    let mut choices = Vec::new();
                    let mut more = false;
                    for (value, &num) in options {
                        let checked = selected.is_some_and(|vs| vs.contains(value));
                        if !checked
                            && !by_field
                            && !self
                                .drawer
                                .tags
                                .display(i, value)
                                .to_lowercase()
                                .contains(&find)
                        {
                            continue;
                        }
                        if choices.len() >= limit && !checked {
                            more = true;
                            if n == 0 {
                                break;
                            }
                            continue;
                        }
                        choices.push((value.clone(), num));
                    }
                    if choices.is_empty() && !by_field && n == 0 {
                        continue;
                    }
                    if i == 6 {
                        choices.sort_by_key(|(v, _)| match v.as_str() {
                            "Not started" => 0,
                            "In progress" => 1,
                            _ => 2,
                        });
                    }
                    if advanced && n > 0 {
                        let key = format!("fd-exclude:{i}");
                        group = group.child(
                            row().mb_1().child(
                                self.button(
                                    &key,
                                    &key,
                                    if neg {
                                        "− Exclude group"
                                    } else {
                                        "+ Include group"
                                    },
                                    None,
                                    false,
                                    cx,
                                )
                                .bg(rgb(p.tint))
                                .text_color(rgb(p.accent))
                                .py_1(),
                            ),
                        );
                    }
                    if i == PERCENT_FACET {
                        let mut comparisons = row().flex_wrap().gap_1();
                        for (idx, &op) in operators(field).iter().enumerate() {
                            let id = format!("fd-comparison:{idx}");
                            comparisons = comparisons.child(
                                self.button(&id, &id, op, None, idx == self.drawer.comparison, cx)
                                    .px_2()
                                    .py_1(),
                            );
                        }
                        group = group.child(
                            col()
                                .gap_2()
                                .pb_2()
                                .child(
                                    row()
                                        .flex_wrap()
                                        .gap_1()
                                        .child(
                                            self.button(
                                                "fd-under-ten",
                                                "fd-under-ten",
                                                "Under 10%",
                                                None,
                                                false,
                                                cx,
                                            )
                                            .px_2(),
                                        )
                                        .child(
                                            self.button(
                                                "fd-at-least-95",
                                                "fd-at-least-95",
                                                "At least 95%",
                                                None,
                                                false,
                                                cx,
                                            )
                                            .px_2(),
                                        ),
                                )
                                .child(comparisons)
                                .child(
                                    row()
                                        .child(div().w(px(74.)).child(
                                            Input::new(&self.drawer.percent).id("fd-percent"),
                                        ))
                                        .child(label("%", 14., p.muted))
                                        .child(self.button(
                                            "fd-apply-percent",
                                            "fd-apply-percent",
                                            "Apply",
                                            None,
                                            true,
                                            cx,
                                        )),
                                )
                                .when(self.drawer.invalid_percent, |c| {
                                    c.child(label(
                                        "Enter a whole number from 0 to 100.",
                                        13.,
                                        p.accent,
                                    ))
                                }),
                        );
                        shown += 1;
                        fields = fields.child(group);
                        continue;
                    }

                    if choices.is_empty() && i != TAG_FACET {
                        group = group.child(
                            label(
                                if field == "Custom Fields" {
                                    "Add a field in Issue Details → Edit Metadata."
                                } else {
                                    "No values"
                                },
                                13.,
                                p.muted,
                            )
                            .p_2()
                            .whitespace_normal(),
                        );
                    }
                    for (j, (v, num)) in choices.into_iter().enumerate() {
                        let on = selected.is_some_and(|vs| vs.contains(&v));
                        group = group.child(self.facet_option(
                            i,
                            j,
                            &v,
                            self.drawer.tags.display(i, &v),
                            num,
                            on,
                            cx,
                        ));
                    }
                    if more {
                        let key = format!("fd-more:{i}");
                        group = group.child(self.button(&key, &key, "Show more", None, false, cx));
                    }
                }
                shown += 1;
                fields = fields.child(group);
            }
            if shown == 0 {
                fields = fields.child(label("No matching fields or values", 14., p.muted).p_3());
            }
        }
        panel = panel.child(fields);
        panel.child(
            col()
                .p_3()
                .gap_2()
                .border_t_1()
                .border_color(rgb(p.line))
                .flex_shrink_0()
                .child(label(format!("{count} matching · {mode}"), 13., p.muted))
                .when(
                    !self.collection.root.children.is_empty() && !self.collection.root.complete(),
                    |f| f.child(label("Fill or remove empty groups to save.", 13., p.accent)),
                )
                .when(self.collection.root.complete(), |footer| {
                    footer.child(row().justify_end().child(self.button(
                        "fd-save",
                        "fd-save",
                        if self.drawer.editing.is_some() {
                            "Save changes"
                        } else {
                            "Save as Smart List"
                        },
                        None,
                        true,
                        cx,
                    )))
                }),
        )
    }

    pub(super) fn save_dialog(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let mut details = col()
            .id("fd-summary")
            .max_h(px(172.))
            .overflow_y_scroll()
            .gap_1();
        let scope = self.active().map(list_caption).unwrap_or(&self.scope);
        details = details
            .child(label(scope.to_owned(), 14., p.ink))
            .child(label(
                format!(
                    "{} matching · {} groups",
                    self.smart.order.len(),
                    if self.collection.root.any {
                        "Any"
                    } else {
                        "All"
                    }
                ),
                13.,
                p.muted,
            ));
        details = details
            .child(group_preview(&self.collection.root, &p, &self.drawer.tags).flex_shrink_0());
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000055))
            .flex()
            .items_center()
            .justify_center()
            .child(
                col()
                    .p_5()
                    .gap_3()
                    .rounded_lg()
                    .shadow_lg()
                    .bg(rgb(p.panel))
                    .w(px(360.))
                    .child(title(
                        if self.drawer.editing.is_some() {
                            "Edit Smart List"
                        } else {
                            "Save as Smart List"
                        },
                        20.,
                        p.ink,
                    ))
                    .child(Input::new(&self.drawer.name).id("fd-name"))
                    .child(details)
                    .when(!self.drawer.error.is_empty(), |d| {
                        d.child(label(self.drawer.error.clone(), 13., p.accent))
                    })
                    .child(
                        row()
                            .justify_end()
                            .child(self.button("fd-cancel", "fd-cancel", "Cancel", None, false, cx))
                            .child(self.button("fd-confirm", "fd-confirm", "Save", None, true, cx)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Library, Query, Store};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AppContext, TestAppContext, px, size};
    #[test]
    fn indexed_results_and_counts_match_saved_queries() {
        use serde_json::json;
        let books = [
            json!({"pub":"A","writer":"Ann; Jo, Ann","inker":"Ann","year":2025,"progress":1}),
            json!({"pub":"B","writer":"Ann Lee","year":"2025","read":true}),
            json!({"pub":"C","editor":"Ann","year":"2024"}),
            json!({}),
        ];
        let base = [2, 0, 3, 1];
        let mut index = super::FacetIndex::default();
        index.prepare(&books, &base, 0..super::FACETS.len());
        assert_eq!(index.fields[&3]["Ann"], [0, 1]);
        let mut c = crate::collection::Collection::default();
        for (i, value) in [
            (0, "A"),
            (0, "B"),
            (2, "2025"),
            (3, "Ann"),
            (6, "Finished"),
            (7, "Missing"),
            (8, "Less Than 10%"),
        ] {
            c.toggle_filter(i, value);
        }
        for any in [true, false] {
            c.root.any = any;
            for exclusions in 0..64 {
                c.root.excluded = [0, 2, 3, 6, 7, 8]
                    .into_iter()
                    .enumerate()
                    .filter_map(|(bit, i)| (exclusions & (1 << bit) != 0).then_some(i))
                    .collect();
                let q = c.filter_query();
                index.evaluate(&q, base.len());
                for skip in 0..=super::FACETS.len() {
                    let mut reference = q.clone();
                    if skip < super::FACETS.len() {
                        reference
                            .groups
                            .retain(|g| g.rules[0].field != super::FACETS[skip]);
                    }
                    for (pos, &id) in base.iter().enumerate() {
                        assert_eq!(
                            index.matches(pos, 1 << skip),
                            reference.test(&books[id]),
                            "any={any} exclusions={exclusions} skip={skip} id={id}"
                        );
                    }
                }
            }
        }
    }
    // Run only beside a disposable copy of the indexed scale071.py catalogue.
    #[gpui_kit::test]
    fn drawer_scale(cx: &mut TestAppContext) {
        if std::env::var("REFORGED_SCALE_TEST").as_deref() != Ok("65000") {
            return;
        }
        assert!(
            std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .starts_with(std::env::temp_dir())
        );
        let total = match std::env::var("REFORGED_DRAWER_SIZE").as_deref() {
            Ok("10000") => 10000,
            _ => 65000,
        };
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1600.), px(1020.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::open().unwrap(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            v.update(cx, |s, cx| {
                s.setup.page = 0;
                s.act("All Comics", w, cx).unwrap();
                assert_eq!(s.books.len(), 65000);
                s.drawer.tags = super::Tags::default()
                    .with_tag(reforged::virtual_tags::Tag {
                        id: 1,
                        name: "Imprint".into(),
                        format: "{Publisher}".into(),
                        enabled: true,
                    })
                    .unwrap();
                s.books.truncate(total);
                for (i, b) in s.books.iter_mut().enumerate() {
                    let n = i / 100;
                    b["pub"] = format!("Press {}", n % 10).into();
                    s.drawer.tags.apply(b);
                    b["writer"] = format!("Writer {}, Maya Chen; Lee Park", n % 37).into();
                    b["read"] = (i % 4 == 0).into();
                    b["progress"] = ((i % 4 == 1) as u64).into();
                }
                s.drawer.invalidate();
                cx.notify();
            });
            w.render_frame(cx);
            let mut step = |key: &str, expected: usize| {
                let start = std::time::Instant::now();
                v.update(cx, |s, cx| {
                    s.act(key, w, cx).unwrap();
                    cx.notify();
                });
                w.render_frame(cx);
                let ms = start.elapsed().as_secs_f64() * 1000.;
                let s = v.read(cx);
                assert_eq!(s.smart.order.len(), expected, "{key}");
                eprintln!("drawer {key} {expected} {ms:.1} ms");
            };
            step("fd-toggle", total);
            step("fd-pick:10:1:Press 2", total / 10);
            step("fd-pick:10:1:Press 2", total);
            step("fd-pick:0:Press 0", total / 10);
            step("fd-pick:0:Press 1", total / 5);
            step("fd-pick:6:Not started", total / 10);
            step("fd-advanced", total / 10);
            step("fd-exclude:0", total * 2 / 5);
            step("fd-any", total * 9 / 10);
            step("fd-all", total * 2 / 5);
            step("fd-expand:3", total * 2 / 5);
            step("fd-pick:3:Maya Chen", total * 2 / 5);
            step("fd-add", total * 2 / 5);
            step("fd-pick:0:Press 2", total / 20);
            step("fd-add", total / 20);
            step("fd-pick:0:Press 3", 0);
            step("fd-up", 0);
            step("fd-any", total / 10);
            step("fd-up", total / 10);
            step("fd-remove:0", total * 2 / 5);
            step("fd-close", total * 2 / 5);
            let s = v.read(cx);
            let ids: Vec<_> = (0..total)
                .filter(|i| i / 100 % 10 >= 2 && i % 4 >= 2)
                .collect();
            assert_eq!(s.smart.order, ids);
            let q = s.saved_filters(cx);
            let stored = serde_json::to_string(&q).unwrap();
            let restored = Query::from_list(&serde_json::json!({"definition":stored})).unwrap();
            assert_eq!(
                s.books
                    .iter()
                    .enumerate()
                    .filter_map(|(i, b)| restored.test(b).then_some(i))
                    .collect::<Vec<_>>(),
                ids
            );
            v.update(cx, |s, cx| {
                s.act("fd-toggle", w, cx).unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            let start = std::time::Instant::now();
            v.read(cx)
                .drawer
                .find
                .clone()
                .update(cx, |e, cx| e.set_value("Maya", w, cx));
            w.render_frame(cx);
            eprintln!(
                "drawer find Maya {:.1} ms",
                start.elapsed().as_secs_f64() * 1000.
            );
            assert_eq!(v.read(cx).drawer.counts[&7]["Maya Chen"], total * 2 / 5);
            let mut frames = Vec::new();
            for _ in 0..20 {
                let start = std::time::Instant::now();
                v.update(cx, |_, cx| cx.notify());
                w.render_frame(cx);
                frames.push(start.elapsed().as_micros());
            }
            frames.sort();
            eprintln!(
                "drawer warm frames median {} p95 {} us",
                frames[9], frames[18]
            );
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn nested_save_edit(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1420.), px(980.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick", cx);
            w.click("All Comics", cx);
            w.click("fd-toggle", cx);
            w.click("fd-advanced", cx);
            w.click("fd-any", cx);
            w.click("fd-add", cx);
            w.click("fd-option-0-0", cx);
            w.click("fd-option-6-0", cx);
            w.click("fd-up", cx);
            w.click("fd-add", cx);
            w.click("fd-expand:8", cx);
            w.click("fd-at-least-95", cx);
            w.click("fd-up", cx);
            w.click("fd-close", cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).smart.order.len(), 1);
            w.click("fd-summary-chip", cx);
            w.click("fd-save", cx);
            v.update(cx, |s, cx| {
                s.drawer
                    .name
                    .update(cx, |e, cx| e.set_value("Nested", w, cx))
            });
            w.click("fd-confirm", cx);
            w.render_frame(cx);
            let scope = v.read(cx).scope.clone();
            assert!(scope.starts_with("list:"));
            v.update(cx, |s, cx| s.act("sl-edit", w, cx).unwrap());
            w.render_frame(cx);
            assert_eq!(v.read(cx).collection.root.children.len(), 2);
            w.click("fd-enter:0", cx);
            w.click("fd-invert", cx);
            w.render_frame(cx);
            assert!(v.read(cx).smart.order.is_empty());
            w.click("fd-up", cx);
            w.click("fd-remove:1", cx);
            w.click("fd-save", cx);
            w.click("fd-confirm", cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).scope, scope);
            assert!(v.read(cx).smart.order.is_empty());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn virtual_tag_walkthrough(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1420.), px(980.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick", cx);
            w.click("All Comics", cx);
            w.click("fd-toggle", cx);
            w.click("fd-tags", cx);
            w.click("fd-tag-new", cx);
            let name = v.read(cx).drawer.tag_editor.as_ref().unwrap().name.clone();
            name.update(cx, |e, cx| e.set_value("Edition", w, cx));
            w.click("fd-tag-save", cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).books[0]["virtual_tags"]["1"], "Example · 2025");
            w.click("fd-tag-edit:1", cx);
            w.click("fd-tag-cancel", cx);
            let search = v.read(cx).drawer.find.clone();
            search.update(cx, |e, cx| e.set_value("Edition", w, cx));
            w.render_frame(cx);
            w.click("fd-option-10-0", cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).smart.order.len(), 1);
            w.click("fd-advanced", cx);
            w.click("fd-tags", cx);
            w.render_frame(cx);
            assert!(v.read(cx).collection.root.filters[&10].contains("1:Example · 2025"));
            w.click("fd-save", cx);
            v.update(cx, |s, cx| {
                s.drawer
                    .name
                    .update(cx, |e, cx| e.set_value("Edition list", w, cx))
            });
            w.click("fd-confirm", cx);
            w.render_frame(cx);
            assert!(v.read(cx).scope.starts_with("list:"));
            assert_eq!(v.read(cx).smart.order.len(), 1);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn read_percentage_walkthrough(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1420.), px(980.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick", cx);
            w.click("Unread", cx);
            w.click("fd-toggle", cx);
            w.click("fd-expand:8", cx);
            w.click("fd-under-ten", cx);
            assert_eq!(v.read(cx).smart.order.len(), 1);
            w.click("fd-at-least-95", cx);
            assert!(v.read(cx).smart.order.is_empty());
            w.click("fd-comparison:2", cx);
            for value in ["101", "0"] {
                v.update(cx, |s, cx| {
                    s.drawer
                        .percent
                        .update(cx, |e, cx| e.set_value(value, w, cx))
                });
                w.click("fd-apply-percent", cx);
                assert_eq!(v.read(cx).drawer.invalid_percent, value == "101");
                assert_eq!(v.read(cx).smart.order.is_empty(), value == "101");
            }
            w.click("fd-save", cx);
            v.update(cx, |s, cx| {
                s.drawer
                    .name
                    .update(cx, |e, cx| e.set_value("Zero progress", w, cx))
            });
            w.click("fd-confirm", cx);
            w.render_frame(cx);
            assert!(!v.read(cx).drawer.open);
            v.update(cx, |s, cx| s.act("sl-edit", w, cx).unwrap());
            w.render_frame(cx);
            let s = v.read(cx);
            assert!(s.drawer.editing.is_some());
            assert_eq!(s.drawer.comparison, 2);
            assert_eq!(s.drawer.percent.read(cx).value().as_ref(), "0");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn native_filter_save(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1420.), px(980.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick", cx);
            w.click("Unread", cx);
            w.click("fd-toggle", cx);
            w.click("fd-option-0-0", cx);
            w.click("fd-advanced", cx);
            w.click("fd-exclude:0", cx);
            assert_eq!(v.read(cx).smart.order.len(), 0);
            w.click("fd-exclude:0", cx);
            w.click("fd-save", cx);
            w.click("fd-cancel", cx);
            assert!(v.read(cx).drawer.open && !v.read(cx).drawer.saving);
            w.click("fd-save", cx);
            w.click("fd-confirm", cx);
            assert!(!v.read(cx).drawer.error.is_empty());
            v.update(cx, |s, cx| {
                s.drawer
                    .name
                    .update(cx, |e, cx| e.set_value("My test", w, cx))
            });
            w.click("fd-confirm", cx);
            w.render_frame(cx);
            let s = v.read(cx);
            assert!(!s.drawer.open && !s.drawer.saving && s.scope.starts_with("list:"));
            assert_eq!(s.smart.order.len(), 1);
            let q = Query::from_list(s.active().unwrap()).unwrap();
            assert!(!q.test(&serde_json::json!({"pub":"Example","read":true})));
            assert!(q.test(&serde_json::json!({"pub":"Example","read":false})));
            let scope = s.scope.clone();
            v.update(cx, |s, cx| {
                s.act("sl-edit", w, cx).unwrap();
                cx.notify()
            });
            w.render_frame(cx);
            assert!(v.read(cx).drawer.editing.is_some());
            w.click("fd-advanced", cx);
            w.click("fd-exclude:0", cx);
            w.click("fd-save", cx);
            w.click("fd-confirm", cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).scope, scope);
            assert!(v.read(cx).smart.order.is_empty());
            assert!(!v.read(cx).drawer.open);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn approved_drawer_walkthrough(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        for width in [960., 1600.] {
            let mut view = None;
            let handle = cx.open_window(size(px(width), px(1020.)), |w, cx| {
                let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
                view = Some(v.clone());
                gpui_kit::base::Root::new(v, w, cx)
            });
            let v = view.unwrap();
            cx.update_window(handle.into(),|_,w,cx|{
                w.render_frame(cx);
                w.click("pref-quick",cx);
                w.click("All Comics",cx);
                v.update(cx,|s,cx|{
                    s.books=[0,1,2,0,0,2,1,0,0,2].into_iter().enumerate().map(|(i,state)|{
                        let series=["Absolute Batman","Absolute Flash","Absolute Green Lantern","3Keys","Alien"][i/2];
                        let publisher=if i<6{"DC Comics"}else if i<8{"Image"}else{"Marvel"};
                        serde_json::json!({"id":i+1,"series":series,"pub":publisher,"issue":1+i%2,"read":state==2,"progress":state})
                    }).collect();
                    s.smart.refresh_members(&s.books,&mut s.counts);
                    cx.notify();
                });
                w.render_frame(cx);
                w.click("fd-toggle",cx);
                w.click("fd-option-0-0",cx);
                w.click("fd-option-0-1",cx);
                w.render_frame(cx);
                assert_eq!(v.read(cx).smart.order.len(),8);
                w.click("fd-option-6-0",cx);
                w.render_frame(cx);
                assert_eq!(v.read(cx).smart.order.len(),4);
                assert_eq!(v.read(cx).drawer.counts[&0]["Marvel"],1);
                w.click("fd-advanced",cx);
                w.click("fd-any",cx);
                w.render_frame(cx);
                assert_eq!(v.read(cx).smart.order.len(),9);
                w.click("fd-all",cx);
                w.click("fd-exclude:0",cx);
                w.render_frame(cx);
                assert_eq!(v.read(cx).smart.order,vec![8]);
                w.click("fd-close",cx);
                w.click("bin",cx);
                w.render_frame(cx);
                assert!(v.read(cx).collection.root.filters.is_empty());
                crate::navigation::side_button(false,w,cx);
                w.render_frame(cx);
                assert_eq!(v.read(cx).scope,"All Comics");
                assert_eq!(v.read(cx).smart.order,vec![8]);
                assert!(v.read(cx).collection.root.excluded.contains(&0));
                w.click("fd-clear-chips",cx);
                w.render_frame(cx);
                assert_eq!(v.read(cx).smart.order.len(),10);
            }).unwrap();
        }
    }
}
