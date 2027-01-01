use super::*;
use gpui_kit::component::checkbox::Checkbox;
use std::{cell::RefCell, collections::HashSet, rc::Rc};
type Key = (i64, String);
pub(super) enum PanTarget {
    Scroll(ScrollHandle),
    Strip { position: f32, last: usize, stride: f32 },
}
#[derive(Default)]
pub(super) struct Interaction {
    pub context: Option<String>,
    pub comic_menu: Option<(Point<Pixels>, bool)>,
    pub convert: Vec<i64>,
    pub original: reforged::Original,
    pub request: u64,
    pub estimate: Option<Result<reforged::Space, String>>,
    pub info: bool,
    pub issue: issue_view::Details,
    pub list_focus: bool,
    pub pending: Vec<Key>,
    pub remove_error: Option<String>,
    pub disk: bool,
    pub skip: bool,
    pub removed: Vec<(i64, String, i64, bool)>,
    pub bounds: Rc<RefCell<Vec<(usize, Bounds<Pixels>)>>>,
    pub start: Option<Point<Pixels>>,
    pub pan: Option<(Point<Pixels>, PanTarget)>,
    pub held_pan: bool,
    pan_timer: Option<Task<()>>,
    pub start_offset: Pixels,
    pub pointer: Point<Pixels>,
    ticking: bool,
    pub rect: Option<Bounds<Pixels>>,
    base: HashSet<Key>,
    pub suppress: bool,
}
fn amount(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.2} GiB", bytes as f64 / 1073741824.)
    } else {
        format!("{} MiB", bytes.div_ceil(1048576))
    }
}
impl Interaction {
    pub fn can_convert(&self) -> bool {
        matches!(&self.estimate,Some(Ok(s)) if s.output>0 && (s.available==0 || s.needed(self.original)<=s.available))
    }
}
impl Library {
    pub(super) fn request_delete(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        if self.confirm || !self.ui.pending.is_empty() {
            return Ok(());
        }
        if self.ui.list_focus && self.active().is_some() {
            self.confirm = true;
        } else if !self.smart.chosen.is_empty() {
            anyhow::ensure!(
                self.running.is_none(),
                "Wait for the current task before removing comics"
            );
            self.ui.pending = self.smart.chosen.iter().cloned().collect();
            self.ui.disk = false;
            self.ui.skip = false;
            if self.db.skip_remove() {
                return self.finish_remove(cx);
            }
        }
        Ok(())
    }
    pub(super) fn finish_remove(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let reviewing = self.reviewing
            && self.ui.pending.len() == 1
            && self
                .ui
                .pending
                .iter()
                .all(|(id, _)| self.vine["jobs"][id.to_string()]["state"] == "review");
        anyhow::ensure!(
            self.running.is_none() || (reviewing && self.running.as_deref() == Some("Comic Vine")),
            "Wait for the current task"
        );
        let next = self.next_review_id();
        let result = self
            .db
            .remove_books(&self.ui.pending, self.ui.disk, self.ui.skip);
        if let Err(e) = &result {
            if self.ui.pending.len() == 1 {
                self.ui.remove_error = Some(format!("Could not remove comic. {e}"));
                cx.notify();
                return Ok(());
            }
        }
        if reviewing
            && result.is_ok()
            && let Some(i) = self.selected
        {
            self.record_review(i, Outcome::Deleted);
        }
        self.ui.pending.clear();
        self.ui.remove_error = None;
        self.notice = None;
        self.smart.clear();
        self.selected = None;
        self.reload()?;
        let n = result?;
        if reviewing {
            self.advance_review(next);
        }
        self.status = format!("Moved {n} to Recycle Bin");
        cx.notify();
        Ok(())
    }
    pub(super) fn modal(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let mut overlay = div()
            .absolute()
            .inset_0()
            .id("delete-overlay")
            .occlude()
            .bg(rgba(0x060a1266))
            .flex()
            .items_center()
            .justify_center();
        let mut card = col()
            .p_5()
            .gap_3()
            .w(px(if self.ui.convert.is_empty() {
                480.
            } else {
                620.
            }))
            .rounded_lg()
            .shadow_lg()
            .bg(rgb(p.panel));
        let caption = if !self.ui.convert.is_empty() {
            let policy = self.ui.original;
            card = card
                .child(title(
                    format!("Convert {} to CBZ?", self.ui.convert.len()),
                    21.,
                    p.ink,
                ))
                .child(label(
                    "CBZs use the same filename and folder. Existing CBZs are skipped.",
                    14.,
                    p.muted,
                ))
                .child(self.original_choices("batch", policy, cx));
            card = match &self.ui.estimate {
                None => card.child(label("Checking archive sizes…", 14., p.muted)),
                Some(Err(reason)) => card.child(label(reason.clone(), 14., p.accent)),
                Some(Ok(s)) => {
                    let needed = s.needed(policy);
                    let free = if s.available == 0 {
                        "Unavailable".to_string()
                    } else {
                        amount(s.available)
                    };
                    let mut info = col().gap_1().bg(rgb(p.bg)).p_3().rounded_md();
                    for (key, value) in [
                        ("Original CBRs", amount(s.source)),
                        ("Estimated CBZ Size", amount(s.output)),
                        ("Estimated Peak Free Space Needed", amount(needed)),
                        ("Available Now", free),
                    ] {
                        info = info.child(
                            row()
                                .child(label(key, 14., p.ink))
                                .child(div().flex_1())
                                .child(title(value, 14., p.ink)),
                        );
                    }
                    if s.skipped > 0 {
                        info = info.child(label(
                            format!("{} existing CBZs skipped", s.skipped),
                            13.,
                            p.muted,
                        ));
                    }
                    if s.available != 0 && needed > s.available {
                        info =
                            info.child(title("Insufficient space for this batch", 14., p.accent));
                    }
                    card.child(info)
                }
            };
            if policy == reforged::Original::Delete {
                "Convert and Permanently Delete CBRs"
            } else {
                "Convert to CBZ"
            }
        } else if self.confirm {
            card = card
                .child(title("Delete Smart List?", 21., p.ink))
                .child(title(
                    self.active().map(list_caption).unwrap_or("").to_owned(),
                    16.,
                    p.accent,
                ))
                .child(label(
                    format!(
                        "Restore this list within {} days. All comics stay in your library.",
                        self.db.retention()
                    ),
                    14.,
                    p.muted,
                ));
            "Delete List"
        } else {
            let n = self.ui.pending.len();
            if let Some(err) = &self.ui.remove_error {
                card = card.child(title(err.clone(), 14., p.accent));
            }
            card = card.child(title(
                if n == 1 {
                    "Remove 1 Comic?".into()
                } else {
                    format!("Remove {n} Comics?")
                },
                21.,
                p.ink,
            ));
            for b in self
                .books
                .iter()
                .filter(|b| self.ui.pending.iter().any(|(id, _)| b["id"] == *id))
                .take(3)
            {
                card = card.child(label(text(b, "file").to_owned(), 13., p.muted).truncate())
            }
            if n > 3 {
                card = card.child(label(format!("and {} more", n - 3), 13., p.muted))
            }
            card = card.child(
                row()
                    .child(
                        Checkbox::new("disk-remove")
                            .checked(self.ui.disk)
                            .on_change(cx.listener(|s, v: &bool, _, cx| {
                                s.ui.disk = *v;
                                s.ui.skip = false;
                                cx.notify()
                            })),
                    )
                    .child(title("Also Remove Files from Disk", 14., p.ink)),
            );
            if self.ui.disk {
                card=card.child(label(format!("Reforged holds these files for {} days, then sends them to the Windows Recycle Bin.",self.db.retention()),14.,p.muted));
                "Recycle Files"
            } else {
                card = card
                    .child(label(
                        format!("Files stay in place. Restore from Reforged’s Recycle Bin within {} days.",self.db.retention()),
                        14.,
                        p.muted,
                    ))
                    .child(
                        row()
                            .child(
                                Checkbox::new("skip-remove")
                                    .checked(self.ui.skip)
                                    .on_change(cx.listener(|s, v: &bool, _, cx| {
                                        s.ui.skip = *v;
                                        cx.notify()
                                    })),
                            )
                            .child(label(
                                "Don’t ask again for library-only removal",
                                14.,
                                p.ink,
                            )),
                    );
                "Remove from Library"
            }
        };
        card = card.child(
            row()
                .justify_end()
                .child(self.button("cancel", "cancel", "Cancel", None, false, cx))
                .when(
                    self.ui.convert.is_empty() || self.ui.can_convert(),
                    |actions| {
                        actions.child(self.button(
                            if self.ui.convert.is_empty() {
                                "delete-confirm"
                            } else {
                                "convert-confirm"
                            },
                            if self.ui.convert.is_empty() {
                                "delete-confirm"
                            } else {
                                "convert-confirm"
                            },
                            caption,
                            None,
                            true,
                            cx,
                        ))
                    },
                ),
        );
        overlay = overlay.child(card);
        div().absolute().inset_0().child(overlay)
    }
    pub(super) fn clear_background(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.smart.clear();
        self.ui.comic_menu = None;
        self.ui.context = None;
        self.ui.list_focus = false;
        self.status = "Ready".into();
        w.focus(&self.grid_focus, cx);
        cx.notify();
    }
    pub(super) fn drag_grid(&self, grid: Div, first: usize, cx: &Context<Self>) -> Div {
        let bounds = self.ui.bounds.clone();
        grid.on_children_prepainted(move |rects, _, _| bounds.borrow_mut().extend((first..).zip(rects)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    s.ui.suppress = false;
                    s.ui.start = Some(e.position);
                    s.ui.start_offset = s.grid_scroll.0.borrow().base_handle.offset().y;
                    s.ui.rect = None;
                    s.ui.base = if e.modifiers.control {
                        s.smart.chosen.clone()
                    } else {
                        HashSet::new()
                    };
                    s.ui.list_focus = false;
                    w.focus(&s.grid_focus, cx);
                }),
            )
    }
    pub(super) fn pan_listener(handle: ScrollHandle, cx: &Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |s, e: &MouseDownEvent, w, cx| {
            let limit = handle.max_offset();
            if limit.x > px(0.) || limit.y > px(0.) {
                s.start_pan(e.position, PanTarget::Scroll(handle.clone()), w, cx);
            }
        })
    }

    pub(super) fn start_pan(&mut self, at: Point<Pixels>, target: PanTarget, w: &mut Window, cx: &mut Context<Self>) {
        self.end_drag(cx);
        cx.stop_propagation();
        self.ui.pan = Some((at, target));
        self.ui.pointer = at;
        self.ui.held_pan = false;
        w.focus(&self.grid_focus, cx);
        self.ui.pan_timer = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                if !matches!(view.update(cx, |s,cx| s.pan_tick(cx)), Ok(true)) { break; }
            }
        }));
        cx.notify();
    }

    pub(super) fn pan_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((origin, target)) = self.ui.pan.as_mut() else { return false };
        let distance = self.ui.pointer - *origin;
        let speed = |d: Pixels| {
            let d = f32::from(d);
            let amount = (d.abs() - 8.).max(0.);
            px(d.signum() * (amount * (0.075 + amount * 0.00065)).min(180.))
        };
        let handle = match target {
            PanTarget::Scroll(handle) => handle,
            PanTarget::Strip { position, last, stride } => {
                // The issue strip advances by whole covers. Keep fractional motion between ticks.
                let old = position.round() as usize;
                *position = (*position + f32::from(speed(distance.x)) / *stride).clamp(0., *last as f32);
                let next = position.round() as usize;
                if next != old {
                    self.ui.issue.strip = Some(next);
                    cx.notify();
                }
                return true;
            }
        };
        let old = handle.offset();
        let limit = handle.max_offset();
        let next = point(
            (old.x - speed(distance.x)).clamp(-limit.x, px(0.)),
            (old.y - speed(distance.y)).clamp(-limit.y, px(0.)),
        );
        if old != next {
            handle.set_offset(next);
            cx.notify();
        }
        true
    }

    pub(super) fn release_pan(&mut self, cx: &mut Context<Self>) {
        // A stationary middle click latches. A held drag ends on release.
        if self.ui.held_pan && self.ui.pan.take().is_some() { cx.notify(); }
    }

    pub(super) fn drag_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some((origin, _)) = &self.ui.pan {
            cx.notify();
            self.ui.pointer = e.position;
            let d = e.position - *origin;
            if e.pressed_button == Some(MouseButton::Middle) && d.x.abs().max(d.y.abs()) > px(8.) {
                self.ui.held_pan = true;
            }
            return;
        }
        let Some(a) = self.ui.start else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        let d = e.position - a;
        if self.ui.rect.is_none() && d.x.abs().max(d.y.abs()) < px(5.) { return; }
        self.ui.pointer = e.position;
        self.drag_update(false, cx);
        if !self.ui.ticking {
            self.ui.ticking = true;
            cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                    if !matches!(view.update(cx, |s, cx| {
                        if s.ui.start.is_none() || s.ui.rect.is_none() {
                            s.ui.ticking = false;
                            return false;
                        }
                        s.drag_update(true, cx);
                        true
                    }), Ok(true)) { break; }
                }
            }).detach();
        }
    }

    pub(super) fn drag_update(&mut self, tick: bool, cx: &mut Context<Self>) {
        let Some(mut a) = self.ui.start else { return };
        let mut b = self.ui.pointer;
        let state = self.grid_scroll.0.borrow();
        let handle = &state.base_handle;
        let viewport = handle.bounds();
        let Some(layout) = state.last_item_size.as_ref() else { return };
        let cols = self.grid_columns;
        let rows = self.smart.order.len().div_ceil(cols);
        if rows == 0 { return; }
        let pitch = layout.contents.height / rows as f32;
        if pitch <= px(0.) { return; }
        let mut offset = handle.offset().y;
        if tick {
            let step = selection_speed(viewport.top() - b.y) - selection_speed(b.y - viewport.bottom());
            let next = (offset + step).clamp(-handle.max_offset().y, px(0.));
            if offset == next { return; }
            offset = next;
            handle.set_offset(point(px(0.), offset));
        }
        // Keep the origin in content coordinates even after its row is recycled.
        a.y += offset - self.ui.start_offset;
        b.y = b.y.clamp(viewport.top(), viewport.bottom());
        let rect = Bounds::new(
            point(a.x.min(b.x), a.y.min(b.y)),
            size((a.x-b.x).abs().max(px(1.)), (a.y-b.y).abs().max(px(1.))),
        );
        self.ui.rect = Some(rect.intersect(&viewport));
        self.ui.suppress = true;
        self.smart.clear();
        self.smart.chosen.clone_from(&self.ui.base);
        let y = viewport.top() + offset;
        let first = ((rect.top() - y) / pitch).floor() as usize;
        let last = (((rect.bottom() - y) / pitch).floor() as usize).min(rows - 1);
        let cells = self.ui.bounds.borrow();
        for &(pos, mut bounds) in cells.iter().take(cols) {
            for row in first..=last {
                bounds.origin.y = y + pitch * row as f32;
                if !rect.intersects(&bounds) { continue; }
                let Some(&i) = self.smart.order.get(row * cols + pos % cols) else { continue };
                let book = &self.books[i];
                self.smart.chosen.insert((book["id"].as_i64().unwrap(), text(book, "stamp").into()));
            }
        }
        cx.notify()
    }
    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.ui.start = None;
        self.ui.base.clear();
        if self.ui.rect.take().is_some() {
            cx.notify()
        }
    }
}

// Distance is signed and grows outward. Keep fine control in the 32 px
// edge band, then ramp up even in a maximized window with little space below.
fn selection_speed(distance: Pixels) -> Pixels {
    let d = f32::from(distance);
    let speed = if d <= 0. {
        24. * (1. + d / 32.).max(0.).powi(2)
    } else {
        24. + d * 1.25
    };
    px(speed.min(144.))
}

#[core::prelude::v1::test]
fn drag_scroll_accelerates_outside_viewport() {
    assert_eq!(selection_speed(px(-33.)), px(0.));
    let steps = [-32., -16., 0., 10., 32., 64., 96.].map(|d| selection_speed(px(d)));
    assert!(steps.windows(2).all(|w| w[1] > w[0]));
    assert_eq!(selection_speed(px(500.)), px(144.));
}
