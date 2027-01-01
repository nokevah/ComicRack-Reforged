use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Place {
    pub page: usize,
    bookmarks: BTreeSet<usize>,
    spread: bool,
    manga: bool,
    width: bool,
    continuous: bool,
}
#[derive(Clone)]
pub(super) struct Book {
    pub id: i64,
    pub stamp: String,
    name: String,
    count: usize,
    pub place: Place,
}
impl Book {
    pub fn from_issue(b: &Value, db: &Store) -> anyhow::Result<Self> {
        let id = b["id"].as_i64().unwrap();
        let count = text(b, "pages").parse::<usize>()?;
        anyhow::ensure!(count > 0, "No pages");
        let mut place: Place = serde_json::from_str(&db.reading_settings(id)?)?;
        place.page = place.page.min(count - 1);
        place.bookmarks.retain(|n| *n < count);
        Ok(Self {
            id,
            stamp: text(b, "stamp").into(),
            name: name(b),
            count,
            place,
        })
    }
    fn range(&self) -> std::ops::Range<usize> {
        let i = self.place.page;
        i..(i + if self.place.spread && i > 0 { 2 } else { 1 }).min(self.count)
    }
    fn display_order(&self, range: std::ops::Range<usize>) -> Vec<usize> {
        let mut pages: Vec<_> = range.collect();
        if self.place.manga { pages.reverse(); }
        pages
    }
    fn turn(&self, right: bool) -> usize {
        let p = &self.place;
        if right != p.manga {
            let end = self.range().end;
            if end < self.count { end } else { p.page }
        } else {
            p.page.saturating_sub(if p.spread { 2 } else { 1 })
        }
    }
}
pub(super) fn wheel(e: &ScrollEvent) -> f32 {
    let (x, y) = match e.delta {
        ScrollDelta::Lines(v) => (v.x, v.y),
        ScrollDelta::Pixels(v) => (f32::from(v.x), f32::from(v.y)),
    };
    if x.abs() > y.abs() { x } else { y }
}
pub(super) fn open_window(
    book: Book,
    owner: WeakEntity<Library>,
    library_window: AnyWindowHandle,
    cx: &mut App,
) {
    let saved = owner
        .upgrade()
        .and_then(|v| v.read(cx).db.reader_size())
        .unwrap_or((760, 1000, false));
    let origin = owner.upgrade().and_then(|v| v.read(cx).db.window_origin(true));
    let (placement, display_id) = restored_bounds(saved, (520,380), origin, cx);
    let options = WindowOptions {
        display_id,
        titlebar: Some(TitlebarOptions {
            title: Some(book.name.clone().into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_min_size: Some(size(px(520.), px(380.))),
        window_bounds: Some(placement),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |w, cx| {
        let view = cx.new(|cx| {
            let mut reader = Reader::new(book, Some(owner), w, cx);
            reader.library_window = Some(library_window);
            reader
        });
        let weak = view.downgrade();
        w.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |s, cx| s.request_close(w, cx)).is_err()
        });
        view
    })
    .detach_and_log_err(cx);
}
struct Page {
    image: Arc<Image>,
    aspect: f32,
}
pub(super) struct Reader {
    book: Book,
    parent: Option<WeakEntity<Library>>,
    library_window: Option<AnyWindowHandle>,
    closing: bool,
    shortcuts: bool,
    initial: WindowBounds,
    remember: bool,
    focus: FocusHandle,
    pages: HashMap<usize, Page>,
    busy: bool,
    failed: HashMap<usize, String>,
    note: String,
    zoom: f32,
    scroll: ScrollHandle,
    page_bar: navigation::Rail,
    strip_bar: navigation::Rail,
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    menu: bool,
    hidden: bool,
    dimensions: HashMap<usize, f32>,
    strip: usize,
    slots: usize,
    thumbs: HashMap<usize, Option<Arc<Image>>>,
    thumb_busy: bool,
    completed: bool,
}
impl Reader {
    pub fn new(
        book: Book,
        parent: Option<WeakEntity<Library>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let mut s = Self {
            book,
            parent,
            library_window: None,
            closing: false,
            shortcuts: false,
            initial: w.window_bounds(),
            remember: false,
            focus,
            pages: HashMap::new(),
            busy: false,
            failed: HashMap::new(),
            note: String::new(),
            zoom: 1.,
            scroll: ScrollHandle::new(),
            page_bar: Default::default(),
            strip_bar: Default::default(),
            drag: None,
            menu: false,
            hidden: false,
            dimensions: HashMap::new(),
            strip: 0,
            slots: 1,
            thumbs: HashMap::new(),
            thumb_busy: false,
            completed: false,
        };
        if s.book.place.continuous {
            s.scroll.scroll_to_top_of_item(s.book.place.page);
        }
        s.load(cx);
        s
    }
    #[cfg(test)]
    pub(super) fn fixture_pages(&mut self, cx: &mut Context<Self>) {
        let owner = self.parent.as_ref().unwrap().upgrade().unwrap();
        let db = &owner.read(cx).db;
        for n in 0..self.book.count {
            let bytes = db.issue_page(self.book.id, &self.book.stamp, n).unwrap();
            let thumb = db
                .page_preview(self.book.id, &self.book.stamp, n, true)
                .unwrap();
            assert!(image::load_from_memory(&thumb).unwrap().width() <= 168);
            self.thumbs.insert(
                n,
                Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, thumb))),
            );
            self.pages.insert(
                n,
                Page {
                    image: Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)),
                    aspect: 1.,
                },
            );
        }
    }
    fn at_end(&self) -> bool {
        self.book.range().end == self.book.count
            && self.book.range().all(|i| self.pages.contains_key(&i))
    }
    fn save(&mut self, navigation: bool, cx: &mut Context<Self>) {
        let Some(parent) = self.parent.clone() else {
            return;
        };
        let b = &self.book;
        let done = self.at_end();
        let result = parent.update(cx, |lib, cx| -> anyhow::Result<()> {
            let settings = serde_json::to_string(&b.place)?;
            // A bookmark or display preference alone should preserve manual read status.
            if !navigation {
                return lib.db.save_reading_settings(b.id, &b.stamp, &settings);
            }
            lib.db.save_progress(b.id, &b.stamp, &settings, done)?;
            lib.sync_progress(b, done);
            cx.notify();
            Ok(())
        });
        match result {
            Ok(Ok(())) => {
                if navigation {
                    self.completed = done;
                }
                self.note.clear();
            }
            Ok(Err(e)) => self.note = e.to_string(),
            Err(_) => self.note = "Library closed. Progress could not be saved.".into(),
        }
    }
    fn browse(&mut self, start: usize, w: &Window, cx: &mut Context<Self>) {
        self.slots = (((f32::from(w.viewport_size().width) - 106.) / 84.).floor() as usize)
            .clamp(1, self.book.count);
        self.strip = start.min(self.book.count - self.slots);
        self.load_thumb(cx);
        cx.notify();
    }
    fn load_thumb(&mut self, cx: &mut Context<Self>) {
        if !self.menu || self.thumb_busy || cfg!(test) {
            return;
        }
        let end = (self.strip + self.slots).min(self.book.count);
        self.thumbs
            .retain(|&i, _| i >= self.strip.saturating_sub(12) && i < end + 12);
        let Some(i) = (self.strip..end)
            .filter(|i| !self.thumbs.contains_key(i))
            .min_by_key(|i| i.abs_diff(self.book.place.page))
        else {
            return;
        };
        let id = self.book.id;
        let stamp = self.book.stamp.clone();
        self.thumb_busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { Store::open()?.page_preview(id, &stamp, i, true) })
                .await;
            let _ = view.update(cx, |s, cx| {
                s.thumb_busy = false;
                s.thumbs.insert(
                    i,
                    result
                        .ok()
                        .map(|data| Arc::new(Image::from_bytes(ImageFormat::Jpeg, data))),
                );
                s.load_thumb(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy || cfg!(test) {
            return;
        }
        let mut range = self.book.range();
        if self.book.place.continuous {
            range.end = (range.end + 2).min(self.book.count);
        }
        self.pages
            .retain(|&i, _| i >= range.start.saturating_sub(1) && i <= range.end);
        let Some(n) = range
            .clone()
            .chain(std::iter::once(range.end))
            .chain(range.start.checked_sub(1))
            .find(|i| {
                *i < self.book.count && !self.pages.contains_key(i) && !self.failed.contains_key(i)
            })
        else {
            return;
        };
        let id = self.book.id;
        let stamp = self.book.stamp.clone();
        self.busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let bytes = Store::open()?.issue_page(id, &stamp, n)?;
                    let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
                        .with_guessed_format()?
                        .into_dimensions()?;
                    Ok::<_, anyhow::Error>((bytes, width as f32 / height as f32))
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok((bytes, aspect)) => {
                        s.dimensions.insert(n, aspect);
                        s.pages.insert(
                            n,
                            Page {
                                image: Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)),
                                aspect,
                            },
                        );
                    }
                    Err(e) => {
                        s.failed.insert(n, e.to_string());
                    }
                }
                if !s.completed && s.at_end() {
                    s.save(true, cx);
                }
                s.load(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn go(&mut self, n: usize, cx: &mut Context<Self>) {
        self.book.place.page = n.min(self.book.count - 1);
        self.menu = false;
        self.drag = None;
        self.failed.clear();
        self.scroll = ScrollHandle::new();
        if self.book.place.continuous {
            self.scroll.scroll_to_top_of_item(self.book.place.page);
        }
        self.save(true, cx);
        self.load(cx);
    }
    fn follow_scroll(&self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.book.place.continuous {
            return;
        }
        let view = cx.weak_entity();
        w.on_next_frame(move |_, cx| {
            let _ = view.update(cx, |s, cx| {
                if !s.book.place.continuous {
                    return;
                }
                let scroll = &s.scroll;
                let mut page = scroll.top_item().min(s.book.count - 1);
                if let Some(rect) = scroll.bounds_for_item(page) {
                    if rect.bottom() + scroll.offset().y
                        < scroll.bounds().top() + scroll.bounds().size.height * 0.25
                    {
                        page = (page + 1).min(s.book.count - 1);
                    }
                }
                if scroll.max_offset().y > px(0.)
                    && scroll.offset().y + scroll.max_offset().y <= px(1.)
                {
                    page = s.book.count - 1;
                }
                if page != s.book.place.page {
                    s.book.place.page = page;
                    s.save(true, cx);
                    s.load(cx);
                    cx.notify();
                }
            });
        });
    }
    fn zoom_by(&mut self, factor: f32) {
        let z = (self.zoom * factor).clamp(0.35, 6.);
        let scale = z / self.zoom;
        let old = self.scroll.offset();
        let size = self.scroll.bounds().size;
        self.scroll.set_offset(point(
            old.x * scale + size.width * ((1. - scale) * 0.5),
            old.y * scale + size.height * ((1. - scale) * 0.5),
        ));
        self.zoom = z;
    }
    fn save_size(&self, w: &Window, cx: &App) {
        let Some(owner) = self.parent.as_ref().and_then(|p| p.upgrade()) else {
            return;
        };
        let db = &owner.read(cx).db;
        let detached = self.library_window.is_some();
        if detached && w.is_fullscreen() {
            return;
        }
        let bounds = if w.is_fullscreen() { self.initial } else { w.window_bounds() };
        let result = save_geometry(db, detached, w, bounds, cx);
        if let Err(e) = result {
            eprintln!("Could not save window size: {e}");
        }
    }
    fn close(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.save_size(w, cx);
        if let Some(handle) = self.library_window {
            w.remove_window();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, library, _| library.activate_window());
            });
        } else if let Some(parent) = &self.parent {
            if w.is_fullscreen() {
                w.toggle_fullscreen();
            }
            let original = self.initial;
            w.on_next_frame(move |w, _| {
                if w.is_fullscreen() {
                    return;
                }
                let was_max = matches!(original, WindowBounds::Maximized(_));
                if was_max != matches!(w.window_bounds(), WindowBounds::Maximized(_)) {
                    w.zoom_window();
                }
                if !was_max && w.window_bounds().get_bounds().size != original.get_bounds().size {
                    w.resize(original.get_bounds().size);
                }
            });
            let _ = parent.update(cx, |s, cx| {
                s.reader = None;
                w.focus(&s.grid_focus, cx);
                cx.notify();
            });
        } else {
            w.remove_window();
        }
    }
    pub(super) fn request_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        let Some(owner) = self.parent.as_ref().and_then(|p| p.upgrade()) else {
            w.remove_window();
            return;
        };
        self.remember = false;
        self.shortcuts = false;
        self.closing = true;
        w.focus(&self.focus, cx);
        let action = owner.read(cx).db.reader_close_action();
        if matches!(action.as_str(), "return" | "quit") {
            self.command(&action, w, cx);
        }
        cx.notify();
    }
    fn finish_close(&mut self, action: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(owner) = self.parent.as_ref().and_then(|p| p.upgrade()) {
            let library = owner.read(cx);
            if action == "quit" && library.running.is_some() {
                self.note =
                    "A library job is running. Return to Reforged or wait for it to finish.".into();
                return;
            }
            if self.remember {
                if let Err(e) = library.db.set_reader_close_action(action) {
                    self.note = format!("Could not save preference. {e}");
                    return;
                }
            }
        }
        if action == "quit" {
            self.save_size(w, cx);
            if let Some(handle) = self.library_window {
                let _ = handle.update(cx, |_, main, cx| {
                    if let Some(owner) = self.parent.as_ref().and_then(|p| p.upgrade()) {
                        let _ = save_geometry(&owner.read(cx).db, false, main, main.window_bounds(), cx);
                    }
                });
            }
            cx.quit();
        } else {
            self.close(w, cx);
        }
    }
    fn command(&mut self, k: &str, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        if self.closing {
            match k {
                "escape" | "cancel" => {
                    self.closing = false;
                    self.remember = false;
                    self.note.clear();
                }
                "remember" => self.remember = !self.remember,
                "return" | "quit" => self.finish_close(k, w, cx),
                _ => {}
            }
            cx.notify();
            return;
        }
        if self.shortcuts || k == "f1" {
            if k == "f1" || k == "escape" {
                self.shortcuts = !self.shortcuts;
            }
            cx.notify();
            return;
        }
        match k {
            "escape" if self.menu => self.menu = false,
            "escape" if w.is_fullscreen() => {
                w.toggle_fullscreen();
                self.hidden = false;
            }
            "escape" if self.hidden => self.hidden = false,
            "escape" | "close" => self.close(w, cx),
            "pop" => {
                if let Some(owner) = self.parent.clone() {
                    open_window(self.book.clone(), owner, w.window_handle(), cx);
                }
                self.close(w, cx);
            }
            "f11" | "f" => {
                self.hidden = !w.is_fullscreen();
                w.toggle_fullscreen();
            }
            "tab" | "h" => self.hidden = !self.hidden,
            "left" | "right" => self.go(self.book.turn(k == "right"), cx),
            "pagedown" | "space" | "pageup" => {
                self.go(self.book.turn((k != "pageup") != self.book.place.manga), cx)
            }
            "home" => self.go(0, cx),
            "end" => self.go(self.book.count - 1, cx),
            "menu" | "g" => {
                self.menu = !self.menu;
                if self.menu {
                    let half =
                        ((f32::from(w.viewport_size().width) - 106.) / 84.).floor() as usize / 2;
                    self.browse(self.book.place.page.saturating_sub(half), w, cx);
                }
            }
            "earlier" => self.browse(self.strip.saturating_sub(self.slots), w, cx),
            "later" => self.browse(self.strip + self.slots, w, cx),
            "b" => {
                let p = &mut self.book.place;
                if !p.bookmarks.remove(&p.page) {
                    p.bookmarks.insert(p.page);
                }
                self.save(false, cx);
            }
            "c" => {
                self.book.place.continuous = !self.book.place.continuous;
                if self.book.place.continuous {
                    self.book.place.spread = false;
                    self.book.place.width = true;
                }
                self.zoom = 1.;
                self.go(self.book.place.page, cx);
            }
            "d" => {
                self.book.place.continuous = false;
                self.book.place.spread = !self.book.place.spread;
                self.go(self.book.place.page, cx);
            }
            "m" => {
                self.book.place.manga = !self.book.place.manga;
                self.save(false, cx);
            }
            "w" | "0" => {
                self.zoom = 1.;
                self.book.place.width = k == "w";
                self.go(self.book.place.page, cx);
            }
            "+" | "=" => self.zoom_by(1.15),
            "-" => self.zoom_by(1. / 1.15),
            "retry" => self.go(self.book.place.page, cx),
            _ => {
                if let Ok(n) = k.strip_prefix("goto-").unwrap_or("").parse() {
                    self.go(n, cx);
                }
            }
        }
        cx.notify();
    }
    fn theme(&self, cx: &App) -> Palette {
        self.parent
            .as_ref()
            .and_then(|p| p.upgrade())
            .map(|p| p.read(cx).palette())
            .unwrap_or_else(|| appearance::palette(0, false, 0))
    }
    fn button(
        &self,
        k: &str,
        caption: impl Into<SharedString>,
        on: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + Styled {
        let key = k.to_string();
        let (bg, ink, hover) = if on {
            let theme = self.theme(cx);
            let ink = if appearance::luminance(theme.accent) > 0.18 {
                0x101216
            } else {
                0xffffff
            };
            (theme.accent, ink, appearance::mix(theme.accent, theme.ink, 10))
        } else if self.closing {
            let theme = self.theme(cx);
            (theme.bg, theme.ink, theme.tint)
        } else {
            (0x292e36, 0xf5f7fa, 0x414b5c)
        };
        row()
            .id(SharedString::from(format!("reader-{k}")))
            .test_support()
            .cursor_pointer()
            .flex_shrink_0()
            .justify_center()
            .rounded_md()
            .px_2()
            .py_1()
            .bg(rgb(bg))
            .hover(move |s| s.bg(rgb(hover)))
            .child(title(caption, 13., ink))
            .on_click(cx.listener(move |s, _, w, cx| s.command(&key, w, cx)))
    }
}
impl Render for Reader {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let b = &self.book;
        let p = &b.place;
        let mut root = col()
            .relative()
            .size_full()
            .bg(rgb(0x101216))
            .font_family("Inter")
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|s, _, w, cx| { cx.stop_propagation(); s.command("pageup",w,cx); }))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|s, _, w, cx| { cx.stop_propagation(); s.command("pagedown",w,cx); }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.is_held
                    && !matches!(e.keystroke.key.as_str(), "left" | "right" | "+" | "-" | "=")
                {
                    return;
                }
                s.command(&e.keystroke.key, w, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, _| s.drag = None))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    s.drag = None;
                    return;
                }
                if let Some((start, offset)) = s.drag {
                    s.scroll.set_offset(point(
                        offset.x + e.position.x - start.x,
                        offset.y + e.position.y - start.y,
                    ));
                    s.follow_scroll(w, cx);
                    cx.notify()
                }
            }));
        if self.closing {
            let theme = self.theme(cx);
            let mut dialog = col()
                .w_full()
                .max_w(px(470.))
                .p_5()
                .gap_3()
                .rounded_xl()
                .bg(rgb(theme.panel))
                .child(title("Close the reader?", 21., theme.ink))
                .child(
                    label(
                        "Return to your library or exit Reforged and all reader windows.",
                        14.,
                        theme.muted,
                    )
                    .whitespace_normal(),
                )
                .child(self.button(
                    "remember",
                    if self.remember {
                        "☑  Always do this"
                    } else {
                        "☐  Always do this"
                    },
                    self.remember,
                    cx,
                ));
            if !self.note.is_empty() {
                dialog =
                    dialog.child(label(self.note.clone(), 13., theme.accent).whitespace_normal());
            }
            return root.items_center().justify_center().child(
                dialog
                    .child(self.button("return", "Return to Reforged", true, cx).py_2())
                    .child(self.button("quit", "Close Reforged", false, cx).py_2())
                    .child(self.button("cancel", "Cancel", false, cx)),
            );
        }
        let range = b.range();
        let caption = if range.len() == 2 {
            format!("{}–{} / {}", range.start + 1, range.end, b.count)
        } else {
            format!("{} / {}", p.page + 1, b.count)
        };
        if !self.hidden {
            let narrow = w.viewport_size().width < px(650.);
            let mut header = row().occlude().child(self.button(
                "close",
                if narrow {
                    "‹ Reforged"
                } else {
                    "‹ Return to Reforged"
                },
                true,
                cx,
            ));
            header = header.child(
                shortcuts::icon("keys-reader", 0xf4f6f9)
                    .test_support()
                    .on_click(cx.listener(|s, _, w, cx| s.command("f1", w, cx))),
            );
            if self.library_window.is_none() && self.parent.is_some() {
                header = header.child(self.button("pop", "New Window", false, cx));
            }
            header = header.child(self.button(
                "f11",
                if w.is_fullscreen() {
                    "Exit Fullscreen"
                } else {
                    "Fullscreen"
                },
                w.is_fullscreen(),
                cx,
            ));
            let top = row()
                .w_full()
                .h(px(42.))
                .px_2()
                .child(title(b.name.clone(), 15., 0xf4f6f9).flex_1().truncate())
                .child(header);
            if w.is_fullscreen() {
                root = root.child(top);
            } else {
                root = root.child(
                    TitleBar::new()
                        .on_close_window(cx.listener(|s, _, w, cx| s.request_close(w, cx)))
                        .h(px(42.))
                        .bg(rgb(0x1c2026))
                        .text_color(rgb(0xffffff))
                        .child(top),
                );
            }
        }
        let mut viewport = row().relative().flex_1().min_h_0().w_full().gap_0();
        let bounds = self.scroll.bounds().size;
        let scroll = self.scroll.clone();
        let view = cx.weak_entity();
        w.on_next_frame(move |_, cx| {
            if scroll.bounds().size != bounds {
                let _ = view.update(cx, |_, cx| cx.notify());
            }
        });
        let width = if bounds.width > px(1.) {
            f32::from(bounds.width)
        } else {
            f32::from(w.viewport_size().width) - 88.
        };
        let height = if bounds.height > px(1.) {
            f32::from(bounds.height)
        } else {
            f32::from(w.viewport_size().height) - 98.
        };
        let order = b.display_order(range.clone());
        let aspect = order
            .iter()
            .map(|n| self.pages.get(n).map_or(0.65, |v| v.aspect))
            .sum::<f32>();
        let h = if p.width {
            width / aspect
        } else {
            (width / aspect).min(height)
        } * self.zoom;
        let mut spread = row()
            .items_start()
            .gap_0()
            .flex_shrink_0()
            .w(px(h * aspect))
            .h(px(h));
        for n in order {
            if let Some(page) = self.pages.get(&n) {
                spread = spread.child(
                    img(page.image.clone())
                        .flex_shrink_0()
                        .w(px(h * page.aspect))
                        .h(px(h))
                        .object_fit(ObjectFit::Contain),
                );
            } else if let Some(error) = self.failed.get(&n) {
                spread = spread.child(
                    col()
                        .gap_2()
                        .child(label(error.clone(), 14., 0xffaaaa))
                        .child(self.button("retry", "Retry", false, cx)),
                );
            } else {
                spread = spread.child(label(format!("Loading page {}…", n + 1), 14., 0xb3bac5));
            }
        }
        let mut canvas = col()
            .id("reader-page")
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, _| {
                    s.drag = Some((e.position, s.scroll.offset()))
                }),
            )
            .on_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                if e.click_count() == 2 {
                    s.command("f11", w, cx);
                }
            }))
            .on_scroll(cx.listener(|s, e: &ScrollEvent, w, cx| {
                let delta = wheel(e);
                if delta == 0. {
                    return;
                }
                if e.modifiers.control {
                    s.zoom_by(if delta > 0. { 1.12 } else { 1. / 1.12 });
                    cx.stop_propagation();
                    cx.notify();
                } else if s.book.place.continuous {
                    s.follow_scroll(w, cx);
                } else {
                    let vertical = match e.delta {
                        ScrollDelta::Lines(v) => v.y,
                        ScrollDelta::Pixels(v) => f32::from(v.y),
                    };
                    // Let the viewport pan until a new vertical gesture starts at an edge.
                    if vertical == 0. || vertical.abs() < delta.abs() { return; }
                    let down = vertical < 0.;
                    let top = -s.scroll.offset().y;
                    if (down && top + px(1.) < s.scroll.max_offset().y) || (!down && top > px(1.)) {
                        return;
                    }
                    let next = s.book.turn(down != s.book.place.manga);
                    if next != s.book.place.page {
                        s.go(next, cx);
                        if !down { s.scroll.scroll_to_bottom(); }
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        if p.continuous {
            for n in 0..b.count {
                let ratio = self.dimensions.get(&n).copied().unwrap_or(0.65);
                let page_height = if p.width {
                    width / ratio
                } else {
                    height.min(width / ratio)
                } * self.zoom;
                let page_width = page_height * ratio;
                let mut frame = row()
                    .justify_center()
                    .flex_shrink_0()
                    .w(px(width.max(page_width)))
                    .h(px(page_height));
                if let Some(image) = self.pages.get(&n) {
                    frame = frame.child(
                        img(image.image.clone())
                            .w(px(page_width))
                            .h(px(page_height))
                            .object_fit(ObjectFit::Contain),
                    );
                } else if let Some(error) = self.failed.get(&n) {
                    frame = frame
                        .child(label(error.clone(), 14., 0xffaaaa))
                        .child(self.button("retry", "Retry", false, cx));
                } else {
                    frame = frame.child(label(format!("Page {}", n + 1), 14., 0xb3bac5));
                }
                canvas = canvas.child(frame);
            }
        } else {
            canvas = canvas.child(
                row()
                    .justify_center()
                    .flex_shrink_0()
                    .w(px(width.max(h * aspect)))
                    .h(px(height.max(h)))
                    .child(spread),
            );
        }
        let arrow = |right| {
            let (side, glyph) = if right {
                ("right", "▶")
            } else {
                ("left", "◀")
            };
            if b.turn(right) == p.page {
                div().w(px(44.)).into_any_element()
            } else {
                self.button(side, glyph, false, cx)
                    .w(px(40.))
                    .h(px(60.))
                    .mx(px(2.))
                    .into_any_element()
            }
        };
        viewport = viewport
            .child(arrow(false))
            .child(canvas)
            .child(arrow(true))
            .child(self.page_bar.horizontal(self.scroll.clone(), self.theme(cx)));
        root = root.child(viewport);
        if !self.hidden || self.menu {
            let accent = self.theme(cx).accent;
            let track = if appearance::luminance(accent) < 0.18 {
                0x929ca9
            } else {
                0x373e48
            };
            root = root.child(
                div()
                    .h(px(2.))
                    .flex_shrink_0()
                    .w_full()
                    .bg(rgb(track))
                    .child(
                        div()
                            .h_full()
                            .w(relative(range.end as f32 / b.count as f32))
                            .bg(rgb(accent)),
                    ),
            );
        }
        if self.menu {
            let slots = (((f32::from(w.viewport_size().width) - 106.) / 84.).floor() as usize)
                .clamp(1, b.count);
            if self.slots != slots {
                let start = self.strip;
                let view = cx.weak_entity();
                w.on_next_frame(move |w, cx| {
                    let _ = view.update(cx, |s, cx| s.browse(start, w, cx));
                });
            }
            let mut list = row()
                .gap(px(4.))
                .justify_center()
                .flex_1()
                .min_w_0()
                .overflow_hidden();
            // Keep the page number legible on the fixed charcoal drawer.
            let accent = self.theme(cx).accent;
            let highlight = (0..=100)
                .step_by(5)
                .map(|t| appearance::mix(accent, 0xffffff, t))
                .find(|&color| appearance::luminance(color) >= 0.31)
                .unwrap_or(0xffffff);
            for n in b.display_order(self.strip..(self.strip + self.slots).min(b.count)) {
                let active = range.contains(&n);
                let mark = if p.bookmarks.contains(&n) { "★ " } else { "" };
                let mut frame = row()
                    .justify_center()
                    .rounded_md()
                    .overflow_hidden()
                    .w_full()
                    .h(px(if active { 110. } else { 94. }))
                    .border_2()
                    .border_color(rgb(if active { highlight } else { 0x46515f }))
                    .bg(rgb(0x20242b));
                frame = match self.thumbs.get(&n) {
                    Some(Some(image)) => frame.child(
                        img(image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                    Some(None) => frame.child(label("Unavailable", 11., 0xffb195)),
                    None => frame.child(label("···", 14., 0xaab4c6)),
                };
                list = list.child(
                    col()
                        .id(SharedString::from(format!("reader-goto-{n}")))
                        .test_support()
                        .cursor_pointer()
                        .items_center()
                        .justify_end()
                        .flex_shrink_0()
                        .w(px(80.))
                        .h(px(134.))
                        .gap_1()
                        .hover(|d| d.bg(rgb(0x343b45)))
                        .rounded_md()
                        .child(frame)
                        .child(title(
                            format!("{mark}{}", n + 1),
                            12.,
                            if active { highlight } else { 0xc1cad5 },
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.go(n, cx);
                            cx.notify();
                        })),
                );
            }
            root = root.child(
                row()
                    .id("page-jump").test_support()
                    .px_2()
                    .py_1()
                    .flex_shrink_0()
                    .bg(rgb(0x282f39))
                    .border_t_1()
                    .border_color(rgb(0x566272))
                    .on_scroll(cx.listener(|s, e: &ScrollEvent, w, cx| {
                        let dy = wheel(e);
                        if dy != 0. {
                            s.browse(
                                if (dy > 0.) != s.book.place.manga {
                                    s.strip.saturating_sub(1)
                                } else {
                                    s.strip + 1
                                },
                                w,
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    }))
                    .child(self.button(if p.manga { "later" } else { "earlier" }, "‹", false, cx).w(px(32.)))
                    .child(list)
                    .child(self.button(if p.manga { "earlier" } else { "later" }, "›", false, cx).w(px(32.))),
            );
            if slots < b.count {
                let last = b.count - slots;
                let start = if p.manga { last.saturating_sub(self.strip) } else { self.strip };
                root = root.child(div().relative().w_full().h(px(13.)).flex_shrink_0().bg(rgb(0x282f39))
                    .child(self.strip_bar.strip(self.theme(cx), start, slots, b.count, true,
                        cx.listener(move |s, index, w, cx| {
                            let start = if s.book.place.manga { last.saturating_sub(*index) } else { *index };
                            s.browse(start, w, cx);
                        }))));
            }
        }
        if !self.note.is_empty() {
            root = root.child(label(self.note.clone(), 13., 0xffb195));
        }
        if !self.hidden || self.menu {
            let controls = row()
                .flex_wrap()
                .justify_center()
                .flex_shrink_0()
                .p_2()
                .bg(rgb(0x1c2026))
                .child(self.button("menu", format!("Pages  {caption}  ▴"), self.menu, cx))
                .child(self.button(
                    "b",
                    if p.bookmarks.contains(&p.page) {
                        "★ Saved"
                    } else {
                        "☆ Bookmark"
                    },
                    p.bookmarks.contains(&p.page),
                    cx,
                ))
                .child(self.button("0", "Fit Page", !p.width && self.zoom == 1., cx))
                .child(self.button("w", "Fit Width", p.width && self.zoom == 1., cx))
                .child(self.button("-", "−", false, cx))
                .child(title(format!("{:.0}%", self.zoom * 100.), 13., 0xe6eaf1))
                .child(self.button("+", "+", false, cx))
                .child(self.button("d", "Two Pages", p.spread, cx))
                .child(self.button("c", "Continuous", p.continuous, cx))
                .child(self.button("m", "Manga Mode", p.manga, cx))
                .child(self.button("h", "Hide Controls", false, cx));
            root = root.child(controls);
        } else {
            root = root.child(row().justify_center().child(self.button(
                "h",
                format!("{caption}   ·   Show Controls"),
                false,
                cx,
            )));
        }
        if self.shortcuts {
            root = root.child(shortcuts::panel(
                true,
                self.theme(cx),
                cx.listener(|s, _, _, cx| {
                    s.shortcuts = false;
                    cx.notify();
                }),
            ));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::{AppContext, Book, Reader, TestAppContext, px, size};
    use gpui_kit::test::{TestEventExt, TestWindowExt};
    #[gpui_kit::test]
    fn detached_return_keeps_library(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut owner = None;
        let main = cx.open_window(size(px(1100.), px(800.)), |w, cx| {
            let v = cx.new(|cx| super::Library::new(super::Store::fixture(), w, cx));
            owner = Some(v.downgrade());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let library = owner.clone().unwrap();
        let mut reader = None;
        let popup = cx.open_window(size(px(520.), px(380.)), |w, cx| {
            let book = Book {
                id: 1,
                stamp: String::new(),
                name: "Test".into(),
                count: 4,
                place: Default::default(),
            };
            let v = cx.new(|cx| {
                let mut r = Reader::new(book, owner, w, cx);
                r.library_window = Some(main.into());
                r
            });
            reader = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        cx.update_window(popup.into(), |_, w, cx| {
            let r = reader.unwrap();
            r.update(cx, |s, cx| s.request_close(w, cx));
            w.render_frame(cx);
            w.click("reader-cancel", cx);
            assert!(!r.read(cx).closing);
            r.update(cx, |s, cx| s.request_close(w, cx));
            w.render_frame(cx);
            w.click("reader-return", cx);
        })
        .unwrap();
        assert!(cx.update_window(popup.into(), |_, _, _| ()).is_err());
        cx.update_window(main.into(), |_, _, cx| {
            let owner = library.upgrade().unwrap();
            assert!(owner.read(cx).db.reader_size().is_some());
            assert!(owner.read(cx).db.window_size().is_none());
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn navigation(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let handle = cx.open_window(size(px(1040.), px(790.)), |w, cx| {
            let book = Book {
                id: 1,
                stamp: String::new(),
                name: "Test".into(),
                count: 6,
                place: Default::default(),
            };
            let v = cx.new(|cx| Reader::new(book, None, w, cx));
            view = Some(v.clone());
            gpui_kit::base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("keys-reader", cx);
            assert!(v.read(cx).shortcuts);
            w.click("keys-done", cx);
            assert!(!v.read(cx).shortcuts);
            crate::navigation::side_button(true,w,cx);
            assert_eq!(v.read(cx).book.place.page, 1);
            crate::navigation::side_button(false,w,cx);
            assert_eq!(v.read(cx).book.place.page, 0);
            w.click("reader-right", cx);
            assert_eq!(v.read(cx).book.place.page, 1);
            w.press("left", cx);
            assert_eq!(v.read(cx).book.place.page, 0);
            w.press("right", cx);
            w.click("reader-d", cx);
            assert_eq!(v.read(cx).book.range(), 1..3);
            w.press("right", cx);
            assert_eq!(v.read(cx).book.range(), 3..5);
            w.click("reader-m", cx);
            w.press("left", cx);
            assert_eq!(v.read(cx).book.range(), 5..6);
            crate::navigation::side_button(false,w,cx);
            assert_eq!(v.read(cx).book.range(),3..5);
            assert_eq!(v.read(cx).book.display_order(3..5),vec![4,3]);
            crate::navigation::side_button(true,w,cx);
            assert_eq!(v.read(cx).book.range(),5..6);
            w.click("reader-b", cx);
            assert!(v.read(cx).book.place.bookmarks.contains(&5));
            w.click("reader-menu", cx);
            w.click("reader-goto-2", cx);
            assert_eq!(v.read(cx).book.place.page, 2);
            w.change_modifiers(
                gpui_kit::Modifiers {
                    control: true,
                    ..Default::default()
                },
                cx,
            );
            w.scroll(
                "reader-page",
                gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., 1.)),
                cx,
            );
            assert!(v.read(cx).zoom > 1.);
            w.scroll(
                "reader-page",
                gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -1.)),
                cx,
            );
            assert!((v.read(cx).zoom - 1.).abs() < 0.01);
            w.change_modifiers(Default::default(), cx);
            w.click("reader-d",cx);
            v.update(cx, |s,cx| { s.zoom = 2.; cx.notify(); });
            w.render_frame(cx);
            assert!(v.read(cx).scroll.max_offset().y > px(0.));
            let down = || gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -1.));
            w.scroll("reader-page",down(),cx);
            assert_eq!(v.read(cx).book.place.page,2);
            v.read(cx).scroll.scroll_to_bottom();
            v.update(cx, |_,cx| cx.notify());
            w.render_frame(cx);
            w.scroll("reader-page",down(),cx);
            assert_eq!(v.read(cx).book.place.page,3);
            assert_eq!(v.read(cx).zoom,2.);
            w.scroll("reader-page",gpui_kit::ScrollDelta::Lines(gpui_kit::point(0.,1.)),cx);
            assert_eq!(v.read(cx).book.place.page,2);
            w.click("reader-c", cx);
            assert!(v.read(cx).book.place.continuous);
            assert!(!v.read(cx).book.place.spread);
            w.click("reader-+", cx);
            assert!(v.read(cx).zoom > 1.);
            w.press("0", cx);
            assert_eq!(v.read(cx).zoom, 1.);
            v.update(cx, |s, _| s.book.count = 44);
            w.click("reader-menu", cx);
            w.click("reader-later", cx);
            assert!(v.read(cx).strip > 0);
            w.render_frame(cx);
            crate::navigation::drag_right(v.read(cx).strip_bar.clone(),w,cx);
            assert_eq!(v.read(cx).strip, 0);
            w.scroll("page-jump", gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., 1.)), cx);
            assert_eq!(v.read(cx).strip,1);
            w.press("m", cx);
            w.render_frame(cx);
            crate::navigation::drag_right(v.read(cx).strip_bar.clone(),w,cx);
            assert_eq!(v.read(cx).strip + v.read(cx).slots, 44);
            while v.read(cx).strip > 0 {
                let before = v.read(cx).strip;
                w.click("reader-earlier", cx);
                assert!(v.read(cx).strip < before);
            }
            w.click("reader-goto-0", cx);
            assert_eq!(v.read(cx).book.place.page, 0);
        })
        .unwrap();
    }
}
