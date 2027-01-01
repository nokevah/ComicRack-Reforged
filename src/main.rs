#![windows_subsystem = "windows"]

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Icon, Theme, ThemeMode, TitleBar,
    input::{Input, InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
const RELEVANCE: usize = 5;
const RELEASE_DATE: usize = 6;
const SORTS: [&str; 7] = ["Library Order", "Series", "Year", "File Size", "Issue Number", "Relevance", "Release Date"];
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
mod drawer;
mod tag_editor;
mod icons;
mod shelves;
mod search_results;
mod navigation;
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
    drawer: drawer::Drawer,
    collection: collection::Collection,
    basket: recycle::Basket,
    chooser: chooser::Chooser,
    bin: Vec<Value>,
    counts: std::collections::HashMap<String, usize>,
    images: std::cell::RefCell<std::collections::VecDeque<(i64, String, Arc<Image>)>>,
    visits: navigation::Visits,
    grid_bar: navigation::Rail,
    workspace_bar: navigation::Rail,
    grid_scroll: UniformListScrollHandle,
    grid_columns: usize,
    logos: [Arc<Image>; 2],
    search: Entity<InputState>,
    search_hits: Option<search_results::Results>,
    match_group: Option<reforged::Category>,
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
    inactive_books: std::collections::HashSet<i64>,
    locations: Vec<std::path::PathBuf>,
    show_locations: bool,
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
        cx.observe_window_activation(window, |s, w, cx| {
            if !w.is_window_active() && s.ui.pan.take().is_some() { cx.notify(); }
        }).detach();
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
                .min(88.)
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
            drawer: drawer::Drawer::new(window,cx),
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
            search_hits: None,
            match_group: None,
            images: Default::default(),
            visits: Default::default(),
            grid_bar: Default::default(),
            workspace_bar: Default::default(),
            grid_scroll: UniformListScrollHandle::new(),
            grid_columns: 1,
            logos: [
                include_bytes!("../assets/light.png").as_slice(),
                include_bytes!("../assets/dark.png").as_slice(),
            ]
            .map(|b| Arc::new(Image::from_bytes(ImageFormat::Png, b.to_vec()))),
            dark: false,
            tab: 0,
            scope: "Dashboard".into(),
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
            inactive_books: Default::default(),
            locations: vec![],
            show_locations: false,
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

    const COVER_LIMIT: usize = 256;

    fn cover_image(&self, index: usize) -> Arc<Image> {
        let book = &self.books[index];
        let id = book["id"].as_i64().unwrap();
        let stamp = text(book, "stamp");
        let mut cache = self.images.borrow_mut();
        if let Some(pos) = cache.iter().position(|(key, version, _)| *key == id && version == stamp) {
            let hit = cache.remove(pos).unwrap();
            let image = hit.2.clone();
            cache.push_back(hit);
            return image;
        }
        let bytes = self.db.cover(id).unwrap_or_else(|_| include_bytes!("../assets/icon.png").to_vec());
        let kind = if bytes.starts_with(&[137, 80]) { ImageFormat::Png } else { ImageFormat::Jpeg };
        let image = Arc::new(Image::from_bytes(kind, bytes));
        if cache.len() >= Self::COVER_LIMIT {
            cache.pop_front();
        }
        cache.push_back((id, stamp.to_owned(), image.clone()));
        image
    }

    fn reload(&mut self) -> anyhow::Result<()> {
        let books = read_rows(&self.db, "books")?;
        // Invalidate stored indices if a scan or removal changed the catalogue.
        if self.books.len() != books.len() || self.books.iter().zip(&books).any(|(a,b)| a["id"] != b["id"]) {
            self.visits = Default::default();
        }
        self.drawer.tags=self.db.virtual_tags()?;
        self.books = books;
        self.search_hits = None;
        shelves::update(&mut self.books);
        self.drawer.invalidate();
        self.collection.index(&self.books, self.db.checklists()?);
        self.scopes = self.db.match_scopes()?;
        self.vine = self.db.call(
            "cv-status",
            &[if self.demo { "demo" } else { "live" }.into()],
        )?;
        if !self.demo {
            self.art.clear();
        }
        self.locations = self.db.library_locations()?;
        self.inactive_books = self.db.inactive_books()?;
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
        self.basket.covers.borrow_mut().clear();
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
            self.smart.queries.insert(id, rules);
        }
        self.smart.refresh_members(&self.books, &mut counts);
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
        if self.tab == 2 && self.inactive_books.contains(&b["id"].as_i64().unwrap_or_default()) {
            return false;
        }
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
            "Recently Released" => b["store_date"].is_string(),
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
        if k == "retry-metadata" {
            self.db.retry_metadata()?;
            self.status = "Metadata writes queued for retry".into();
            return Ok(());
        }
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
        if k.starts_with("fd-") {return self.drawer_action(k,w,cx);}
        if k=="Filters" {
            if self.tab==2 || self.scope=="Recycle Bin" || collection::special(&self.scope) || self.smart.editor.is_some() || self.ui.info || self.detail {
                self.act("All Comics",w,cx)?;
            }
            self.drawer.open=true;
            return Ok(());
        }
        if k.starts_with("ci-") {
            return self.collection_action(k, w, cx);
        }
        if matches!(k, "Dashboard" | "Series" | "Duplicates") {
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
            if !self.selected.is_some_and(|i| self.smart.order.contains(&i) && self.smart.contains(&self.books[i])) {
                return Ok(());
            }
            self.ui.issue = Default::default();
            self.ui.info = true;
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
                | "Recently Released"
                | "Dashboard"
                | "Series"
                | "Duplicates"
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
            "locations" => self.show_locations = !self.show_locations,
            "add-library" => self.choose_library(None,cx),
            key if key.starts_with("location-") => {
                anyhow::ensure!(self.running.is_none(), "Wait for the active task");
                let (op,index) = key.rsplit_once('-').unwrap();
                let path = self.locations.get(index.parse::<usize>()?).cloned()
                    .ok_or_else(|| anyhow::anyhow!("Location changed"))?;
                match op {
                    "location-scan" if path == self.db.folder()? => self.start(Job::Scan(Some(path)),cx),
                    "location-scan" => self.start(Job::Library(path),cx),
                    "location-relink" => self.choose_library(Some(path),cx),
                    "location-hide" => {
                        self.db.detach_library(&path)?;
                        self.smart.chosen.clear();
                        self.selected = None;
                        self.reload()?;
                        self.status = "Location removed from Library · Files unchanged".into();
                    }
                    _ => {}
                }
            }
            "pin-location" => {
                anyhow::ensure!(self.running.is_none(), "Wait for the active task");
                let keep = !self.locations.contains(&self.db.folder()?);
                self.db.keep_current_location(keep)?;
                self.locations = self.db.library_locations()?;
                self.status = if keep {
                    "Pinned · Books stay in Library when you change folders"
                } else {
                    "Unpinned · Books stay visible until you change folders"
                }.into();
            }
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
                self.images.borrow_mut().clear();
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
                } else if self.tab == 2 {
                    "Selected · Choose Issue Details to inspect"
                } else {
                    "Double-click a comic to open Issue Details"
                }
                .into()
            }
            "details" => self.detail = true,
            _ => {
                self.drawer.editing=None;
                self.clear_drawer(w,cx);
                self.drawer.open=false;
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
                if k == "Recently Released" {
                    self.sorting = RELEASE_DATE;
                    self.descending = true;
                }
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
    fn library_cell(&self, i: usize, tile: f32, vine_view: bool, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let compact = self.look.compact;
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
                .child(img(self.cover_image(i)).w(px(32.)).h(px(49.)))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(title(name(b), 14., title_color).truncate())
                        .child(label(if self.scope == "Recently Released" {
                            collection::release_caption(b)
                        } else { text(b, "file").to_owned() }, 12., p.muted).truncate())
                        .when(self.scope == "Search Results", |c| c.child(self.match_caption(i, false, tile))),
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
                            img(self.cover_image(i))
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
                    title(text(b, "series").to_owned(), 14., title_color).w_full().truncate()
                        .mt(px(if compact { 2. } else { 4. }))
                        .line_height(rems(if compact { 1.08 } else { 1.31 })),
                )
                .child(
                    label(
                        if self.scope == "Recently Released" {
                            collection::release_caption(b)
                        } else {
                            format!(
                                "#{}{}{}",
                                issue(b),
                                if self.look.year && !text(b, "year").is_empty() {
                                    format!("  ·  {}", text(b, "year"))
                                } else {
                                    String::new()
                                },
                                if b["favorite"] == true { "   ★" } else { "" }
                            )
                        },
                        13.,
                        if picked { 0xffffff } else { p.muted },
                    )
                    .w_full().truncate().line_height(rems(if compact {
                        1.
                    } else {
                        1.22
                    })),
                );
        }
        if self.scope == "Search Results" && !self.list_view && self.tab == 0 {
            cell = cell.child(self.match_caption(i, picked, tile));
        }
        cell.into_any_element()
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
            || matches!(id,"fd-save"|"fd-confirm"|"fd-toggle")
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
                || matches!(id, "Dashboard" | "Filters")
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
        if id.starts_with("trash-row-"){el=el.aria_label(if active{"Deselect item"}else{"Select item"});}
        if id.starts_with("fd-option-"){el=el.aria_label(key.splitn(3,':').last().unwrap_or_default().to_string());}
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
        self.search_page(&query, w, cx);
        if let Some((id,_))=&self.drawer.editing && self.scope!=format!("list:{id}") {
            self.drawer.editing=None;
            self.clear_drawer(w,cx);
        }
        // Scrolling should not repeat a full text search on every frame.
        if !query.trim().is_empty() && self.search_hits.as_ref().is_none_or(|hits| hits.query != *query) {
            self.search_hits = Some(search_results::Results::new(&query, &self.books));
        }
        if self.scope != "Search Results" || self.match_group.is_some_and(|g| self.search_hits.as_ref().is_none_or(|r| r.count(g) == 0)) {
            self.match_group = None;
        }
        let members = self.smart.members.get(&self.scope).filter(|_| self.tab != 2);
        let filterable=self.tab!=2 && !collection::special(&self.scope) && self.scope!="Recycle Bin";
        let accepts = |&i: &usize| {
            if let Some((_,source))=&self.drawer.editing {return source.test(&self.books[i]);}
            if let Some(flags) = members { return flags[i]; }
            let b = &self.books[i];
            self.in_view(b)
        };
        let mut visible: Vec<usize> = if !query.trim().is_empty() && let Some(hits) = &self.search_hits {
            hits.order.iter().copied().filter(|&i| hits.includes(i, self.match_group)).filter(accepts).collect()
        } else {
            (0..self.books.len()).filter(accepts).collect()
        };
        let unfiltered=visible.len();
        if filterable && (self.drawer.open || self.collection.root.count()>0) {
            self.drawer.filter(&self.books,&self.collection,&mut visible);
        }
        let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse::<f64>().ok());
        if self.sorting != RELEVANCE {
            visible.sort_by(|&i, &j| {
            let (a, b) = (&self.books[i], &self.books[j]);
            match self.sorting {
                RELEASE_DATE => collection::release_order(b, a),
                1 => text(a, "series")
                    .cmp(text(b, "series"))
                    .then_with(|| text(a, "vol").cmp(text(b, "vol")))
                    .then_with(|| {
                        number(&a["issue"]).partial_cmp(&number(&b["issue"])).unwrap_or(std::cmp::Ordering::Equal)
                    }),
                2 => number(&a["year"]).partial_cmp(&number(&b["year"])).unwrap_or(std::cmp::Ordering::Equal),
                4 => number(&a["issue"]).partial_cmp(&number(&b["issue"])).unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| text(a, "series").cmp(text(b, "series"))),
                3 => a["mb"]
                    .as_f64()
                    .partial_cmp(&b["mb"].as_f64())
                    .unwrap_or(std::cmp::Ordering::Equal),
                _ => i.cmp(&j),
            }.then_with(|| i.cmp(&j))
            });
        }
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
        if self.smart.order != visible {
            self.ui.pan = None;
            self.grid_scroll = UniformListScrollHandle::new();
            self.ui.bounds.borrow_mut().clear();
            self.smart.order.clone_from(&visible);
        }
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
        let heading=heading.to_owned();
        let show_filters=filterable && !info && !self.detail && self.smart.editor.is_none() && self.wizard==0;
        let drawer_open=show_filters && self.drawer.open;
        let drawer_width=380. * self.look.font as f32 / 16.;
        let overlay=width-drawer_width<820.;
        let reserved=if drawer_open && !overlay {drawer_width} else {0.};
        let drawer=drawer_open.then(||self.drawer_panel(count,drawer_width,cx));
        let issue_heading = info.then(|| heading.to_owned());
        let mut toolbar = row()
            .flex_wrap()
            .mb_2()
            .child(title(heading.to_owned(), 24., p.ink))
            .child(if self.scope == "Search Results" {
                let unit = if count == 1 { "result" } else { "results" };
                let total = if count >= 1000 { format!("{},{:03}", count / 1000, count % 1000) } else { count.to_string() };
                div().px_3().py_1().rounded_md().bg(rgb(p.tint))
                    .child(title(format!("{total} {unit}"), 18., p.accent))
            } else {
                div().child(label(if bin { format!("{} days for new deletions", self.db.retention()) }
                    else if show_filters && self.collection.root.count()>0{format!("{count} of {unfiltered} issues")}
                    else { format!("{} issues", count) }, 13., p.muted))
            })
            .child(
                div()
                    .id("toolbar-space")
                    .flex_1()
                    .h(px(18.))
                    .test_support()
                    .on_click(cx.listener(|s, _, w, cx| s.clear_background(w, cx))),
            );
        if show_filters {
            let n:usize=self.collection.root.count();
            toolbar=toolbar.child(self.button("fd-toggle","fd-toggle",if n==0{"Filters".to_owned()}else{format!("Filters · {n}")},Some(IconName::Search),drawer_open||n>0,cx));
        }
        if !query.trim().is_empty() && !bin && !self.detail && self.tab != 2 && self.collection.root.count()==0 {
            toolbar = toolbar.child(self.button(
                "save",
                "save",
                if self.match_group.is_some() { "Save full search as Smart List" } else { "Save as Smart List" },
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
                        .flex_wrap()
                        .rounded_md()
                        .bg(rgb(p.panel))
                        .border_1()
                        .border_color(rgb(p.line))
                        .child(self.button(
                            "sort",
                            "sort",
                            SORTS[self.sorting],
                            Some(IconName::ChevronDown),
                            self.sort_open,
                            cx,
                        ))
                        .when(self.sort_open, |mut choices| {
                            for (i, name) in SORTS.iter().enumerate() {
                                if i == self.sorting || (i == RELEASE_DATE && self.scope != "Recently Released") || (i == RELEVANCE && self.scope != "Search Results") { continue; }
                                let key = format!("sort:{i}");
                                choices = choices.child(self.button(&key, &key, *name, None, false, cx));
                            }
                            choices
                        })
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
                } else {
                    // Manage still uses its own file inspector.
                    toolbar = toolbar.child(self.button(
                        "details",
                        "details",
                        if width < 1090. { "Details" } else { "Issue Details" },
                        Some(IconName::FileText),
                        true,
                        cx,
                    ));
                }
            }
        }
        let mut actions = None;
        let workspace_scroll = w.use_keyed_state(SharedString::from(format!("body-scroll-{}-{}-{}-{}", self.tab, self.scope, self.ui.info, self.ui.issue.tab)), cx, |_, _| ScrollHandle::new()).read(cx).clone();
        self.record_visit(&workspace_scroll, cx);
        let mut show_workspace_bar = true;
        let mut body = col()
            .id("workspace")
            .size_full()
            .min_w_0()
            .p_4()
            .overflow_y_scroll()
            .child(toolbar.flex_shrink_0());
        if show_filters && (self.collection.root.count()>0 || self.drawer.editing.is_some()){body=body.child(self.chips(cx));}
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
                        .flex_wrap()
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
                        .child(self.button("locations", "locations", format!("Locations ({})", self.locations.len()), None, self.show_locations, cx))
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
                if self.show_locations {
                    let current = std::path::Path::new(&self.folder);
                    let mut panel = col().gap_2().p_3().mb_2().rounded_lg().bg(rgb(p.panel)).flex_shrink_0()
                        .child(row().flex_wrap().gap_2()
                            .child(title("Library locations", 16., p.ink))
                            .child(self.button("add-library","add-library","Add read-only folder",None,true,cx))
                            .child(self.button("pin-location","pin-location","Keep import folder in Library",None,
                                self.locations.iter().any(|r| r == current),cx)))
                        .child(label("Relink checks every file before switching folders. Removing a location leaves its files on disk.",13.,p.muted));
                    for (i,path) in self.locations.iter().enumerate() {
                        let mut line = row().gap_1().child(label(path.display().to_string(),13.,p.ink).min_w_0().flex_1().truncate());
                        for (action,name) in [("scan","Rescan"),("relink","Relink"),("hide","Remove location")] {
                            if action == "hide" && path == current { continue; }
                            let key = format!("location-{action}-{i}");
                            line = line.child(self.button(&key,&key,name,None,false,cx));
                        }
                        panel = panel.child(line);
                    }
                    body = body.child(panel);
                }
            }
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
            show_workspace_bar = self.scope != "Dashboard";
            body = col()
                .id(SharedString::from(format!(
                    "collection-{}-{}",
                    self.scope, self.collection.key
                )))
                .size_full()
                .min_w_0()
                .p_4()
                .overflow_y_scroll()
                .child(self.collection_panel(&visible, w, width - 270., cx));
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
                    .child(img(self.cover_image(i)).w(px(275.)).h(px(426.)))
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
            if self.scope == "Search Results" && let Some(results) = &self.search_hits {
                body = body.child(self.match_filters(results, cx));
            }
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
            }
            if n != 0 {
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
            let available = width - reserved - 232. - 14. - 32. * self.look.font as f32 / 16.;
            let columns = (available / (self.zoom.read(cx).value().start() + gap))
                .floor()
                .max(1.);
            let tile = ((available - 2.) / columns - gap).floor().max(74.);
            let list = self.tab == 2 || self.list_view;
            let across = if list { 1 } else { columns as usize };
            let spacing = if list { 3. } else { gap };
            if self.grid_columns != across {
                let bounds = self.ui.bounds.borrow();
                let viewport = self.grid_scroll.0.borrow().base_handle.bounds();
                let anchor = bounds.iter().find(|(index, rect)| {
                    viewport.intersects(rect) && self.selected.is_some_and(|i| self.smart.order.get(*index) == Some(&i))
                });
                let first = anchor.or_else(|| bounds.first()).map_or(0, |(index, _)| *index);
                let strategy = if anchor.is_some() { ScrollStrategy::Center } else { ScrollStrategy::Top };
                self.grid_columns = across;
                self.grid_scroll.scroll_to_item_strict(first / across, strategy);
            }
            let mut grid = div().w_full().flex_1().min_h(px(140.)).overflow_hidden();
            let scroll = self.grid_scroll.clone();
            let rows = count.div_ceil(across);
            let virtual_grid = uniform_list("library-rows", rows,
                cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                    s.ui.bounds.borrow_mut().clear();
                    range.map(|r| {
                        let first = r * across;
                        let mut row = div().flex().items_start().gap(px(spacing))
                            .w_full().pb(px(spacing));
                        for &i in s.smart.order.iter().skip(first).take(across) {
                            row = row.child(s.library_cell(i, tile, vine_view, cx));
                        }
                        s.drag_grid(row, first, cx)
                    }).collect()
                })
            ).track_scroll(&scroll).size_full();
            grid = grid.relative()
                .on_mouse_down(MouseButton::Middle, Self::pan_listener(scroll.0.borrow().base_handle.clone(), cx))
                .child(virtual_grid)
                .child(self.grid_bar.draw(scroll.0.borrow().base_handle.clone(), p));
            if self.tab != 2 && !self.list_view {
                let weak = cx.weak_entity();
                grid = grid.child(canvas(|_, _, _| (), move |bounds, _, w, _| {
                    w.on_mouse_event(move |event: &ScrollEvent, phase, w, cx| {
                    if !phase.capture() || !bounds.contains(&event.position) || !event.modifiers.control { return; }
                    cx.stop_propagation();
                    w.prevent_default();
                    let _ = weak.update(cx, |s, cx| {
                    let dy = match event.delta {
                        ScrollDelta::Lines(v) => v.y,
                        ScrollDelta::Pixels(v) => f32::from(v.y),
                    };
                    if dy == 0. {
                        return;
                    }
                    let old = s.zoom.read(cx).value().start();
                    // Advance far enough to change the rendered column count on narrow windows.
                    let mut next = old;
                    while (available / (next + gap)).floor().max(1.) == columns {
                        let step = (next + 4. * dy.signum()).clamp(88., 284.);
                        if step == next {
                            break;
                        }
                        next = step;
                    }
                    if old == next { return; }
                    s.zoom
                        .update(cx, |slider, cx| slider.set_value(next, w, cx));
                    cx.notify();
                    });
                    });
                }).absolute().inset_0());
            }
            body = body.child(
                col()
                    .id("comic-space")
                    .w_full()
                    .flex_1()
                    .min_h(px(160.))
                    .child(grid)
                    .child(div().id("grid-bottom").test_support().w(px(52.)).h(px(if n == 0 { 10. } else { 66. })).flex_shrink_0())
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
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|s, _, w, cx| s.navigate(false, w, cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|s, _, w, cx| s.navigate(true, w, cx)))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| s.drag_move(e, cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|s, _, _, cx| s.release_pan(cx)))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(|s, _, _, cx| s.release_pan(cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, cx| s.end_drag(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|s, _, _, cx| s.end_drag(cx)))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.drawer.saving {
                    if matches!(e.keystroke.key.as_str(),"escape"|"enter") {
                        if let Err(err)=s.drawer_action(if e.keystroke.key=="escape"{"fd-cancel"}else{"fd-confirm"},w,cx){s.status=err.to_string();}
                        cx.notify();
                    }
                    return;
                }
                if s.drawer.open && e.keystroke.key=="escape" && !s.ui.info && !s.detail && !s.look.open && !s.shortcuts && s.ui.pending.is_empty() && s.ui.convert.is_empty() && !s.confirm {
                    s.drawer.open=false;cx.notify();return;
                }
                if s.ui.pan.take().is_some() {
                    cx.notify();
                    if e.keystroke.key == "escape" { cx.stop_propagation(); return; }
                }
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
                        .child(body.track_scroll(&workspace_scroll)
                            .on_mouse_down(MouseButton::Middle, Self::pan_listener(workspace_scroll.clone(), cx))
                            .flex_1().min_h_0())
                        .children(show_workspace_bar.then(|| self.workspace_bar.draw(workspace_scroll, p)))
                        .children(actions),
                ).relative().when_some(drawer,|container,d| if overlay {
                    container.child(div().absolute().right_0().top_0().bottom_0().occlude().shadow_lg().child(d))
                }else{container.child(d)}),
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
            .when(self.drawer.saving,|root|root.child(self.save_dialog(cx)))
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
            .when(self.ui.pan.is_some(), |root| {
                let pointer = self.ui.pointer;
                let size = w.viewport_size();
                let follow = |pos: Pixels, edge: Pixels| {
                    if pos + px(56.) <= edge { pos + px(12.) } else { (pos - px(56.)).max(px(0.)) }
                };
                let p = self.palette();
                let mut marker = div().absolute().left(follow(pointer.x, size.width)).top(follow(pointer.y, size.height))
                    .size(px(40.)).rounded_full().shadow_md().bg(rgb(p.panel))
                    .border_1().border_color(rgb(p.muted));
                for (glyph,x,y) in [("▲",14.,2.),("▼",14.,26.),("◀",2.,14.),("▶",26.,14.)] {
                    marker = marker.child(div().absolute().left(px(x)).top(px(y)).size(px(10.))
                        .flex().justify_center().items_center().text_size(px(9.)).text_color(rgb(p.ink)).child(glyph));
                }
                marker = marker.child(div().absolute().left(px(16.)).top(px(16.)).size(px(6.)).rounded_full().bg(rgb(p.accent)));
                root.child(div().absolute().inset_0().size_full().occlude()
                    .child(marker)
                    .on_mouse_move(cx.listener(|s,e: &MouseMoveEvent,_,cx| s.drag_move(e,cx)))
                    .on_mouse_up(MouseButton::Middle, cx.listener(|s,_,_,cx| s.release_pan(cx)))
                    .on_any_mouse_down(cx.listener(|s,_,_,cx| {
                        s.ui.pan = None;
                        cx.stop_propagation();
                        cx.notify();
                    })))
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
fn save_geometry(db: &Store, reader: bool, w: &Window, bounds: WindowBounds, cx: &App) -> anyhow::Result<()> {
    let rect = bounds.get_bounds();
    let width = f32::from(rect.size.width).round() as u32;
    let height = f32::from(rect.size.height).round() as u32;
    let max = matches!(bounds, WindowBounds::Maximized(_));
    if reader { db.save_reader_size(width,height,max)?; }
    else { db.save_window_size(width,height,max)?; }
    if let Some(display) = w.display(cx) {
        let offset = rect.origin - display.visible_bounds().origin;
        db.save_window_origin(reader, &display.uuid()?.to_string(), offset.x.into(), offset.y.into())?;
    }
    Ok(())
}

fn fit_window(work: Bounds<Pixels>, requested: Size<Pixels>, offset: Option<Point<Pixels>>) -> Bounds<Pixels> {
    let fitted = size(requested.width.min(work.size.width), requested.height.min(work.size.height));
    let dx = work.size.width - fitted.width;
    let dy = work.size.height - fitted.height;
    let pos = offset.unwrap_or(point(dx * 0.5, dy * 0.5));
    Bounds::new(work.origin + point(pos.x.clamp(px(0.),dx),pos.y.clamp(px(0.),dy)), fitted)
}

fn startup_bounds(db: &Store, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    restored_bounds(db.window_size().unwrap_or((1320,880,false)), (940,600), db.window_origin(false), cx)
}

fn restored_bounds(
    (width, height, maximized): (u32, u32, bool),
    minimum: (u32, u32),
    origin: Option<(String, f32, f32)>,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>) {
    let saved = origin.as_ref().and_then(|(id,_,_)| cx.displays().into_iter()
        .find(|d| d.uuid().is_ok_and(|uuid| uuid.to_string() == *id)));
    let offset = saved.as_ref().and(origin).map(|(_,x,y)| point(px(x),px(y)));
    let display = saved.or_else(|| cx.primary_display());
    let work = display.as_ref().map(|d| d.visible_bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.),px(0.)), size(px(1320.),px(880.))));
    let rect = fit_window(work, size(px(width.max(minimum.0) as f32),px(height.max(minimum.1) as f32)),offset);
    let bounds = if maximized { WindowBounds::Maximized(rect) } else { WindowBounds::Windowed(rect) };
    (bounds, display.map(|d| d.id()))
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
            let (placement, display_id) = startup_bounds(&db, cx);
            let options = WindowOptions {
                display_id,
                titlebar: Some(TitlebarOptions {
                    title: Some("ComicRack Reforged".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_min_size: Some(size(px(940.), px(600.))),
                window_bounds: Some(placement),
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
                            if let Err(e) = save_geometry(&s.db, false, window, window.window_bounds(), cx) {
                                eprintln!("Could not save library placement: {e}");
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
            use gpui_kit::{Bounds, point};
            assert_eq!(db.window_size(), None);
            db.save_window_origin(true,"left",50.,30.).unwrap();
            db.save_window_origin(false,"right",90.,80.).unwrap();
            assert_eq!(db.window_origin(true), Some(("left".into(),50.,30.)));
            assert_eq!(db.window_origin(false), Some(("right".into(),90.,80.)));
            let work = Bounds::new(point(px(-1920.),px(40.)),size(px(1920.),px(1000.)));
            let req = size(px(800.),px(600.));
            assert_eq!(super::fit_window(work,req,Some(point(px(50.),px(30.)))).origin,point(px(-1870.),px(70.)));
            assert_eq!(super::fit_window(work,req,Some(point(px(-50.),px(800.)))).origin,point(px(-1920.),px(440.)));
            assert_eq!(super::fit_window(work,req,None).origin,point(px(-1360.),px(240.)));
            db.save_window_size(960, 610, true).unwrap();
            assert!(db.save_window_size(0, 0, false).is_err());
            assert_eq!(db.reader_size(), None);
            db.save_reader_size(680, 990, false).unwrap();
            assert_eq!(db.reader_size(), Some((680, 990, false)));
            assert_eq!(db.window_size(), Some((960, 610, true)));
            let placement = super::startup_bounds(&db, cx).0;
            assert!(matches!(placement, gpui_kit::WindowBounds::Maximized(_)));
            assert_eq!(placement.get_bounds().size, size(px(960.), px(610.)));
            db.save_window_size(30000, 20000, false).unwrap();
            let bounds = super::startup_bounds(&db, cx).0;
            assert!(matches!(bounds, gpui_kit::WindowBounds::Windowed(_)));
            assert!(bounds.get_bounds().size.width < px(30000.));
        })
    }
    #[gpui_kit::test]
    fn scale_walkthrough(cx: &mut TestAppContext) {
        if std::env::var("REFORGED_SCALE_TEST").as_deref() != Ok("65000") { return; }
        assert!(std::env::current_exe().unwrap().parent().unwrap().starts_with(std::env::temp_dir()));
        cx.update(gpui_kit::init);
        let mut view = None;
        let start = std::time::Instant::now();
        let handle = cx.open_window(size(px(1440.), px(950.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::open().unwrap(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            v.update(cx, |s, cx| { s.setup.page = 0; s.tab = 0; s.scope = "All Comics".into(); cx.notify(); });
            w.render_frame(cx);
            eprintln!("open + frame {:?} {}", start.elapsed(), v.read(cx).status);
            assert_eq!(v.read(cx).smart.order.len(), 65000);
            let mut scopes = vec!["All Comics".to_string(), "Dashboard".to_string()];
            scopes.extend(v.read(cx).lists.iter().map(|l| format!("list:{}",l["id"])));
            for scope in scopes {
                v.update(cx, |s,cx| { s.act(&scope,w,cx).unwrap(); cx.notify(); });
                w.render_frame(cx);
                let count = v.read(cx).smart.order.len();
                if scope.starts_with("list:") {
                    assert_eq!(count, v.read(cx).counts[&scope]);
                }
                let mut frames = Vec::new();
                for scale in [1.25,1.5,1.,1.5,1.,1.25,1.5,1.] {
                    let now = std::time::Instant::now();
                    w.set_scale_factor(scale);
                    v.update(cx, |_,cx| cx.notify());
                    w.render_frame(cx);
                    frames.push(now.elapsed().as_micros());
                    assert_eq!(v.read(cx).smart.order.len(),count);
                }
                eprintln!("{scope} ({count}) scale frames us {frames:?}");
            }
            w.click("All Comics",cx);
            w.render_frame(cx);
            w.click("pick:0",cx);
            assert_eq!(v.read(cx).smart.chosen.len(),1);
            w.click("grid-bottom",cx);
            assert!(v.read(cx).smart.chosen.is_empty());
            let columns = v.read(cx).grid_columns;
            let scroll = v.read(cx).grid_scroll.clone();
            {
                use gpui_kit::{MouseDownEvent, MouseMoveEvent, MouseUpEvent, MouseButton};
                let handle = scroll.0.borrow().base_handle.clone();
                let origin = handle.bounds().center();
                super::navigation::middle_click(origin,w,cx);
                assert!(v.read(cx).ui.pan.is_some());
                for sign in [1.,-1.] {
                    w.dispatch_event(MouseMoveEvent {position:origin+point(px(0.),px(200.*sign)),..Default::default()}.to_platform_input(),cx);
                    v.update(cx,|s,cx| for _ in 0..100 { assert!(s.pan_tick(cx)); });
                    w.render_frame(cx);
                    if sign > 0. { assert!(-handle.offset().y > handle.bounds().size.height * 3.); }
                    else { assert!(handle.offset().y.abs() < px(1.)); }
                }
                super::navigation::middle_click(origin,w,cx);
                assert!(v.read(cx).ui.pan.is_none());
                let moved = origin + point(px(0.), px(80.));
                w.dispatch_event(MouseDownEvent {position:origin,button:MouseButton::Middle,..Default::default()}.to_platform_input(),cx);
                w.render_frame(cx);
                w.dispatch_event(MouseMoveEvent {position:moved,pressed_button:Some(MouseButton::Middle),..Default::default()}.to_platform_input(),cx);
                assert!(v.read(cx).ui.held_pan);
                w.dispatch_event(MouseUpEvent {position:moved,button:MouseButton::Middle,..Default::default()}.to_platform_input(),cx);
                w.render_frame(cx);
                assert!(v.read(cx).ui.pan.is_none());
                assert!(v.read(cx).smart.chosen.is_empty());
                let rail = &v.read(cx).grid_bar;
                let start = rail.thumb.get().expect("painted grid thumb").center();
                let handle = scroll.0.borrow().base_handle.clone();
                let end = point(start.x, handle.bounds().bottom() - px(1.));
                w.dispatch_event(MouseDownEvent { position:start, button:MouseButton::Left, ..Default::default() }.to_platform_input(),cx);
                w.render_frame(cx);
                w.dispatch_event(MouseMoveEvent { position:end, pressed_button:Some(MouseButton::Left), ..Default::default() }.to_platform_input(),cx);
                w.render_frame(cx);
                w.dispatch_event(MouseUpEvent { position:end, button:MouseButton::Left, ..Default::default() }.to_platform_input(),cx);
                w.render_frame(cx);
                assert!(v.read(cx).ui.bounds.borrow().iter().any(|(i,_)| *i == 64999), "drag to end");
                assert!(v.read(cx).grid_bar.thumb.get().unwrap().bottom() >= handle.bounds().bottom() - px(2.));
            }
            w.click("Dashboard",cx);
            w.render_frame(cx);
            // Reading activity can add shelves above Recently Added.
            let workspace = v.read(cx).visits.test_workspace();
            workspace.set_offset(point(px(0.), -workspace.max_offset().y));
            v.update(cx, |_,cx| cx.notify());
            w.render_frame(cx);
            w.click("recent-next",cx);
            assert!(v.read(cx).collection.shelf_start[0] > 0);
            w.click("recent-prev",cx);
            assert_eq!(v.read(cx).collection.shelf_start[0], 0);
            w.click("All Comics",cx);
            w.render_frame(cx);
            let scroll = v.read(cx).grid_scroll.clone();
            let next = std::time::Instant::now();
            for index in [120, 32500, 64999] {
                scroll.scroll_to_item_strict(index / columns, super::ScrollStrategy::Top);
                v.update(cx, |_,cx| cx.notify());
                w.render_frame(cx);
                let bounds = v.read(cx).ui.bounds.borrow();
                assert!(bounds.iter().any(|(i,_)| *i == index), "missing {index}");
                assert!(bounds.len() < 120);
            }
            eprintln!("three scroll jumps {:?}, covers {}", next.elapsed(), v.read(cx).images.borrow().len());
            assert!(v.read(cx).images.borrow().len() <= Library::COVER_LIMIT);
            let handle = scroll.0.borrow().base_handle.clone();
            scroll.scroll_to_item_strict(32500 / columns, super::ScrollStrategy::Top);
            v.update(cx, |_,cx| cx.notify());
            w.render_frame(cx);
            let target = 32500 + columns;
            let idx = v.read(cx).smart.order[target];
            w.click(gpui_kit::SharedString::from(format!("pick:{idx}")), cx);
            for (limit, dy) in [(284.,1.), (88.,-1.)] {
                let zoom = v.read(cx).zoom.clone();
                zoom.update(cx, |slider,cx| slider.set_value(limit, w, cx));
                w.render_frame(cx);
                assert!(v.read(cx).ui.bounds.borrow().iter().any(|(i,r)| *i == target && handle.bounds().intersects(r)), "zoom {limit}");
                let before = handle.offset();
                w.dispatch_event(ScrollEvent {
                    position: handle.bounds().center(),
                    delta: ScrollDelta::Lines(point(0.,dy)),
                    modifiers: gpui_kit::Modifiers { control: true, ..Default::default() },
                    ..Default::default()
                }.to_platform_input(),cx);
                w.render_frame(cx);
                assert_eq!(handle.offset(),before);
            }
            let before = handle.offset();
            v.update(cx, |s,cx| {
                s.ui.start = Some(handle.bounds().center());
                s.ui.start_offset = before.y;
                s.ui.pointer = handle.bounds().bottom_right();
                for _ in 0..40 { s.drag_update(true,cx); }
                s.end_drag(cx);
            });
            w.render_frame(cx);
            assert!(handle.offset().y < before.y - handle.bounds().size.height);
            assert!(v.read(cx).smart.chosen.len() > v.read(cx).grid_columns);
            v.update(cx, |s,cx| { s.act("sel-all",w,cx).unwrap(); cx.notify(); });
            w.render_frame(cx);
            assert_eq!(v.read(cx).smart.chosen.len(),65000);
            v.update(cx, |s,cx| { s.act("sel-clear",w,cx).unwrap(); cx.notify(); });
            let stress = std::env::var("REFORGED_SOAK").as_deref() == Ok("1");
            if stress {
                for mode in ["grid", "list"] {
                    w.click(mode, cx);
                    w.render_frame(cx);
                    let stride = if mode == "list" { 1 } else { v.read(cx).grid_columns };
                    let scroll = v.read(cx).grid_scroll.clone();
                    for pass in 0..8 {
                        for step in 0..200 {
                            let pos = if pass % 2 == 0 { step } else { 199 - step };
                            scroll.scroll_to_item_strict((64999 * pos / 199) / stride, super::ScrollStrategy::Top);
                            v.update(cx, |_,cx| cx.notify());
                            w.render_frame(cx);
                        }
                        eprintln!("soak {mode} {pass} covers {}", v.read(cx).images.borrow().len());
                        assert!(v.read(cx).images.borrow().len() <= Library::COVER_LIMIT);
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                }
                w.click("grid",cx);
            }
            // In-memory only. Keep the same books, results and UI workload across profiles.
            if let Ok(profile) = std::env::var("REFORGED_SEARCH_PROFILE") {
                assert!(matches!(profile.as_str(), "sparse" | "credits" | "prose"));
                if profile != "sparse" {
                    v.update(cx, |s, cx| {
                        for (i, book) in s.books.iter_mut().enumerate() {
                            let writer = book["writer"].as_str().unwrap_or_default();
                            book["writer"] = format!("{writer}, Maya Chen, Elliot Reed").into();
                            for (key, names) in [
                                ("penciller", "Ren Flores, Lena Park"),
                                ("inker", "Ana Costa, Tariq Bell"),
                                ("cover_artist", "Ren Flores, Kira Hart, Noa Patel"),
                                ("colorist", "Ravi Shah, Tessa Moore"),
                                ("letterer", "Morgan Cruz, Erin Wu"),
                                ("editor", "Iris Lane, Jude Stone"),
                                ("characters", "The Courier, Sparrow, North Star, The Watchmaker, Night Signal, Juniper, Brass, Arrowhead"),
                            ] { book[key] = names.into(); }
                            let story = "The Last Dispatch";
                            let issue = format!("Dispatch {}. ", (b'A' + (i % 26) as u8) as char) +
                                &"The courier crosses the river before dawn. A torn map points the crew toward a locked station, where the last train waits for a signal that never comes. ".repeat(5);
                            let series = "In a city divided by the tide, a team of messengers carries letters between districts. Each delivery uncovers a piece of the past and tests the trust that holds the team together. ".repeat(3);
                            book["story_arc"] = story.into();
                            if profile == "prose" {
                                book["summary"] = issue.into();
                                book["series_description"] = series.into();
                            }
                        }
                        s.search_hits = None;
                        cx.notify();
                    });
                    w.render_frame(cx);
                }
                let input = v.read(cx).search.clone();
                if stress && profile == "prose" {
                    for round in 0..11 {
                        if round == 6 {
                            v.update(cx, |s,cx| {
                                s.books[0]["summary"] = "quasarprobe".into();
                                s.search_hits = None;
                                cx.notify();
                            });
                        }
                        for q in ["s","se","ser","series","series 0","series 02","series 021","Flores","messengers","quasarprobe"] {
                            let now = std::time::Instant::now();
                            input.update(cx, |input,cx| input.set_value(q,w,cx));
                            w.render_frame(cx);
                            let count = v.read(cx).smart.order.len();
                            if q == "quasarprobe" { assert_eq!(count, usize::from(round >= 6)); }
                            eprintln!("latency {round} {} {} {count}", q.replace(' ', "_"), now.elapsed().as_micros());
                        }
                    }
                }
                for query in ["s", "se", "ser", "seri", "series", "series 0", "series 02", "series 021", "Flores", "messengers"] {
                    let start = std::time::Instant::now();
                    input.update(cx, |q,cx| q.set_value(query,w,cx));
                    w.render_frame(cx);
                    let n = v.read(cx).smart.order.len();
                    eprintln!("profile {profile} {query} {} {n}", start.elapsed().as_millis());
                    if query == "Flores" { assert_eq!(n, if profile == "sparse" { 0 } else { 65000 }); }
                    if query == "messengers" { assert_eq!(n, if profile == "prose" { 65000 } else { 0 }); }
                }
            }
            let input = v.read(cx).search.clone();
            w.click("Dashboard",cx);
            input.update(cx, |q,cx| q.set_value(r#""Series 021" +#22"#,w,cx));
            w.render_frame(cx);
            assert_eq!(v.read(cx).scope,"Search Results");
            assert_eq!(v.read(cx).smart.order.len(),1);
            input.update(cx, |q,cx| q.set_value("",w,cx));
            w.render_frame(cx);
            assert_eq!(v.read(cx).scope,"Dashboard");
            w.click("All Comics",cx);
            let search = std::time::Instant::now();
            for query in [r#""Series 021""#, r#""Series 021" -#21"#, "Series 21", "Series 21 -#21", "Series 21 +#22", "Series 21 +22"] {
                input.update(cx, |q,cx| q.set_value(query,w,cx));
                w.render_frame(cx);
                let app = v.read(cx);
                assert_eq!(app.sorting, super::RELEVANCE);
                let hits = &app.smart.order;
                assert!(!hits.is_empty());
                eprintln!("{query} matched {}",hits.len());
                if query.starts_with('"') {
                    assert_eq!(hits.len(), if query.contains('-') {99} else {100});
                    assert!(hits.iter().all(|&i| super::text(&app.books[i],"series") == "Series 021"));
                } else {
                    for name in ["Series 021","Series 121","Series 210"] {
                        assert!(hits.iter().any(|&i| super::text(&app.books[i],"series") == name),"{query}: {name}");
                    }
                    if query == "Series 21" {
                        assert!(super::text(&app.books[hits[0]],"series").contains("21"));
                    }
                }
                if query.ends_with("-#21") { assert!(hits.iter().all(|&i| super::issue(&app.books[i]) != "21")); }
                if query.ends_with("+#22") { assert!(hits.iter().all(|&i| super::issue(&app.books[i]) == "22")); }
            }
            input.update(cx, |q,cx| q.set_value("Series 649",w,cx));
            w.render_frame(cx);
            eprintln!("seven searches {:?} results {}", search.elapsed(), v.read(cx).smart.order.len());
            assert_eq!(v.read(cx).smart.order.len(),100);
            assert_eq!(v.read(cx).grid_scroll.logical_scroll_top_index(),0);
            w.click("sort",cx);
            w.click("sort:4",cx);
            assert_eq!(v.read(cx).sorting,4);
            w.click("reverse",cx);
            assert_eq!(super::issue(&v.read(cx).books[v.read(cx).smart.order[0]]),"100");
            w.click("reverse",cx);
            w.click("sort",cx);
            w.click("sort:0",cx);
            let filtered = v.read(cx).grid_scroll.clone();
            filtered.scroll_to_item_strict(6, super::ScrollStrategy::Top);
            v.update(cx, |_,cx| cx.notify());
            w.render_frame(cx);
            let offset = filtered.0.borrow().base_handle.offset();
            assert!(offset.y < px(0.));
            w.click("Dashboard",cx);
            super::navigation::side_button(false,w,cx);
            assert_eq!(v.read(cx).scope,"Search Results");
            assert_eq!(&*input.read(cx).value(),"Series 649");
            assert_eq!(v.read(cx).smart.order.len(),100);
            assert_eq!(v.read(cx).grid_scroll.0.borrow().base_handle.offset(),offset);
            super::navigation::side_button(true,w,cx);
            assert_eq!(v.read(cx).scope,"Dashboard");
            super::navigation::side_button(false,w,cx);
            w.click("Unread",cx);
            super::navigation::side_button(true,w,cx);
            assert_eq!(v.read(cx).scope,"Unread");
            super::navigation::side_button(false,w,cx);
            assert_eq!(v.read(cx).scope,"Search Results");
            v.update(cx, |s,cx| {
                s.act("ci-run:0",w,cx).unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            use gpui_kit::{ScrollEvent,ScrollDelta,point,InputEvent};
            let anchor = v.read(cx).ui.issue.pane.bounds().center();
            super::navigation::middle_click(anchor,w,cx);
            let page = match &v.read(cx).ui.pan {
                Some((_,super::interaction::PanTarget::Scroll(handle))) => handle.clone(),
                _ => panic!("expected a vertical series page"),
            };
            let before = page.offset();
            w.dispatch_event(gpui_kit::MouseMoveEvent { position:anchor + point(px(0.),px(200.)), ..Default::default() }.to_platform_input(),cx);
            v.update(cx, |s,cx| for _ in 0..20 { assert!(s.pan_tick(cx)); });
            w.render_frame(cx);
            assert!(page.offset().y < before.y);
            super::navigation::middle_click(anchor,w,cx);
            w.dispatch_event(ScrollEvent {
                position: anchor,
                delta: ScrollDelta::Lines(point(0.,-500.)),
                ..Default::default()
            }.to_platform_input(),cx);
            w.render_frame(cx);
        }).unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            let page = v.read(cx).ui.issue.pane.clone();
            let before_pick = page.offset();
            let last = *v.read(cx).collection.runs[0].books.last().unwrap();
            w.click(gpui_kit::SharedString::from(format!("ci-file-local-{last}")),cx);
            assert_eq!(v.read(cx).selected,Some(last));
            assert_eq!(v.read(cx).ui.issue.tab,4);
            w.render_frame(cx);
            assert!(before_pick.y < px(0.));
            assert_eq!(v.read(cx).ui.issue.pane.offset(),before_pick);
            w.press("escape",cx);
            v.update(cx, |s,cx| { s.act("Manage",w,cx).unwrap(); cx.notify(); });
            w.render_frame(cx);
            w.click("locations",cx);
            assert!(v.read(cx).show_locations);
        }).unwrap();
    }

    #[gpui_kit::test]
    fn recently_released_is_independent_of_add_order(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1460.), px(1450.)), |w, cx| {
            let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick",cx);
            assert!(w.try_find("all-releases").is_none());
            v.update(cx, |s,cx| {
                s.books = (0..23).map(|n| {
                    let mut book = s.books[0].clone();
                    book["id"] = (1000+n).into();
                    if n < 22 { book["store_date"] = format!("2024-12-{:02}",22-n).into(); }
                    book
                }).collect();
                s.collection.invalidate_dashboard();
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("card-recent-22").is_some());
            assert!(w.try_find("card-released-0").is_some());
            assert!(w.try_find("card-released-21").is_none());
            w.click("recent-next",cx);
            v.update(cx, |s,cx| { s.collection.slides = [None; 2]; cx.notify(); });
            w.render_frame(cx);
            assert!(w.try_find("card-recent-22").is_none());
            assert!(w.try_find("card-recent-15").is_some());
            assert!(w.try_find("card-released-0").is_some());
            w.click("released-next",cx);
            w.click("released-next",cx);
            v.update(cx, |s,cx| { s.collection.slides = [None; 2]; cx.notify(); });
            w.render_frame(cx);
            assert!(w.try_find("card-released-19").is_some());
            w.click("released-next",cx);
            w.click("released-prev",cx);
            v.update(cx, |s,cx| { s.collection.slides = [None; 2]; cx.notify(); });
            w.render_frame(cx);
            assert!(w.try_find("card-released-7").is_some());
            w.click("released-prev",cx);
            v.update(cx, |s,cx| { s.collection.slides = [None; 2]; cx.notify(); });
            w.render_frame(cx);
            assert!(w.try_find("card-released-0").is_some());
            assert!(w.try_find("card-recent-15").is_some());
            w.click("all-releases", cx);
            assert_eq!(v.read(cx).scope,"Recently Released");
            assert_eq!(v.read(cx).smart.order,(0..22).collect::<Vec<_>>());
            w.click("reverse",cx);
            assert_eq!(v.read(cx).smart.order[0],21);
            w.click("Dashboard",cx);
            assert_eq!(v.read(cx).scope,"Dashboard");
        }).unwrap();
    }

    #[gpui_kit::test]
    fn dashboard_stack_layout(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        for width in [940., 1900.] {
            let mut view = None;
            let handle = cx.open_window(size(px(width), px(1100.)), |w, cx| {
                let v = cx.new(|cx| Library::new(Store::fixture(), w, cx));
                view = Some(v.clone());
                gpui_kit::base::Root::new(v, w, cx)
            });
            let v = view.unwrap();
            cx.update_window(handle.into(), |_, w, cx| {
                w.render_frame(cx);
                w.click("pref-quick", cx);
                v.update(cx, |s,cx| {
                    s.books = (0..6).map(|n| {
                        let mut b = s.books[0].clone();
                        b["id"] = (1000+n).into();
                        b["read"] = false.into();
                        b["progress"] = 1.into();
                        b
                    }).collect();
                    s.collection.invalidate_dashboard();
                    cx.notify();
                });
                w.render_frame(cx);
                let front = w.find("next-up-1").bounds();
                let rear = w.find("next-up-5").bounds();
                let chart = w.find("reading-ring").bounds();
                assert_eq!(front.size, rear.size);
                assert_eq!(front.origin.y, rear.origin.y);
                assert!(rear.right() < px(width) && chart.right() <= px(width));
                assert!(!rear.intersects(&chart));
                if width > 1500. { assert!(front.origin.x < px(width * 0.56)); }
                w.click_at("next-up-5", gpui_kit::point(px(100.), px(70.)),cx);
                assert_eq!(v.read(cx).selected, Some(5));
                w.press("escape",cx);
                v.update(cx, |s,cx| {
                    for n in 6..28 {
                        let mut book = s.books[0].clone();
                        book["id"] = (1000+n).into();
                        s.books.push(book);
                    }
                    s.collection.invalidate_dashboard();
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.try_find("next-up-17").is_none());
                let cover_id = |i: usize| gpui_kit::SharedString::from(format!("next-up-{i}"));
                let hidden = (2..=17).find(|&i| w.try_find(cover_id(i)).is_none()).unwrap();
                v.update(cx, |s,cx| {
                    s.books[0]["read"] = true.into();
                    s.collection.invalidate_dashboard();
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.try_find("next-up-1").is_none());
                let back = w.find(cover_id(hidden)).bounds();
                assert!(!back.intersects(&w.find("reading-ring").bounds()));
                w.click_at(cover_id(hidden), gpui_kit::point(px(100.), px(70.)),cx);
                assert_eq!(v.read(cx).selected, Some(hidden));
            }).unwrap();
        }
    }

    #[gpui_kit::test]
    fn search_categories_walkthrough(cx: &mut TestAppContext) {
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
            assert_eq!(v.read(cx).scope, "Dashboard");
            v.update(cx, |s, _| {
                for id in [9001, 9002] {
                    let mut b = s.books[0].clone();
                    b["id"] = id.into();
                    s.books.push(b);
                }
                s.books[0]["series"] = "Starlight".into();
                s.books[1]["characters"] = "Starlight".into();
                s.books[2]["summary"] = "The last Starlight returns.".into();
            });
            let input = v.read(cx).search.clone();
            input.update(cx, |q,cx| q.set_value("Starlight",w,cx));
            w.render_frame(cx);
            assert_eq!(v.read(cx).smart.order,[0,1,2]);
            w.click("match-Characters",cx);
            assert_eq!(v.read(cx).smart.order,[1]);
            w.click("list",cx);
            w.click("match-Description",cx);
            assert_eq!(v.read(cx).smart.order,[2]);
            w.click("match-All",cx);
            assert_eq!(v.read(cx).smart.order,[0,1,2]);
            w.click("match-Series",cx);
            input.update(cx, |q,cx| q.set_value("returns",w,cx));
            w.render_frame(cx);
            assert_eq!(v.read(cx).smart.order,[2]);
            assert_eq!(v.read(cx).match_group,None);
            input.update(cx, |q,cx| q.set_value("",w,cx));
            w.render_frame(cx);
            assert_eq!(v.read(cx).scope,"Dashboard");
        }).unwrap();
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
            let pane = &v.read(cx).ui.issue.pane;
            assert_eq!(pane.max_offset().y, px(0.), "local series, {:?}", pane.bounds());
            let i = v.read(cx).collection.runs[0].books[0];
            w.click(
                gpui_kit::SharedString::from(format!("ci-file-local-{i}")),
                cx,
            );
            assert!(v.read(cx).ui.info);
            w.press("escape", cx);
            w.click("run-0", cx);
            w.click("tab-0", cx);
            let read = w.find("issue-read").bounds();
            let tabs = w.find("tab-0").bounds();
            for tab in ["tab-1", "tab-2", "tab-3", "tab-4", "tab-0"] {
                w.click(tab, cx);
                w.render_frame(cx);
                assert_eq!(w.find("issue-read").bounds(), read, "{tab}");
                assert_eq!(w.find("tab-0").bounds(), tabs, "{tab}");
            }
            w.click("issue-edit", cx);
            w.render_frame(cx);
            assert_eq!(w.find("issue-save").bounds().origin, read.origin);
            w.click("issue-cancel", cx);
            w.click("tab-4", cx);
            assert_eq!(v.read(cx).ui.issue.tab, 4);
            v.update(cx,|s,cx|{
                s.books[i]["comicvine"]=serde_json::json!({"volume":7,"issue":101});
                s.collection.index(&s.books,serde_json::json!({"lists":{"7":{"at":reforged::now(),"items":[{"id":101,"number":"1"},{"id":102,"number":"2","cover":"https://example.invalid/cover.jpg"}]}}}));
                s.collection.select_run(i);
                cx.notify();
            });
            w.render_frame(cx);
            let pane = &v.read(cx).ui.issue.pane;
            assert_eq!(pane.max_offset().y, px(0.), "verified series, {:?}", pane.bounds());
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

                s.collection.index(&s.books,serde_json::Value::Null);
                cx.notify();
            });
            w.click("Duplicates", cx);
            w.click(gpui_kit::SharedString::from(format!("ci-keep:{i}")),cx);
            w.click("ci-review:0",cx);
            w.click("ci-cancel:0",cx);
            assert!(v.read(cx).ui.pending.is_empty());
            w.click("Filters", cx);
            assert!(v.read(cx).drawer.open);
            w.click("fd-option-6-0",cx);
            assert!(v.read(cx).collection.root.filters.contains_key(&6));
            w.click("fd-close",cx);
            w.click("fd-chip-6-0",cx);
            assert!(v.read(cx).collection.root.filters.is_empty());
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
    fn metadata_desktop(cx: &mut TestAppContext) {
        use std::{fs, io::{Read, Write}, time::Duration};
        // The actual background job opens its own executable-relative database.
        // Run in a fresh directory so it cannot see a developer's catalogue.
        let exe = std::env::current_exe().unwrap();
        if exe.file_name().unwrap() != "metadata-smoke.exe" {
            let temp = tempfile::tempdir().unwrap();
            let child = temp.path().join("metadata-smoke.exe");
            fs::copy(exe, &child).unwrap();
            for phase in ["enabled", "disabled"] {
                let result = std::process::Command::new(&child)
                    .args(["--exact", "ui::metadata_desktop", "--nocapture"])
                    .env("REFORGED_METADATA_TEST", phase)
                    .status().unwrap();
                assert!(result.success(), "{phase} metadata test failed");
            }
            return;
        }
        let enabled = std::env::var("REFORGED_METADATA_TEST").unwrap() == "enabled";
        let root = exe.parent().unwrap().join("ReforgedData/Inbox");
        let file = root.join("Example 001.cbz");
        if enabled {
            fs::create_dir_all(&root).unwrap();
            let mut zip = zip::ZipWriter::new(fs::File::create_new(&file).unwrap());
            zip.start_file("cover.png", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(include_bytes!("../assets/icon.png")).unwrap();
            zip.finish().unwrap();
        }
        let db = Store::open().unwrap();
        if enabled {
            db.scan(Some(&root), &|_,_,_| {}).unwrap();
            db.finish_setup(None).unwrap();
        }
        assert_eq!(db.auto_metadata(), enabled);
        let before = fs::read(&file).unwrap();
        let title = if enabled { "Embedded title" } else { "Catalogue only" };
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
            w.click("All Comics", cx);
            w.double_click("pick:0", cx);
            w.click("issue-edit", cx);
            if enabled {
                w.click("issue-custom-add", cx);
                let (key,value)=v.read(cx).ui.issue.custom[0].clone();
                key.update(cx,|e,cx|e.set_value("Box",w,cx));
                value.update(cx,|e,cx|e.set_value("Shelf 12",w,cx));
            } else {
                assert_eq!(v.read(cx).books[0]["custom"]["Box"],"Shelf 12");
            }
            let input = v.read(cx).ui.issue.editing[2].clone();
            input.update(cx, |q, cx| q.set_value(title, w, cx));
            w.click("issue-save", cx);
            assert_eq!(v.read(cx).books[0]["title"], title);
            assert_eq!(fs::read(&file).unwrap(), before);
            w.press("escape", cx);
            v.update(cx, |_, cx| Library::watch_import(cx));
        }).unwrap();
        cx.run_until_parked();
        // SQLite uses wall time. GPUI timers use the test clock.
        std::thread::sleep(Duration::from_secs(4));
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        for _ in 0..150 {
            if cx.update(|cx| v.read(cx).running.is_none()) { break; }
            std::thread::sleep(Duration::from_millis(20));
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
        cx.update(|cx| {
            let s = v.read(cx);
            assert!(s.running.is_none());
            assert!(!s.db.metadata_due());
            assert_eq!(s.db.metadata_failures(), 0);
            assert_eq!(s.db.call("books", &[]).unwrap()[0]["title"], title);
            assert_eq!(s.db.call("books",&[]).unwrap()[0]["custom"]["Box"],"Shelf 12");
            let writes = s.history.iter().filter(|e| e.notification() == "Writing CBZ Metadata finished").count();
            assert_eq!(writes, usize::from(enabled), "{}", s.status);
            if enabled {
                assert!(s.history[0].short().contains("1 CBZ files updated"));
                s.db.set_auto_metadata(false).unwrap();
            } else {
                assert_eq!(fs::read(&file).unwrap(), before);
            }
        });
        let mut xml = String::new();
        zip::ZipArchive::new(fs::File::open(file).unwrap()).unwrap()
            .by_name("ComicInfo.xml").unwrap().read_to_string(&mut xml).unwrap();
        assert!(!xml.contains("Shelf 12"));
        assert!(xml.contains("<Title>Embedded title</Title>"), "{xml}");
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
        v.update(cx, |s, _| {
            let first = s.cover_image(0);
            let second = s.cover_image(1);
            s.books.swap(0, 1);

            s.books[0]["stamp"] = "outdated".into();
            assert!(!std::sync::Arc::ptr_eq(&second, &s.cover_image(0)));
            s.reload().unwrap();
            assert!(std::sync::Arc::ptr_eq(&first, &s.cover_image(0)));
        });
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("pref-quick", cx);
            assert_eq!(v.read(cx).scope, "Dashboard");
            w.click("All Comics", cx);
            assert!(w.try_find("details").is_none());
            v.update(cx, |s,cx| s.act("details",w,cx).unwrap());
            assert!(!v.read(cx).ui.info);
            w.click("list", cx);
            assert!(w.try_find("details").is_none());
            w.right_click("pick:1", cx);
            w.click("cmd-details", cx);
            assert_eq!(v.read(cx).selected,Some(1));
            assert!(v.read(cx).ui.info);
            w.click("back",cx);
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
            w.right_click("pick:1", cx);
            w.click("cmd-details", cx);
            assert!(v.read(cx).ui.info);
            assert_eq!(v.read(cx).selected, Some(1));
            w.click("issue-more", cx);
            w.click("cmd-flow-quick", cx);
            assert_eq!(v.read(cx).flow.preview.as_ref().unwrap().0.books.len(), 1);
            w.click("Library", cx);
            w.click("All Comics", cx);
            w.double_click("pick:0", cx);
            super::navigation::side_button(false,w,cx);
            assert!(!v.read(cx).ui.info);
            super::navigation::side_button(true,w,cx);
            assert!(v.read(cx).ui.info);
            assert_eq!(v.read(cx).selected,Some(0));
            w.scroll(
                "cover-strip",
                gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -1.)),
                cx,
            );
            assert_eq!(v.read(cx).ui.issue.strip, Some(1), "wheel over strip without click");
            w.render_frame(cx);
            // The bottom edge of the strip may sit below the fold on a short window.
            w.scroll("issue-more", gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -20.)), cx);
            w.render_frame(cx);
            let anchor = v.read(cx).ui.issue.bar.thumb.get().unwrap().center() - gpui_kit::point(px(0.),px(65.));
            super::navigation::middle_click(anchor,w,cx);
            v.update(cx, |s,cx| {
                s.ui.pointer = anchor + gpui_kit::point(px(150.),px(0.));
                for _ in 0..20 { assert!(s.pan_tick(cx)); }
            });
            assert!(v.read(cx).ui.issue.strip.unwrap() > 1);
            super::navigation::middle_click(anchor,w,cx);
            w.render_frame(cx);
            super::navigation::drag_right(v.read(cx).ui.issue.bar.clone(),w,cx);
            assert!(v.read(cx).ui.issue.strip.unwrap() > 1);
            w.click("issue-recenter", cx);
            assert_eq!(v.read(cx).ui.issue.strip, None);
            w.scroll("cover-strip", gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -1.)), cx);
            w.render_frame(cx);
            assert_eq!(v.read(cx).selected, Some(0));
            w.click("issue-more", cx);
            w.press("escape", cx);
            assert!(v.read(cx).ui.info);
            w.click("thumb-7", cx);
            assert_eq!(v.read(cx).ui.issue.strip,Some(1));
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
            w.scroll("pref-open", gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -50.)), cx);
            w.render_frame(cx);
            assert!(v.read(cx).db.auto_metadata());
            w.click("auto-metadata", cx);
            assert!(!v.read(cx).db.auto_metadata());
            w.click("auto-metadata", cx);
            assert!(v.read(cx).db.auto_metadata());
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
            assert_eq!(v.read(cx).scope, "Dashboard");
            w.click("All Comics", cx);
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
                assert_eq!(v.read(cx).smart.chosen.len(),1,"mode {mode}, bounds {:?}, status {}",v.read(cx).ui.bounds.borrow(),v.read(cx).status);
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
            w.double_click("pick:0", cx);
            for button in [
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
                let mut another=s.books[0].clone();another["id"]=99999.into();s.books.push(another);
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
            v.update(cx,|s,_|{s.running=None;s.books.pop();});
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
