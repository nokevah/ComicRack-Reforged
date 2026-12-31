use super::*;

impl Library {
    pub(super) fn open_comic_menu(
        &mut self,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ui.context = None;
        self.ui.list_focus = false;
        self.sort_open = false;
        self.ui.comic_menu = Some((at, true));
        w.focus(&self.grid_focus, cx);
        cx.notify();
    }
    pub(super) fn favourite_action(&self, info: bool) -> (&'static str, &'static str) {
        let all = if info {
            self.selected
                .is_some_and(|i| self.books[i]["favorite"] == true)
        } else {
            self.smart
                .order
                .iter()
                .filter(|&&i| self.smart.contains(&self.books[i]))
                .all(|&i| self.books[i]["favorite"] == true)
        };
        if all {
            ("sel-unfav", "Favourite")
        } else {
            ("sel-fav", "Favourite")
        }
    }
    pub(super) fn comic_buttons(&self, cx: &Context<Self>) -> Div {
        let mut tools = row().gap_1().flex_wrap().flex_shrink_0();
        for (key, caption) in [
            ("sel-read", "Mark Read"),
            ("sel-unread", "Mark Unread"),
            self.favourite_action(false),
        ] {
            tools = tools.child(self.button(key, key, caption, None, false, cx));
        }
        if self.tab != 2 || (!self.vine_open && !self.exporting) {
            tools = tools.child(self.button(
                "comic-more",
                "comic-more",
                "More  ▾",
                None,
                self.ui.comic_menu.is_some(),
                cx,
            ));
        }
        tools
    }
    pub(super) fn comic_popup(
        &self,
        at: Point<Pixels>,
        context: bool,
        info: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette();
        let n = if info { 1 } else { self.smart.chosen.len() };
        let mut entries = Vec::new();
        if context {
            if !info {
                entries.push(("details", "Issue Details"));
            }
            entries.extend([
                ("sel-read", "Mark Read"),
                ("sel-unread", "Mark Unread"),
                self.favourite_action(info),
            ]);
        }
        entries.push(("selection-match", "Scrape Metadata"));
        if n == 1
            && self
                .selected
                .is_some_and(|i| self.books[i]["comicvine"]["issue"].is_number())
        {
            entries.push(("fix-match", "Fix Match"));
        }
        entries.extend([
            ("flow-write", "Write Metadata"),
            ("flow-quick", "Quick Organize…"),
        ]);
        if self.smart.order.iter().any(|&i| {
            (if info {
                Some(i) == self.selected
            } else {
                self.smart.contains(&self.books[i])
            }) && text(&self.books[i], "file")
                .to_lowercase()
                .ends_with(".cbr")
        }) {
            entries.push(("convert-here", "Convert to CBZ…"));
        }
        entries.extend([
            ("selection-export", "Export CBZ…"),
            ("comic-remove", "Remove…"),
        ]);
        let viewport = w.viewport_size();
        let width = px(228.);
        let height = px((entries.len() as f32 + 1.) * (self.look.font as f32 * 1.6 + 14.) + 32.)
            .min(viewport.height - px(20.));
        let x = (at.x - if context { px(0.) } else { width * 0.5 })
            .min(viewport.width - width - px(10.))
            .max(px(10.));
        let y = if at.y + height > viewport.height - px(10.) {
            at.y - height
        } else {
            at.y
        };
        let mut popup = col()
            .absolute()
            .top(y.max(px(10.)))
            .left(x)
            .w(width)
            .max_h(height)
            .p_1()
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.line))
            .rounded_lg()
            .shadow_lg()
            .id("comic-menu")
            .occlude()
            .overflow_y_scroll()
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.ui.comic_menu = None;
                cx.notify();
            }))
            .child(
                title(
                    if info {
                        "This issue".into()
                    } else {
                        format!("{n} selected")
                    },
                    13.,
                    p.muted,
                )
                .px_3()
                .py_1(),
            );
        for (key, caption) in entries {
            if matches!(key, "selection-match" | "comic-remove" | "flow-quick") {
                popup = popup.child(div().h(px(1.)).flex_shrink_0().my_1().bg(rgb(p.line)));
            }
            popup = popup.child(
                self.button(&format!("cmd-{key}"), key, caption, None, false, cx)
                    .w_full()
                    .flex_shrink_0(),
            );
        }
        popup
    }
}
