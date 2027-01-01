use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Default, Clone)]
pub(super) struct Rail {
    grab: Rc<Cell<Option<Pixels>>>,
    pub(super) thumb: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Rail {
    pub(super) fn draw(&self, handle: ScrollHandle, p: Palette) -> impl IntoElement {
        self.native(handle, p, false)
    }

    pub(super) fn horizontal(&self, handle: ScrollHandle, p: Palette) -> impl IntoElement {
        self.native(handle, p, true)
    }

    fn native(&self, handle: ScrollHandle, p: Palette, horizontal: bool) -> impl IntoElement {
        let source = handle.clone();
        self.render_track(p, horizontal, false, move |_| {
            let viewport = source.bounds();
            let (span, max, pos) = if horizontal {
                (viewport.size.width, source.max_offset().x, -source.offset().x)
            } else {
                (viewport.size.height, source.max_offset().y, -source.offset().y)
            };
            if max <= px(0.) { return None; }
            Some((viewport, span / (span + max), pos / max))
        }, move |at, w, _| {
            let mut offset = handle.offset();
            if horizontal { offset.x = -handle.max_offset().x * at; }
            else { offset.y = -handle.max_offset().y * at; }
            handle.set_offset(offset);
            w.refresh();
        })
    }

    // Virtual strips have no offscreen widgets. Seek by first visible item.
    pub(super) fn strip(&self, p: Palette, start: usize, slots: usize, total: usize, slim: bool,
        change: impl Fn(&usize, &mut Window, &mut App) + 'static) -> impl IntoElement {
        let last = total.saturating_sub(slots);
        self.render_track(p, true, slim, move |bounds| {
            if last == 0 { return None; }
            Some((bounds, slots as f32 / total as f32, start as f32 / last as f32))
        }, move |at, w, cx| change(&((at * last as f32).round() as usize), w, cx))
    }

    fn render_track(&self, p: Palette, horizontal: bool, slim: bool,
        metrics: impl FnOnce(Bounds<Pixels>) -> Option<(Bounds<Pixels>, f32, f32)> + 'static,
        change: impl Fn(f32, &mut Window, &mut App) + 'static) -> impl IntoElement {
        let rail = self.clone();
        canvas(move |bounds, w, _| {
            let (viewport, ratio, position) = metrics(bounds)?;
            let span = if horizontal { viewport.size.width } else { viewport.size.height };
            if span <= px(32.) { return None; }
            let length = (span * ratio).max(px(32.)).min(span - px(1.));
            let travel = span - length;
            let off = travel * position.clamp(0., 1.);
            let (track, thumb) = if horizontal {
                let origin = point(viewport.left(), viewport.bottom() - px(13.));
                (Bounds::new(origin, size(span, px(13.))),
                 Bounds::new(origin + point(off, px(if slim { 4.5 } else { 3.5 })), size(length, px(if slim { 4. } else { 6. }))))
            } else {
                let origin = point(viewport.right() - px(13.), viewport.top());
                (Bounds::new(origin, size(px(13.), span)),
                 Bounds::new(origin + point(px(2.), off), size(px(9.), length)))
            };
            let hit = w.insert_hitbox(track, HitboxBehavior::Normal);
            Some((track, thumb, hit, travel, length))
        }, move |_, state, w, _| {
            let Some((track, thumb, hit, travel, length)) = state else {
                rail.thumb.set(None);
                rail.grab.set(None);
                return;
            };
            rail.thumb.set(Some(thumb));
            // Keep the full 13 px pointer target even on the thinner horizontal track.
            let painted = if horizontal {
                Bounds::new(track.origin + point(px(0.), px(if slim { 4. } else { 2.5 })), size(track.size.width, px(if slim { 5. } else { 8. })))
            } else { track };
            w.paint_quad(fill(painted, rgb(p.line)).corner_radii(px(6.)));
            let color = if rail.grab.get().is_some() || hit.is_hovered(w) { p.accent } else { p.muted };
            w.paint_quad(fill(thumb, rgb(color)).corner_radii(px(5.)));
            let axis = move |pt: Point<Pixels>| if horizontal { pt.x } else { pt.y };
            let start = axis(thumb.origin);
            let change = Rc::new(change);
            let seek = move |y: Pixels, grab: Pixels, w: &mut Window, cx: &mut App| {
                let at = ((y - axis(track.origin) - grab) / travel).clamp(0., 1.);
                change(at, w, cx);
            };
            let grab = rail.grab.clone();
            let jump = seek.clone();
            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                if !phase.capture() || e.button != MouseButton::Left || !hit.is_hovered(w) { return; }
                let y = axis(e.position);
                let offset = if y >= start && y <= start + length {
                    y - start
                } else {
                    let middle = length / 2.;
                    jump(y, middle, w, cx);
                    middle
                };
                grab.set(Some(offset));
                w.refresh();
                cx.stop_propagation();
            });
            let grab = rail.grab.clone();
            w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                if !phase.capture() { return; }
                if let Some(offset) = grab.get() {
                    if e.pressed_button != Some(MouseButton::Left) { grab.set(None); return; }
                    seek(axis(e.position), offset, w, cx);
                    cx.stop_propagation();
                }
            });
            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                if phase.capture() && e.button == MouseButton::Left && rail.grab.take().is_some() {
                    w.refresh();
                    cx.stop_propagation();
                }
            });
        }).absolute().inset_0().size_full()
    }
}

// Route the wheel before a parent scroll area can consume it. A normal
// hitbox respects clipped rows and occluding menus without taking focus.
pub(super) fn shelf_wheel(
    listener: impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(|bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal), move |_, hit, w, _| {
        w.on_mouse_event(move |e: &ScrollEvent, phase, w, cx| {
            if phase.capture() && hit.should_handle_scroll(w) && hit.bounds.contains(&e.position) {
                listener(e, w, cx);
            }
        });
    }).absolute().inset_0().size_full()
}

#[cfg(test)]
pub(super) fn middle_click(position: Point<Pixels>, w: &mut Window, cx: &mut App) {
    use gpui_kit::{InputEvent, test::TestWindowExt};
    w.dispatch_event(MouseDownEvent { position, button: MouseButton::Middle, ..Default::default() }.to_platform_input(),cx);
    w.render_frame(cx);
    w.dispatch_event(MouseUpEvent { position, button: MouseButton::Middle, ..Default::default() }.to_platform_input(),cx);
    w.render_frame(cx);
}

#[cfg(test)]
pub(super) fn drag_right(rail: Rail, w: &mut Window, cx: &mut App) {
    use gpui_kit::{InputEvent, test::TestWindowExt};
    let start = rail.thumb.get().expect("horizontal thumb").center();
    assert!(start.y < w.viewport_size().height, "thumb {start:?} outside {:?}",w.viewport_size());
    let end = point(w.viewport_size().width - px(1.), start.y);
    w.dispatch_event(MouseDownEvent { position: start, button: MouseButton::Left, ..Default::default() }.to_platform_input(),cx);
    assert!(rail.grab.get().is_some(), "missed thumb at {start:?}");
    w.render_frame(cx);
    w.dispatch_event(MouseMoveEvent { position: end, pressed_button: Some(MouseButton::Left), ..Default::default() }.to_platform_input(),cx);
    w.render_frame(cx);
    w.dispatch_event(MouseUpEvent { position: end, button: MouseButton::Left, ..Default::default() }.to_platform_input(),cx);
    w.render_frame(cx);
}

// Session-only history stores view state, never actions or archive contents.
#[derive(Default)]
pub(super) struct Visits {
    previous: Vec<Visit>,
    current: Option<Visit>,
    next: Vec<Visit>,
    restore: Option<(Point<Pixels>, Point<Pixels>)>,
}

#[derive(Clone)]
struct Visit {
    tab: usize,
    scope: String,
    issue: Option<usize>,
    issue_tab: usize,
    strip: Option<usize>,
    selected: Option<usize>,
    query: String,
    group: Option<reforged::Category>,
    sort: usize,
    descending: bool,
    list: bool,
    filters: collection::FilterGroup,
    path: Vec<usize>,
    gaps: bool,
    grid: ScrollHandle,
    workspace: ScrollHandle,
    offsets: (Point<Pixels>, Point<Pixels>),
}

impl Visit {
    fn freeze(&mut self) {
        self.offsets = (self.grid.offset(), self.workspace.offset());
    }
}

impl Library {
    pub(super) fn search_page(&mut self, query: &str, w: &mut Window, cx: &mut Context<Self>) {
        if (self.scope != "Search Results" && self.sorting == RELEVANCE)
            || (self.scope != "Recently Released" && self.sorting == RELEASE_DATE) {
            self.sorting = 0;
            self.descending = false;
        }
        if self.visits.restore.is_some() || self.wizard != 0 || self.smart.editor.is_some()
            || self.setup.page != 0 || self.tab == 2 { return; }
        let results = self.scope == "Search Results";
        if query.trim().is_empty() {
            if results {
                if let Some(parent) = self.visits.previous.iter().rfind(|v| v.scope != "Search Results").cloned() {
                    self.apply_visit(parent,w,cx);
                } else {
                    self.scope = "All Comics".into();
                }
            }
        } else if !results || self.visits.current.as_ref().is_some_and(|v| v.query != query) {
            self.match_group = None;
            self.tab = 0;
            if !results {
                self.sorting = RELEVANCE;
                self.descending = false;
            }
            self.scope = "Search Results".into();
            self.ui.info = false;
            self.ui.issue = Default::default();
            self.ui.list_focus = false;
            self.smart.clear();
            self.selected = None;
            self.sort_open = false;
        }
    }

    pub(super) fn record_visit(&mut self, workspace: &ScrollHandle, cx: &Context<Self>) {
        if self.setup.page != 0 || self.wizard != 0 || self.smart.editor.is_some() || self.reviewing {
            return;
        }
        let grid = self.grid_scroll.0.borrow().base_handle.clone();
        let restoring = self.visits.restore.take();
        if let Some((a,b)) = restoring {
            grid.set_offset(a);
            workspace.set_offset(b);
        }
        let visit = Visit {
            tab: self.tab, scope: self.scope.clone(),
            issue: if self.ui.info { self.selected } else { None },
            issue_tab: self.ui.issue.tab, strip: self.ui.issue.strip,
            selected: self.selected.filter(|&i| self.books.get(i).is_some_and(|b| self.smart.contains(b))),
            group: self.match_group,
            query: self.search.read(cx).value().to_string(),
            sort: self.sorting, descending: self.descending, list: self.list_view,
            filters: self.collection.root.clone(), path:self.collection.path.clone(), gaps: self.collection.gaps_only,
            grid, workspace: workspace.clone(), offsets: Default::default(),
        };
        let history = &mut self.visits;
        if let Some(mut old) = history.current.replace(visit) {
            let here = history.current.as_ref().unwrap();
            if restoring.is_some() { return; }
            // Typing, scrolling, selection and switching detail tabs update the same entry.
            if old.tab == here.tab && old.scope == here.scope && old.issue == here.issue {
                if old.query != here.query || old.group != here.group { history.next.clear(); }
                return;
            }
            old.freeze();
            // Esc and the Library breadcrumb already returned to the parent.
            if old.issue.is_some() && here.issue.is_none() && old.tab == here.tab && old.scope == here.scope
                && let Some(parent) = history.previous.iter().rposition(|v| v.issue.is_none() && v.tab == here.tab && v.scope == here.scope)
            {
                history.previous.truncate(parent);
                history.next.clear();
                history.next.push(old);
                return;
            }
            history.next.clear();
            if history.previous.len() >= 64 { history.previous.remove(0); }
            history.previous.push(old);
        }
    }

    pub(super) fn navigate(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.confirm || !self.ui.pending.is_empty() || !self.ui.convert.is_empty()
            || self.ui.issue.opening.is_some() || self.ui.issue.owner.is_some()
            || self.ui.comic_menu.is_some() || self.ui.context.is_some()
            || self.smart.editor.is_some() || self.basket.confirm || self.scrape_popup
            || self.wizard != 0 || self.reviewing || self.setup.page != 0 || self.shortcuts
            || self.look.open || self.activity || self.sort_open || self.detail
            || self.visits.restore.is_some() { return; }
        let h = &mut self.visits;
        let Some(target) = (if forward { h.next.pop() } else { h.previous.pop() }) else {
            if !forward && self.ui.info {
                self.ui.info = false;
                self.ui.issue = Default::default();
                cx.notify();
            }
            return;
        };
        if let Some(mut current) = h.current.take() {
            current.freeze();
            if forward { h.previous.push(current); } else { h.next.push(current); }
        }
        self.apply_visit(target,w,cx);
    }

    fn apply_visit(&mut self, target: Visit, w: &mut Window, cx: &mut Context<Self>) {
        self.visits.restore = Some(target.offsets);
        self.end_drag(cx);
        self.ui.pan = None;
        self.ui.list_focus = false;
        self.tab = target.tab;
        self.scope = target.scope;
        self.match_group = target.group;
        self.sorting = target.sort;
        self.descending = target.descending;
        self.list_view = target.list;
        self.collection.reset();
        self.drawer.tags_tab=false;
        self.collection.root = target.filters;
        self.collection.path=target.path;
        self.drawer.restore_percent(&self.collection, w, cx);
        if !self.collection.root.children.is_empty(){self.drawer.advanced=true;}
        self.drawer.invalidate();
        self.collection.gaps_only = target.gaps;
        self.ui.issue = Default::default();
        self.ui.info = target.issue.is_some();
        self.selected = target.issue.or(target.selected);
        self.smart.clear();
        if let Some(i) = self.selected {
            self.smart.select(&self.books, i, false, false);
            if self.ui.info {
                self.ui.issue.tab = target.issue_tab;
                self.ui.issue.strip = target.strip;
                if target.issue_tab == 4 { self.collection.select_run(i); }
            }
        }
        if &*self.search.read(cx).value() != target.query.as_str() {
            self.search.update(cx, |input,cx| input.set_value(target.query,w,cx));
        }
        w.focus(&self.grid_focus,cx);
        cx.notify();
    }
}

#[cfg(test)]
pub(super) fn side_button(forward: bool, w: &mut Window, cx: &mut App) {
    use gpui_kit::{InputEvent, test::TestWindowExt};
    let button = MouseButton::Navigate(if forward { NavigationDirection::Forward } else { NavigationDirection::Back });
    let position = point(px(350.),px(250.));
    w.dispatch_event(MouseDownEvent { position, button, ..Default::default() }.to_platform_input(),cx);
    w.dispatch_event(MouseUpEvent { position, button, ..Default::default() }.to_platform_input(),cx);
    w.render_frame(cx);
}

#[cfg(test)]
impl Visits {
    pub(super) fn test_workspace(&self) -> ScrollHandle {
        self.current.as_ref().unwrap().workspace.clone()
    }
}
