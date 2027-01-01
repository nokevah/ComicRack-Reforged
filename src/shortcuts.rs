use super::*;

pub(super) fn icon(id: &'static str, ink: u32) -> Stateful<Div> {
    let mut keys = col()
        .items_center()
        .border_1()
        .border_color(rgb(ink))
        .rounded(px(3.))
        .p(px(2.))
        .gap(px(2.));
    for _ in 0..2 {
        let mut line = row().gap(px(2.));
        for _ in 0..5 {
            line = line.child(div().size(px(2.)).bg(rgb(ink)));
        }
        keys = keys.child(line);
    }
    row()
        .id(id)
        .aria_label("Keyboard shortcuts (F1)")
        .occlude()
        .cursor_pointer()
        .justify_center()
        .size(px(32.))
        .flex_shrink_0()
        .rounded_md()
        .hover(|d| d.bg(rgba((ink << 8) | 0x22)))
        .child(keys.child(div().w(px(10.)).h(px(2.)).bg(rgb(ink))))
}

pub(super) fn panel(
    reader: bool,
    p: Palette,
    close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let close = std::rc::Rc::new(close);
    let backdrop = close.clone();
    let items: &[(&str, &str)] = if reader {
        &[
            ("Turn pages", "←  →"),
            ("Previous / next page", "Mouse Back / Forward"),
            ("Next / previous", "PgDn / PgUp"),
            ("First / last", "Home / End"),
            ("Jump to page", "G"),
            ("Bookmark", "B"),
            ("Zoom", "Ctrl + wheel  ·  + / −"),
            ("Pan", "Drag"),
            ("Fit page / width", "0 / W"),
            ("Two pages", "D"),
            ("Continuous scroll", "C"),
            ("Manga Mode", "M"),
            ("Fullscreen", "F / F11"),
            ("Toggle controls", "H / Tab"),
            ("Back", "Esc"),
        ]
    } else {
        &[
            ("Open issue details", "Double-click"),
            ("Browsing history", "Mouse Back / Forward"),
            ("Toggle selection", "Ctrl + click"),
            ("Select range", "Shift + click"),
            ("Add range", "Ctrl + Shift + click"),
            ("Select area", "Drag"),
            ("Select all results", "Ctrl + A"),
            ("Resize covers", "Ctrl + wheel"),
            ("Remove selection or list", "Delete"),
            ("Dismiss or clear", "Esc"),
        ]
    };
    let mut rows = col().id("keys-scroll").min_h_0().overflow_y_scroll();
    for &(name, key) in items.iter().chain([("Keyboard shortcuts", "F1")].iter()) {
        let section = match name {
            "Turn pages" => "NAVIGATION",
            "Open issue details" => "SELECTION",
            "Zoom" | "Resize covers" => "VIEW",
            "Fullscreen" | "Remove selection or list" => "WINDOW & CONTROLS",
            _ => "",
        };
        if !section.is_empty() {
            rows = rows.child(
                row()
                    .mt_2()
                    .mb_1()
                    .flex_shrink_0()
                    .child(title(section, 11., p.accent))
                    .child(div().h(px(1.)).flex_1().bg(rgb(p.line))),
            );
        }
        let mut line = row()
            .py_1()
            .px_1()
            .rounded_md()
            .flex_shrink_0()
            .gap_1()
            .hover(move |d| d.bg(rgb(p.tint)))
            .child(label(name, 14., p.ink).flex_1());
        for part in key.split(" / ").flat_map(|x| x.split("  ")) {
            if matches!(part, "·") {
                line = line.child(label(part, 12., p.muted));
            } else {
                line = line.child(
                    row()
                        .justify_center()
                        .min_w(px(26.))
                        .h(px(24.))
                        .px_1()
                        .rounded_md()
                        .bg(rgb(p.bg))
                        .border_1()
                        .border_b_2()
                        .border_color(rgb(p.line))
                        .child(title(part, 12., p.ink)),
                );
            }
        }
        rows = rows.child(line);
    }
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .bg(rgba(0x00000077))
        .id("keys-overlay")
        .occlude()
        .on_click(move |e, w, cx| backdrop(e, w, cx))
        .child(
            col()
                .max_h_full()
                .max_w_full()
                .w(px(450.))
                .p_4()
                .gap_3()
                .bg(rgb(p.panel))
                .rounded_xl()
                .shadow_lg()
                .id("keys-card")
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    row()
                        .child(icon("keys-heading", p.accent))
                        .child(
                            title(
                                if reader {
                                    "Reader shortcuts"
                                } else {
                                    "Library shortcuts"
                                },
                                19.,
                                p.ink,
                            )
                            .flex_1(),
                        )
                        .child(
                            title("Done", 14., p.accent)
                                .cursor_pointer()
                                .p_2()
                                .rounded_md()
                                .bg(rgb(p.tint))
                                .id("keys-done")
                                .test_support()
                                .on_click(move |e, w, cx| close(e, w, cx)),
                        ),
                )
                .child(rows),
        )
}
