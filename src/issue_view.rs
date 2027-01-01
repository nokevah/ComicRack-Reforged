use super::*;
#[derive(Default)]
pub(super) struct Details {
    pub(super) opening: Option<bool>,
    remember: bool,
    pub(super) tab: usize,
    pub(super) pane: ScrollHandle,
    pub(super) strip: Option<usize>,
    pub(super) bar: navigation::Rail,
    error: String,
    pub(super) custom: Vec<(Entity<InputState>,Entity<InputState>)>,
    pub(super) editing: Vec<Entity<InputState>>,
    pub(super) owner: Option<(i64, String)>,
}
fn custom_row(name:&str, value:&str, w:&mut Window, cx:&mut Context<Library>) -> (Entity<InputState>,Entity<InputState>) {
    (cx.new(|cx|InputState::new(w,cx).placeholder("Field name").default_value(name.to_owned())),
     cx.new(|cx|InputState::new(w,cx).placeholder("Value").default_value(value.to_owned())))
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
        if k == "issue-recenter" {
            d.strip = None;
            cx.notify();
            return Ok(());
        }
        if let Some(n) = k.strip_prefix("issue-pick:") {
            let (n, strip) = match n.split_once(':') {
                Some((idx, start)) => (idx.parse::<usize>()?, Some(start.parse::<usize>()?)),
                None => (n.parse::<usize>()?, None),
            };
            anyhow::ensure!(self.smart.order.contains(&n), "Issue no longer visible");
            self.smart.select(&self.books, n, false, false);
            self.selected = Some(n);
            *d = Details { strip, ..Default::default() };
            self.status = name(&self.books[n]);
            return Ok(());
        }
        if let Some(tab) = k.strip_prefix("issue-tab:") {
            d.owner = None;
            d.tab = tab.parse()?;
            d.pane = ScrollHandle::new();
            if d.tab == 4 {
                self.collection.select_run(i);
            }
            d.editing.clear();
            d.custom.clear();
            d.error.clear();

            return Ok(());
        }
        match k {
            "issue-edit" => {
                d.tab = 1;
                d.pane = ScrollHandle::new();
                d.owner = Some((id, stamp));
                d.error.clear();
                d.custom = b["custom"].as_object().into_iter().flatten()
                    .map(|(key,v)|custom_row(key,v.as_str().unwrap_or_default(),w,cx)).collect();
                d.editing = reforged::ISSUE_FIELDS
                    .iter()
                    .map(|(_, key)| {
                        let value = field(b, key);
                        cx.new(|cx| InputState::new(w, cx).default_value(value))
                    })
                    .collect();
            }
            "issue-custom-add" if !d.editing.is_empty() && d.custom.len()<32 => {
                let pair=custom_row("","",w,cx);
                pair.0.update(cx,|e,cx|e.focus(w,cx));
                d.custom.push(pair);
                d.error.clear();
            }
            key if key.starts_with("issue-custom-remove:") => {
                let j=key.split_once(':').unwrap().1.parse::<usize>()?;
                if j<d.custom.len(){d.custom.remove(j);}
                d.error.clear();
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
                let custom:Vec<_>=d.custom.iter().map(|(k,v)|(k.read(cx).value().to_string(),v.read(cx).value().to_string())).collect();
                let saved = match self.db.call(
                    "metadata",
                    &[id.to_string(), Value::Object(patch).to_string(),serde_json::to_string(&custom)?],
                ) {
                    Ok(saved) => saved,
                    Err(e) => {
                        d.error = e.to_string();
                        return Err(e);
                    }
                };
                *d = Details::default();
                self.reload()?;
                self.status = if saved["queued"] == true {
                    "Saved in library · CBZ update queued"
                } else {
                    "Saved in library"
                }.into();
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
        // The window sets the frame dimensions. Only the tab body scrolls.
        let scale = self.look.font as f32 / 16.;
        // Reserve room for the cover strip on shorter windows.
        let frame = (height - 405. * scale).clamp(440. * scale, 580. * scale);
        let size = frame.min(535. * scale).min(width * if small { 0.50 } else { 0.52 });
        let content_width = width - 40. * scale - 2.
            - if small { 0. } else { size * 0.68 + 20. * scale };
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
            .items_center()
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
                        img(self.cover_image(i))
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        }
        let mut data = col().min_w_0().gap_2().h(px(frame)).flex_shrink_0();
        data = if small { data.w_full() } else { data.flex_1() };
        let volume = field(b, "vol");
        let mut byline = field(b, "pub").to_uppercase();
        if !volume.is_empty() {
            byline += &format!("    /    VOLUME {volume}");
        }
        // Reserve optional lines so the tabs stay put when changing issues.
        data = data.child(title(byline, 12., p.accent).h(rems(1.15)).truncate());
        let font = if width < 850. { 23. } else { 29. };
        data = data.child(
            row().flex_shrink_0()
                .child(title(field(b, "series"), font, p.ink).min_w_0().truncate())
                .child(label(format!("#{}", issue(b)), font, p.muted).flex_shrink_0()),
        );
        data = data.child(label(field(b, "title"), 18., p.ink).h(rems(1.75)).truncate());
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
        let header = data.child(tabs.flex_shrink_0());
        let mut data = col().gap_2().min_w_0().flex_shrink_0();
        if !d.error.is_empty() {
            data = data.child(title(d.error.clone(), 14., p.accent));
        }
        match d.tab {
            4 => {
                if let Some(r) = self.collection.current().filter(|r| r.books.contains(&i)) {
                    data = data.child(self.run_panel(r, content_width - 12., frame < 535. * scale, cx));
                } else {
                    data = data.child(label("Reopen Series to refresh this volume.", 14., p.muted));
                }
            }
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
                if d.editing.is_empty() && let Some(values)=b["virtual_tags"].as_object() && !values.is_empty() {
                    data=data.child(title("Virtual Tags",15.,p.ink));
                    for (&id,tag) in &self.drawer.tags.defs {
                        if let Some(v)=values.get(&id.to_string()).and_then(Value::as_str) {
                            data=data.child(row().items_start()
                                .child(label(tag.name.clone(),13.,p.muted).w(relative(0.34)).whitespace_normal())
                                .child(label(v.to_owned(),14.,p.ink).flex_1().min_w_0().whitespace_normal()));
                        }
                    }
                }
                if !d.editing.is_empty() {
                    let hint = if self.db.auto_metadata() {
                        "Eligible Inbox CBZs update automatically after saving."
                    } else {
                        "Automatic CBZ updates are off."
                    };
                    data = data.child(label(format!("Clear a field to remove your override. {hint}"), 13., p.muted).whitespace_normal());
                }
                if !d.editing.is_empty() {
                    data=data.child(row().justify_between()
                        .child(title("Custom Fields",15.,p.ink))
                        .when(d.custom.len()<32, |r|r.child(self.button("issue-custom-add","issue-custom-add","+ Add field",None,false,cx).py_1())))
                        .child(label("Stored in this library only",13.,p.muted));
                    for (j,(key,value)) in d.custom.iter().enumerate() {
                        let remove=format!("issue-custom-remove:{j}");
                        data=data.child(row().flex_shrink_0()
                            .child(div().w(relative(0.34)).min_w_0().child(Input::new(key).id(SharedString::from(format!("custom-key-{j}")))))
                            .child(div().flex_1().min_w_0().child(Input::new(value).id(SharedString::from(format!("custom-value-{j}")))))
                            .child(self.button(&remove,&remove,"Remove",None,false,cx).px_2()));
                    }
                    data=data.child(title("Comic metadata",15.,p.ink).pt_2().border_t_1().border_color(rgb(p.line)));
                } else if let Some(fields)=b["custom"].as_object() {
                    data=data.child(title("Custom Fields",15.,p.ink));
                    for (key,value) in fields {
                        data=data.child(row().items_start()
                            .child(label(key.clone(),13.,p.muted).w(relative(0.34)).whitespace_normal())
                            .child(label(value.as_str().unwrap_or_default().to_owned(),14.,p.ink).flex_1().min_w_0().whitespace_normal()));
                    }
                    data=data.child(title("Comic metadata",15.,p.ink).pt_2().border_t_1().border_color(rgb(p.line)));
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
        if shelves::partial(b) && d.editing.is_empty() {
            data = data.child(title(format!("Continue on page {}", shelves::position(b)), 14., p.accent));
        }
        let pane = SharedString::from(format!("issue-pane-{i}-{}-{}", d.tab, !d.editing.is_empty()));
        let data = header.child(col().id(pane).min_h_0().flex_1().overflow_y_scroll()
            .track_scroll(&d.pane)
            .on_mouse_down(MouseButton::Middle, Self::pan_listener(d.pane.clone(), cx))
            .child(data));
        let mut footer = row().flex_shrink_0().flex_wrap().pt_3().gap_2().border_t_1().border_color(rgb(p.line));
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
            footer = footer.child(reading).child(state).child(options);
        } else {
            footer = footer
                .child(self.button("issue-save","issue-save","Save to Library",None,true,cx))
                .child(self.button("issue-cancel","issue-tab:1","Cancel",None,false,cx));
        }
        body = body.child(card.child(data.child(footer)));
        if d.tab == 4 {
            return body;
        }
        let order: Vec<_> = if let Some(run) = self.collection.runs.iter().find(|r| r.books.contains(&i)) {
            let members: std::collections::HashSet<_> = run.books.iter().copied().collect();
            self.smart.order.iter().copied().filter(|idx| members.contains(idx)).collect()
        } else { vec![i] };
        let pos = order.iter().position(|n| *n == i).unwrap_or(0);
        let slots = ((width / 120.).floor() as usize).clamp(1, 12);
        let n = slots.min(order.len());
        let last = order.len() - n;
        let start = d
            .strip
            .unwrap_or_else(|| pos.saturating_sub(n / 2))
            .min(last);
        let mut head = row().child(title(text(&self.books[i], "series").to_owned(), 18., p.ink).flex_1().truncate());
        if !(start..start + n).contains(&pos) {
            let number = issue(&self.books[i]);
            let caption = if pos < start {
                format!("← Back to #{number}")
            } else {
                format!("Back to #{number} →")
            };
            head = head.child(self.button("issue-recenter", "issue-recenter", caption, None, true, cx));
        }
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
            .on_mouse_down(MouseButton::Middle, cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                if last > 0 {
                    let target = interaction::PanTarget::Strip {
                        position: start as f32, last, stride: (width / slots as f32).max(1.),
                    };
                    s.start_pan(e.position, target, w, cx);
                }
            }))
            .test_support()
            .items_start()
            .w_full()
            .flex_shrink_0()
            .relative()
            .child(navigation::shelf_wheel(cx.listener(move |s, e: &ScrollEvent, _, cx| {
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
            })));
        let tile = ((width - 8. * (slots - 1) as f32 * self.look.font as f32 / 16.) / slots as f32)
            .floor()
            .clamp(50., 160.);
        for &idx in &order[start..start + n] {
            let book = &self.books[idx];
            let k = format!("issue-pick:{idx}:{start}");
            let active = idx == i;
            let contrast = if appearance::luminance(p.accent) > 0.18 { 0x101114 } else { 0xffffff };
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
                            .relative()
                            .overflow_hidden()
                            .p(px(3.))
                            .rounded_md()
                            .border_2()
                            .when(active, |frame| frame.bg(rgb(p.accent)))
                            .border_color(rgb(if active { p.accent } else { p.bg }))
                            .child(
                                img(self.cover_image(idx))
                                    .w_full()
                                    .h(px((tile - 10.) * 1.56))
                                    .object_fit(ObjectFit::Contain),
                            )
                            .when(active, |frame| frame.child(
                                row().absolute().bottom(px(4.)).right(px(4.))
                                    .rounded_tl_md().bg(rgb(p.accent)).px_2().py_1()
                                    .max_w_full().child(title(format!("✓ #{}", issue(book)), 13., contrast).truncate())
                            )),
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
                        if active { p.accent } else { p.muted },
                    )),
            );
        }
        let body = body.child(head).child(strip);
        if last == 0 { return body; }
        body.child(div().relative().w_full().h(px(13.)).flex_shrink_0()
            .child(d.bar.strip(p, start, n, order.len(), false, cx.listener(|s, index, _, cx| {
                s.ui.issue.strip = Some(*index);
                cx.notify();
            }))))
    }
}
