#![windows_subsystem = "windows"]

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Theme, ThemeMode, TitleBar,
    input::{Input, InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
const SORTS: [&str; 4] = ["Library Order", "Series", "Year", "File Size"];
use reforged::{Store, matches};
use serde_json::Value;
use std::{borrow::Cow, sync::Arc};

mod activity;
mod chooser;
mod comic_actions;
mod instance;
mod interaction;
mod issue_view;
mod jobs;
mod lists;
mod reader;
mod recap;
mod recycle;
mod shortcuts;
use reforged::review_log::{Entry, Outcome};
mod setup;
mod vine_panel;
mod wizard;
mod workflow_panel;
use jobs::Job;
#[derive(Clone, Copy)]
struct Palette {
    bg: u32,
    panel: u32,
    rail: u32,
    ink: u32,
    muted: u32,
    accent: u32,
    tint: u32,
    line: u32,
}
mod appearance;
mod collection;
mod icons;
mod shelves;
fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn label(t: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(rems(size / 16.))
        .text_color(rgb(color))
        .child(t.into())
}
fn title(t: impl Into<SharedString>, size: f32, color: u32) -> Div {
    label(t, size, color).font_weight(FontWeight::SEMIBOLD)
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn issue(b: &Value) -> String {
    b["issue"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| b["issue"].to_string())
}
// Leave user-defined list names intact, including case.
fn list_caption(l: &Value) -> &str {
    match (l["id"].as_i64(), text(l, "term"), text(l, "name")) {
        (Some(1), "Absolute", "Absolute titles") => "Absolute Titles",
        (Some(2), "2024", "2024 titles") => "2024 Titles",
        (_, _, name) => name,
    }
}
fn name(b: &Value) -> String {
    format!("{} #{}", text(b, "series"), issue(b))
}
fn read_rows(store: &Store, key: &str) -> anyhow::Result<Vec<Value>> {
    Ok(serde_json::from_value(store.call(key, &[])?)?)
}
struct Library {
    db: Store,
    books: Vec<Value>,
    lists: Vec<Value>,
    smart: lists::Lists,
    grid_focus: FocusHandle,
    scrape_popup: bool,
    scrape_ids: Vec<i64>,
    reader: Option<Entity<reader::Reader>>,
    shortcuts: bool,
    collection: collection::Collection,
    basket: recycle::Basket,
    chooser: chooser::Chooser,
    bin: Vec<Value>,
    counts: std::collections::HashMap<String, usize>,
    images: Vec<Arc<Image>>,
    logos: [Arc<Image>; 2],
    search: Entity<InputState>,
    dark: bool,
    look: appearance::Appearance,
    tab: usize,
    scope: String,
    selected: Option<usize>,
    detail: bool,
    zoom: Entity<SliderState>,
    setup: setup::Setup,
    list_view: bool,
    sorting: usize,
    descending: bool,
    sort_open: bool,
    activity: bool,
    notice: Option<String>,
    history: Vec<activity::Entry>,
    running: Option<String>,
    preview: Option<Value>,
    meter: activity::Meter,
    show_usage: bool,
    history_details: bool,
    exporting: bool,
    organizing: bool,
    flow: workflow_panel::Workspace,
    patterns: [Entity<InputState>; 2],
    folder: String,
    transfer: Value,
    vine: Value,
    wizard: usize,
    reviewing: bool,
    pass: recap::ReviewPass,
    vine_open: bool,
    match_settings: bool,
    inspect_match: Option<usize>,
    matched_only: bool,
    scopes: Value,
    show_related: bool,
    clear_target: Option<i64>,
    art: std::collections::HashMap<String, Arc<Image>>,
    key_entry: Entity<InputState>,
    show_key: bool,
    demo: bool,
    apply_run: bool,
    vine_query: Entity<InputState>,
    candidate_page: usize,
    status: String,
    confirm: bool,
    ui: interaction::Interaction,
    undo: Option<String>,
}
impl Library {
    fn new(db: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search Library"));
        cx.subscribe(&search, |s, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                s.detail = false;
                s.confirm = false;

                let q = input.read(cx).value();
                s.status = if q.is_empty() {
                    "Ready".into()
                } else {
                    "Save this search as a Smart List".into()
                };
                cx.notify()
            }
        })
        .detach();
        let look = appearance::Appearance::new(&db, window, cx);
        let zoom = cx.new(|_| {
            SliderState::new()
                .min(116.)
                .max(284.)
                .step(4.)
                .default_value(look.cover as f32)
        });
        cx.subscribe(&zoom, |_, _, event, cx| {
            if matches!(event, SliderEvent::Change(_)) {
                cx.notify()
            }
        })
        .detach();
        let patterns = db
            .templates()
            .unwrap_or_else(|_| reforged::organize::DEFAULTS.map(String::from))
            .map(|v| {
                let input = cx.new(|cx| InputState::new(window, cx).default_value(v));
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
                    .detach();
                input
            });
        let mut s = Self {
            collection: Default::default(),
            setup: setup::Setup::new(&db, cx),
            look,
            organizing: false,
            flow: workflow_panel::Workspace::new(window, cx),
            patterns,
            db,
            books: vec![],
            lists: vec![],
            smart: Default::default(),
            reader: None,
            shortcuts: false,
            grid_focus: cx.focus_handle(),
            scrape_popup: false,
            scrape_ids: vec![],
            basket: Default::default(),
            chooser: Default::default(),
            bin: vec![],
            counts: Default::default(),
            search,
            images: vec![],
            logos: [
                include_bytes!("../assets/light.png").as_slice(),
                include_bytes!("../assets/dark.png").as_slice(),
            ]
            .map(|b| Arc::new(Image::from_bytes(ImageFormat::Png, b.to_vec()))),
            dark: false,
            tab: 0,
            scope: "All Comics".into(),
            selected: None,
            detail: false,
            zoom,
            list_view: false,
            sorting: 0,
            descending: false,
            sort_open: false,
            activity: false,
            notice: None,
            history: vec![],
            running: None,
            preview: None,
            meter: Default::default(),
            show_usage: false,
            history_details: false,
            exporting: false,
            folder: String::new(),
            transfer: Value::Null,
            vine: Value::Null,
            wizard: 0,
            reviewing: false,
            pass: Default::default(),
            art: Default::default(),
            vine_open: false,
            match_settings: false,
            inspect_match: None,
            matched_only: false,
            scopes: Value::Null,
            show_related: false,
            clear_target: None,
            show_key: false,
            key_entry: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder("Comic Vine API Key")
            }),
            demo: false,
            apply_run: false,
            candidate_page: 0,
            vine_query: cx
                .new(|cx| InputState::new(window, cx).placeholder("Different Series Name")),
            status: "Ready".into(),
            confirm: false,
            ui: Default::default(),
            undo: None,
        };
        #[cfg(not(test))]
        Self::watch_import(cx);
        s.flow.saved = s.db.recipes().unwrap_or_default();
        if let Err(e) =
            s.db.recover_workflow()
                .and_then(|_| s.db.recover_conversions())
                .and_then(|_| s.db.expire_bin())
                .and(s.reload())
        {
            s.status = e.to_string()
        }
        #[cfg(not(test))]
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;
                if view
                    .update(cx, |s, cx| {
                        let now = reforged::now();
                        if s.bin
                            .iter()
                            .any(|l| l["expires"].as_i64().is_some_and(|t| t <= now))
                            || s.ui.removed.iter().any(|r| r.2 <= now)
                        {
                            if let Err(err) = s.reload() {
                                s.status = err.to_string();
                            }
                            cx.notify();
                        }
                        if (s.activity
                            || s.running.is_some()
                            || activity::warning(&s.vine["usage"]).is_some())
                            && let Ok(v) = s.db.call("cv-usage", &["live".into()])
                            && s.vine["usage"] != v
                        {
                            s.vine["usage"] = v;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        if s.look.system {
            s.dark = appearance::is_dark(window);
        }
        if let Err(e) = s.update_brand() {
            s.status = e.to_string()
        }
        cx.observe_window_appearance(window, |s, w, cx| {
            if s.look.system {
                s.dark = appearance::is_dark(w);
                s.sync_theme(w, cx);
                cx.notify();
            }
        })
        .detach();
        s.sync_theme(window, cx);
        s
    }
    fn sync_theme(&mut self, w: &mut Window, cx: &mut App) {
        self.look.gear = icons::settings_button(self.frame_palette().ink);
        self.look.button = icons::palette_button(self.frame_palette().ink);
        let colour = self.icon_colour();
        if let Err(e) = self.look.icons.apply(w, colour) {
            self.status = format!("Window icon unavailable · {e}");
        }
        Theme::change(
            if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(w),
            cx,
        );
        let p = self.palette();
        Theme::update(cx, |t| {
            t.font_size = px(self.look.font as f32);
            t.colors.primary = rgb(p.accent).into();
            t.colors.primary_foreground = rgb(p.panel).into();
            t.colors.ring = rgb(p.accent).into();
            t.colors.accent = rgb(p.tint).into();
        });
    }
    fn reload(&mut self) -> anyhow::Result<()> {
        let books = read_rows(&self.db, "books")?;
        if self.images.len() != books.len()
            || self
                .books
                .iter()
                .zip(&books)
                .any(|(a, b)| a["id"] != b["id"])
        {
            self.images = books
                .iter()
                .map(|b| {
                    let bytes = self
                        .db
                        .cover(b["id"].as_i64().unwrap())
                        .unwrap_or_else(|_| include_bytes!("../assets/icon.png").to_vec());
                    let kind = if bytes.starts_with(&[137, 80]) {
                        ImageFormat::Png
                    } else {
                        ImageFormat::Jpeg
                    };
                    Arc::new(Image::from_bytes(kind, bytes))
                })
                .collect();
        }
        self.books = books;
        shelves::update(&mut self.books);
        self.collection.index(&self.books, self.db.checklists()?);
        self.scopes = self.db.match_scopes()?;
        self.vine = self.db.call(
            "cv-status",
            &[if self.demo { "demo" } else { "live" }.into()],
        )?;
        if !self.demo {
            self.art.clear();
        }
        self.folder = self.db.folder()?.display().to_string();
        self.lists = read_rows(&self.db, "lists")?;
        self.basket = Default::default();
        self.bin = read_rows(&self.db, "bin")?;
        self.transfer = self.db.call("transfer", &[])?;
        let mode = self.db.call("theme", &[])?;
        self.look.hybrid = mode == "hybrid";
        self.look.system = mode == "system";
        if !self.look.system {
            self.dark = mode == "dark";
        }
        let mut counts = std::collections::HashMap::new();
        for id in [
            "All Comics",
            "root",
            "Favorites",
            "Unread",
            "Keep Reading",
            "On Deck",
        ] {
            counts.insert(
                id.to_owned(),
                self.books
                    .iter()
                    .filter(|b| Self::matches_scope(id, b))
                    .count(),
            );
        }
        self.ui.removed = self.db.removed()?;
        counts.insert("bin".into(), self.bin.len() + self.ui.removed.len());
        for book in &self.books {
            for key in ["pub", "folder"] {
                *counts
                    .entry(format!("{key}:{}", text(book, key)))
                    .or_default() += 1;
            }
        }
        self.smart.queries.clear();
        for list in &self.lists {
            let id = format!("list:{}", list["id"]);
            let rules = reforged::smart::Query::from_list(list)?;
            let total = self.books.iter().filter(|b| rules.test(b)).count();
            self.smart.queries.insert(id.clone(), rules);
            counts.insert(id, total);
        }
        counts.insert("Series".into(), self.collection.runs.len());
        counts.insert("Duplicates".into(), self.collection.copies.len());
        self.counts = counts;
        if self.scope.starts_with("list:") && self.active().is_none() {
            self.scope = "All Comics".into()
        }
        Ok(())
    }
    fn active(&self) -> Option<&Value> {
        self.lists
            .iter()
            .find(|l| format!("list:{}", l["id"]) == self.scope)
    }
    fn in_view(&self, b: &Value) -> bool {
        if self.matched_only && self.tab == 2 && self.vine_open {
            return self.vine["jobs"][b["id"].to_string()]["state"] == "matched";
        }
        if self.scope.starts_with("list:") {
            return self
                .smart
                .queries
                .get(&self.scope)
                .is_some_and(|q| q.test(b));
        }
        Self::matches_scope(&self.scope, b)
    }
    fn matches_scope(scope: &str, b: &Value) -> bool {
        match scope {
            "Favorites" => b["favorite"] == true,
            "Keep Reading" => shelves::partial(b),
            "On Deck" => b["on_deck"] == true,
            "Unread" => b["read"] == false,

            s if s.starts_with("pub:") => text(b, "pub") == &s[4..],
            s if s.starts_with("folder:") => text(b, "folder") == &s[7..],
            _ => true,
        }
    }
    fn act(&mut self, k: &str, w: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        if let Some(value) = k.strip_prefix("original-batch-")
            && !self.ui.convert.is_empty()
        {
            self.ui.original = reforged::Original::parse(value)?;
            return Ok(());
        }
        if !self.ui.convert.is_empty() {
            if k == "cancel" {
                self.ui.convert.clear();
            }
            if k == "convert-confirm" && self.running.is_none() && self.ui.can_convert() {
                let ids = std::mem::take(&mut self.ui.convert);
                self.start(Job::Convert(ids, self.ui.original), cx);
            }
            return Ok(());
        }
        if self.confirm || !self.ui.pending.is_empty() {
            if k == "cancel" {
                self.confirm = false;
                self.ui.pending.clear();
                self.ui.remove_error = None;
                return Ok(());
            }
            if k != "delete-confirm" {
                return Ok(());
            }
            if !self.confirm {
                return self.finish_remove(cx);
            }
        }
        self.ui.context = None;
        self.ui.comic_menu = None;
        if matches!(k, "comic-more" | "issue-more") {
            self.ui.comic_menu = Some((w.mouse_position(), false));
            w.focus(&self.grid_focus, cx);
            return Ok(());
        }
        if self.ui.info
            && matches!(
                k,
                "flow-write"
                    | "flow-quick"
                    | "convert-here"
                    | "selection-match"
                    | "selection-export"
                    | "comic-remove"
                    | "sel-read"
                    | "sel-unread"
                    | "sel-fav"
                    | "sel-unfav"
            )
        {
            let i = self
                .selected
                .filter(|i| self.smart.order.contains(i))
                .ok_or_else(|| anyhow::anyhow!("Issue no longer visible"))?;
            self.smart.select(&self.books, i, false, false);
        }
        if k == "comic-remove" {
            self.ui.list_focus = false;
            return self.request_delete(cx);
        }
        if k.starts_with("flow-") || k == "save-patterns" {
            if let Err(e) = self.flow_action(k, w, cx) {
                self.flow.message = e.to_string();
                return Err(e);
            }
            return Ok(());
        }
        if k.starts_with("ci-") {
            return self.collection_action(k, w, cx);
        }
        if matches!(k, "Dashboard" | "Series" | "Duplicates" | "Filters") {
            self.collection.reset();
            self.ui.list_focus = false;
        }
        if k.starts_with("recap-") {
            return self.recap_action(k, w, cx);
        }
        if k.starts_with("issue-") {
            return self.issue_action(k, w, cx);
        }
        if k == "back" && self.ui.info {
            self.ui.issue = Default::default();
            self.ui.info = false;
            return Ok(());
        }
        if k == "details" && self.tab != 2 {
            self.ui.issue = Default::default();
            self.ui.info = !self.ui.info;
            return Ok(());
        }
        if !k.starts_with("pick:")
            && !matches!(
                k,
                "favorite"
                    | "read"
                    | "sel-read"
                    | "sel-unread"
                    | "sel-fav"
                    | "sel-unfav"
                    | "grid"
                    | "list"
                    | "sort"
                    | "reverse"
            )
        {
            self.ui.issue = Default::default();
            self.ui.info = false;
        }
        if k.starts_with("whole-") {
            anyhow::ensure!(
                self.active().is_some() && !self.smart.order.is_empty(),
                "No comics in this list"
            );
            self.selection_action("sel-all", cx)?;
            return self.act(&k[6..], w, cx);
        }
        if k == "convert-here" {
            anyhow::ensure!(self.running.is_none(), "Wait for the current task");
            self.ui.convert = self
                .smart
                .order
                .iter()
                .map(|i| &self.books[*i])
                .filter(|b| {
                    self.smart.contains(b) && text(b, "file").to_lowercase().ends_with(".cbr")
                })
                .filter_map(|b| b["id"].as_i64())
                .collect();
            anyhow::ensure!(!self.ui.convert.is_empty(), "Select CBR files to convert");
            self.ui.original = self.db.original_policy();
            self.ui.estimate = None;
            self.ui.request += 1;
            let token = self.ui.request;
            let ids = self.ui.convert.clone();
            cx.spawn(async move |view, cx| {
                let estimate = cx
                    .background_executor()
                    .spawn(async move {
                        Store::open()
                            .and_then(|db| db.conversion_space(&ids))
                            .map_err(|err| format!("{err:#}"))
                    })
                    .await;
                let _ = view.update(cx, |s, cx| {
                    if s.ui.request == token {
                        s.ui.estimate = Some(estimate);
                        cx.notify();
                    }
                });
            })
            .detach();
            return Ok(());
        }
        if let Some(key) = k.strip_prefix("original-setup-") {
            self.setup.original = reforged::Original::parse(key)?;
            return Ok(());
        }
        if let Some(key) = k.strip_prefix("original-settings-") {
            self.db
                .set_original_policy(reforged::Original::parse(key)?)?;
            return Ok(());
        }
        if k.starts_with("trash-") && self.scope == "Recycle Bin" {
            return self.bin_action(k);
        }
        self.basket.confirm = false;
        if let Some(days) = k.strip_prefix("bin-days-") {
            self.db.set_retention(days.parse()?)?;
            self.setup.days = self.db.retention();
            return Ok(());
        }
        if k == "ask-remove" {
            self.db.ask_remove()?;
            return Ok(());
        }
        if let Some(id) = k.strip_prefix("recover-book:") {
            let id = id.parse()?;
            self.db.restore_book(id)?;
            if id < 0 {
                self.status = "Original restored beside CBZ · scan to add it to the library".into();
            }
            self.reload()?;
            return Ok(());
        }
        if k.starts_with("list:") {
            w.focus(&self.grid_focus, cx);
            self.ui.list_focus = true;
        }
        if k.starts_with("pick:")
            || k.starts_with("sel-")
            || matches!(
                k,
                "Manage" | "Browse" | "Library" | "sl-new" | "sl-edit" | "save"
            )
        {
            self.ui.list_focus = false;
        }
        if k == "delete" {
            self.confirm = self.active().is_some();
            return Ok(());
        }
        if k.starts_with("look-") {
            return self.change_appearance(k, w, cx);
        }
        if k.starts_with("pref-") {
            return self.preference_action(k, w, cx);
        }
        if k.starts_with("sl-") || k == "save" {
            return self.list_action(k, w, cx);
        }
        if k.starts_with("sel-") {
            w.focus(&self.grid_focus, cx);
            return self.selection_action(k, cx);
        }
        if matches!(
            k,
            "Library"
                | "Browse"
                | "Manage"
                | "All Comics"
                | "Favorites"
                | "Unread"
                | "Keep Reading"
                | "On Deck"
                | "Dashboard"
                | "Series"
                | "Duplicates"
                | "Filters"
                | "Recycle Bin"
                | "save"
                | "delete"
                | "matched-summary"
                | "fix-match"
                | "queue-open"
                | "scan"
                | "ce-preview"
        ) || k.starts_with("list:")
            || k.starts_with("folder:")
            || k.starts_with("pub:")
        {
            self.smart.editor = None;
            if k != "Manage" {
                self.smart.clear()
            }
        }
        let search = self.search.read(cx).value().trim().to_string();
        let confirming = self.confirm;
        let clear = self.clear_target.take();
        self.confirm = false;
        if self.running.is_none() {
            self.status = "Ready".into();
        }
        let sort_open = self.sort_open;
        self.sort_open = false;
        if self.wizard > 0
            && self.running.is_some()
            && !matches!(k, "activity" | "usage" | "history-details")
        {
            return Ok(());
        }
        if self.wizard > 0 && matches!(k, "scan" | "save" | "reload") {
            anyhow::bail!("Finish or cancel the import first")
        }
        if matches!(k, "vine" | "fix-match" | "matched-summary" | "cancel-fix")
            || k == "cv-mode"
            || k.starts_with("queue-")
            || k.starts_with("pick:")
            || k.starts_with("cv-use-")
            || ["Library", "Manage", "Browse"].contains(&k)
        {
            self.chooser.reset();
            self.show_related = false;
            self.apply_run = false;
            self.candidate_page = 0;
            self.vine_query.update(cx, |q, cx| q.set_value("", w, cx));
        }
        if matches!(
            k,
            "vine"
                | "Library"
                | "Browse"
                | "matched-summary"
                | "cancel-fix"
                | "cv-mode"
                | "Manage"
                | "queue-open"
                | "reload"
                | "sources"
                | "organize"
                | "exports"
        ) || k.starts_with("pick:")
        {
            if !k.starts_with("pick:") && k != "cancel-fix" {
                self.matched_only = false;
            }
            self.inspect_match = None;
            self.match_settings = false;
        }
        match k {
            "change-series" if self.running.is_none() => {
                let b = &self.books[self
                    .selected
                    .ok_or_else(|| anyhow::anyhow!("Select a comic"))?];
                self.db
                    .reopen_waiting(self.demo, b["id"].as_i64().unwrap(), text(b, "stamp"))?;
                self.reload()?;
                return self.act("queue-open", w, cx);
            }
            "hide-scrape" => self.scrape_popup = false,
            "review-delete" if self.reviewing => {
                let i = self
                    .selected
                    .filter(|i| self.queue().contains(i))
                    .ok_or_else(|| anyhow::anyhow!("Choose a review"))?;
                let b = &self.books[i];
                self.ui.pending = vec![(b["id"].as_i64().unwrap(), text(b, "stamp").to_owned())];
                self.ui.disk = false;
                self.ui.skip = false;
            }
            "selection-match" => {
                let review = self
                    .queue()
                    .into_iter()
                    .find(|i| self.smart.contains(&self.books[*i]));
                let new = self
                    .books
                    .iter()
                    .any(|b| self.smart.contains(b) && self.needs_lookup(b));
                if !new && let Some(i) = review {
                    self.selected = Some(i);
                    return self.act("queue-open", w, cx);
                }
                self.tab = 2;
                self.vine_open = true;
                self.reviewing = false;
                self.matched_only = false;
                self.inspect_match = None;
                self.organizing = false;
                self.exporting = false;
                self.detail = false;
                self.reload()?;
            }
            "selection-export" => {
                self.tab = 2;
                self.exporting = true;
                self.organizing = false;
                self.vine_open = false;
                self.detail = false;
            }
            "match-settings" => self.match_settings = !self.match_settings,
            "fix-match" | "matched-summary" => {
                self.tab = 2;
                self.vine_open = true;
                self.reviewing = false;
                self.detail = false;
                self.organizing = false;
                self.exporting = false;
                self.match_settings = false;
                self.matched_only = true;
                self.scope = "All Comics".into();
                self.search.update(cx, |q, cx| q.set_value("", w, cx));
                self.inspect_match = if k == "fix-match" {
                    self.selected
                } else {
                    None
                };
            }
            "cancel-fix" => {}
            "show-related" => self.show_related = !self.show_related,
            "queue-open" | "queue-next" | "queue-prev" => {
                self.activity = false;
                self.tab = 2;
                self.detail = false;
                self.vine_open = true;
                self.scrape_popup = false;
                self.reviewing = true;
                self.exporting = false;
                self.organizing = false;
                self.scope = "All Comics".into();
                self.search.update(cx, |q, cx| q.set_value("", w, cx));
                if k == "queue-open" {
                    self.pass = Default::default();
                }
                self.move_review(match k {
                    "queue-prev" => -1,
                    "queue-next" => 1,
                    _ => 0,
                });
            }
            "skip-issue" if self.reviewing => {
                if let Some(i) = self.selected {
                    let next = self.next_review_id();
                    self.record_review(i, Outcome::Skipped);
                    self.advance_review(next);
                }
            }

            _ if k.starts_with("art:") && !self.demo => {
                let b = &self.books[self.selected.unwrap()];
                let n = k[4..].parse::<usize>()?;
                let issue = &self.vine["jobs"][b["id"].to_string()]["rows"][n];
                self.start(Job::Art(vine_panel::best_art(issue).to_owned()), cx)
            }
            _ if k.starts_with("opt:") => {
                anyhow::ensure!(self.running.is_none(), "Wait for the active task");
                self.vine["options"] =
                    self.db.call("cv-option", &["live".into(), k[4..].into()])?;
            }
            "organize" => self.open_flow(k, w, cx)?,
            "vine" | "sources" | "exports" => {
                self.detail = false;
                self.reviewing = false;
                self.vine_open = k == "vine";
                self.exporting = k == "exports";
                self.organizing = k == "organize";
                self.candidate_page = 0;
                self.apply_run = false;
                if self.vine_open {
                    self.reload()?;
                }
            }
            "vine-pause" => {
                self.db.call("cv-pause", &["live".into()])?;
                self.status = "Pause requested".into();
            }
            "vine-key" => {
                self.show_key = !self.show_key;
            }
            "vine-save" => {
                self.db.save_vine_key(&self.key_entry.read(cx).value())?;
                self.key_entry = cx.new(|cx| {
                    InputState::new(w, cx)
                        .masked(true)
                        .placeholder("Comic Vine API Key")
                });
                self.show_key = false;
                self.reload()?;
                self.status = "API key saved to Windows Credential Manager".into()
            }
            "vine-more" => self.candidate_page += 1,
            "vine-prev" => self.candidate_page = self.candidate_page.saturating_sub(1),

            "clear-saved" => {
                self.clear_target = self.selected.and_then(|i| self.books[i]["id"].as_i64());
                self.status="Confirm to remove the match and its saved volume preference. Manual edits stay.".into();
            }
            "cv-clear"
                if clear.is_none()
                    || clear != self.selected.and_then(|i| self.books[i]["id"].as_i64()) =>
            {
                anyhow::bail!("Select the match to clear")
            }
            _ if k.starts_with("raw-") || k == "cv-search" => self.choose_action(k, cx)?,
            _ if k.starts_with("cv-") => self.vine_action(k, &search, cx)?,
            "transfer" => {
                let current = self.db.call("transfer", &[])?;
                let next = match current.as_str() {
                    Some("auto") => "direct",
                    Some("direct") => "local",
                    Some("local") => "pipeline",
                    _ => "auto",
                };
                self.transfer = self.db.call("transfer", &[next.to_string()])?;
                self.status = format!("Transfer preference for the next export · {next}");
            }
            "history-details" => self.history_details = !self.history_details,
            "usage" => self.show_usage = !self.show_usage,
            "choose" => self.choose_folder(cx),
            "scan" => self.start(Job::Scan(None), cx),
            "ce-start" => {
                anyhow::ensure!(self.running.is_none(), "Wait for the active task");
                if !cfg!(test) {
                    Store::migration_dir()?;
                }
                self.setup.page = 0;
                self.wizard = 1;
                self.preview = None;
                self.activity = false;
            }
            "ce-path" => {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    Store::migration_dir()?.display().to_string(),
                ));
                self.status = "Migration folder path copied".into();
            }
            "ce-preview" => self.start(Job::Preview, cx),
            "ce-next" => self.wizard = 3,
            "ce-back" => self.wizard = self.wizard.saturating_sub(1),
            "ce-cancel" => {
                self.wizard = 0;
                self.preview = None;
            }
            "ce-import" => {
                if self.wizard == 3
                    && let Some(v) = &self.preview
                    && v["preview"] == true
                {
                    self.start(Job::Import(text(v, "token").into()), cx)
                }
            }
            "export" | "export-all" => {
                let ids: Vec<_> = self
                    .books
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| {
                        if k == "export" {
                            self.smart.contains(b) && self.in_view(b) && matches(b, &search)
                        } else {
                            self.in_view(b) && matches(b, &search)
                        }
                    })
                    .filter_map(|(_, b)| b["id"].as_i64())
                    .collect();
                anyhow::ensure!(!ids.is_empty(), "Select a book first");
                self.start(Job::Export(ids), cx)
            }

            "reload" => {
                self.images.clear();
                self.reload()?;
                self.sync_theme(w, cx);
                self.status = "Catalogue refreshed".into()
            }
            "activity" => {
                self.activity = !self.activity;
                self.notice = None;
            }
            "api-warning" => {
                self.activity = true;
                self.show_usage = true;
            }
            "notice-open" => {
                self.notice = None;
                self.activity = true;
            }
            "notice-dismiss" => self.notice = None,
            "grid" => self.list_view = false,
            "list" => self.list_view = true,
            "sort" => self.sort_open = !sort_open,
            "reverse" => self.descending = !self.descending,
            _ if k.starts_with("sort:") => self.sorting = k[5..].parse()?,
            "back" => self.detail = false,
            "delete-confirm" if confirming => {
                if let Some(l) = self.active() {
                    let id = l["id"].to_string();
                    self.db.call("trash", std::slice::from_ref(&id))?;
                    self.undo = Some(id);
                    self.reload()?;
                    self.status = "Moved to Recycle Bin".into()
                }
            }
            "cancel" => {}
            "favorite" | "read" => {
                if let Some(i) = self.selected {
                    let b = &self.books[i];
                    self.db
                        .call(k, &[b["id"].to_string(), (b[k] != true).to_string()])?;
                    self.reload()?;
                    self.status = "Saved locally".into()
                }
            }
            _ if k.starts_with("restore:") => {
                let id = k[8..].to_string();
                self.db.call("restore", std::slice::from_ref(&id))?;
                self.undo = None;
                self.reload()?;
                self.status = "Smart List restored".into()
            }
            _ if k.starts_with("pick:") => {
                self.apply_run = false;
                self.candidate_page = 0;
                self.vine_query.update(cx, |i, cx| i.set_value("", w, cx));
                let i = k[5..].parse::<usize>()?;
                self.selected = if !self.reviewing
                    && !self.smart.chosen.is_empty()
                    && !self.smart.contains(&self.books[i])
                {
                    self.smart
                        .order
                        .iter()
                        .copied()
                        .find(|&n| self.smart.contains(&self.books[n]))
                } else {
                    Some(i)
                };
                self.status = if self.reviewing {
                    "Review the saved candidates"
                } else {
                    "Selected · Choose Issue Details to inspect"
                }
                .into()
            }
            "details" => self.detail = true,
            _ => {
                self.reviewing = false;
                self.wizard = 0;
                self.preview = None;
                self.tab = if k == "Browse" || k.starts_with("pub:") || k.starts_with("folder:") {
                    1
                } else if k == "Manage" {
                    2
                } else {
                    0
                };
                self.scope = if ["Library", "Browse", "Manage"].contains(&k) {
                    "All Comics".into()
                } else {
                    k.into()
                };
                self.detail = false;
                if k != "Manage" {
                    self.selected = None;
                }
                self.search.update(cx, |i, cx| i.set_value("", w, cx));
            }
        }
        if matches!(k, "reload" | "favorite" | "read" | "save" | "delete")
            || k.starts_with("restore:")
        {
            let entry = match k {
                "favorite" | "read" => self
                    .selected
                    .map(|i| {
                        let b = &self.books[i];
                        format!(
                            "{}   ·   {}",
                            name(b),
                            match (k, b[k] == true) {
                                ("favorite", true) => "Added to Favorites",
                                ("favorite", false) => "Removed from Favorites",
                                (_, true) => "Marked read",
                                _ => "Marked unread",
                            }
                        )
                    })
                    .unwrap_or_default(),
                "delete" if !confirming => String::new(),
                "save" => format!("Smart List saved   ·   {search}"),
                _ => self.status.clone(),
            };
            if !entry.is_empty() {
                self.history.insert(0, entry.into());
                self.history.truncate(50);
            }
        }
        Ok(())
    }
    fn button(
        &self,
        id: &str,
        key: &str,
        caption: impl Into<SharedString>,
        icon: Option<IconName>,
        active: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + Styled + ParentElement {
        let p = if matches!(
            id,
            "Library"
                | "Browse"
                | "Manage"
                | "activity"
                | "look-menu"
                | "look-settings"
                | "review-notice"
                | "notice-open"
                | "notice-dismiss"
                | "undo"
        ) {
            self.frame_palette()
        } else {
            self.palette()
        };
        let choice = (self.ui.info
            && matches!(id, "sel-read" | "sel-unread" | "sel-fav" | "sel-unfav"))
            || id.starts_with("ci-")
            || id.starts_with("issue-")
            || id.starts_with("flow-")
            || id.starts_with("recap-")
            || id.starts_with("sl-")
            || id.starts_with("trash-")
            || id.starts_with("raw-")
            || id.starts_with("cv-use-")
            || id == "skip-issue"
            || id == "cv-search"
            || id.starts_with("original-")
            || id.starts_with("bin-days-")
            || id.starts_with("pref-days-")
            || id == "delete-confirm"
            || id == "save"
            || id.starts_with("look-font-")
            || id.starts_with("look-cover-")
            || matches!(id, "look-compact" | "look-roomy")
            || id.starts_with("pref-layout-")
            || id.starts_with("pref-level-")
            || matches!(id, "pref-all" | "pref-keep" | "pref-exclude");
        let fill = self.icon_colour();
        let strong = active
            && (choice
                || self.counts.contains_key(id)
                || matches!(
                    id,
                    "grid"
                        | "list"
                        | "details"
                        | "convert-here"
                        | "convert-confirm"
                        | "selection-export"
                        | "export"
                        | "export-all"
                ));
        let k = key.to_string();
        let mut el = row()
            .id(SharedString::from(id.to_owned()))
            .cursor_pointer()
            .px_3()
            .py(px(6.))
            .rounded_md()
            .text_size(rems(14. / 16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(if active { p.accent } else { p.ink }))
            .hover({
                let primary = id == "next-match";
                let hover_selected = self.tab != 2
                    && !self.list_view
                    && id
                        .strip_prefix("pick:")
                        .and_then(|n| n.parse::<usize>().ok())
                        .and_then(|i| self.books.get(i))
                        .is_some_and(|b| self.smart.contains(b));
                move |d| {
                    if strong || hover_selected {
                        d.bg(rgb(appearance::mix(fill, 0, 10)))
                    } else if primary {
                        d.bg(rgb(appearance::mix(p.accent, p.ink, 20)))
                    } else {
                        d.bg(rgb(p.tint))
                    }
                }
            });
        if matches!(id, "activity" | "look-menu" | "look-settings") {
            el = el.occlude();
            if id == "look-settings" {
                el = el.aria_label("Settings");
            }
            if id == "look-menu" {
                el = el.aria_label("Themes");
            }
        }
        if choice {
            el = el
                .border_1()
                .border_color(rgb(if active { fill } else { p.line }))
                .bg(rgb(if active { fill } else { p.bg }))
                .text_color(rgb(if active { 0xffffff } else { p.ink }));
        } else if active {
            el = if matches!(id, "Library" | "Manage" | "Browse") {
                el.bg(rgb(p.panel)).shadow_sm()
            } else {
                el.bg(rgb(p.tint))
            }
        }
        if strong {
            el = el.bg(rgb(fill)).text_color(rgb(0xffffff));
        }
        if let Some(i) = id
            .strip_prefix("pick:")
            .and_then(|s| s.parse::<usize>().ok())
            && self.tab != 2
        {
            el = el.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if !s.smart.order.contains(&i) {
                        return;
                    }
                    if !s.smart.contains(&s.books[i]) {
                        s.smart.select(&s.books, i, false, false);
                    }
                    s.selected = Some(i);
                    s.open_comic_menu(e.position, w, cx);
                }),
            );
        }
        if id.starts_with("list:") {
            let scope = k.clone();
            el = el.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, _, w, cx| {
                    if s.act(&scope, w, cx).is_ok() {
                        s.ui.context = Some(scope.clone());
                    }
                    cx.notify()
                }),
            );
        }
        if matches!(key, "sel-fav" | "sel-unfav" | "favorite") {
            let filled = key == "sel-unfav" || (key == "favorite" && active);
            el = el.child(
                label(
                    if filled { "★" } else { "☆" },
                    18.,
                    if filled { p.accent } else { p.muted },
                )
                .line_height(rems(1.1)),
            );
        } else if let Some(ic) = icon {
            el = el.child(Icon::new(ic))
        }
        let caption: SharedString = caption.into();
        if let Some(total) = self.counts.get(id) {
            el = el
                .child(div().min_w_0().flex_1().truncate().child(caption))
                .child(
                    label(
                        total.to_string(),
                        13.,
                        if strong {
                            0xffffff
                        } else if active {
                            p.accent
                        } else {
                            p.muted
                        },
                    )
                    .flex_shrink_0(),
                );
        } else if !caption.is_empty() {
            el = el.child(caption);
        }
        el.test_support()
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                // A card or command click is not a background click.
                if k.starts_with("pick:") || k == "sel-all" {
                    cx.stop_propagation();
                }
                if let Some(i) = k
                    .strip_prefix("pick:")
                    .and_then(|n| n.parse::<usize>().ok())
                    && !s.reviewing
                {
                    if s.ui.suppress {
                        return;
                    }
                    let m = e.modifiers();
                    w.focus(&s.grid_focus, cx);
                    s.smart.select(&s.books, i, m.control, m.shift);
                    if e.click_count() == 2 && s.tab != 2 {
                        s.ui.issue = Default::default();
                        s.ui.info = true;
                    }
                }
                if let Err(e) = s.act(&k, w, cx) {
                    s.status = if e.to_string().contains("UNIQUE") {
                        "That list name is already in use. Choose another name.".into()
                    } else {
                        e.to_string()
                    }
                }
                cx.notify()
            }))
    }
}
impl Render for Library {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(reader) = &self.reader {
            return col().size_full().child(reader.clone());
        }
        let p = self.frame_palette();
        let width = f32::from(w.viewport_size().width);
        if self.reviewing {
            self.move_review(0);
        }
        let query = self.search.read(cx).value();
        let mut visible = self
            .books
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                self.in_view(b)
                    && matches(b, &query)
                    && (self.scope != "Filters" || self.collection.accepts(b))
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        visible.sort_by(|&i, &j| {
            let (a, b) = (&self.books[i], &self.books[j]);
            match self.sorting {
                1 => text(a, "series")
                    .cmp(text(b, "series"))
                    .then_with(|| text(a, "vol").cmp(text(b, "vol")))
                    .then_with(|| {
                        a["issue"]
                            .as_f64()
                            .partial_cmp(&b["issue"].as_f64())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    }),
                2 => text(a, "year").cmp(text(b, "year")),
                3 => a["mb"]
                    .as_f64()
                    .partial_cmp(&b["mb"].as_f64())
                    .unwrap_or(std::cmp::Ordering::Equal),
                _ => i.cmp(&j),
            }
        });
        if self.descending {
            visible.reverse();
        }
        if self.ui.info
            && (self.scope == "Series" || self.selected.is_some_and(|i| !visible.contains(&i)))
            && let Some(run) = self.collection.current()
            && self.selected.is_some_and(|i| run.books.contains(&i))
        {
            visible.clone_from(&run.books);
        }
        self.smart.order = visible.clone();
        self.smart.retain_visible(&self.books);
        if !self.reviewing
            && !self.smart.chosen.is_empty()
            && !self
                .selected
                .is_some_and(|i| self.books.get(i).is_some_and(|b| self.smart.contains(b)))
        {
            self.selected = visible
                .iter()
                .copied()
                .find(|&i| self.smart.contains(&self.books[i]));
        }
        if self.ui.info
            && (!self.selected.is_some_and(|i| visible.contains(&i))
                || self.ui.issue.owner.as_ref().is_some_and(|(id, stamp)| {
                    self.selected
                        .and_then(|i| self.books.get(i))
                        .is_none_or(|b| b["id"] != *id || text(b, "stamp") != stamp)
                }))
        {
            self.ui.issue = Default::default();
            self.ui.info = false;
        }
        let count = visible.len();
        let bin = self.scope == "Recycle Bin";
        let info = self.ui.info
            && count > 0
            && !bin
            && self.tab != 2
            && self.smart.editor.is_none()
            && self.wizard == 0;
        if !self.reviewing && !self.selected.is_some_and(|n| visible.contains(&n)) {
            self.apply_run = false;
            self.candidate_page = 0;
            self.inspect_match = None;
            self.selected = visible.first().copied();
            self.detail = false;
        }
        let mut nav = row()
            .occlude()
            .gap_0()
            .p_1()
            .rounded_lg()
            .bg(rgb(if self.dark || self.look.hybrid {
                p.bg
            } else {
                p.rail
            }))
            .flex_shrink_0();
        for (i, t) in ["Library", "Browse", "Manage"].iter().enumerate() {
            nav = nav.child(self.button(t, t, *t, None, i == self.tab, cx));
        }
        let full_brand = width >= if self.look.font > 16 { 1280. } else { 1140. };
        let mut brand = row()
            .flex_shrink_0()
            .child(img(self.logos[(self.dark || self.look.hybrid) as usize].clone()).size(px(34.)));
        if full_brand {
            brand = brand.child(
                row()
                    .gap_1()
                    .mr_3()
                    .child(title("ComicRack", 19., p.ink))
                    .child(label("Reforged", 19., p.muted)),
            );
        }
        let head =
            TitleBar::new()
                .h(px(56.))
                .pl_5()
                .bg(rgb(p.panel))
                .text_color(rgb(p.ink))
                .border_color(rgb(p.line))
                .child(
                    row()
                        .w_full()
                        .h_full()
                        .pr_3()
                        .child(brand)
                        .child(nav)
                        .child(div().flex_1().h_full())
                        .child(
                            div()
                                .occlude()
                                .w(px((width - if full_brand { 1008. } else { 798. })
                                    .clamp(116., 430.)))
                                .child(Input::new(&self.search).id("query").cleanable(true)),
                        )
                        .child(self.button(
                            "activity",
                            "activity",
                            "Activity",
                            Some(IconName::Activity),
                            self.activity,
                            cx,
                        ))
                        .child(shortcuts::icon("keys-app", p.ink).test_support().on_click(
                            cx.listener(|s, _, w, cx| {
                                s.shortcuts = !s.shortcuts;
                                w.focus(&s.grid_focus, cx);
                                cx.notify();
                            }),
                        ))
                        .child(
                            self.button(
                                "look-menu",
                                "look-menu",
                                "",
                                None,
                                self.look.open && !self.look.settings,
                                cx,
                            )
                            .child(img(self.look.button.clone()).size(px(19.))),
                        )
                        .child(
                            self.button(
                                "look-settings",
                                "look-settings",
                                "",
                                None,
                                self.look.open && self.look.settings,
                                cx,
                            )
                            .child(img(self.look.gear.clone()).size(px(19.))),
                        ),
                );
        if self.setup.page != 0 {
            return col()
                .size_full()
                .bg(rgb(self.palette().bg))
                .font_family("Inter")
                .text_color(rgb(self.palette().ink))
                .child(
                    TitleBar::new()
                        .h(px(56.))
                        .pl_5()
                        .bg(rgb(p.panel))
                        .text_color(rgb(p.ink))
                        .child(
                            row()
                                .child(
                                    img(self.logos[(self.dark || self.look.hybrid) as usize]
                                        .clone())
                                    .size(px(32.)),
                                )
                                .child(title("ComicRack Reforged", 19., p.ink)),
                        ),
                )
                .child(self.setup_panel(cx))
                .child(
                    label(self.status.clone(), 13., p.muted)
                        .px_4()
                        .py_2()
                        .bg(rgb(p.panel)),
                );
        }
        let p = self.palette();
        let mut rail = col()
            .id("rail")
            .w(px(232.))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .bg(rgb(p.rail))
            .border_r_1()
            .border_color(rgb(p.line))
            .p_3()
            .gap_1();
        let cap = |s: &'static str| title(s, 11., p.muted).mt_2().mb_1().pl_3();
        if self.tab == 1 {
            rail = rail.child(cap("FOLDERS")).child(self.button(
                "root",
                "Browse",
                "Test Library",
                Some(IconName::FolderOpen),
                self.scope == "All Comics",
                cx,
            ));
            for (prefix, field) in [("folder", "folder"), ("pub", "pub")] {
                if prefix == "pub" {
                    rail = rail.child(cap("PUBLISHERS"))
                }
                let names = self
                    .books
                    .iter()
                    .map(|b| text(b, field))
                    .collect::<std::collections::BTreeSet<_>>();
                for name in names {
                    let k = format!("{prefix}:{name}");
                    rail = rail.child(self.button(
                        &k,
                        &k,
                        name.to_owned(),
                        Some(IconName::Folder),
                        self.scope == k,
                        cx,
                    ));
                }
            }
        } else if self.tab == 2 && self.wizard == 0 {
            let queue = self.queue();
            let active = if self.reviewing && self.pass.browsing() {
                ""
            } else if self.reviewing {
                "queue-open"
            } else if self.vine_open {
                "vine"
            } else if self.organizing {
                "organize"
            } else if self.exporting {
                "exports"
            } else {
                "sources"
            };
            rail = rail.child(cap("MANAGE"));
            for (key, icon, action, hint) in [
                (
                    "sources",
                    IconName::FolderOpen,
                    "Import Folder",
                    "Find New Comics".into(),
                ),
                (
                    "vine",
                    IconName::Search,
                    "Scrape Metadata",
                    "Comic Vine".into(),
                ),
                (
                    "queue-open",
                    IconName::BookOpen,
                    "Manual Matching",
                    format!(
                        "{} to review",
                        if self.pass.browsing() {
                            self.review_count()
                        } else {
                            queue.len()
                        }
                    ),
                ),
                (
                    "organize",
                    IconName::List,
                    "Organize",
                    "Profiles & Workflows".into(),
                ),
                (
                    "exports",
                    IconName::ArrowDown,
                    "Export CBZ",
                    "Create Copies".into(),
                ),
            ] {
                rail = rail.child(
                    self.button(key, key, "", Some(icon), active == key, cx)
                        .flex_shrink_0()
                        .child(
                            col()
                                .min_w_0()
                                .child(title(
                                    action,
                                    14.,
                                    if active == key { p.accent } else { p.ink },
                                ))
                                .child(label(hint, 12., p.muted)),
                        ),
                );
            }
            let waiting = self
                .books
                .iter()
                .filter(|b| self.vine["jobs"][b["id"].to_string()]["state"] == "waiting")
                .count();
            rail = rail
                .child(self.button(
                    "recap-history",
                    "recap-history",
                    "Review History",
                    None,
                    self.reviewing && self.pass.archive.is_some(),
                    cx,
                ))
                .child(self.button(
                    "recap-waiting",
                    "recap-waiting",
                    format!("Saved for Later  ·  {waiting}"),
                    None,
                    self.reviewing && self.pass.shelf,
                    cx,
                ));
            if self.reviewing && !queue.is_empty() {
                rail = rail.child(cap("REVIEW QUEUE"));
                let mut list = col()
                    .id("review-list")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll();
                for n in queue {
                    let k = format!("pick:{n}");
                    list = list.child(
                        self.button(&k, &k, "", None, Some(n) == self.selected, cx)
                            .flex_shrink_0()
                            .child(
                                label(
                                    name(&self.books[n]),
                                    13.,
                                    if Some(n) == self.selected {
                                        p.accent
                                    } else {
                                        p.ink
                                    },
                                )
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                            ),
                    );
                }
                rail = rail.child(list);
            } else {
                rail = rail.child(cap("TOOLS")).child(self.button(
                    "reload",
                    "reload",
                    "Refresh",
                    Some(IconName::RefreshCw),
                    false,
                    cx,
                ));
            }
        } else {
            rail = rail.child(cap("LIBRARY"));
            for (t, ic) in [
                ("Dashboard", IconName::LayoutGrid),
                ("All Comics", IconName::BookOpen),
                ("Keep Reading", IconName::BookOpen),
                ("On Deck", IconName::List),
                ("Favorites", IconName::Star),
                ("Unread", IconName::EyeOff),
                ("Duplicates", IconName::FileText),
                ("Filters", IconName::Search),
            ] {
                rail = rail.child(self.button(t, t, t, Some(ic), self.scope == t, cx))
            }
            rail = rail.child(cap("SMART LISTS"));
            for l in &self.lists {
                let k = format!("list:{}", l["id"]);
                rail = rail.child(self.button(
                    &k,
                    &k,
                    list_caption(l).to_owned(),
                    Some(IconName::List),
                    self.scope == k,
                    cx,
                ));
                if self.ui.context.as_ref() == Some(&k) {
                    rail = rail.child(
                        col()
                            .p_1()
                            .bg(rgb(p.panel))
                            .rounded_md()
                            .shadow_sm()
                            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                                s.ui.context = None;
                                cx.notify();
                            }))
                            .child(self.button(
                                "menu-convert",
                                "whole-convert-here",
                                "Convert to CBZ",
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-scrape",
                                "whole-selection-match",
                                "Scrape Metadata",
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-quick",
                                "whole-flow-quick",
                                "Quick Organize",
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-write",
                                "whole-flow-write",
                                "Write Metadata",
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-automation",
                                "flow-auto",
                                if self.flow.saved.contains_key(&k) {
                                    "Run Automation"
                                } else {
                                    "Automation…"
                                },
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-export",
                                "whole-selection-export",
                                "Export CBZ Copies",
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-read",
                                "whole-sel-read",
                                "Mark All Read",
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-unread",
                                "whole-sel-unread",
                                "Mark All Unread",
                                None,
                                false,
                                cx,
                            ))
                            .child(div().border_t_1().border_color(rgb(p.line)))
                            .child(self.button(
                                "menu-edit",
                                "sl-edit",
                                "Edit Smart List",
                                None,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "menu-delete",
                                "delete",
                                "Delete Smart List",
                                Some(IconName::Delete),
                                false,
                                cx,
                            )),
                    );
                }
            }
            rail = rail
                .child(self.button(
                    "sl-new",
                    "sl-new",
                    "New Smart List",
                    Some(IconName::Plus),
                    false,
                    cx,
                ))
                .child(cap("TOOLS"))
                .child(self.button(
                    "scan",
                    "scan",
                    "Scan Import Folder",
                    Some(IconName::FolderOpen),
                    false,
                    cx,
                ))
                .child(self.button(
                    "reload",
                    "reload",
                    "Refresh",
                    Some(IconName::RefreshCw),
                    false,
                    cx,
                ))
                .child(self.button(
                    "bin",
                    "Recycle Bin",
                    "Recycle Bin",
                    Some(IconName::Delete),
                    bin,
                    cx,
                ));
        }
        let heading = if self.tab == 2 {
            if self.detail {
                "Issue Details"
            } else if self.exporting {
                "Export CBZ"
            } else if self.organizing {
                "Organize"
            } else {
                "Import Folder"
            }
        } else if let Some(l) = self.active() {
            list_caption(l)
        } else {
            self.scope
                .split_once(':')
                .map_or(self.scope.as_str(), |(_, v)| v)
        };
        let issue_heading = info.then(|| heading.to_owned());
        let mut toolbar = row()
            .flex_wrap()
            .mb_2()
            .child(title(heading.to_owned(), 24., p.ink))
            .child(label(
                if bin {
                    format!("{} days for new deletions", self.db.retention())
                } else {
                    format!("{} issues", count)
                },
                13.,
                p.muted,
            ))
            .child(
                div()
                    .id("toolbar-space")
                    .flex_1()
                    .h(px(18.))
                    .test_support()
                    .on_click(cx.listener(|s, _, w, cx| s.clear_background(w, cx))),
            );
        if !query.trim().is_empty() && !bin && !self.detail && self.tab != 2 {
            toolbar = toolbar.child(self.button(
                "save",
                "save",
                "Create Smart List from Search",
                Some(IconName::Plus),
                true,
                cx,
            ));
        }
        if !bin && count > 0 && !(self.tab == 2 && self.organizing && !self.detail) {
            if self.detail {
                toolbar = toolbar.child(self.button(
                    "back",
                    "back",
                    "Back",
                    Some(IconName::ArrowLeft),
                    true,
                    cx,
                ))
            } else {
                toolbar = toolbar.child(
                    row()
                        .gap_0()
                        .rounded_md()
                        .bg(rgb(p.panel))
                        .border_1()
                        .border_color(rgb(p.line))
                        .child(self.button(
                            "sort",
                            "sort",
                            if width < 1090. && self.sorting == 0 {
                                "Order"
                            } else {
                                SORTS[self.sorting]
                            },
                            Some(IconName::ChevronDown),
                            self.sort_open,
                            cx,
                        ))
                        .child(self.button(
                            "reverse",
                            "reverse",
                            "",
                            Some(if self.descending {
                                IconName::ArrowDown
                            } else {
                                IconName::ArrowUp
                            }),
                            false,
                            cx,
                        )),
                );
                if self.tab != 2 {
                    if !self.list_view {
                        toolbar = toolbar.child(
                            div()
                                .w(px(if width < 1100. { 68. } else { 126. }))
                                .mx_2()
                                .child(
                                    Slider::new(&self.zoom)
                                        .bg(rgb(p.accent))
                                        .text_color(rgb(p.accent))
                                        .accessibility_label("Cover Size"),
                                ),
                        );
                    }
                    toolbar = toolbar.child(
                        row()
                            .gap_0()
                            .rounded_md()
                            .bg(rgb(p.panel))
                            .border_1()
                            .border_color(rgb(p.line))
                            .child(self.button(
                                "grid",
                                "grid",
                                "",
                                Some(IconName::LayoutGrid),
                                !self.list_view,
                                cx,
                            ))
                            .child(self.button(
                                "list",
                                "list",
                                "",
                                Some(IconName::List),
                                self.list_view,
                                cx,
                            )),
                    );
                }
                toolbar = toolbar.child(self.button(
                    "details",
                    "details",
                    if width < 1090. {
                        "Details"
                    } else {
                        "Issue Details"
                    },
                    Some(IconName::FileText),
                    true,
                    cx,
                ));
            }
        }
        let mut actions = None;
        let mut body = col()
            .id("workspace")
            .size_full()
            .min_w_0()
            .p_4()
            .overflow_y_scroll()
            .child(toolbar.flex_shrink_0());
        let vine_view = self.tab == 2 && self.vine_open && !self.detail;
        if self.smart.editor.is_some() {
            body = col()
                .id("smart-editor")
                .size_full()
                .min_w_0()
                .p_4()
                .overflow_y_scroll()
                .child(self.list_editor(cx));
        } else if self.wizard > 0 {
            body = col()
                .id("ce-wizard")
                .size_full()
                .min_w_0()
                .p_4()
                .overflow_y_scroll()
                .child(self.wizard_panel(cx));
        } else if vine_view {
            let key = if self.inspect_match.is_some() {
                "fix-workspace"
            } else if self.matched_only {
                "matched-workspace"
            } else if self.reviewing {
                "review-workspace"
            } else {
                "vine-workspace"
            };
            self.sync_chooser(w, cx);
            self.cache_visible_art();
            body = col()
                .id(key)
                .size_full()
                .min_w_0()
                .p_4()
                .overflow_y_scroll()
                .child(self.vine_panel(self.selected.unwrap_or_default(), width, cx));
        } else if self.tab == 2 && !self.detail {
            if self.exporting {
                let caption = match self.transfer.as_str() {
                    Some("direct") => "Direct",
                    Some("local") => "Local Staging",
                    Some("pipeline") => "Pipelined",
                    _ => "Auto",
                };
                let mut controls = row()
                    .flex_wrap()
                    .mb_2()
                    .flex_shrink_0()
                    .child(label(
                        "Copies with ComicInfo.xml go to Exports",
                        13.,
                        p.muted,
                    ))
                    .child(div().flex_1())
                    .child(self.button(
                        "transfer",
                        "transfer",
                        format!("Transfer · {caption}"),
                        None,
                        false,
                        cx,
                    ));
                if count > 0 {
                    if !self.smart.chosen.is_empty() {
                        controls = controls.child(self.button(
                            "export",
                            "export",
                            format!("Export Selected ({})", self.smart.chosen.len()),
                            None,
                            true,
                            cx,
                        ));
                    }
                    controls = controls.child(self.button(
                        "export-all",
                        "export-all",
                        format!("Export {count} in View"),
                        None,
                        self.smart.chosen.is_empty(),
                        cx,
                    ));
                }
                body = body.child(controls);
            } else if !self.organizing {
                body = body.child(
                    row()
                        .mb_2()
                        .flex_shrink_0()
                        .child(
                            label(self.folder.clone(), 13., p.muted)
                                .min_w_0()
                                .flex_1()
                                .truncate(),
                        )
                        .child(self.button(
                            "pref-filter",
                            "pref-filter",
                            "Publishers",
                            Some(IconName::List),
                            false,
                            cx,
                        ))
                        .child(self.button("choose", "choose", "Choose Folder", None, false, cx))
                        .child(self.button(
                            "scan-now",
                            "scan",
                            "Scan Import Folder",
                            Some(IconName::RefreshCw),
                            true,
                            cx,
                        )),
                );
            }
        }
        if self.wizard == 0 && !vine_view && self.sort_open && !bin && count > 0 && !self.detail {
            let mut options =
                row()
                    .mb_4()
                    .justify_end()
                    .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                        s.sort_open = false;
                        cx.notify();
                    }));
            for (i, name) in SORTS.iter().enumerate() {
                let key = format!("sort:{i}");
                options =
                    options.child(self.button(&key, &key, *name, None, self.sorting == i, cx));
            }
            body = body.child(options);
        }
        if self.smart.editor.is_some()
            || self.wizard > 0
            || (vine_view && (self.reviewing || self.inspect_match.is_some()))
        {
        } else if info {
            let i = self.selected.unwrap();
            body = col()
                .id("issue-workspace")
                .size_full()
                .min_w_0()
                .p_4()
                .overflow_y_scroll()
                .child(self.issue_view(
                    i,
                    issue_heading.as_deref().unwrap(),
                    width - 232. - 32. * self.look.font as f32 / 16.,
                    f32::from(w.viewport_size().height),
                    cx,
                ));
        } else if self.tab == 0 && collection::special(&self.scope) {
            body = col()
                .id(SharedString::from(format!(
                    "collection-{}-{}",
                    self.scope, self.collection.key
                )))
                .size_full()
                .min_w_0()
                .p_4()
                .overflow_y_scroll()
                .child(self.collection_panel(&visible, width - 270., cx));
        } else if self.tab == 2 && self.organizing && !self.detail {
            body = col()
                .id("organize-workspace")
                .size_full()
                .min_w_0()
                .p_4()
                .overflow_y_scroll()
                .child(self.workflow_panel(cx));
        } else if bin {
            body = body.child(self.recycle_panel(cx));
        } else if count == 0 {
            body = body.child(label(
                if self.books.is_empty() {
                    "Use Manage to choose a test folder and scan it."
                } else {
                    "No matching issues."
                },
                16.,
                p.muted,
            ))
        } else if self.detail {
            let i = self.selected.unwrap();
            let b = &self.books[i];
            let fav = b["favorite"] == true;
            let read = b["read"] == true;
            let mut data = col()
                .gap_3()
                .flex_1()
                .child(title(
                    format!(
                        "{}   /   VOLUME {}",
                        text(b, "pub").to_uppercase(),
                        text(b, "vol")
                    ),
                    13.,
                    p.accent,
                ))
                .child(title(name(b), 30., p.ink))
                .child(label(text(b, "title").to_owned(), 19., p.ink))
                .child(label(
                    format!(
                        "{}   ·   {} pages   ·   {} MB   ·   {}",
                        text(b, "year"),
                        text(b, "pages"),
                        b["mb"],
                        text(b, "format")
                    ),
                    14.,
                    p.muted,
                ));
            for (k, v) in [("Writer", "writer"), ("Source File", "file")] {
                data = data.child(title(k, 12., p.muted)).child(label(
                    text(b, v).to_owned(),
                    15.,
                    p.ink,
                ))
            }
            if self.vine["jobs"][b["id"].to_string()]["state"] == "matched" {
                data = data.child(self.button(
                    "fix-match",
                    "fix-match",
                    "Fix Match",
                    Some(IconName::Search),
                    true,
                    cx,
                ));
            }
            body = body.child(
                row()
                    .items_start()
                    .rounded_lg()
                    .bg(rgb(p.panel))
                    .p_4()
                    .gap_6()
                    .child(img(self.images[i].clone()).w(px(275.)).h(px(426.)))
                    .child(
                        data.child(
                            row()
                                .flex_wrap()
                                .child(self.button(
                                    "favorite",
                                    "favorite",
                                    "Favourite",
                                    None,
                                    fav,
                                    cx,
                                ))
                                .child(self.button(
                                    "read",
                                    "read",
                                    if read { "Mark Unread" } else { "Mark Read" },
                                    None,
                                    read,
                                    cx,
                                )),
                        ),
                    ),
            );
        } else {
            let n = self.smart.chosen.len();
            let mut bar = row().flex_wrap().flex_shrink_0().mb_2().child(self.button(
                "sel-all",
                "sel-all",
                "Select All",
                None,
                false,
                cx,
            ));
            if n == 0 {
                bar = bar.child(label(
                    "Ctrl-click to select issues  ·  Shift-click for a range",
                    13.,
                    p.muted,
                ));
            } else {
                let tools = row()
                    .flex_wrap()
                    .gap_1()
                    .child(title(format!("{n} selected"), 14., p.accent).pl_2())
                    .child(self.button("sel-clear", "sel-clear", "Clear", None, false, cx))
                    .child(div().w(px(1.)).h(px(20.)).bg(rgb(p.line)))
                    .child(self.comic_buttons(cx));
                actions = Some(
                    row()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_3()
                        .justify_center()
                        .child(
                            tools
                                .id("floating-tools")
                                .occlude()
                                .px_2()
                                .py_1()
                                .bg(rgb(p.panel))
                                .border_1()
                                .border_color(rgb(p.line))
                                .rounded_xl()
                                .shadow_lg(),
                        ),
                );
            }
            body = body.child(
                bar.w_full()
                    .id("selection-space")
                    .on_click(cx.listener(|s, _, w, cx| s.clear_background(w, cx))),
            );
            let compact = self.look.compact;
            let gap = if compact { 10. } else { 16. };
            let available = width - 232. - 32. * self.look.font as f32 / 16.;
            let columns = (available / (self.zoom.read(cx).value().start() + gap))
                .floor()
                .max(1.);
            let tile = ((available - 2.) / columns - gap).floor().max(90.);
            let mut grid = div()
                .flex()
                .flex_wrap()
                .gap(px(if self.tab == 2 || self.list_view {
                    3.
                } else {
                    gap
                }))
                .w_full()
                .flex_shrink_0();
            for i in visible {
                let b = &self.books[i];
                let picked = self.smart.contains(b)
                    || (vine_view && self.smart.chosen.is_empty() && Some(i) == self.selected);
                let key = format!("pick:{i}");
                let title_color = if picked && self.tab != 2 && !self.list_view {
                    0xffffff
                } else {
                    p.ink
                };
                let mut cell = self
                    .button(&key, &key, "", None, false, cx)
                    .p_1()
                    .items_start()
                    .gap_1();
                if self.tab == 2 || self.list_view {
                    cell = cell
                        .w_full()
                        .border_l_2()
                        .border_color(rgb(if picked { p.accent } else { p.panel }))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(rgb(if picked {
                            appearance::mix(p.panel, p.accent, 30)
                        } else {
                            p.panel
                        }))
                        .items_center()
                        .gap_3()
                        .child(img(self.images[i].clone()).w(px(32.)).h(px(49.)))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(title(name(b), 14., title_color).truncate())
                                .child(label(text(b, "file").to_owned(), 12., p.muted).truncate()),
                        )
                        .child(
                            label(
                                if text(b, "vol").is_empty() {
                                    String::new()
                                } else {
                                    format!("Vol. {}", text(b, "vol"))
                                },
                                13.,
                                p.muted,
                            )
                            .w(px(72.)),
                        )
                        .child(
                            label(format!("{} pages", text(b, "pages")), 13., p.muted).w(px(68.)),
                        )
                        .child(label(format!("{} MB", b["mb"]), 13., p.muted).w(px(88.)))
                        .child(title(
                            if self.vine_open && self.tab == 2 {
                                match self.vine["jobs"][b["id"].to_string()]["state"].as_str() {
                                    Some("matched") => "Matched",
                                    Some("pending") => "Pending",
                                    Some("review") => "Review",
                                    _ => "Unmatched",
                                }
                            } else if shelves::partial(b) {
                                "In progress"
                            } else if b["read"] == true {
                                "Read"
                            } else {
                                "Unread"
                            },
                            13.,
                            p.accent,
                        ));
                } else {
                    cell = cell
                        .flex_col()
                        .gap(px(if compact { 0. } else { 4. }))
                        .w(px(tile))
                        .when(picked, |card| card.bg(rgb(self.icon_colour())))
                        .child(
                            div()
                                .w_full()
                                .rounded_md()
                                .overflow_hidden()
                                .border_2()
                                .border_color(rgb(if picked { p.accent } else { p.bg }))
                                .relative()
                                .child(
                                    img(self.images[i].clone())
                                        .w_full()
                                        .h(px((tile - 12.) * 1.55))
                                        .rounded_sm(),
                                )
                                .when(shelves::partial(b), |card| {
                                    let fraction = (b["progress"].as_u64().unwrap_or(0) as f32
                                        + 1.)
                                        / text(b, "pages").parse::<f32>().unwrap_or(1.).max(1.);
                                    card.child(
                                        title(shelves::position(b), 12., 0xffffff)
                                            .absolute()
                                            .bottom(px(4.))
                                            .right_0()
                                            .rounded_tl_lg()
                                            .px_2()
                                            .py_1()
                                            .bg(rgba(0x101216e6)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom_0()
                                            .left_0()
                                            .w_full()
                                            .h(px(4.))
                                            .bg(rgb(0x353942))
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(relative(fraction.min(1.)))
                                                    .bg(rgb(p.accent)),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            title(text(b, "series").to_owned(), 14., title_color)
                                .mt(px(if compact { 2. } else { 4. }))
                                .line_height(rems(if compact { 1.08 } else { 1.31 })),
                        )
                        .child(
                            label(
                                format!(
                                    "#{}{}{}",
                                    issue(b),
                                    if self.look.year && !text(b, "year").is_empty() {
                                        format!("  ·  {}", text(b, "year"))
                                    } else {
                                        String::new()
                                    },
                                    if b["favorite"] == true { "   ★" } else { "" }
                                ),
                                13.,
                                if picked { 0xffffff } else { p.muted },
                            )
                            .line_height(rems(if compact {
                                1.
                            } else {
                                1.22
                            })),
                        );
                }
                grid = grid.child(cell)
            }
            if self.tab != 2 && !self.list_view {
                grid = grid.on_scroll(cx.listener(move |s, event: &ScrollEvent, w, cx| {
                    let dy = match event.delta {
                        ScrollDelta::Lines(v) => v.y,
                        ScrollDelta::Pixels(v) => f32::from(v.y),
                    };
                    if !event.modifiers.control || dy == 0. {
                        return;
                    }
                    cx.stop_propagation();
                    let old = s.zoom.read(cx).value().start();
                    // Advance far enough to change the rendered column count on narrow windows.
                    let mut next = old;
                    while (available / (next + gap)).floor().max(1.) == columns {
                        let step = (next + 4. * dy.signum()).clamp(116., 284.);
                        if step == next {
                            break;
                        }
                        next = step;
                    }
                    s.zoom
                        .update(cx, |slider, cx| slider.set_value(next, w, cx));
                    cx.notify();
                }));
            }
            body = body.child(
                col()
                    .id("comic-space")
                    .w_full()
                    .flex_grow(1.)
                    .flex_shrink_0()
                    .child(self.drag_grid(grid, cx))
                    .child(
                        div()
                            .id("grid-bottom")
                            .test_support()
                            .h(px(76.))
                            .flex_shrink_0(),
                    )
                    .on_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                        if let ClickEvent::Mouse(m) = e {
                            let d = m.up.position - m.down.position;
                            if d.x.abs().max(d.y.abs()) < px(5.) && !e.is_right_click() {
                                s.clear_background(w, cx);
                            }
                        }
                    })),
            )
        }
        let p = self.frame_palette();
        let mut foot = row()
            .px_5()
            .h(px(36.))
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .child(title("Test Library", 13., p.accent))
            .child(
                label(
                    if self.notice.is_some() && self.running.is_none() {
                        String::new()
                    } else {
                        self.running.clone().unwrap_or_else(|| self.status.clone())
                    },
                    13.,
                    p.muted,
                )
                .min_w_0()
                .truncate(),
            );
        if let Some(id) = &self.undo {
            foot = foot.child(self.button(
                "undo",
                &format!("restore:{id}"),
                "Undo",
                Some(IconName::Undo),
                true,
                cx,
            ))
        }
        if self.running.is_some() && !self.activity {
            foot = foot.child(self.meter.summary(p, false).flex_1().min_w_0());
        }
        let reviews = self.review_count();
        if reviews > 0 && !self.reviewing && self.wizard == 0 && !self.activity {
            foot = foot.child(
                self.button(
                    "review-notice",
                    "queue-open",
                    format!("{reviews} to review"),
                    None,
                    true,
                    cx,
                )
                .flex_shrink_0(),
            );
        }
        if let Some(note) = &self.notice {
            foot = foot
                .child(
                    self.button("notice-open", "notice-open", note.clone(), None, true, cx)
                        .flex_shrink_0(),
                )
                .child(self.button(
                    "notice-dismiss",
                    "notice-dismiss",
                    "",
                    Some(IconName::X),
                    false,
                    cx,
                ));
        }
        let p = self.palette();
        let activity = self.activity_panel(cx);
        let mut alerts = col().flex_shrink_0();
        if !self.activity
            && let Some(reason) = activity::warning(&self.vine["usage"])
        {
            alerts = alerts.child(
                row()
                    .px_4()
                    .bg(rgb(p.panel))
                    .child(title(
                        reason,
                        13.,
                        if self.dark { 0xff9baa } else { 0xb82240 },
                    ))
                    .child(self.button(
                        "api-warning",
                        "api-warning",
                        "View API Usage",
                        None,
                        true,
                        cx,
                    )),
            );
        }
        col()
            .relative()
            .track_focus(&self.grid_focus)
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| s.drag_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, cx| s.end_drag(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|s, _, _, cx| s.end_drag(cx)))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.ui.issue.opening.is_some() {
                    if e.keystroke.key == "escape" {
                        s.ui.issue.opening = None;
                        cx.notify();
                    }
                    return;
                }
                if s.ui.comic_menu.is_some() {
                    if e.keystroke.key == "escape" {
                        s.ui.comic_menu = None;
                        cx.notify();
                    }
                    return;
                }
                if s.shortcuts {
                    if matches!(e.keystroke.key.as_str(), "escape" | "f1") {
                        s.shortcuts = false;
                        cx.notify();
                    }
                    return;
                }
                if s.confirm || !s.ui.pending.is_empty() || !s.ui.convert.is_empty() {
                    if e.keystroke.key == "escape" {
                        s.confirm = false;
                        s.ui.pending.clear();
                        s.ui.remove_error = None;
                        s.ui.convert.clear();
                        cx.notify()
                    }
                    return;
                }
                if e.keystroke.key == "f1" && !e.is_held {
                    s.shortcuts = true;
                    cx.notify();
                    return;
                }
                if e.keystroke.key == "escape" {
                    s.basket.confirm = false;
                    s.scrape_popup = false;
                    s.ui.context = None;
                    if s.ui.info {
                        s.ui.info = false;
                        s.ui.issue = Default::default();
                        cx.notify();
                        return;
                    }
                    if s.scope == "Series" && !s.collection.key.is_empty() {
                        s.collection.reset();
                    }
                    s.sort_open = false;
                    s.end_drag(cx);
                    cx.notify();
                }
                if s.grid_focus.is_focused(w)
                    && s.smart.editor.is_none()
                    && !s.detail
                    && !s.ui.info
                    && !s.reviewing
                    && s.wizard == 0
                    && !s.look.open
                    && !collection::special(&s.scope)
                    && s.scope != "Recycle Bin"
                {
                    if e.keystroke.key == "delete" && !e.is_held {
                        s.ui.context = None;
                        if let Err(err) = s.request_delete(cx) {
                            s.status = err.to_string()
                        }
                        cx.notify()
                    } else if e.keystroke.modifiers.control && e.keystroke.key == "a" {
                        let _ = s.selection_action("sel-all", cx);
                    } else if e.keystroke.key == "escape" {
                        s.smart.clear();
                        cx.notify();
                    }
                }
                if e.keystroke.key == "escape" && s.smart.editor.is_some() {
                    s.smart.editor = None;
                    cx.notify();
                }
                if s.look.open && e.keystroke.key == "escape" {
                    s.look.open = false;
                    cx.notify();
                }
            }))
            .size_full()
            .bg(rgb(p.bg))
            .font_family("Inter")
            .text_color(rgb(p.ink))
            .child(head)
            .child(
                div().flex().flex_1().min_h_0().child(rail).child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .relative()
                        .child(body.flex_1().min_h_0())
                        .children(actions),
                ),
            )
            .child(activity)
            .child(alerts)
            .child(foot.child(div().flex_1()).child(label(
                concat!("v", env!("CARGO_PKG_VERSION")),
                12.,
                self.frame_palette().muted,
            )))
            .when(
                self.scrape_popup
                    && self.running.as_deref() == Some("Comic Vine")
                    && !self.activity
                    && !self.reviewing,
                |root| root.child(self.scrape_card(cx)),
            )
            .when_some(self.ui.comic_menu, |root, (point, context)| {
                root.child(self.comic_popup(point, context, info, w, cx))
            })
            .child(self.theme_picker(cx))
            .when(info && self.ui.issue.opening.is_some(), |r| {
                r.child(self.open_prompt(cx))
            })
            .when(self.shortcuts, |root| {
                root.child(shortcuts::panel(
                    false,
                    self.palette(),
                    cx.listener(|s, _, _, cx| {
                        s.shortcuts = false;
                        cx.notify();
                    }),
                ))
            })
            .when_some(self.ui.rect, |root, r| {
                root.child(
                    div()
                        .absolute()
                        .left(r.origin.x)
                        .top(r.origin.y)
                        .w(r.size.width)
                        .h(r.size.height)
                        .border_2()
                        .border_color(rgb(self.palette().accent))
                        .bg(rgba((self.palette().accent << 8) | 0x38)),
                )
            })
            .when(
                self.confirm || !self.ui.pending.is_empty() || !self.ui.convert.is_empty(),
                |root| root.child(self.modal(cx)),
            )
    }
}
fn startup_bounds(db: &Store, cx: &App) -> WindowBounds {
    restored_bounds(
        db.window_size().unwrap_or((1320, 880, false)),
        (940, 600),
        cx,
    )
}
fn restored_bounds(
    (width, height, maximized): (u32, u32, bool),
    minimum: (u32, u32),
    cx: &App,
) -> WindowBounds {
    let work = cx
        .primary_display()
        .map(|display| display.visible_bounds().size)
        .unwrap_or(size(px(1320.), px(880.)));
    let restored = size(
        px(width.max(minimum.0) as f32).min(work.width),
        px(height.max(minimum.1) as f32).min(work.height),
    );
    let bounds = Bounds::centered(None, restored, cx);
    if maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}
fn main() {
    if std::env::args().any(|arg| arg == "--sync-desktop-icon") {
        let result = (|| -> anyhow::Result<()> {
            let root = std::env::current_exe()?.with_file_name("ReforgedData");
            let db = root.join("Sandbox.sqlite3");
            let saved = if db.is_file() {
                let conn = rusqlite::Connection::open_with_flags(
                    db,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )?;
                let raw: String = conn.query_row(
                    "SELECT coalesce((SELECT value FROM settings WHERE key='appearance'),'{}')",
                    [],
                    |r| r.get(0),
                )?;
                serde_json::from_str(&raw)?
            } else {
                Value::Null
            };
            let i = appearance::NAMES
                .iter()
                .position(|name| saved["name"] == *name)
                .unwrap_or(0);
            let custom = saved["custom"].as_u64().unwrap_or(0x095fae) as u32;
            icons::desktop::sync(appearance::palette(i, false, custom).accent)
        })();
        if result.is_err() {
            std::process::exit(1);
        }
        return;
    }
    let Some(_instance) = instance::acquire().expect("Windows instance guard") else {
        return;
    };
    let db = Store::open().expect("Open isolated catalogue");
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let _ = cx
                .text_system()
                .add_fonts(vec![Cow::Borrowed(include_bytes!("../assets/Inter.ttf"))]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("ComicRack Reforged".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_min_size: Some(size(px(940.), px(600.))),
                window_bounds: Some(startup_bounds(&db, cx)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |w, cx| {
                let view = cx.new(|cx| Library::new(db, w, cx));
                view.update(cx, |s, cx| {
                    if std::env::args().any(|a| a == "--offline-review") {
                        s.demo = true;
                        s.setup.page = 0;
                        s.tab = 2;
                        s.vine_open = true;
                        s.reviewing = true;
                        if let Err(e) = s.reload() {
                            s.status = e.to_string()
                        }
                    }
                    if s.books.is_empty() && s.setup.page == 0 {
                        s.start(Job::Scan(None), cx)
                    }
                });
                let weak = view.downgrade();
                w.on_window_should_close(cx, move |window, cx| {
                    if let Some(reader) = weak.upgrade().and_then(|v| v.read(cx).reader.clone()) {
                        reader.update(cx, |s, cx| s.request_close(window, cx));
                        return false;
                    }
                    weak.update(cx, |s, cx| {
                        if s.running.is_some() {
                            s.activity = true;
                            s.status =
                                "Waiting for the current job. Close again when it finishes.".into();
                            cx.notify();
                            false
                        } else {
                            let placement = window.window_bounds();
                            let normal = placement.get_bounds().size;
                            if let Err(e) = s.db.save_window_size(
                                f32::from(normal.width).round() as u32,
                                f32::from(normal.height).round() as u32,
                                matches!(placement, WindowBounds::Maximized(_)),
                            ) {
                                eprintln!("Could not save window size: {e}");
                            }
                            true
                        }
                    })
                    .unwrap_or(true)
                });
                view
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(test)]
mod ui {
    use super::{Library, Store};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AppContext, TestAppContext, px, size};
    #[gpui_kit::test]
    fn size_and_maximized_restore(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let db = Store::fixture();
            assert_eq!(db.window_size(), None);
            db.save_window_size(960, 610, true).unwrap();
            assert!(db.save_window_size(0, 0, false).is_err());
            assert_eq!(db.reader_size(), None);
            db.save_reader_size(680, 990, false).unwrap();
            assert_eq!(db.reader_size(), Some((680, 990, false)));
            assert_eq!(db.window_size(), Some((960, 610, true)));
            let placement = super::startup_bounds(&db, cx);
            assert!(matches!(placement, gpui_kit::WindowBounds::Maximized(_)));
            assert_eq!(placement.get_bounds().size, size(px(960.), px(610.)));
            db.save_window_size(30000, 20000, false).unwrap();
            let bounds = super::startup_bounds(&db, cx);
            assert!(matches!(bounds, gpui_kit::WindowBounds::Windowed(_)));
            assert!(bounds.get_bounds().size.width < px(30000.));
        })
    }
    #[gpui_kit::test]
    fn collection_walkthrough(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1280.), px(950.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick", cx);
            w.click("Dashboard", cx);
            assert_eq!(v.read(cx).scope, "Dashboard");
            w.click("stat-Series & volumes", cx);
            w.click("run-0", cx);
            assert!(!v.read(cx).collection.key.is_empty());
            let i = v.read(cx).collection.runs[0].books[0];
            w.click(
                gpui_kit::SharedString::from(format!("ci-file-local-{i}")),
                cx,
            );
            assert!(v.read(cx).ui.info);
            w.press("escape", cx);
            w.click("run-0", cx);
            w.click("tab-0", cx);
            w.click("tab-4", cx);
            assert_eq!(v.read(cx).ui.issue.tab, 4);
            v.update(cx,|s,cx|{
                s.books[i]["comicvine"]=serde_json::json!({"volume":7,"issue":101});
                s.collection.index(&s.books,serde_json::json!({"lists":{"7":{"at":reforged::now(),"items":[{"id":101,"number":"1"},{"id":102,"number":"2","cover":"https://example.invalid/cover.jpg"}]}}}));
                s.collection.select_run(i);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("ci-tab:2",cx);
            assert_eq!(v.read(cx).ui.issue.tab,4);
            assert!(v.read(cx).running.is_none());
            w.click("ci-tab:1",cx);
            w.press("escape", cx);
            w.click("Dashboard", cx);
            assert!(v.read(cx).collection.key.is_empty());
            v.update(cx,|s,cx|{
                let mut b=s.books[i].clone();
                b["id"]=9999.into();
                s.books.push(b);
                s.images.push(s.images[i].clone());
                s.collection.index(&s.books,serde_json::Value::Null);
                cx.notify();
            });
            w.click("Duplicates", cx);
            w.click(gpui_kit::SharedString::from(format!("ci-keep:{i}")),cx);
            w.click("ci-review:0",cx);
            w.click("ci-cancel:0",cx);
            assert!(v.read(cx).ui.pending.is_empty());
            w.click("Filters", cx);
            w.click("ci-facet:6", cx);
            w.click("ci-option-0", cx);
            w.click("ci-clear:6", cx);
            w.click("All Comics", cx);
            assert_eq!(v.read(cx).scope, "All Comics");
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn publisher_walkthrough(cx: &mut TestAppContext) {
        // Opt-in snapshot beside a standalone test executable. Only preview and cancel.
        if std::env::var_os("REFORGED_WIZARD_SNAPSHOT").is_none() {
            return;
        }
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1320.), px(880.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::open().unwrap(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("look-settings", cx);
            w.click("pref-open", cx);
            w.click("pref-next", cx);
            assert_eq!(v.read(cx).setup.level(cx), 1);
            w.click("pref-next", cx);
            w.click("pref-preview", cx);
            w.render_frame(cx);
            let setup = &v.read(cx).setup;
            assert!(setup.show_excluded);
            assert_eq!(setup.items.len(), 73);
            assert_eq!(setup.items.iter().filter(|i| i.excluded).count(), 22);
            assert_eq!(
                setup
                    .items
                    .iter()
                    .filter(|i| i.publisher == "Unknown")
                    .count(),
                13
            );
            w.click("pref-cancel", cx);
            assert_eq!(v.read(cx).books.len(), 73);
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn workflow_snapshot(cx: &mut TestAppContext) {
        if std::env::var_os("REFORGED_WORKFLOW_QA").is_none() {
            return;
        }
        assert!(
            std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .ends_with("QA060")
        );
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1320.), px(880.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::open().unwrap(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(v.read(cx).books.len(), 69);
            assert!(v.read(cx).books.iter().all(|b| b["format"] == "CBZ"));

            w.right_click(gpui_kit::SharedString::from("list:6"), cx);
            w.click("menu-automation", cx);
            assert!(v.read(cx).organizing);
            if v.read(cx).flow.preview.is_some() {
                w.click("flow-edit", cx);
            }
            w.click("flow-filename", cx);
            w.click("flow-add:7", cx);
            assert!(
                v.read(cx).patterns[1]
                    .read(cx)
                    .value()
                    .ends_with("{writer}")
            );
            w.click("pref-layout-0", cx);
            w.click("flow-save", cx);
            assert!(
                v.read(cx).flow.saved.contains_key("list:6"),
                "{}",
                v.read(cx).flow.message
            );
            w.click("flow-preview", cx);
            let s = v.read(cx);
            let (batch, rows) = s.flow.preview.as_ref().unwrap();
            assert_eq!(rows.len(), 64);
            assert!(
                !batch.recipe.scrape
                    && !batch.recipe.convert
                    && batch.recipe.write
                    && batch.recipe.organize
            );
            for row in rows {
                if !row["warning"].is_null() {
                    println!("{}", row);
                }
            }
            assert_eq!(rows.iter().filter(|r| !r["warning"].is_null()).count(), 2);
            let result = s.db.run_batch(batch.clone(), &|_, _, _| {}).unwrap();
            println!("{}", result["workflow"]);
            for e in result["errors"].as_array().unwrap().iter().take(2) {
                println!("{e}");
            }
            assert_eq!(result["written"], 62);
            assert_eq!(result["moved"], 62);
            assert_eq!(result["skipped"], 2);
            assert_eq!(result["retry"].as_array().unwrap().len(), 2);
            v.update(cx, |s, _| {
                s.flow.preview = None;
                s.flow.result = Some(result);
                s.reload().unwrap();
            });
            w.render_frame(cx);
            w.click("flow-retry", cx);
            w.click("pref-layout-5", cx);
            w.click("flow-preview", cx);
            let s = v.read(cx);
            let (fallback, rows) = s.flow.preview.as_ref().unwrap();
            assert_eq!(rows.len(), 2);
            let result = s.db.run_batch(fallback.clone(), &|_, _, _| {}).unwrap();
            println!("{result}");
            assert_eq!(result["moved"], 2);
            assert_eq!(result["written"], 2);
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn chooser_snapshot(cx: &mut TestAppContext) {
        if std::env::var_os("REFORGED_CHOOSER_SNAPSHOT").is_none() {
            return;
        }
        assert!(
            std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .ends_with("ReviewHistoryQA/Test")
        );
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1320.), px(880.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::open().unwrap(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(v.read(cx).books.len(), 73);
            assert!(v.read(cx).books.iter().all(|b| b["format"] == "CBZ"));
            assert_eq!(v.read(cx).ui.removed.len(), 0);
            let target = gpui_kit::SharedString::from(format!(
                "list:{}",
                v.read(cx)
                    .lists
                    .iter()
                    .find(|l| l["name"] == "Unscraped")
                    .unwrap()["id"]
            ));
            w.right_click(target, cx);
            assert_eq!(v.read(cx).smart.order.len(), 12);
            w.click("menu-scrape", cx);
            assert!(v.read(cx).reviewing);
            assert_eq!(v.read(cx).queue().len(), 12);
            assert!(v.read(cx).running.is_none());
            w.render_frame(cx);
            let index = |title: &str, cx: &gpui_kit::App| {
                v.read(cx)
                    .books
                    .iter()
                    .position(|b| super::text(b, "series").starts_with(title))
                    .unwrap()
            };
            for (title, disk) in [("Archie Digital", false), ("The Great Death", true)] {
                w.click(
                    gpui_kit::SharedString::from(format!("pick:{}", index(title, cx))),
                    cx,
                );
                w.render_frame(cx);
                let next = v.read(cx).next_review_id().unwrap();
                w.click("review-delete", cx);
                assert_eq!(v.read(cx).ui.pending.len(), 1);
                if disk {
                    w.click("disk-remove", cx);
                    assert!(v.read(cx).ui.disk);
                }
                w.click("delete-confirm", cx);
                w.render_frame(cx);
                assert!(
                    v.read(cx).ui.pending.is_empty(),
                    "{:?}",
                    v.read(cx).ui.remove_error
                );
                assert_eq!(v.read(cx).books[v.read(cx).selected.unwrap()]["id"], next);
            }
            assert_eq!(v.read(cx).ui.removed.len(), 2);
            w.click(
                gpui_kit::SharedString::from(format!("pick:{}", index("Pop Kill", cx))),
                cx,
            );
            w.render_frame(cx);
            if !v.read(cx).chooser.open {
                w.click("raw-open", cx);
            }
            for heading in [
                "raw-sort-series",
                "raw-sort-publisher",
                "raw-sort-year",
                "raw-sort-year",
            ] {
                w.click(heading, cx);
                w.render_frame(cx);
            }
            v.update(cx, |s, cx| s.choose_action("raw-row-14", cx).unwrap());
            w.render_frame(cx);
            assert_eq!(v.read(cx).chooser.selected()["volume"]["id"], 177372);
            w.click("raw-wait", cx);
            assert_eq!(
                v.read(cx).vine["jobs"]["33"]["waiting_volume"]["id"],
                177372
            );
            w.click(
                gpui_kit::SharedString::from(format!("pick:{}", index("X-O Manowar", cx))),
                cx,
            );
            w.render_frame(cx);
            if !v.read(cx).chooser.open {
                w.click("raw-open", cx);
            }
            w.click("raw-wait", cx);
            assert_eq!(
                v.read(cx).vine["jobs"]["49"]["waiting_volume"]["id"],
                177686
            );
            for _ in 0..8 {
                w.click("skip-issue", cx);
                w.render_frame(cx);
            }
            assert!(v.read(cx).queue().is_empty());
            assert_eq!(v.read(cx).pass.count(super::Outcome::Deleted), 2);
            assert_eq!(v.read(cx).pass.count(super::Outcome::Waiting), 2);
            assert_eq!(v.read(cx).pass.count(super::Outcome::Skipped), 8);
            let waiting = reforged::smart::Rule::new("Matching Status", "Saved for Later");
            assert_eq!(
                v.read(cx).books.iter().filter(|b| waiting.test(b)).count(),
                2
            );
            w.click("finish-review", cx);
            w.click("recap-waiting", cx);
            assert_eq!(v.read(cx).pass.count(super::Outcome::Waiting), 2);
            w.click("recap-history", cx);
            assert_eq!(v.read(cx).pass.count(super::Outcome::Deleted), 2);
            assert_eq!(v.read(cx).pass.count(super::Outcome::Skipped), 8);
            assert_eq!(v.read(cx).pass.covers.len(), 12);
            w.click("review-skipped", cx);
            assert_eq!(v.read(cx).queue().len(), 8);
            w.click("skip-issue", cx);
            w.click("recap-history", cx);
            assert_eq!(v.read(cx).pass.count(super::Outcome::Skipped), 1);
            w.click("recap-older", cx);
            assert_eq!(v.read(cx).pass.covers.len(), 12);
            w.click("recap-filter-Deleted", cx);
            w.render_frame(cx);
            w.click("recap-bin", cx);
            assert_eq!(v.read(cx).counts["bin"], 4);
            w.click("recover-book:11", cx);
            w.click("recover-book:43", cx);
            assert_eq!(v.read(cx).ui.removed.len(), 0);
            w.click("trash-all", cx);
            w.click("trash-delete", cx);
            w.click("trash-cancel", cx);
            assert_eq!(v.read(cx).bin.len(), 2);
            w.click("trash-delete", cx);
            w.click("trash-confirm", cx);
            assert!(v.read(cx).bin.is_empty());
            assert_eq!(v.read(cx).books.len(), 73);
            w.click("Manage", cx);
            w.click("queue-open", cx);
            // Exercise the matched card with an existing saved result and no live API calls.
            let matched = v.update(cx, |s, _| {
                let i = s
                    .books
                    .iter()
                    .position(|b| b["matching_status"] == "Matched")
                    .unwrap();
                s.record_review(i, super::Outcome::Matched);
                i
            });
            w.click("recap-history", cx);
            assert_eq!(v.read(cx).pass.count(super::Outcome::Matched), 1);
            w.click("recap-item:0", cx);
            assert_eq!(v.read(cx).inspect_match, Some(matched));
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn converted_snapshot(cx: &mut TestAppContext) {
        if std::env::var_os("REFORGED_CONVERTED_SNAPSHOT").is_none() {
            return;
        }
        assert!(
            std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .ends_with("0.5.4/Test")
        );
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1320.), px(880.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::open().unwrap(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(v.read(cx).books.len(), 73);
            assert!(v.read(cx).books.iter().all(|b| b["format"] == "CBZ"));
            assert_eq!(v.read(cx).ui.removed.len(), 41);
            let target = gpui_kit::SharedString::from(format!(
                "list:{}",
                v.read(cx)
                    .lists
                    .iter()
                    .find(|l| l["name"] == "Unscraped")
                    .unwrap()["id"]
            ));
            w.right_click(target, cx);
            assert_eq!(v.read(cx).smart.order.len(), 20);
            w.click("menu-scrape", cx);
            assert!(v.read(cx).reviewing);
            assert_eq!(v.read(cx).queue().len(), 20);
            assert!(v.read(cx).running.is_none());
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn smart_snapshot(cx: &mut TestAppContext) {
        if std::env::var_os("REFORGED_LIST_SNAPSHOT").is_none() {
            return;
        }
        assert!(
            std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .ends_with("0.5.4/UITest")
        );
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1320.), px(880.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::open().unwrap(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(v.read(cx).books.len(), 73);
            w.double_click("pick:0", cx);
            assert!(v.read(cx).ui.info);
            w.click("back", cx);
            let convert = gpui_kit::SharedString::from(format!(
                "list:{}",
                v.read(cx)
                    .lists
                    .iter()
                    .find(|l| l["name"] == "Convert to CBZ")
                    .unwrap()["id"]
            ));
            w.right_click(convert.clone(), cx);
            w.click("menu-convert", cx);
            assert_eq!(v.read(cx).ui.convert.len(), 41);
            w.click("original-batch-delete", cx);
            assert_eq!(v.read(cx).ui.original, reforged::Original::Delete);
            assert_eq!(v.read(cx).db.original_policy(), reforged::Original::Recycle);
            w.click("cancel", cx);
            w.right_click(convert, cx);
            w.click("toolbar-space", cx);
            assert!(v.read(cx).ui.context.is_none());
            w.click("All Comics", cx);
            w.drag_to("pick:0", "pick:2", cx);
            assert_eq!(v.read(cx).smart.chosen.len(), 3);
            w.press("delete", cx);
            assert_eq!(v.read(cx).ui.pending.len(), 3);
            w.click("cancel", cx);
            assert_eq!(v.read(cx).books.len(), 73);
            w.click("pick:0", cx);
            w.press("delete", cx);
            let id = v.read(cx).books[0]["id"].as_i64().unwrap();
            w.click("delete-confirm", cx);
            assert_eq!(v.read(cx).books.len(), 72, "{}", v.read(cx).status);
            w.click("bin", cx);
            w.click(
                gpui_kit::SharedString::from(format!("recover-book:{id}")),
                cx,
            );
            assert_eq!(v.read(cx).books.len(), 73, "{}", v.read(cx).status);
            w.click("All Comics", cx);
            w.click("sl-new", cx);
            w.click("sl-name", cx);
            w.input("To Be Imported", cx);
            w.click("sl-value:0", cx);
            w.click("sl-value:0:CBZ", cx);
            w.click("sl-add", cx);
            w.click("sl-field:1", cx);
            w.click("sl-field:1:Comic Vine ID", cx);
            w.click("sl-op:1", cx);
            w.click("sl-op:1:Is Not", cx);
            w.click("sl-save", cx);
            assert_eq!(v.read(cx).smart.order.len(), 26, "{}", v.read(cx).status);
            let list = gpui_kit::SharedString::from(v.read(cx).scope.clone());
            w.right_click(list.clone(), cx);
            w.click("menu-edit", cx);
            assert!(v.read(cx).smart.editor.is_some());
            w.click("sl-cancel", cx);
            w.click(list.clone(), cx);
            w.press("delete", cx);
            assert!(v.read(cx).confirm);
            w.press("delete", cx);
            assert!(v.read(cx).confirm);
            w.click("cancel", cx);
            w.right_click(list, cx);
            w.click("menu-delete", cx);
            assert!(v.read(cx).confirm);
            w.click("delete-confirm", cx);
            w.click("sl-new", cx);
            w.click("sl-name", cx);
            w.input("Archive check", cx);
            w.click("sl-save", cx);
            assert_eq!(v.read(cx).smart.order.len(), 41, "{}", v.read(cx).status);
            w.click("sel-all", cx);
            assert_eq!(v.read(cx).smart.chosen.len(), 41);
            w.click("list", cx);
            w.click("sel-clear", cx);
            let first = v.read(cx).smart.order[0];
            w.click(gpui_kit::SharedString::from(format!("pick:{first}")), cx);
            assert_eq!(v.read(cx).smart.chosen.len(), 1);
            let pick = |i: usize| gpui_kit::SharedString::from(format!("pick:{i}"));
            let order = v.read(cx).smart.order.clone();
            w.click_with_modifiers(
                pick(order[3]),
                gpui_kit::Modifiers {
                    shift: true,
                    ..Default::default()
                },
                cx,
            );
            assert_eq!(v.read(cx).smart.chosen.len(), 4);
            w.click_with_modifiers(
                pick(order[1]),
                gpui_kit::Modifiers {
                    control: true,
                    ..Default::default()
                },
                cx,
            );
            assert_eq!(v.read(cx).smart.chosen.len(), 3);
            w.press("escape", cx);
            assert!(v.read(cx).smart.chosen.is_empty());
            w.press("ctrl-a", cx);
            assert_eq!(v.read(cx).smart.chosen.len(), 41);
            w.click("grid", cx);
            assert_eq!(v.read(cx).smart.chosen.len(), 41);
            let target = gpui_kit::SharedString::from(v.read(cx).scope.clone());
            w.right_click(target, cx);
            w.click("menu-edit", cx);
            w.click("sl-value:0", cx);
            w.click("sl-value:0:CBZ", cx);
            w.click("sl-save", cx);
            assert_eq!(v.read(cx).smart.order.len(), 32);
            assert!(v.read(cx).smart.chosen.is_empty());
            let target = gpui_kit::SharedString::from(v.read(cx).scope.clone());
            w.right_click(target, cx);
            w.click("menu-edit", cx);
            w.click("sl-add", cx);
            w.click("sl-field:1", cx);
            w.click("sl-field:1:Read", cx);
            w.click("sl-value:1", cx);
            w.click("sl-value:1:No", cx);
            w.click("sl-save", cx);
            w.click("reverse", cx);
            v.update(cx, |s, _| {
                let order = s.smart.order.clone();
                assert_eq!(order.len(), 32);
                s.smart.select(&s.books, order[1], false, false);
                s.smart.select(&s.books, order[4], false, true);
                assert_eq!(s.smart.chosen.len(), 4);
                s.smart.select(&s.books, order[2], true, false);
                assert_eq!(s.smart.chosen.len(), 3);
                assert!(s.smart.contains(&s.books[order[3]]));
            });
            w.click("sel-all", cx);
            w.click("sel-read", cx);
            assert_eq!(v.read(cx).smart.order.len(), 0);
            assert!(v.read(cx).smart.chosen.is_empty());
            assert_eq!(v.read(cx).counts["Unread"], 41);
            let target = gpui_kit::SharedString::from(v.read(cx).scope.clone());
            w.right_click(target, cx);
            w.click("menu-edit", cx);
            w.click("sl-any", cx);
            w.click("sl-save", cx);
            assert_eq!(v.read(cx).smart.order.len(), 73);
            let target = gpui_kit::SharedString::from(v.read(cx).scope.clone());
            w.right_click(target, cx);
            w.click("menu-delete", cx);
            w.click("delete-confirm", cx);
            w.click("undo", cx);
            let db = Store::open().unwrap();
            let l = db.call("lists", &[]).unwrap();
            let q =
                reforged::smart::Query::from_list(l.as_array().unwrap().last().unwrap()).unwrap();
            assert!(q.any);
            assert_eq!(q.rules.len(), 2);
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn issue_navigation_and_edits(cx: &mut TestAppContext) {
        use std::io::Write;
        let db = Store::fixture();
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join("ReforgedData/Inbox");
        std::fs::create_dir_all(&root).unwrap();
        let folder = tempfile::tempdir_in(root).unwrap();
        for n in 1..=10 {
            let mut z = zip::ZipWriter::new(
                std::fs::File::create(folder.path().join(format!("Example {n}.cbz"))).unwrap(),
            );
            for page in 0..4 {
                z.start_file(
                    format!("{page}.png"),
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
                z.write_all(include_bytes!("../assets/icon.png")).unwrap();
            }
            z.finish().unwrap();
        }
        db.scan(Some(folder.path()), &|_, _, _| {}).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1140.), px(880.)), |w, cx| {
            let v = cx.new(|cx| Library::new(db, w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick", cx);
            w.click("list", cx);
            w.click("pick:0", cx);
            w.right_click("pick:1", cx);
            w.click("toolbar-space", cx);
            assert!(v.read(cx).ui.comic_menu.is_none());
            assert!(v.read(cx).smart.chosen.is_empty());
            w.click("grid", cx);
            w.click("pick:0", cx);
            w.right_click("pick:1", cx);
            assert_eq!(v.read(cx).selected, Some(1));
            assert_eq!(v.read(cx).smart.chosen.len(), 1);
            w.click("cmd-sel-fav", cx);
            assert_eq!(v.read(cx).books[1]["favorite"], true);
            assert_ne!(v.read(cx).books[0]["favorite"], true);
            w.click("sel-unfav", cx);
            w.drag_to("pick:0", "pick:2", cx);
            w.right_click("pick:1", cx);
            assert_eq!(v.read(cx).smart.chosen.len(), 3);
            w.click("cmd-sel-fav", cx);
            assert!(v.read(cx).books[..3].iter().all(|b| b["favorite"] == true));
            w.click("sel-unfav", cx);
            w.click("comic-more", cx);
            assert!(v.read(cx).ui.comic_menu.is_some());
            w.press("escape", cx);
            assert!(v.read(cx).ui.comic_menu.is_none());
            w.click("details", cx);
            w.click("issue-more", cx);
            w.click("cmd-flow-quick", cx);
            assert_eq!(v.read(cx).flow.preview.as_ref().unwrap().0.books.len(), 1);
            w.click("Library", cx);
            w.click("All Comics", cx);
            w.double_click("pick:0", cx);
            w.scroll(
                "cover-strip",
                gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -1.)),
                cx,
            );
            assert_eq!(v.read(cx).selected, Some(0));
            w.click("issue-more", cx);
            w.press("escape", cx);
            assert!(v.read(cx).ui.info);
            w.click("thumb-7", cx);
            w.click("sel-fav", cx);
            assert_eq!(
                v.read(cx).favourite_action(true),
                ("sel-unfav", "Favourite")
            );
            w.click("sel-unfav", cx);
            assert_eq!(v.read(cx).favourite_action(true), ("sel-fav", "Favourite"));
            w.click("sel-read", cx);
            assert_eq!(v.read(cx).books[7]["read"], true);
            w.click("sel-unread", cx);
            assert_eq!(v.read(cx).books[7]["read"], false);
            assert_eq!(v.read(cx).selected, Some(7));
            w.scroll(
                "cover-strip",
                gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., 1.)),
                cx,
            );
            w.click("thumb-2", cx);
            w.click("issue-left", cx);
            w.click("issue-left", cx);
            w.click("keys-app", cx);
            assert!(v.read(cx).shortcuts);
            w.press("escape", cx);
            assert!(!v.read(cx).shortcuts && v.read(cx).ui.info);
            w.click("issue-read", cx);
            w.click("issue-cancel-open", cx);
            assert!(v.read(cx).reader.is_none());
            w.click("issue-read", cx);
            w.click("issue-remember", cx);
            w.click("issue-inline", cx);
            assert_eq!(v.read(cx).db.reader_open_action(), "inline");
            assert!(v.read(cx).reader.is_some());
            let reader = v.read(cx).reader.clone().unwrap();
            w.click("reader-right", cx);
            assert_eq!(v.read(cx).counts["Keep Reading"], 1);
            assert_eq!(v.read(cx).books[0]["progress"], 1);
            reader.update(cx, |s, cx| s.fixture_pages(cx));
            assert_eq!(v.read(cx).books[0]["read"], false);
            w.click("reader-menu", cx);
            w.click("reader-goto-3", cx);
            assert_eq!(v.read(cx).counts["Keep Reading"], 0);
            assert_eq!(v.read(cx).books[0]["read"], true);
            assert_eq!(v.read(cx).db.call("books", &[]).unwrap()[0]["read"], true);
            assert_eq!(v.read(cx).counts["On Deck"], 1);
            w.click("reader-menu", cx);
            w.click("reader-goto-1", cx);
            assert_eq!(v.read(cx).counts["On Deck"], 0);
            assert_eq!(v.read(cx).counts["Keep Reading"], 1);
            assert_eq!(v.read(cx).books[0]["read"], false);
            let saved = v.read(cx).db.call("books", &[]).unwrap();
            assert_eq!(saved[0]["read"], false);
            assert_eq!(saved[0]["progress"], 1);
            w.press("end", cx);
            assert_eq!(v.read(cx).counts["Keep Reading"], 0);
            assert_eq!(v.read(cx).counts["On Deck"], 1);
            reader.update(cx, |s, cx| s.request_close(w, cx));
            w.render_frame(cx);
            w.click("reader-remember", cx);
            w.press("escape", cx);
            assert!(v.read(cx).db.reader_close_action().is_empty());
            reader.update(cx, |s, cx| s.request_close(w, cx));
            w.render_frame(cx);
            w.click("reader-remember", cx);
            w.click("reader-return", cx);
            assert!(v.read(cx).reader.is_none());
            assert_eq!(v.read(cx).db.reader_close_action(), "return");
            w.click("issue-read", cx);
            let reader = v.read(cx).reader.clone().unwrap();
            reader.update(cx, |s, cx| s.request_close(w, cx));
            assert!(v.read(cx).reader.is_none());
            w.render_frame(cx);
            w.click("issue-read", cx);
            w.click("reader-close", cx);
            assert!(v.read(cx).reader.is_none());
            w.click("issue-right", cx);
            assert_eq!(v.read(cx).selected, Some(1));
            w.click("thumb-2", cx);
            assert_eq!(v.read(cx).selected, Some(2));
            w.click("issue-left", cx);
            let before = std::fs::read(super::text(&v.read(cx).books[1], "path")).unwrap();
            w.click("issue-edit", cx);
            let input = v.read(cx).ui.issue.editing[2].clone();
            input.update(cx, |q, cx| q.set_value("New title", w, cx));
            w.click("issue-save", cx);
            let b = &v.read(cx).books[1];
            assert_eq!(b["title"], "New title");
            assert_eq!(std::fs::read(super::text(b, "path")).unwrap(), before);
            w.press("escape", cx);
            assert!(!v.read(cx).ui.info);
            w.click("look-settings", cx);
            w.click("look-reader-reset", cx);
            w.click("look-reader-ask", cx);
            assert!(v.read(cx).db.reader_close_action().is_empty());
            w.click("look-settings", cx);
            w.double_click("pick:0", cx);
            w.click("issue-read", cx);
            w.click("issue-window", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(cx.windows().len(), 2));
    }
    #[gpui_kit::test]
    fn desktop_workflow(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1320.), px(1040.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(v.read(cx).setup.page,1);
            assert_eq!(v.read(cx).setup.days,14);
            w.click("watch-folder",cx);
            assert!(v.read(cx).setup.watch);
            w.click("original-setup-keep",cx);
            assert_eq!(v.read(cx).setup.original,reforged::Original::Keep);
            w.click("pref-days-7",cx);
            w.click("pref-quick",cx);
            assert_eq!(v.read(cx).db.retention(),7);
            assert_eq!(v.read(cx).db.original_policy(),reforged::Original::Keep);
            assert!(v.read(cx).db.watching());
            assert_eq!(v.read(cx).db.rules().unwrap(),reforged::publishers::Rules::default());
            assert_eq!(v.read(cx).setup.page,0);
            w.click("look-settings",cx);
            w.click("bin-days-30",cx);
            assert_eq!(v.read(cx).db.retention(),30);
            w.click("pref-open",cx);
            assert_eq!(v.read(cx).setup.days,30);
            w.click("pref-days-14",cx);
            w.click("pref-next",cx);
            for i in [2,0,1] {
                w.click(gpui_kit::SharedString::from(format!("pref-level-{i}")),cx);
                assert_eq!(v.read(cx).setup.level(cx),i);
            }
            w.click("pref-next",cx);
            w.click("pref-keep",cx);
            w.click("pref-select",cx);
            w.click("pref-next",cx);
            for i in [1,2,3,4,0]{
                w.click(gpui_kit::SharedString::from(format!("pref-layout-{i}")),cx);
                for (input,want) in v.read(cx).patterns.iter().zip(reforged::organize::LAYOUTS[i].1){
                    assert_eq!(input.read(cx).value().as_ref(),want);
                }
            }
            w.click("pref-finish",cx);
            assert!(!v.read(cx).db.first_start().unwrap());
            let initial_rules=v.read(cx).db.rules().unwrap();
            let initial_patterns=v.read(cx).db.templates().unwrap();
            w.click("look-settings",cx);
            w.click("look-font-18",cx);
            for (key,page) in [("pref-matching",2),("pref-publishers",3),("pref-organize",4)]{
                w.click(key,cx);
                assert_eq!(v.read(cx).setup.page,page);
                w.click(match page{2=>"pref-level-2",3=>"pref-all",_=>"pref-layout-2"},cx);
                w.click("pref-cancel",cx);
                assert!(v.read(cx).look.open && v.read(cx).look.settings);
            }
            assert_eq!(v.read(cx).db.templates().unwrap(),initial_patterns);
            assert_eq!(v.read(cx).db.rules().unwrap(),initial_rules);
            assert_eq!(v.read(cx).setup.level(cx),1);
            w.click("pref-matching",cx);w.click("pref-level-2",cx);w.click("pref-finish",cx);
            assert_eq!(v.read(cx).setup.level(cx),2);
            assert_eq!(v.read(cx).db.rules().unwrap(),initial_rules);
            w.click("pref-publishers",cx);w.click("pref-all",cx);w.click("pref-finish",cx);
            assert_eq!(v.read(cx).db.rules().unwrap(),reforged::publishers::Rules::default());
            assert_eq!(v.read(cx).db.templates().unwrap(),initial_patterns);
            w.click("pref-organize",cx);w.click("pref-layout-2",cx);w.click("pref-finish",cx);
            assert_eq!(v.read(cx).db.templates().unwrap(),reforged::organize::LAYOUTS[2].1.map(String::from));
            assert_eq!(v.read(cx).look.summaries,["Relaxed","Include All","Series & Run"].map(String::from));
            assert_eq!(v.read(cx).setup.level(cx),2);
            w.click("look-reset",cx);w.click("look-close",cx);
            assert_eq!(v.read(cx).counts["Favorites"], 0);
            assert_eq!(v.read(cx).counts["pub:Example"], 1);
            w.click("look-menu",cx);
            for i in 0..super::appearance::NAMES.len(){
              w.click(gpui_kit::SharedString::from(format!("look-{i}")),cx);
              assert_eq!(v.read(cx).look.index,i);
            }
            w.click("look-apply",cx);
            w.click("look-hybrid",cx);
            assert!(v.read(cx).look.hybrid && !v.read(cx).dark);
            assert_ne!(v.read(cx).frame_palette().panel,v.read(cx).palette().panel);
            assert_eq!(v.read(cx).db.call("theme",&[]).unwrap(),"hybrid");
            v.update(cx,|s,_|s.reload().unwrap());
            assert!(v.read(cx).look.hybrid);
            w.click("look-system",cx);
            assert!(v.read(cx).look.system);
            w.click("look-dark",cx);
            assert!(v.read(cx).dark);
            w.click("look-light",cx);
            w.click("look-0",cx);
            w.click("look-close",cx);
            assert!(!v.read(cx).look.open);
            w.click("look-settings",cx);
            w.click("look-font-18",cx);
            w.click("look-cover-136",cx);
            w.click("look-roomy",cx);
            let saved=v.read(cx).db.call("appearance",&[]).unwrap();
            assert_eq!(saved["font"],18);
            assert_eq!(saved["compact"],false);
            assert_eq!(v.read(cx).zoom.read(cx).value().start(),136.);
            w.click("look-menu",cx);
            assert!(!v.read(cx).look.settings && v.read(cx).look.open);
            w.click("look-settings",cx);
            w.click("look-reset",cx);
            w.click("look-close",cx);
            assert!(v.read(cx).look.compact && !v.read(cx).look.open);
            {
                use gpui_kit::{ScrollEvent,ScrollDelta,point,Modifiers,InputEvent};
                for (control,dy,sign) in [(false,1.,0.),(true,1.,1.),(true,-1.,-1.)]{
                    w.render_frame(cx);
                    let before=v.read(cx).zoom.read(cx).value().start();
                    w.dispatch_event(ScrollEvent{position:point(px(310.),px(210.)),delta:ScrollDelta::Lines(point(0.,dy)),modifiers:Modifiers{control,..Default::default()},..Default::default()}.to_platform_input(),cx);
                    let after=v.read(cx).zoom.read(cx).value().start();
                    assert_eq!((after-before)*sign,(after-before).abs());
                    if control{assert_ne!(before,after)}
                }
            }
            for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 1.] {
                w.set_scale_factor(scale);
                w.render_frame(cx);
                assert_eq!(w.scale_factor(), scale);
                w.click("Favorites", cx);
                assert_eq!(v.read(cx).scope, "Favorites");
                for k in ["look-menu","look-dark","look-close"]{w.click(k,cx);}
                assert!(v.read(cx).dark);
                w.click("All Comics", cx);
                w.click("pick:0", cx);
                assert!(v.read(cx).selected.is_some());
                for k in ["look-menu","look-light","look-close"]{w.click(k,cx);}
                assert!(!v.read(cx).dark);
            }
            for button in [
                "list", "grid", "sort", "sort:1", "reverse", "activity", "dismiss",
            ] {
                w.click(button, cx);
            }
            for mode in ["list","grid"] {
                w.click(mode,cx);
                w.click("grid-bottom",cx);
                w.render_frame(cx);
                w.click("pick:0",cx);
                assert_eq!(v.read(cx).smart.chosen.len(),1,"mode {mode}");
                w.render_frame(cx);
                w.click("grid-bottom",cx);
                assert!(v.read(cx).smart.chosen.is_empty());
                w.render_frame(cx);w.double_click("pick:0",cx);
                assert!(v.read(cx).ui.info);
                for k in ["tab-3","tab-2","tab-1","tab-0","issue-edit","issue-cancel","tab-0","thumb-0","back"]{w.click(k,cx);}
                assert!(!v.read(cx).ui.info);
            }
            assert_eq!(v.read(cx).sorting, 1);
            assert!(v.read(cx).descending);
            assert!(!v.read(cx).activity);
            for button in [
                "pick:0",
                "details",
                "sel-fav",
                "sel-read",
                "back",
                "look-menu","look-dark","look-close",
                "Browse",
                "pub:Example",
                "Manage",
                "Library",
            ] {
                w.click(button, cx)
            }
            assert!(v.read(cx).dark);
            assert_eq!(v.read(cx).books[0]["favorite"], true);
            assert_eq!(v.read(cx).books[0]["read"], true);
            w.click("Manage", cx);
            v.update(cx,|s,cx|{
                s.running=Some("Comic Vine".into());
                s.meter.update(12,73,"The Amazing Spider-Man");
                s.meter.update(12,73,"Next request in 3s");
                s.history.insert(0,super::activity::Entry::finished("Scanning Folder",Some(&serde_json::json!({"books":73,"indexed":0,"cached":73,"ms":27})),"Scan results",&s.meter));
                cx.notify();
            });
            for scale in [1.,1.5,2.,2.5,1.] {
                w.set_scale_factor(scale);
                w.render_frame(cx);
                w.click("activity",cx);
                w.render_frame(cx);
                w.click("usage",cx);
                w.click("history-details",cx);
                w.render_frame(cx);
                assert!(v.read(cx).activity);
                w.click("dismiss",cx);
            }
            v.update(cx,|s,cx|{s.running=None;cx.notify();});
            v.update(cx,|s,cx|{s.notice=Some("Comic Vine paused".into());cx.notify();});
            w.render_frame(cx);
            w.click("notice-open",cx);
            assert!(v.read(cx).activity);
            assert!(v.read(cx).notice.is_none());
            w.render_frame(cx);
            w.click("dismiss",cx);
            w.click("exports",cx);
            assert!(v.read(cx).exporting);
            w.click("sources",cx);
            assert!(!v.read(cx).exporting);
            w.click("vine", cx);
            w.render_frame(cx);
            assert!(v.read(cx).vine_open);
            w.click("match-settings",cx);
            w.click("cv-mode", cx);
            assert!(v.read(cx).demo);
            v.update(cx,|s,cx|{
                let id=s.books[0]["id"].to_string();
                s.vine["jobs"][id]=serde_json::json!({"state":"matched","rows":[],"chosen":0});
                cx.notify();
            });
            w.render_frame(cx);
            w.click("matched-summary",cx);
            w.render_frame(cx);
            assert!(v.read(cx).matched_only);
            w.click("fix-match",cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).inspect_match,Some(0));
            w.click("cancel-fix",cx);
            w.render_frame(cx);
            assert!(v.read(cx).inspect_match.is_none());
            w.click("vine",cx);
            v.update(cx,|s,cx|{
                let id=s.books[0]["id"].to_string();
                s.vine["jobs"][&id]=serde_json::json!({"state":"review","rows":[{"issue":{"id":99,"issue_number":"1"}}],"reason":"Partial results · check manually"});
                s.scopes[&id]="one".into();
                let mut another=s.books[0].clone();another["id"]=99999.into();s.books.push(another);s.images.push(s.images[0].clone());
                let second="99999";
                s.scopes[second]="one".into();
                cx.notify();
            });
            w.render_frame(cx);
            v.update(cx,|s,cx|{s.running=Some("Comic Vine".into());cx.notify();});
            w.click("Library",cx);
            w.render_frame(cx);
            w.click("review-notice",cx);
            w.render_frame(cx);
            assert!(v.read(cx).reviewing);
            assert_eq!(v.read(cx).selected,Some(0));
            w.click("show-related",cx);
            assert!(v.read(cx).show_related);
            w.click("vine-run",cx);
            assert!(v.read(cx).apply_run);
            w.render_frame(cx);
            w.click("review-delete",cx);
            assert_eq!(v.read(cx).ui.pending.len(),1);
            w.press("escape",cx);
            assert!(v.read(cx).ui.pending.is_empty());
            w.click("skip-issue",cx);
            assert!(v.read(cx).reviewing && v.read(cx).queue().is_empty());
            assert_eq!(v.read(cx).review_count(),1);
            v.update(cx,|s,_|{s.running=None;s.books.pop();s.images.pop();});
            w.click("vine",cx);
            w.click("queue-open",cx);
            w.render_frame(cx);
            assert!(v.read(cx).reviewing);
            assert_eq!(v.read(cx).selected,None);
            w.click("vine",cx);
            assert!(!v.read(cx).reviewing);
            assert!(v.read(cx).vine_open);
            w.click("match-settings",cx);
            w.click("cv-mode", cx);
            w.click("sources",cx);
            assert!(!v.read(cx).vine_open);
            w.click("look-settings",cx);
            w.click("pref-open",cx);
            w.click("ce-start",cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).wizard,1);
            v.update(cx,|s,cx|{
                s.preview=Some(serde_json::json!({"preview":true,"records":2,"matched":1,"unmatched":1,"list_items":1,"unmatched_examples":["Other.cbz"]}));
                s.wizard=2;
                cx.notify();
            });
            w.render_frame(cx);w.click("ce-next",cx);
            assert_eq!(v.read(cx).wizard,3);
            w.click("ce-back",cx);w.click("ce-cancel",cx);
            assert_eq!(v.read(cx).wizard,0);
            assert!(v.read(cx).preview.is_none());
            w.click("organize", cx);
            assert!(v.read(cx).organizing);
            w.click("pref-filter",cx);
            assert_eq!(v.read(cx).setup.page,5);
            w.click("pref-invert",cx);
            w.click("pref-keep",cx);
            w.click("pref-select",cx);
            w.click("pref-cancel",cx);
            assert_eq!(v.read(cx).setup.page,0);
            w.click("save-patterns", cx);
            assert!(v.read(cx).db.removed().unwrap().is_empty());
            w.click("organize", cx);
            w.click("Library", cx);
            assert_eq!(v.read(cx).counts["Favorites"], 1);
            assert_eq!(v.read(cx).counts["Unread"], 0);
            w.click("query", cx);
            w.input("Demo", cx);
            w.click("save", cx);w.click("sl-save",cx);
            assert_eq!(v.read(cx).lists.len(), 3);
            let target=gpui_kit::SharedString::from(v.read(cx).scope.clone());
            w.right_click(target,cx);
            w.click("menu-delete", cx);
            assert!(v.read(cx).bin.is_empty());
            w.click("delete-confirm", cx);
            assert_eq!(v.read(cx).counts["bin"], 1);
            assert_eq!(v.read(cx).bin.len(), 1);
            w.click("undo", cx);
            assert_eq!(v.read(cx).counts["bin"], 0);
            v.update(cx,|s,_|{
                s.books=serde_json::from_value(serde_json::json!([{"id":1},{"id":2},{"id":3}])).unwrap();
                s.vine=serde_json::json!({"jobs":{"1":{"state":"review"},"2":{"state":"matched"},"3":{"state":"review"}}});
                s.selected=None;s.move_review(0);assert_eq!(s.selected,Some(0));
                s.move_review(1);assert_eq!(s.selected,Some(2));
                s.move_review(1);assert_eq!(s.selected,Some(2));
                s.vine["jobs"]["1"]["state"]="matched".into();
                s.move_review(0);assert_eq!(s.selected,Some(2));
                s.selected=None;s.reload().unwrap();
            });
            assert_eq!(v.read(cx).counts["list:3"], 1);
            assert_eq!(v.read(cx).lists.len(), 3);
        })
        .unwrap()
    }
}
