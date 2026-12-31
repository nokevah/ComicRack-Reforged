use super::*;
#[derive(Default)]
pub(super) struct Details {
    pub(super) opening: Option<bool>,
    remember: bool,
    pub(super) tab: usize,
    strip: Option<usize>,
    error: String,
    pub(super) editing: Vec<Entity<InputState>>,
    pub(super) owner: Option<(i64, String)>,
}
fn field(b: &Value, k: &str) -> String {
    match &b[k] {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}
fn date(b: &Value) -> String {
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let month = field(b, "month")
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| months.get(n))
        .copied()
        .unwrap_or("");
    format!("{month} {}", field(b, "year")).trim().into()
}
fn fact(label_text: &str, value: String, p: Palette) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(label(label_text.to_owned(), 12., p.muted))
        .child(
            title(
                if value.is_empty() {
                    "—".to_owned()
                } else {
                    value
                },
                14.,
                p.ink,
            )
            .whitespace_normal(),
        )
}
impl Library {
    pub(super) fn issue_action(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let i = self
            .selected
            .ok_or_else(|| anyhow::anyhow!("Select an issue"))?;
        let b = &self.books[i];
        let id = b["id"].as_i64().unwrap();
        let stamp = text(b, "stamp").to_owned();
        let d = &mut self.ui.issue;
        if let Some(n) = k.strip_prefix("issue-pick:") {
            let n = n.parse::<usize>()?;
            anyhow::ensure!(self.smart.order.contains(&n), "Issue no longer visible");
            self.smart.select(&self.books, n, false, false);
            self.selected = Some(n);
            *d = Details::default();
            self.status = name(&self.books[n]);
            return Ok(());
        }
        if let Some(tab) = k.strip_prefix("issue-tab:") {
            d.owner = None;
            d.tab = tab.parse()?;
            if d.tab == 4 {
                self.collection.select_run(i);
            }
            d.editing.clear();
            d.error.clear();

            return Ok(());
        }
        match k {
            "issue-edit" => {
                d.tab = 1;
                d.owner = Some((id, stamp));
                d.error.clear();
                d.editing = reforged::ISSUE_FIELDS
                    .iter()
                    .map(|(_, key)| {
                        let value = field(b, key);
                        cx.new(|cx| InputState::new(w, cx).default_value(value))
                    })
                    .collect();
            }
            "issue-save" => {
                anyhow::ensure!(
                    d.owner.as_ref() == Some(&(id, stamp)) && self.running.is_none(),
                    "Issue changed or busy"
                );
                self.db
                    .verify_selection(std::slice::from_ref(d.owner.as_ref().unwrap()))?;
                let mut patch = b["overrides"].as_object().cloned().unwrap_or_default();
                for ((tag, key), input) in reforged::ISSUE_FIELDS.iter().zip(&d.editing) {
                    let v = input.read(cx).value().trim().to_string();
                    if v.is_empty() {
                        patch.remove(*tag);
                    } else if v != field(b, key) {
                        patch.insert(tag.to_string(), v.into());
                    }
                }
                if let Err(e) = self.db.call(
                    "metadata",
                    &[id.to_string(), Value::Object(patch).to_string()],
                ) {
                    d.error = e.to_string();
                    return Err(e);
                }
                *d = Details::default();
                self.reload()?;
                self.status = "Saved in library · Use Write Metadata to update the CBZ".into();
            }
            "issue-cancel-open" => d.opening = None,
            "issue-read" | "issue-inline" | "issue-window" | "issue-first" => {
                let first = d.opening.unwrap_or(k == "issue-first");
                let target = match k {
                    "issue-inline" => "inline".to_owned(),
                    "issue-window" => "window".to_owned(),
                    _ => self.db.reader_open_action(),
                };
                if !matches!(target.as_str(), "window" | "inline") {
                    d.opening = Some(first);
                    d.remember = false;
                    w.focus(&self.grid_focus, cx);
                    return Ok(());
                }
                if d.opening.take().is_some() && d.remember {
                    self.db.set_reader_open_action(&target)?;
                }
                let mut book = reader::Book::from_issue(b, &self.db)?;
                if first {
                    book.place.page = 0;
                    self.db.save_progress(
                        book.id,
                        &book.stamp,
                        &serde_json::to_string(&book.place)?,
                        false,
                    )?;
                    self.sync_progress(&book, false);
                }
                if target == "window" {
                    // Read the saved reader bounds only after the Library update releases its borrow.
                    let owner = cx.weak_entity();
                    let library = w.window_handle();
                    cx.defer(move |cx| reader::open_window(book, owner, library, cx));
                } else {
                    let parent = cx.weak_entity();
                    self.reader = Some(cx.new(|cx| reader::Reader::new(book, Some(parent), w, cx)));
                }
            }
            _ => anyhow::bail!("Unknown issue action"),
        }
        Ok(())
    }
    pub(super) fn open_prompt(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette();
        div()
            .absolute()
            .inset_0()
            .id("open-modal")
            .occlude()
            .bg(rgba(0x00000077))
            .flex()
            .items_center()
            .justify_center()
            .child(
                col()
                    .w(px(460.))
                    .max_w_full()
                    .p_5()
                    .gap_3()
                    .rounded_xl()
                    .shadow_lg()
                    .bg(rgb(p.panel))
                    .child(title("Open Reader", 21., p.ink))
                    .child(label(
                        "Where would you like to read this comic?",
                        14.,
                        p.muted,
                    ))
                    .child(
                        row()
                            .flex_wrap()
                            .child(self.button(
                                "issue-window",
                                "issue-window",
                                "New Window",
                                Some(IconName::BookOpen),
                                true,
                                cx,
                            ))
                            .child(self.button(
                                "issue-inline",
                                "issue-inline",
                                "This Window",
                                None,
                                false,
                                cx,
                            )),
                    )
                    .child(
                        row()
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .pt_2()
                            .child(
                                gpui_kit::component::checkbox::Checkbox::new("issue-remember")
                                    .label("Always use this choice")
                                    .checked(self.ui.issue.remember)
                                    .on_change(cx.listener(|s, v: &bool, _, cx| {
                                        s.ui.issue.remember = *v;
                                        cx.notify();
                                    })),
                            )
                            .child(div().flex_1())
                            .child(self.button(
                                "issue-cancel-open",
                                "issue-cancel-open",
                                "Cancel",
                                None,
                                false,
                                cx,
                            )),
                    ),
            )
    }
    pub(super) fn issue_view(
        &self,
        i: usize,
        heading: &str,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let b = &self.books[i];
        let d = &self.ui.issue;
        let p = self.palette();
        let small = width < 660.;
        let size = if d.tab == 4 {
            150.
        } else {
            (height * 0.52)
                .clamp(290., 535.)
                .min(width * if small { 0.95 } else { 0.59 })
        };
        let mut body = col().gap_3().flex_shrink_0().min_w_0();
        let scope = heading.to_owned();
        body = body.child(
            row()
                .child(self.button(
                    "back",
                    "back",
                    if self.tab == 1 { "Browse" } else { "Library" },
                    Some(IconName::ArrowLeft),
                    false,
                    cx,
                ))
                .child(label("›", 15., p.muted))
                .child(
                    self.button("issue-return", "back", scope.clone(), None, true, cx)
                        .min_w_0(),
                )
                .child(label("›", 15., p.muted))
                .child(title("Issue Details", 13., p.ink))
                .child(div().flex_1()),
        );
        let mut card = row()
            .items_start()
            .gap_5()
            .rounded_xl()
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .p_5()
            .flex_shrink_0();
        if small {
            card = card.flex_col().items_center();
        }
        {
            card = card.child(
                col()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .when(d.editing.is_empty(), |cover| {
                        cover.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|s, e: &MouseDownEvent, w, cx| {
                                s.open_comic_menu(e.position, w, cx)
                            }),
                        )
                    })
                    .w(px(size * 0.68))
                    .h(px(size))
                    .child(
                        img(self.images[i].clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        }
        let mut data = col().min_w_0().gap_2();
        data = if small { data.w_full() } else { data.flex_1() };
        let volume = field(b, "vol");
        let mut byline = field(b, "pub").to_uppercase();
        if !volume.is_empty() {
            byline += &format!("    /    VOLUME {volume}");
        }
        if !byline.is_empty() {
            data = data.child(title(byline, 12., p.accent));
        }
        let font = if width < 850. { 23. } else { 29. };
        data = data.child(
            row()
                .flex_wrap()
                .child(title(field(b, "series"), font, p.ink).whitespace_normal())
                .child(label(format!("#{}", issue(b)), font, p.muted)),
        );
        if !text(b, "title").is_empty() {
            data = data.child(label(field(b, "title"), 18., p.ink).whitespace_normal());
        }
        let facts = [
            date(b),
            format!("Issue {}", issue(b)),
            format!("{} pages", field(b, "pages")),
            format!("{} MB", field(b, "mb")),
            field(b, "format"),
        ];
        data = data.child(label(
            facts
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("   ·   "),
            13.,
            p.muted,
        ));
        let mut tabs = row().flex_wrap().border_b_1().border_color(rgb(p.line));
        for (j, t) in [
            (0, "Overview"),
            (4, "Series"),
            (1, "Metadata"),
            (2, "Pages"),
            (3, "File"),
        ] {
            let k = format!("issue-tab:{j}");
            let active = j == d.tab;
            tabs = tabs.child(
                self.button(&format!("tab-{j}"), &k, t, None, false, cx)
                    .px_1()
                    .rounded_none()
                    .border_b_2()
                    .border_color(rgb(if active { p.accent } else { p.panel }))
                    .text_color(rgb(if active { p.accent } else { p.muted })),
            );
        }
        data = data.child(tabs);
        if d.tab == 4 {
            body = body.child(card.child(data));
            if let Some(r) = self.collection.current().filter(|r| r.books.contains(&i)) {
                return body.child(self.run_panel(r, cx));
            }
            return body.child(label("Reopen Series to refresh this volume.", 14., p.muted));
        }
        if !d.error.is_empty() {
            data = data.child(title(d.error.clone(), 14., p.accent));
        }
        match d.tab {
            0 => {
                let summary = text(b, "summary");
                if !summary.is_empty() {
                    data = data.child(
                        label(summary.to_owned(), 14., p.ink)
                            .line_height(rems(1.35))
                            .whitespace_normal()
                            .py_1(),
                    );
                }
                for (a, x, c, y) in [
                    ("Writer", "writer", "Art", "penciller"),
                    ("Colors", "colorist", "Letters", "letterer"),
                ] {
                    data = data.child(
                        row()
                            .items_start()
                            .child(fact(a, field(b, x), p))
                            .child(fact(c, field(b, y), p)),
                    );
                }
                let status = if let Some(n) = b["comicvine"]["issue"].as_i64() {
                    format!("✓  Matched    Comic Vine   ·   {n}")
                } else {
                    field(b, "matching_status")
                };
                data = data.child(title(status, 13., p.accent).mt_1());
            }
            1 => {
                if !d.editing.is_empty() {
                    data=data.child(row().child(self.button("issue-save","issue-save","Save to Library",None,true,cx)).child(self.button("issue-cancel","issue-tab:1","Cancel",None,false,cx)))
                 .child(label("Clear a field to remove your override. Saving leaves the archive unchanged.",13.,p.muted));
                }
                for (j, (tag, key)) in reforged::ISSUE_FIELDS.iter().enumerate() {
                    let mut line = row()
                        .items_start()
                        .child(label(tag.to_string(), 13., p.muted).w(px(99.)));
                    if let Some(input) = d.editing.get(j) {
                        line = line.child(div().flex_1().min_w_0().child(
                            Input::new(input).id(SharedString::from(format!("metadata-{j}"))),
                        ));
                    } else {
                        let value = field(b, key);
                        if value.is_empty() {
                            continue;
                        }
                        line = line.child(
                            label(value, 14., p.ink)
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal(),
                        );
                    }
                    data = data.child(line);
                }
            }
            2 => {
                data = data
                    .child(label(
                        format!(
                            "{} pages · Read resumes where you left off.",
                            field(b, "pages")
                        ),
                        14.,
                        p.muted,
                    ))
                    .child(row().child(self.button(
                        "issue-first",
                        "issue-first",
                        "Start at Page 1",
                        None,
                        false,
                        cx,
                    )));
            }
            _ => {
                data = data
                    .child(fact("File", field(b, "file"), p))
                    .child(fact("Location", field(b, "path"), p))
                    .child(fact(
                        "Embedded ComicInfo.xml",
                        if b["metadata"] == true {
                            "Present".into()
                        } else {
                            "Absent".into()
                        },
                        p,
                    ));
            }
        }
        if d.editing.is_empty() {
            let (status, caption) = if b["read"] == true {
                ("sel-unread", "Mark Unread")
            } else {
                ("sel-read", "Mark Read")
            };
            let (fav, fav_label) = self.favourite_action(true);
            let reading = row().gap_1().child(self.button(
                "issue-read",
                "issue-read",
                "Read",
                Some(IconName::BookOpen),
                true,
                cx,
            ));
            let state = row()
                .gap_1()
                .child(self.button(status, status, caption, None, false, cx))
                .child(self.button(fav, fav, fav_label, None, false, cx));
            let options = row()
                .gap_1()
                .child(self.button("issue-edit", "issue-edit", "Edit Metadata", None, false, cx))
                .child(self.button(
                    "issue-more",
                    "issue-more",
                    "More  ▾",
                    None,
                    self.ui.comic_menu.is_some(),
                    cx,
                ));
            if shelves::partial(b) {
                data = data.child(
                    title(
                        format!("Continue on page {}", shelves::position(b)),
                        14.,
                        p.accent,
                    )
                    .mt_2(),
                );
            }
            data = data.child(
                row()
                    .flex_wrap()
                    .mt_2()
                    .pt_3()
                    .gap_2()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(reading)
                    .child(state)
                    .child(options),
            );
        }
        body = body.child(card.child(data));
        let order = &self.smart.order;
        let pos = order.iter().position(|n| *n == i).unwrap_or(0);
        let slots = ((width / 120.).floor() as usize).clamp(1, 12);
        let n = slots.min(order.len());
        let last = order.len() - n;
        let start = d
            .strip
            .unwrap_or_else(|| pos.saturating_sub(n / 2))
            .min(last);
        let mut head = row().child(title(scope, 18., p.ink).flex_1().truncate());
        for (id, symbol, target) in [
            ("issue-left", "‹", pos.checked_sub(1)),
            ("issue-right", "›", Some(pos + 1)),
        ] {
            if let Some(idx) = target.and_then(|j| order.get(j)) {
                head = head.child(
                    self.button(id, &format!("issue-pick:{idx}"), symbol, None, false, cx)
                        .rounded_full(),
                );
            }
        }
        let mut strip = row()
            .id("cover-strip")
            .test_support()
            .items_start()
            .w_full()
            .flex_shrink_0()
            .on_scroll(cx.listener(move |s, e: &ScrollEvent, _, cx| {
                let dy = reader::wheel(e);
                if dy != 0. && last > 0 {
                    let old = s.ui.issue.strip.unwrap_or(start).min(last);
                    s.ui.issue.strip = Some(if dy < 0. {
                        (old + 1).min(last)
                    } else {
                        old.saturating_sub(1)
                    });
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        let tile = ((width - 8. * (slots - 1) as f32 * self.look.font as f32 / 16.) / slots as f32)
            .floor()
            .clamp(50., 160.);
        for &idx in &order[start..start + n] {
            let book = &self.books[idx];
            let k = format!("issue-pick:{idx}");
            let active = idx == i;
            strip = strip.child(
                self.button(&format!("thumb-{idx}"), &k, "", None, false, cx)
                    .flex_col()
                    .items_start()
                    .min_w_0()
                    .w(px(tile))
                    .flex_shrink_0()
                    .p_0()
                    .gap_1()
                    .child(
                        div()
                            .w_full()
                            .h(px((tile - 10.) * 1.56 + 10.))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .p(px(3.))
                            .rounded_md()
                            .border_2()
                            .border_color(rgb(if active { p.accent } else { p.bg }))
                            .child(
                                img(self.images[idx].clone())
                                    .w_full()
                                    .h(px((tile - 10.) * 1.56))
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .child(
                        title(
                            field(book, "series"),
                            13.,
                            if active { p.accent } else { p.ink },
                        )
                        .w_full()
                        .truncate(),
                    )
                    .child(label(
                        format!("#{}  {}", issue(book), field(book, "year")),
                        12.,
                        p.muted,
                    )),
            );
        }
        body.child(head).child(strip)
    }
}
