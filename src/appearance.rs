use super::*;
pub const NAMES: [&str; 12] = [
    "Blueprint",
    "Sea Glass",
    "Crimson",
    "Amethyst",
    "Glacier",
    "Moss",
    "Cobalt",
    "Jade",
    "Iris",
    "Graphite",
    "Deep Red",
    "Custom",
];
const CUSTOM: usize = NAMES.len() - 1;
const PAIRS: [[u32; 2]; CUSTOM] = [
    [0x095fae, 0x83bfff],
    [0x006855, 0x61dfbe],
    [0xbd0030, 0xff6485],
    [0x7437a8, 0xd1a3ff],
    [0x00637b, 0x68dbfa],
    [0x40641c, 0xafe182],
    [0x095fae, 0x83bfff],
    [0x006855, 0x61dfbe],
    [0x6240bb, 0xbba4ff],
    [0x303339, 0xe2e4ea],
    [0x850101, 0xff5151],
];
const BASES: [[[u32; 6]; 2]; 4] = [
    [
        [0xf3f6fa, 0xffffff, 0x192333, 0x526277, 0xd6dfea, 0xe8eff8],
        [0x0c1523, 0x162235, 0xecf3ff, 0xafbfd5, 0x2d405a, 0x101c2e],
    ],
    [
        [0xeef6f3, 0xfcfffd, 0x102e29, 0x42645d, 0xc9dfd7, 0xe1efe9],
        [0x0b1918, 0x132725, 0xe7f7f2, 0xa0c4ba, 0x2a4741, 0x0f211f],
    ],
    [
        [0xf5f4fb, 0xfefdff, 0x241e38, 0x5e5874, 0xded9ed, 0xece9f7],
        [0x151322, 0x211d34, 0xf6f1ff, 0xbdb5d6, 0x3b3454, 0x1b182c],
    ],
    [
        [0xf5f5f5, 0xffffff, 0x18191b, 0x56595e, 0xd9dade, 0xeaeaec],
        [0x101113, 0x1d1e21, 0xf3f4f5, 0xb4b7bf, 0x36383e, 0x16171a],
    ],
];
pub fn mix(a: u32, b: u32, t: u32) -> u32 {
    [0, 8, 16]
        .into_iter()
        .map(|s| ((((a >> s) & 255) * (100 - t) + ((b >> s) & 255) * t) / 100) << s)
        .sum()
}
pub(super) fn luminance(c: u32) -> f32 {
    let f = |s: u32| {
        let x = ((c >> s) & 255) as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    f(16) * 0.2126 + f(8) * 0.7152 + f(0) * 0.0722
}
pub(super) fn palette(i: usize, dark: bool, custom: u32) -> Palette {
    let d = dark as usize;
    let [bg, panel, ink, muted, line, rail] = BASES[match i {
        6..=8 => i - 6,
        _ => 3,
    }][d];
    let mut accent = PAIRS.get(i).map_or(custom, |pair| pair[d]);
    if i == CUSTOM {
        for t in (0..=100).step_by(5) {
            accent = mix(custom, ink, t);
            let a = luminance(accent) + 0.05;
            let b = luminance(mix(rail, accent, 12)) + 0.05;
            if (if dark { a / b } else { b / a }) >= 4.5 {
                break;
            }
        }
    }
    let tint = if i == 2 {
        if dark { 0x420b20 } else { 0xf9e6ec }
    } else if i == 10 {
        if dark { 0x330606 } else { 0xf3eaea }
    } else if i == 0 {
        if dark { 0x24384e } else { 0xdbeaf8 }
    } else {
        mix(panel, accent, if dark { 16 } else { 10 })
    };
    Palette {
        bg,
        panel,
        ink,
        muted,
        line,
        rail,
        accent,
        tint,
    }
}
pub struct Appearance {
    pub open: bool,
    pub settings: bool,
    pub summaries: [String; 3],
    pub gear: Arc<Image>,
    pub font: u32,
    pub cover: u32,
    pub compact: bool,
    pub year: bool,
    pub index: usize,
    pub system: bool,
    pub hybrid: bool,
    pub icons: icons::Icons,
    pub button: Arc<Image>,
    follow: bool,
    custom: u32,
    input: Entity<InputState>,
}
impl Appearance {
    pub fn new(db: &Store, w: &mut Window, cx: &mut Context<Library>) -> Self {
        let saved = db.call("appearance", &[]).unwrap_or_default();
        let custom = saved["custom"].as_u64().unwrap_or(0x095fae) as u32;
        Self {
            open: false,
            settings: false,
            summaries: Default::default(),
            gear: icons::settings_button(0x18191b),
            font: saved["font"].as_u64().unwrap_or(16).clamp(14, 18) as u32,
            cover: saved["cover"].as_u64().unwrap_or(192).clamp(116, 284) as u32,
            compact: saved["compact"] != false,
            year: saved["year"] != false,
            index: NAMES.iter().position(|n| saved["name"] == *n).unwrap_or(0),
            system: false,
            hybrid: false,
            icons: Default::default(),
            button: icons::palette_button(0x18191b),
            follow: saved["follow"] != false,
            custom,
            input: cx.new(|cx| InputState::new(w, cx).default_value(format!("#{custom:06X}"))),
        }
    }
    pub fn name(&self) -> &'static str {
        NAMES[self.index]
    }
}
pub fn is_dark(w: &Window) -> bool {
    matches!(
        w.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}
impl Library {
    pub(super) fn frame_palette(&self) -> Palette {
        palette(
            self.look.index,
            self.dark || self.look.hybrid,
            self.look.custom,
        )
    }
    pub(super) fn icon_colour(&self) -> u32 {
        palette(self.look.index, false, self.look.custom).accent
    }
    pub(super) fn palette(&self) -> Palette {
        palette(self.look.index, self.dark, self.look.custom)
    }
    pub(super) fn update_brand(&mut self) -> anyhow::Result<()> {
        for (d, logo) in self.logos.iter_mut().enumerate() {
            let bytes = [
                include_bytes!("../assets/light.png").as_slice(),
                include_bytes!("../assets/dark.png").as_slice(),
            ][d];
            let p = palette(self.look.index, d == 1, self.look.custom);
            let mut out = bytes.to_vec();
            if self.look.follow && p.accent != PAIRS[0][d] {
                let mut im = image::load_from_memory(bytes)?.into_rgba8();
                for px in im.pixels_mut() {
                    if px[3] == 0 {
                        continue;
                    }
                    let weight = if d == 0 {
                        (px[0] as u32).saturating_sub(9) * 100 / 69
                    } else {
                        191u32.saturating_sub(px[1] as u32) * 100 / 46
                    };
                    let c = mix(p.accent, p.panel, weight.min(100) * 30 / 100);
                    px[0] = (c >> 16) as u8;
                    px[1] = (c >> 8) as u8;
                    px[2] = c as u8;
                }
                let mut buf = std::io::Cursor::new(Vec::new());
                im.write_to(&mut buf, image::ImageFormat::Png)?;
                out = buf.into_inner();
            }
            *logo = Arc::new(Image::from_bytes(ImageFormat::Png, out));
        }
        Ok(())
    }
    pub(super) fn refresh_summaries(&mut self) {
        use reforged::publishers::Mode;
        let matching = self.vine["options"]["tolerance"]
            .as_u64()
            .and_then(|n| ["Strict", "Balanced", "Relaxed"].get(n as usize).copied())
            .unwrap_or("Unavailable")
            .to_owned();
        let publishers = self
            .db
            .rules()
            .map(|r| match r.mode {
                Mode::All => "Include All".to_owned(),
                Mode::Keep | Mode::Exclude => {
                    let verb = if r.mode == Mode::Keep {
                        "Keep"
                    } else {
                        "Exclude"
                    };
                    let names = r
                        .selected
                        .iter()
                        .take(5)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ");
                    let more = if r.selected.len() > 5 {
                        format!(" and {} more", r.selected.len() - 5)
                    } else {
                        String::new()
                    };
                    format!("{verb} {} · {names}{more}", r.selected.len())
                }
            })
            .unwrap_or_else(|_| "Unavailable".into());
        let layout = self
            .db
            .templates()
            .map(|saved| {
                reforged::organize::LAYOUTS
                    .iter()
                    .find(|(_, pair)| *pair == [saved[0].as_str(), saved[1].as_str()])
                    .map(|(name, _)| name.to_string())
                    .unwrap_or_else(|| format!("Custom · {}", saved.join(" / ")))
            })
            .unwrap_or_else(|_| "Unavailable".into());
        self.look.summaries = [matching, publishers, layout];
    }
    pub(super) fn change_appearance(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        match k {
            "look-menu" | "look-settings" => {
                let settings = k == "look-settings";
                self.look.open = !self.look.open || settings != self.look.settings;
                self.look.settings = settings;
                if settings && self.look.open {
                    self.refresh_summaries();
                }
                return Ok(());
            }
            "look-reader-reset"=>{self.db.set_reader_open_action("")?;return Ok(());}
            "look-reader-ask" => {
                self.db.set_reader_close_action("")?;
                return Ok(());
            }
            "look-reset" => {
                self.look.font = 16;
                self.look.cover = 192;
                self.look.compact = true;
                self.look.year = true;
            }
            "look-compact" => self.look.compact = true,
            "look-roomy" => self.look.compact = false,
            "look-year" => self.look.year = !self.look.year,
            "look-font-14" | "look-font-16" | "look-font-18" => self.look.font = k[10..].parse()?,
            "look-cover-136" | "look-cover-192" | "look-cover-256" => {
                self.look.cover = k[11..].parse()?
            }
            "look-follow" => self.look.follow = !self.look.follow,
            "look-light" | "look-dark" | "look-system" | "look-hybrid" => {
                self.db.call("theme", &[k[5..].into()])?;
                self.look.hybrid = k == "look-hybrid";
                self.look.system = k == "look-system";
                self.dark = k == "look-dark" || self.look.system && is_dark(w);
            }
            "look-apply" => {
                let v = self.look.input.read(cx).value();
                let raw = v.trim().trim_start_matches('#');
                anyhow::ensure!(
                    raw.len() == 6 && raw.bytes().all(|c| c.is_ascii_hexdigit()),
                    "Enter six hex digits, for example #095FAE"
                );
                self.look.custom = u32::from_str_radix(raw, 16)?;
                self.look.index = CUSTOM;
            }
            _ => {
                let i = k[5..].parse::<usize>()?;
                anyhow::ensure!(i < NAMES.len(), "Unknown theme");
                self.look.index = i
            }
        }
        self.db.call("appearance",&[serde_json::json!({"name":self.look.name(),"custom":self.look.custom,"follow":self.look.follow,"font":self.look.font,"cover":self.look.cover,"compact":self.look.compact,"year":self.look.year}).to_string()])?;
        if k.starts_with("look-cover-") || k == "look-reset" {
            self.zoom.update(cx, |slider, cx| {
                slider.set_value(self.look.cover as f32, w, cx)
            });
        }
        if self.look.settings {
            Theme::update(cx, |t| t.font_size = px(self.look.font as f32));
            w.set_rem_size(px(self.look.font as f32));
            return Ok(());
        }
        self.update_brand()?;
        self.sync_theme(w, cx);
        Ok(())
    }
    pub(super) fn theme_picker(&self, cx: &Context<Self>) -> Div {
        if !self.look.open {
            return div();
        }
        let p = self.palette();
        let drawer=col().h_full().w(px(if self.look.settings{448.}else{396.})).max_w_full()
            .shadow_lg().bg(rgb(p.panel)).border_l_1().border_color(rgb(p.line))
            .child(
                row().px_4().py_3().flex_shrink_0().border_b_1().border_color(rgb(p.line))
                    .child(title(
                        if self.look.settings {
                            "Settings"
                        } else {
                            "Themes"
                        },
                        21.,
                        p.ink,
                    ))
                    .child(div().flex_1())
                    .child(self.button(
                        "look-close",
                        if self.look.settings {
                            "look-settings"
                        } else {
                            "look-menu"
                        },
                        "Done",
                        None,
                        true,
                        cx,
                    )),
            );
        let mut panel=col().id("appearance-drawer").occlude().min_h_0().flex_1().overflow_y_scroll().px_4().pb_5().gap_2();
        if self.look.settings {
            let section=|caption:&'static str| title(caption,14.,p.accent).mt_2().pt_3().pb_1()
                .border_t_1().border_color(rgb(p.line)).flex_shrink_0();
            panel=panel.child(title("LIBRARY",14.,p.accent).mt_3()).child(self.bin_choices(false,cx));
            if self.db.skip_remove() {
                panel = panel.child(self.button(
                    "ask-remove",
                    "ask-remove",
                    "Ask Before Removing Comics Again",
                    None,
                    true,
                    cx,
                ));
            }
            for (index, (key, caption, icon)) in [
                ("pref-matching", "Matching Tolerance", IconName::Search),
                ("pref-publishers", "Publishers", IconName::BookOpen),
                (
                    "pref-organize",
                    "Organization Presets",
                    IconName::FolderOpen,
                ),
                ("pref-open", "Re-run Setup", IconName::RefreshCw),
            ]
            .into_iter()
            .enumerate()
            {
                let mut info = col().flex_1().min_w_0().child(caption);
                if let Some(value) = self.look.summaries.get(index) {
                    info = info.child(
                        label(value.clone(), 13., p.muted)
                            .whitespace_normal()
                            .line_height(rems(1.12)),
                    );
                }
                panel = panel.child(
                    self.button(key, key, "", Some(icon), false, cx)
                        .child(info)
                        .flex_shrink_0()
                        .border_1()
                        .border_color(rgb(p.line))
                        .bg(rgb(p.bg)),
                );
            }
            panel=panel.child(section("READER"));
            let target=self.db.reader_open_action();
            let location=match target.as_str(){"inline"=>"This Window","window"=>"New Window",_=>"Ask every time"};
            let mut open=row().flex_wrap().child(title("On open",14.,p.ink)).child(label(location,14.,p.muted)).child(div().flex_1());
            if !target.is_empty(){open=open.child(self.button("look-reader-reset","look-reader-reset","Ask Again",None,true,cx));}
            panel=panel.child(open);
            let choice=self.db.reader_close_action();
            let caption=match choice.as_str(){"return"=>"Return to Reforged","quit"=>"Close Reforged",_=>"Ask every time"};
            let mut close=row().flex_wrap().child(title("On close",14.,p.ink)).child(label(caption,14.,p.muted)).child(div().flex_1());
            if !choice.is_empty(){close=close.child(self.button("look-reader-ask","look-reader-ask","Ask Again",None,true,cx));}
            panel=panel.child(close).child(section("DISPLAY"));
            for (heading, options) in [
                (
                    "Font Size",
                    vec![
                        ("look-font-14", "Small", self.look.font == 14),
                        ("look-font-16", "Default", self.look.font == 16),
                        ("look-font-18", "Large", self.look.font == 18),
                    ],
                ),
                (
                    "Default Cover Size",
                    vec![
                        ("look-cover-136", "Small", self.look.cover == 136),
                        ("look-cover-192", "Medium", self.look.cover == 192),
                        ("look-cover-256", "Large", self.look.cover == 256),
                    ],
                ),
                (
                    "Cover Spacing",
                    vec![
                        ("look-compact", "Compact", self.look.compact),
                        ("look-roomy", "Roomy", !self.look.compact),
                    ],
                ),
            ] {
                let mut line = row().flex_wrap();
                for (key, name, selected) in options {
                    line = line.child(self.button(key, key, name, None, selected, cx));
                }
                panel = panel.child(row().flex_wrap().flex_shrink_0().child(title(heading, 14., p.ink)).child(div().flex_1()).child(line.gap_1()));
                if heading == "Default Cover Size" {
                    panel = panel.child(label(
                        "Use Ctrl + mouse wheel for temporary zoom in the grid.",
                        13.,
                        p.muted,
                    ));
                }
            }
            panel = panel
                .child(
                    div().mt_2().child(
                        gpui_kit::component::checkbox::Checkbox::new("show-year")
                            .checked(self.look.year)
                            .label("Show Year Under Covers")
                            .on_change(cx.listener(|s, _, w, cx| {
                                if let Err(e) = s.change_appearance("look-year", w, cx) {
                                    s.status = e.to_string()
                                }
                                cx.notify();
                            })),
                    ),
                )
                .child(
                    row()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .mt_1()
                        .pt_1()
                        .child(self.button(
                            "look-reset",
                            "look-reset",
                            "Reset Display Settings",
                            None,
                            false,
                            cx,
                        )),
                );
            panel = panel
                .child(section("METADATA"))
                .child(gpui_kit::component::checkbox::Checkbox::new("auto-metadata")
                    .label("Automatically write metadata to CBZ files")
                    .checked(self.db.auto_metadata())
                    .on_change(cx.listener(|s, on: &bool, _, cx| {
                        if let Err(e) = s.db.set_auto_metadata(*on) {
                            s.status = e.to_string();
                        }
                        cx.notify();
                    })))
                .child(label("Saves edits and accepted matches in the background for writable Inbox CBZs. Turning this off cancels queued writes.", 13., p.muted).whitespace_normal())
                .child(section("CBZ CONVERSION")).child(self.original_choices("settings", self.db.original_policy(), cx))
                .child(section("IMPORTS")).child(self.import_controls(false, cx));
        } else {
            // Keep stable palette IDs independent of the swatch order.
            for pair in [[0, 6], [4, 1], [7, 5], [8, 3], [2, 10], [9, CUSTOM]].iter() {
                let mut line = row().flex_shrink_0();
                for &i in pair {
                    let k = format!("look-{i}");
                    let active = self.look.index == i;
                    let swatch = palette(i, false, self.look.custom);
                    line = line.child(
                        self.button(&k, &k, "", None, active, cx)
                            .flex_1()
                            .min_w_0()
                            .h(px(40.))
                            .border_1()
                            .border_color(rgb(if active { p.accent } else { p.line }))
                            .child(
                                div()
                                    .size(px(18.))
                                    .rounded_full()
                                    .bg(rgb(swatch.accent))
                                    .border_1()
                                    .border_color(rgb(p.line)),
                            )
                            .child(NAMES[i]),
                    );
                }
                panel = panel.child(line);
            }
            if self.look.index == CUSTOM {
                panel = panel
                    .child(
                        row()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&self.look.input).id("accent-input")),
                            )
                            .child(self.button(
                                "look-apply",
                                "look-apply",
                                "Apply Colour",
                                None,
                                true,
                                cx,
                            )),
                    )
                    .child(label(
                        format!("Adjusted for readability   #{:06X}", p.accent),
                        13.,
                        p.muted,
                    ));
            }
            panel = panel.child(title("Mode", 16., p.ink).mt_2());
            for pair in [
                (
                    "look-light",
                    "Light",
                    !self.look.system && !self.dark && !self.look.hybrid,
                ),
                ("look-dark", "Dark", !self.look.system && self.dark),
                ("look-system", "System", self.look.system),
                ("look-hybrid", "Hybrid", self.look.hybrid),
            ]
            .chunks(2)
            {
                let mut line = row().flex_shrink_0();
                for &(k, t, on) in pair {
                    let dark = k == "look-dark" || k == "look-system" && self.dark;
                    let frame = palette(
                        self.look.index,
                        dark || k == "look-hybrid",
                        self.look.custom,
                    );
                    let body = palette(self.look.index, dark, self.look.custom);
                    let preview = col()
                        .w(px(38.))
                        .h(px(27.))
                        .rounded_sm()
                        .overflow_hidden()
                        .border_1()
                        .border_color(rgb(p.line))
                        .bg(rgb(frame.panel))
                        .child(div().h(px(5.)))
                        .child(
                            div()
                                .h(px(16.))
                                .bg(rgb(body.bg))
                                .pl_1()
                                .pt_1()
                                .child(div().w(px(10.)).h(px(8.)).bg(rgb(body.accent))),
                        );
                    line = line.child(
                        self.button(k, k, "", None, on, cx)
                            .flex_1()
                            .h(px(46.))
                            .border_1()
                            .border_color(rgb(if on { p.accent } else { p.line }))
                            .child(preview)
                            .child(t),
                    );
                }
                panel = panel.child(line);
            }
            panel = panel
                .child(label(
                    "Hybrid pairs a light workspace with a dark masthead and footer.",
                    13.,
                    p.muted,
                ))
                .child(
                    div()
                        .mt_2()
                        .pt_3()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .child(
                            gpui_kit::component::checkbox::Checkbox::new("logo-theme")
                                .checked(self.look.follow)
                                .label("Match Masthead Logo to Theme")
                                .on_change(cx.listener(|s, _, w, cx| {
                                    if let Err(e) = s.change_appearance("look-follow", w, cx) {
                                        s.status = e.to_string()
                                    }
                                    cx.notify();
                                })),
                        ),
                );
        }
        div()
            .absolute()
            .top(px(56.))
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .justify_end()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("drawer-backdrop")
                    .occlude()
                    .bg(rgba(0x080d181e))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.look.open = false;
                        cx.notify()
                    })),
            )
            .child(drawer.child(panel))
    }
}
#[core::prelude::v1::test]
fn custom_contrast() {
    for c in [0, 0xffffff, 0xababab, 0x00ff00, 0x550022] {
        for dark in [false, true] {
            let p = palette(CUSTOM, dark, c);
            let a = luminance(p.accent) + 0.05;
            let b = luminance(p.panel) + 0.05;
            assert!(a.max(b) / a.min(b) >= 4.5);
        }
    }
}
