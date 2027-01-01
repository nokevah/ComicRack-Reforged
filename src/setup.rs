use super::*;
use gpui_kit::component::checkbox::Checkbox;
use reforged::publishers::{FIVE, Item, Mode, Rules};
use std::collections::BTreeSet;

pub(super) struct Setup {
    pub page: usize,
    pub(super) import: std::path::PathBuf,
    pub(super) watch: bool,
    pub(super) original: reforged::Original,
    pub(super) days: i64,
    direct: bool,
    slider: Entity<SliderState>,
    rules: Rules,
    pub(super) items: Vec<Item>,
    held: usize,
    known: BTreeSet<String>,
    inspect: Option<String>,
    pub show_excluded: bool,
}
impl Setup {
    pub fn new(db: &Store, cx: &mut Context<Library>) -> Self {
        let level = db
            .call("cv-status", &["live".into()])
            .ok()
            .and_then(|v| v["options"]["tolerance"].as_u64())
            .unwrap_or(1);
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(2.)
                .step(1.)
                .default_value(level as f32)
        });
        cx.subscribe(&slider, |_, _, _: &SliderEvent, cx| cx.notify())
            .detach();
        Self {
            direct: false,
            days: db.retention(),
            import: db.folder().unwrap_or_default(),
            watch: db.watching(),
            original: if db.first_start().unwrap_or(false) {
                reforged::Original::Delete
            } else {
                db.original_policy()
            },
            page: usize::from(db.first_start().unwrap_or(true)),
            slider,
            rules: db.rules().unwrap_or_default(),
            items: vec![],
            held: 0,
            known: db
                .publisher_names()
                .unwrap_or_else(|_| FIVE.map(String::from).into()),
            inspect: None,
            show_excluded: false,
        }
    }
    pub(super) fn level(&self, cx: &App) -> usize {
        self.slider.read(cx).value().start().round().clamp(0., 2.) as usize
    }
    fn update(&mut self) {
        for item in &mut self.items {
            item.excluded = self.rules.excludes(&item.publisher, item.id)
        }
    }
}
impl Library {
    pub(super) fn preference_action(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(self.running.is_none(), "Finish the current activity first");
        self.status = "Ready".into();
        match key {
            "pref-open" | "pref-filter" | "pref-matching" | "pref-publishers" | "pref-organize" => {
                self.setup = Setup::new(&self.db, cx);
                self.setup.page = match key {
                    "pref-open" => 1,
                    "pref-matching" => 2,
                    "pref-publishers" => 3,
                    "pref-organize" => 4,
                    _ => 5,
                };
                self.setup.direct = (2..=4).contains(&self.setup.page);
                self.look.open = false;
                if matches!(self.setup.page, 3 | 5) {
                    self.setup.items = self.db.publisher_preview(&self.setup.rules)?;
                }
                if self.setup.page == 5 {
                    self.setup.held = self.db.quarantined()?;
                }
            }
            _ if key.starts_with("pref-days-") => {
                self.setup.days = key["pref-days-".len()..].parse()?
            }
            "pref-tolerance" => {
                self.vine["options"] = self.db.call(
                    "cv-tolerance",
                    &["live".into(), self.setup.level(cx).to_string()],
                )?;
                self.status = "Tolerance saved for the next comparison".into();
            }
            "pref-level-0" | "pref-level-1" | "pref-level-2" => {
                let level = key["pref-level-".len()..].parse::<u8>()?;
                self.setup
                    .slider
                    .update(cx, |slider, cx| slider.set_value(level as f32, w, cx));
            }
            "pref-next" => {
                if self.setup.page == 2 {
                    self.setup.items = self.db.publisher_preview(&self.setup.rules)?
                }
                if self.setup.page == 3 {
                    anyhow::ensure!(
                        self.setup.rules.mode != Mode::Keep
                            || !self.setup.rules.selected.is_empty(),
                        "Choose at least one publisher"
                    )
                }
                self.setup.page += 1;
            }
            "pref-back" => self.setup.page -= 1,
            "pref-quick" | "pref-finish" | "pref-cancel" => {
                let fresh = self.db.first_start()?;
                let save_import = !self.setup.direct && matches!(key, "pref-quick" | "pref-finish");
                let changed = save_import && self.setup.import != self.db.folder()?;
                let import = self.setup.import.clone();
                let direct = self.setup.direct;
                let page = self.setup.page;
                if key == "pref-finish" && direct && page == 2 {
                    self.vine["options"] = self.db.call(
                        "cv-tolerance",
                        &["live".into(), self.setup.level(cx).to_string()],
                    )?;
                } else if key == "pref-finish" && direct && page == 3 {
                    self.db.save_publisher_rules(&self.setup.rules)?;
                } else if key == "pref-finish" {
                    let f = self.patterns[0].read(cx).value();
                    let n = self.patterns[1].read(cx).value();
                    anyhow::ensure!(
                        example(&f, &n)["warnings"] == serde_json::json!([]),
                        "Check the naming example before saving"
                    );
                    if direct {
                        self.db.save_templates(&f, &n)?;
                    } else {
                        self.db.finish_setup(Some((
                            &self.setup.rules,
                            self.setup.level(cx) as u64,
                            &f,
                            &n,
                        )))?;
                    }
                } else if key == "pref-quick" {
                    if fresh {
                        let [f, n] = reforged::organize::DEFAULTS;
                        self.db.finish_setup(Some((&Rules::default(), 1, f, n)))?;
                    } else {
                        self.db.finish_setup(None)?;
                    }
                }
                if !direct && matches!(key, "pref-quick" | "pref-finish") {
                    self.db.set_retention(self.setup.days)?;
                    self.db.set_watching(self.setup.watch)?;
                    self.db.set_original_policy(self.setup.original)?;
                }
                if self.setup.page <= 4 && (!direct || page == 4) {
                    for (input, val) in self.patterns.iter().zip(self.db.templates()?) {
                        input.update(cx, |q, cx| q.set_value(val, w, cx));
                    }
                }
                self.setup = Setup::new(&self.db, cx);
                self.setup.page = 0;
                self.reload()?;
                if direct {
                    self.refresh_summaries();
                    self.look.settings = true;
                    self.look.open = true;
                    if key == "pref-finish" {
                        self.status = match page {
                            2 => "Matching tolerance saved",
                            3 => "Publisher rules saved for the next scan",
                            _ => "Organization presets saved",
                        }
                        .into()
                    }
                } else if key == "pref-finish" {
                    self.status =
                        "Preferences saved · publisher rules apply on the next scan".into();
                }
                if changed {
                    self.start(Job::Scan(Some(import)), cx);
                } else if fresh && self.books.is_empty() && !cfg!(test) {
                    self.start(Job::Scan(None), cx)
                }
            }
            "pref-select" | "pref-invert" | "pref-none" => {
                let mut all = self.setup.known.clone();
                all.extend(self.setup.items.iter().map(|i| i.publisher.clone()));
                all.remove("Unknown");
                let rules = &mut self.setup.rules;
                if rules.mode == Mode::All {
                    rules.mode = Mode::Keep;
                }
                rules.selected = match key {
                    "pref-select" => all,
                    "pref-none" => BTreeSet::new(),
                    _ => all.difference(&rules.selected).cloned().collect(),
                };
            }
            "pref-preview" => {
                self.setup.show_excluded = !self.setup.show_excluded;
                self.setup.inspect = None;
            }
            _ if key.starts_with("pref-layout-") => {
                let index = key["pref-layout-".len()..].parse::<usize>()?;
                let (_, patterns) = reforged::organize::LAYOUTS[index];
                for (input, val) in self.patterns.iter().zip(patterns) {
                    input.update(cx, |q, cx| q.set_value(val, w, cx));
                }
            }
            "pref-all" => self.setup.rules = Rules::default(),
            "pref-keep" => self.setup.rules.mode = Mode::Keep,
            "pref-exclude" => self.setup.rules.mode = Mode::Exclude,
            "pref-review" => {
                self.setup.inspect = None;
                self.setup.page = 6;
            }
            "pref-apply" | "pref-save" => {
                let result = self.db.apply_rules(&self.setup.rules, key == "pref-save")?;
                self.setup.page = 0;
                self.selected = None;
                self.reload()?;
                self.status = format!("{} excluded · files unchanged", result["excluded"]);
            }
            "pref-hold" => {
                anyhow::ensure!(self.setup.page == 6, "Review exclusions first");
                let n = self.db.quarantine(&self.setup.rules, &self.setup.items)?;
                self.selected = None;
                self.reload()?;
                self.preference_action("pref-filter", w, cx)?;
                self.status = format!("{n} moved to quarantine");
            }
            "pref-restore" => {
                let n = self.db.restore_quarantine()?;
                self.reload()?;
                self.preference_action("pref-filter", w, cx)?;
                self.status = format!("{n} restored · saved filters apply on rescan");
            }
            _ if key.starts_with("pref-see:") => {
                self.setup.show_excluded = false;
                let name = &key[9..];
                self.setup.inspect = if self.setup.inspect.as_deref() == Some(name) {
                    None
                } else {
                    Some(name.to_owned())
                };
            }
            _ => anyhow::bail!("Unknown preference"),
        }
        self.setup.update();
        Ok(())
    }
    pub(super) fn tolerance_panel(&self, save: bool, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let level = self.setup.level(cx);
        let mut bar = row()
            .flex_wrap()
            .child(title("Matching Tolerance", 15., p.ink))
            .child(label("Strict", 13., p.muted))
            .child(
                div().mx_3().w(px(220.)).child(
                    Slider::new(&self.setup.slider)
                        .bg(rgb(p.accent))
                        .text_color(rgb(p.accent))
                        .accessibility_label("Matching Tolerance"),
                ),
            )
            .child(label("Relaxed", 13., p.muted));
        if save {
            bar = bar.child(self.button(
                "pref-tolerance",
                "pref-tolerance",
                "Save Tolerance",
                None,
                true,
                cx,
            ))
        }
        col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(rgb(p.panel))
            .child(bar)
            .child(title(
                [
                    "Strict · Send more covers to manual review",
                    "Balanced · Allow small framing and scan differences",
                    "Relaxed · Allow larger differences in artwork",
                ][level],
                14.,
                p.accent,
            ))
            .child(label(
                "Reforged checks the series and issue first. A conflicting volume, publisher or date still goes to Manual Matching.",
                13.,
                p.muted,
            ))
    }
    pub(super) fn layout_choices(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let mut choices = row().flex_wrap().gap_1();
        for (i, (caption, patterns)) in reforged::organize::LAYOUTS.iter().enumerate() {
            let k = format!("pref-layout-{i}");
            let active = self
                .patterns
                .iter()
                .zip(patterns)
                .all(|(q, v)| q.read(cx).value().as_ref() == *v);
            let caption = if *patterns == reforged::organize::DEFAULTS {
                format!("{caption} (Recommended)")
            } else {
                caption.to_string()
            };
            choices = choices.child(self.button(&k, &k, caption, None, active, cx));
        }
        col().gap_1().child(label("Choose a layout to fill both patterns, then adjust them below. Volume identifies the run. Year comes from the issue.",13.,p.muted)).child(choices)
    }
    pub(super) fn original_choices(
        &self,
        section: &str,
        selected: reforged::Original,
        cx: &Context<Self>,
    ) -> Div {
        use reforged::Original::*;
        let p = self.palette();
        let mut choices = row().flex_wrap().gap_1();
        for (choice, caption) in [
            (Delete, "Delete Original (Recommended)"),
            (Recycle, "Move to Recycle Bin"),
            (Keep, "Keep Alongside CBZ"),
        ] {
            let id = format!("original-{section}-{}", choice.key());
            choices = choices.child(self.button(&id, &id, caption, None, choice == selected, cx));
        }
        let help=match selected {
            Delete=>"Permanently deletes each CBR after the CBZ passes verification. This cannot be undone.".into(),
            Recycle=>format!("Restore originals for {} days. Both files use disk space during that time.",if section=="setup"{self.setup.days}else{self.db.retention()}),
            Keep=>"Keeps both files in the same folder. Only the CBZ appears in the library.".to_owned(),
        };
        col()
            .flex_shrink_0()
            .gap_1()
            .child(title("After Successful Conversion", 15., p.ink))
            .child(choices)
            .child(label(
                help,
                13.,
                if selected == Delete {
                    p.accent
                } else {
                    p.muted
                },
            ))
    }
    pub(super) fn import_controls(&self, setup: bool, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let path = if setup {
            self.setup.import.display().to_string()
        } else {
            self.folder.clone()
        };
        let watch = if setup {
            self.setup.watch
        } else {
            self.db.watching()
        };
        col()
            .gap_1()
            .flex_shrink_0()
            .child(
                row()
                    .child(title("Import Folder", 15., p.ink))
                    .child(div().flex_1())
                    .child(self.button(
                        "import-choose",
                        "choose",
                        "Choose Folder",
                        Some(IconName::FolderOpen),
                        false,
                        cx,
                    )),
            )
            .child(label(path, 12., p.muted).whitespace_normal())
            .child(
                gpui_kit::component::checkbox::Checkbox::new("watch-folder")
                    .label("Watch for Changes")
                    .checked(watch)
                    .on_change(cx.listener(move |s, v: &bool, _, cx| {
                        if setup {
                            s.setup.watch = *v
                        } else if let Err(e) = s.db.set_watching(*v) {
                            s.status = e.to_string()
                        }
                        cx.notify();
                    })),
            )
            .child(label(
                "Scan automatically while Reforged is open. Choose the test Inbox or a subfolder.",
                13.,
                p.muted,
            ))
    }
    pub(super) fn bin_choices(&self, setup: bool, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let days = if setup {
            self.setup.days
        } else {
            self.db.retention()
        };
        let mut choices = row().flex_wrap().gap_1();
        if !setup {
            choices = choices
                .child(title("Recycle Bin · Days", 14., p.ink))
                .child(div().flex_1());
        }
        for n in [7, 14, 30] {
            let key = format!("{}-days-{n}", if setup { "pref" } else { "bin" });
            choices = choices.child(self.button(
                &key,
                &key,
                if !setup {
                    n.to_string()
                } else if n == 14 {
                    "14 Days (Recommended)".to_owned()
                } else {
                    format!("{n} Days")
                },
                None,
                days == n,
                cx,
            ));
        }
        if !setup {
            return col().child(choices);
        }
        col().gap_1().child(title("Recycle Bin",15.,p.ink)).child(choices)
            .child(label("Applies to new deletions only. Importing and organizing comics won’t put them here.",13.,p.muted))
    }
    pub(super) fn setup_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let page = self.setup.page;
        let action = |key: &str, name: &str, on| {
            self.button(key, key, name.to_string(), None, on, cx)
                .into_any_element()
        };
        let first = page == 1 && self.db.first_start().unwrap_or(false);
        let mut card = col().w_full().max_w(px(850.)).flex_shrink_0().p_5().gap_3();
        if self.setup.direct {
            card = card.child(title("Settings", 14., p.accent));
        } else if page <= 4 {
            let mut steps = row().gap_2().flex_wrap();
            for (n, name) in ["Overview", "Matching", "Publishers", "Organize"]
                .iter()
                .enumerate()
            {
                let active = n + 1 == page;
                let colour = if n < page { p.accent } else { p.muted };
                steps =
                    steps.child(
                        col()
                            .flex_1()
                            .min_w(px(118.))
                            .gap_2()
                            .child(
                                row()
                                    .child(
                                        title(
                                            format!("0{}", n + 1),
                                            12.,
                                            if active { p.panel } else { colour },
                                        )
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(if active { p.accent } else { p.bg })),
                                    )
                                    .child(title(*name, 14., colour)),
                            )
                            .child(div().h(px(3.)).rounded_full().bg(rgb(if n < page {
                                p.accent
                            } else {
                                p.line
                            }))),
                    );
            }
            card = card.child(steps);
        }
        let heading = [
            "",
            if first {
                "Welcome to Reforged"
            } else {
                "Your Library Setup"
            },
            "How Closely Should Covers Match?",
            "Which Publishers Do You Collect?",
            "How Should Your Comics Be Named?",
            "Publisher Checklist",
            "Review Before Moving Files",
        ][page];
        if page == 1 {
            let mut covers = row().gap_1().flex_shrink_0();
            if self.books.is_empty() {
                covers = covers.child(img(self.logos[self.dark as usize].clone()).size(px(78.)));
            } else {
                for image in (0..self.books.len().min(4)).map(|i| self.cover_image(i)) {
                    covers = covers.child(
                        img(image.clone())
                            .w(px(58.))
                            .h(px(90.))
                            .object_fit(ObjectFit::Contain)
                            .rounded_sm()
                            .shadow_md(),
                    );
                }
            }
            card=card.child(row().flex_wrap().rounded_lg().bg(rgb(p.tint)).p_4().gap_4()
                .child(col().flex_1().min_w(px(230.)).gap_1()
                    .child(title(if first{"RECOMMENDED SETTINGS"}else{"CURRENT SETTINGS"},11.,p.accent))
                    .child(title(heading,26.,p.ink))
                    .child(label(if first{"Start with the defaults or choose how Reforged handles your collection."}else{"Re-run setup to change matching, publishers or your folder preset. You can review each choice before saving."},14.,p.ink)))
                .child(covers));
        } else {
            card = card.child(title(heading, 24., p.ink));
        }
        let mut buttons = row().flex_wrap();
        if page == 1 {
            let level = if first { 1 } else { self.setup.level(cx) };
            let matching = ["Strict", "Balanced", "Relaxed"][level];
            let publishers = if first || self.setup.rules.mode == Mode::All {
                "All Publishers (Recommended)".into()
            } else {
                format!(
                    "{} {} Publishers",
                    if self.setup.rules.mode == Mode::Keep {
                        "Keep"
                    } else {
                        "Exclude"
                    },
                    self.setup.rules.selected.len()
                )
            };
            let [folder, file] = if first {
                reforged::organize::DEFAULTS.map(String::from)
            } else {
                self.db
                    .templates()
                    .unwrap_or_else(|_| reforged::organize::DEFAULTS.map(String::from))
            };
            let path = example(&folder, &file);
            for (icon,(heading,detail)) in [IconName::Search,IconName::BookOpen,IconName::FolderOpen].into_iter().zip([
(format!("{matching} Matching{}",if level==1{" (Recommended)"}else{""}),["Close artwork matches only. Expect more manual reviews.","Allow small scan differences when the issue details agree. Uncertain matches go to Manual Matching.","Allow larger differences. Review automatic matches for possible mistakes."][level].to_owned()),
(publishers,if first || self.setup.rules.mode==Mode::All{"Every comic appears after scanning, even when its publisher is unknown.".into()}else{format!("{}. Unknown publishers stay visible.",self.setup.rules.selected.iter().cloned().collect::<Vec<_>>().join(", "))}),
(if [folder.as_str(),file.as_str()]==reforged::organize::DEFAULTS{"Publisher & Run (Recommended)".to_owned()}else{"Organization Preview".to_owned()},format!("Example   {}",text(&path,"to")))]){
card=card.child(row().gap_3().py_1()
.child(div().flex().items_center().justify_center().size(px(42.)).flex_shrink_0().rounded_lg().bg(rgb(p.tint)).text_color(rgb(p.accent)).child(Icon::new(icon)))
.child(col().flex_1().min_w_0().gap_1().child(title(heading,16.,p.ink)).child(label(detail,14.,p.muted))));
}
            card = card
                .child(
                    row()
                        .gap_4()
                        .items_start()
                        .child(self.import_controls(true, cx).flex_1().min_w_0())
                        .child(self.bin_choices(true, cx).flex_1().min_w_0()),
                )
                .child(self.original_choices("setup", self.setup.original, cx));
            card=card.child(label("Setup leaves your files in place. You can return anytime from Settings → Re-run Setup.",13.,p.muted));
            if !first {
                buttons = buttons.child(action("ce-start", "Import from CE", false));
            }
            buttons = buttons
                .child(action(
                    "pref-next",
                    if first { "Customize" } else { "Re-run Setup" },
                    !first,
                ))
                .child(div().flex_1())
                .child(action(
                    "pref-quick",
                    if self.setup.original
                        != (if first {
                            reforged::Original::Delete
                        } else {
                            self.db.original_policy()
                        })
                        || self.setup.days != self.db.retention()
                        || self.setup.watch != self.db.watching()
                        || self.setup.import != self.db.folder().unwrap_or_default()
                    {
                        "Save Preferences"
                    } else if first {
                        "Use Recommended Settings"
                    } else {
                        "Keep Current Settings"
                    },
                    first,
                ));
        } else if page <= 4 {
            if page == 2 {
                card = card.child(label("When Comic Vine returns an uncertain result, Reforged compares the artwork on your cover with the candidate cover.",14.,p.muted)).child(self.tolerance_panel(false,cx));
                for (n, (name, help)) in [
                    ("Strict", "Cropped or faded scans may need your approval."),
                    (
                        "Balanced (Recommended)",
                        "Allows small shifts, borders and colour changes.",
                    ),
                    (
                        "Relaxed",
                        "Fewer prompts, with a higher risk of incorrect matches.",
                    ),
                ]
                .iter()
                .enumerate()
                {
                    let selected = n == self.setup.level(cx);
                    let key = format!("pref-level-{n}");
                    card = card.child(
                        self.button(&key, &key, "", None, selected, cx)
                            .w_full()
                            .py_2()
                            .child(
                                div()
                                    .w(px(224.))
                                    .min_w_0()
                                    .whitespace_normal()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(*name),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_normal()
                                    .font_weight(FontWeight::NORMAL)
                                    .child(*help),
                            ),
                    );
                }
                card = card.child(label(
                    "This affects future comparisons. Saved matches stay as they are.",
                    13.,
                    p.muted,
                ));
            }
            if page == 4 {
                let v = example(
                    &self.patterns[0].read(cx).value(),
                    &self.patterns[1].read(cx).value(),
                );
                let mut preview = col()
                    .gap_1()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(p.tint))
                    .child(title(text(&v, "to").to_owned(), 14., p.accent))
                    .child(label(
                        "Example only. Saving won’t rename or move files. ",
                        13.,
                        p.ink,
                    ));
                if let Some(warnings) = v["warnings"].as_array() {
                    for warning in warnings {
                        preview = preview.child(label(
                            warning
                                .as_str()
                                .unwrap_or("Check the naming pattern")
                                .to_owned(),
                            13.,
                            p.ink,
                        ));
                    }
                }
                card=card.child(self.layout_choices(cx)).child(preview)
                    .child(label("Folder Pattern",13.,p.muted).mt_3())
                    .child(Input::new(&self.patterns[0]).id("setup-folders"))
                    .child(label("Filename Without Extension",13.,p.muted)).child(Input::new(&self.patterns[1]).id("setup-name"))
                    .child(label("{publisher}    {series}    {volume}    {year}    {issue:03}    {title}    {writer}",13.,p.muted));
            }
            if !self.setup.direct {
                buttons = buttons.child(action("pref-back", "Back", false));
            }
            buttons = buttons
                .child(div().flex_1())
                .child(action("pref-cancel", "Cancel", false))
                .child(if self.setup.direct || page == 4 {
                    action("pref-finish", "Save Preferences", true)
                } else {
                    action("pref-next", "Next", true)
                });
        }
        if page == 3 || page == 5 || page == 6 {
            let rules = &self.setup.rules;
            let items = &self.setup.items;
            let unknown = items.iter().filter(|i| i.publisher == "Unknown").count();
            let excluded = items.iter().filter(|i| i.excluded).count();
            if page != 6 {
                card = card.child(
                    row()
                        .flex_wrap()
                        .child(action(
                            "pref-all",
                            "Include All (Recommended)",
                            rules.mode == Mode::All,
                        ))
                        .child(action(
                            "pref-keep",
                            "Keep Selected",
                            rules.mode == Mode::Keep,
                        ))
                        .child(action(
                            "pref-exclude",
                            "Exclude Selected",
                            rules.mode == Mode::Exclude,
                        )),
                );
                card=card.child(label(match rules.mode{
Mode::All=>"Show every publisher, including new ones. Checking a box switches to Keep Selected.",
Mode::Keep=>"Show checked publishers. Other known publishers stay hidden, including new ones until you select them.",
Mode::Exclude=>"Hide checked publishers. New publishers appear automatically unless you exclude them."
},14.,p.ink));
                let names: BTreeSet<_> = self
                    .setup
                    .known
                    .iter()
                    .cloned()
                    .chain(items.iter().map(|i| i.publisher.clone()))
                    .chain(rules.selected.iter().cloned())
                    .collect();
                let mut grid = row().flex_wrap().gap_2();
                let mut names: Vec<_> = names.into_iter().collect();
                let mut counts = std::collections::HashMap::new();
                for i in items {
                    *counts.entry(&i.publisher).or_insert(0usize) += 1;
                }
                names.sort_by_key(|name| !counts.contains_key(name));
                if page == 5 || page == 3 {
                    card = card.child(
                        row()
                            .flex_wrap()
                            .child(label(
                                format!(
                                    "{} publishers · current folder first",
                                    names.iter().filter(|n| n.as_str() != "Unknown").count()
                                ),
                                13.,
                                p.muted,
                            ))
                            .child(div().flex_1())
                            .child(action("pref-select", "Select All", false))
                            .child(action("pref-none", "Clear", false))
                            .child(action("pref-invert", "Invert", false)),
                    );
                }
                for name in names {
                    let n = counts.get(&name).copied().unwrap_or(0);
                    let mut line = row().w(px(252.)).min_w_0().p_2().rounded_md().bg(rgb(p.bg));
                    let key = format!("pref-see:{name}");
                    if name != "Unknown" {
                        let tag = name.clone();
                        line = line.child(
                            Checkbox::new(SharedString::from(format!("check-{name}")))
                                .checked(rules.mode != Mode::All && rules.selected.contains(&name))
                                .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                                    let r = &mut s.setup.rules;
                                    if r.mode == Mode::All {
                                        r.mode = Mode::Keep
                                    }
                                    if *checked {
                                        r.selected.insert(tag.clone());
                                    } else {
                                        r.selected.remove(&tag);
                                    }
                                    s.setup.update();
                                    cx.notify()
                                })),
                        );
                    }
                    line = line.child(
                        label(name.clone(), 13., p.ink)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    );
                    if n > 0 || page == 5 {
                        line = line.child(action(
                            &key,
                            &n.to_string(),
                            self.setup.inspect.as_ref() == Some(&name),
                        ));
                    }
                    grid = grid.child(line);
                }
                card=card.child(col().id("publisher-grid").max_h(px(260.)).overflow_y_scroll().child(grid.flex_shrink_0())).child(label("Unknown publishers stay visible for matching. Select a count to inspect the files.",13.,p.muted));
            }
            if page == 3 {
                card=card.child(label("The filter applies on the next scan. Hidden comics skip matching and export. No files are moved or deleted.",13.,p.muted));
                if !items.is_empty() {
                    card=card.child(row().flex_wrap().child(title(format!("{} scanned   ·   {} kept   ·   {unknown} unknown   ·   {excluded} excluded",items.len(),items.len()-unknown-excluded),14.,p.accent)).child(div().flex_1()).child(action("pref-preview",if self.setup.show_excluded{"Hide Exclusions"}else{"Preview Exclusions"},self.setup.show_excluded)));
                }
            }
            if page >= 5 {
                card = card.child(title(
                    format!(
                        "{} kept   ·   {unknown} unknown   ·   {excluded} excluded",
                        items.len() - unknown - excluded
                    ),
                    15.,
                    p.accent,
                ));
                if page == 5 {
                    card=card.child(label("Applies to the whole scan folder. Filtering hides excluded books without moving them. Individual exceptions last until the next scan.",13.,p.muted));
                    buttons = buttons.child(action("pref-cancel", "Close", false));
                    if self.setup.held > 0 {
                        buttons = buttons.child(action(
                            "pref-restore",
                            &format!("Restore {} Quarantined", self.setup.held),
                            false,
                        ))
                    }
                    if excluded > 0 {
                        buttons =
                            buttons.child(action("pref-review", "Review for Quarantine", false))
                    }
                    buttons = buttons
                        .child(div().flex_1())
                        .child(action("pref-apply", "Apply Once", false))
                        .child(action("pref-save", "Apply and Save", true));
                } else {
                    card=card.child(label("Checked files move to ReforgedData / Quarantine. Restore them here later. Uncheck any files you want to keep.",14.,p.ink));
                    buttons = buttons
                        .child(action("pref-back", "Back", false))
                        .child(div().flex_1());
                    if excluded > 0 {
                        buttons = buttons.child(action(
                            "pref-hold",
                            &format!("Move {excluded} to Quarantine"),
                            true,
                        ))
                    }
                }
            }
            if page == 6 || self.setup.show_excluded || self.setup.inspect.is_some() {
                let mut list = col()
                    .id("publisher-files")
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .gap_2();
                let mut files: Vec<_> = items
                    .iter()
                    .filter(|i| {
                        if page == 6 {
                            i.excluded || rules.exceptions.contains(&i.id)
                        } else if self.setup.show_excluded {
                            i.excluded
                        } else {
                            Some(&i.publisher) == self.setup.inspect.as_ref()
                        }
                    })
                    .collect();
                files.sort_by_key(|i| (&i.publisher, &i.file));
                if files.is_empty() {
                    list = list.child(label("No files in this selection.", 13., p.muted));
                }
                let mut group = "";
                for i in files {
                    if group != i.publisher {
                        group = &i.publisher;
                        list = list.child(title(group.to_owned(), 14., p.accent).flex_shrink_0());
                    }
                    let id = i.id;
                    let mut line = row().flex_shrink_0();
                    if page == 6 {
                        line = line.child(
                            Checkbox::new(SharedString::from(format!("hold-{id}")))
                                .checked(i.excluded)
                                .on_change(cx.listener(move |s, on: &bool, _, cx| {
                                    if *on {
                                        s.setup.rules.exceptions.remove(&id);
                                    } else {
                                        s.setup.rules.exceptions.insert(id);
                                    }
                                    s.setup.update();
                                    cx.notify()
                                })),
                        )
                    }
                    list = list.child(line.child(label(i.file.clone(), 13., p.ink).flex_1()));
                }
                card = card.child(list);
            }
        }
        col().flex_1().min_h_0().items_center().p_5().child(
            col()
                .w_full()
                .max_w(px(830.))
                .border_1()
                .border_color(rgb(p.line))
                .shadow_md()
                .min_h_0()
                .rounded_lg()
                .bg(rgb(p.panel))
                .overflow_hidden()
                .child(
                    col()
                        .id(SharedString::from(format!("setup-{page}")))
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(card),
                )
                .child(
                    buttons
                        .flex_shrink_0()
                        .px_5()
                        .py_3()
                        .border_t_1()
                        .border_color(rgb(p.line)),
                ),
        )
    }
}
fn example(f: &str, n: &str) -> Value {
    reforged::organize::plan(&[serde_json::json!({"series":"Absolute Flash","pub":"DC Comics","vol":"2025","year":"2026","issue":22,"title":"Example","writer":"Writer","file":"sample.cbz"})],f,n).remove(0)
}
