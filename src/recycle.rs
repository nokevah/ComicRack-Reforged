use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Basket {
    pub covers: std::cell::RefCell<std::collections::HashMap<(i64, i64), Option<Arc<Image>>>>,
    selected: BTreeSet<(bool, i64, i64)>,
    pub(super) confirm: bool,
}
fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once(['/', '\\'])
        .map_or((path, ""), |(folder, name)| (name, folder))
}

impl Library {
    fn bin_art(&self, list: bool, id: i64, expires: i64) -> Div {
        let p = self.palette();
        let tile = div()
            .w(px(52.))
            .h(px(if list { 40. } else { 78. }))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .bg(rgb(p.bg))
            .text_color(rgb(p.muted));
        if list {
            return tile.child(Icon::new(IconName::List));
        }
        let mut cache = self.basket.covers.borrow_mut();
        let cover = cache.entry((id, expires)).or_insert_with(|| {
            let bytes = self.db.bin_cover(id, expires).ok()?;
            let format = if bytes.starts_with(&[137, 80]) {
                ImageFormat::Png
            } else if bytes.starts_with(&[255, 216]) {
                ImageFormat::Jpeg
            } else {
                return None;
            };
            Some(Arc::new(Image::from_bytes(format, bytes)))
        });
        if let Some(image) = cover {
            tile.child(
                img(image.clone())
                    .size_full()
                    .rounded_md()
                    .object_fit(ObjectFit::Contain),
            )
        } else {
            tile.child(Icon::new(IconName::BookOpen))
        }
    }

    fn entries(&self) -> Vec<(&'static str, String, (bool, i64, i64))> {
        let mut entries: Vec<_> = self
            .ui
            .removed
            .iter()
            .map(|(id, path, expires, disk)| {
                let kind = if *id < 0 {
                    "Original CBRs"
                } else if *disk {
                    "Comic Files"
                } else {
                    "Library Entries"
                };
                (kind, path.clone(), (false, *id, *expires))
            })
            .collect();
        entries.extend(self.bin.iter().map(|l| {
            (
                "Smart Lists",
                list_caption(l).to_owned(),
                (
                    true,
                    l["id"].as_i64().unwrap(),
                    l["expires"].as_i64().unwrap(),
                ),
            )
        }));
        entries.sort_by_cached_key(|(kind, name, _)| (*kind, split_path(name).0.to_lowercase()));
        entries
    }
    pub(super) fn bin_action(&mut self, k: &str) -> anyhow::Result<()> {
        let entries = self.entries();
        let confirmed = std::mem::take(&mut self.basket.confirm);
        let selected = &mut self.basket.selected;
        match k {
            "trash-all" => selected.extend(entries.iter().map(|r| r.2)),
            "trash-clear" => selected.clear(),
            "trash-cancel" => {}
            "trash-delete" => self.basket.confirm = !selected.is_empty(),
            "trash-confirm" if confirmed && !selected.is_empty() => {
                anyhow::ensure!(self.running.is_none(), "Wait for the current task");
                let mut done = 0;
                let mut failures = vec![];
                for (list, id, expires) in std::mem::take(selected) {
                    match self.db.purge_entry(list, id, expires) {
                        Ok(()) => {
                            done += 1;
                            if list {
                                self.undo = None;
                            }
                        }
                        Err(e) => failures.push(e.to_string()),
                    }
                }
                self.reload()?;
                self.status = format!("{done} permanently deleted");
                if let Some(e) = failures.first() {
                    self.status
                        .push_str(&format!(" · {} failed · {e}", failures.len()));
                }
            }
            _ => {
                if let Some(key) = k.strip_prefix("trash-row-") {
                    if let Some((_, _, entry)) = entries
                        .iter()
                        .find(|r| format!("{}:{}", r.2.0, r.2.1) == key)
                    {
                        if !selected.remove(entry) {
                            selected.insert(*entry);
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn recycle_panel(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let mut panel = col().gap_0().flex_shrink_0();
        let entries = self.entries();
        if entries.is_empty() {
            return panel.child(label("Your Recycle Bin is empty.", 15., p.muted));
        }
        let n = self.basket.selected.len();
        let mut bar = row().flex_wrap().mb_2();
        if self.basket.confirm {
            let files = entries
                .iter()
                .filter(|(kind, _, key)| {
                    matches!(*kind, "Original CBRs" | "Comic Files")
                        && self.basket.selected.contains(key)
                })
                .count();
            bar = bar
                .child(title(
                    format!(
                        "Permanently delete {n} selected items, including {files} stored files?"
                    ),
                    15.,
                    p.ink,
                ))
                .child(label(
                    "This cannot be undone. Library-only files stay on disk.",
                    13.,
                    p.muted,
                ))
                .child(self.button("trash-cancel", "trash-cancel", "Cancel", None, false, cx))
                .child(self.button(
                    "trash-confirm",
                    "trash-confirm",
                    "Delete Permanently",
                    None,
                    true,
                    cx,
                ));
        } else {
            bar = bar
                .child(self.button("trash-all", "trash-all", "Select All", None, false, cx))
                .child(label(
                    if n == 0 {
                        format!("{} items", entries.len())
                    } else {
                        format!("{n} selected")
                    },
                    14.,
                    p.muted,
                ));
            if n > 0 {
                bar = bar
                    .child(self.button("trash-clear", "trash-clear", "Clear", None, false, cx))
                    .child(div().flex_1())
                    .child(self.button(
                        "trash-delete",
                        "trash-delete",
                        "Delete Permanently",
                        None,
                        true,
                        cx,
                    ));
            }
        }
        panel = panel.child(bar);
        let mut last = "";
        let mut section = col().flex_shrink_0();
        let mut counts = std::collections::BTreeMap::new();
        for (kind, _, _) in &entries {
            *counts.entry(*kind).or_insert(0usize) += 1;
        }
        for (kind, name, key) in entries {
            if last != kind {
                if !last.is_empty() {
                    panel = panel.child(section);
                }
                panel = panel.child(
                    row()
                        .mt_3()
                        .mb_2()
                        .child(div().w(px(4.)).h(px(18.)).rounded_full().bg(rgb(p.accent)))
                        .child(title(kind, 18., p.ink))
                        .child(label(counts[kind].to_string(), 14., p.muted)),
                );
                section = col()
                    .flex_shrink_0()
                    .rounded_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.panel));
                last = kind;
            }
            let (list, id, expires) = key;
            let k = format!("trash-row-{list}:{id}");
            let restore = if list {
                format!("restore:{id}")
            } else {
                format!("recover-book:{id}")
            };
            let days = (expires - reforged::now() + 86399) / 86400;
            let on = self.basket.selected.contains(&key);
            let (file, folder) = if list {
                (name.as_str(), "")
            } else {
                split_path(&name)
            };
            let short = folder
                .rsplit(['/', '\\'])
                .take(2)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("  ›  ");
            let expiry = match days {
                ..=0 => "Expires today".into(),
                1 => "1 day left".into(),
                _ => format!("{days} days left"),
            };
            let mut item = row()
                .px_3()
                .py_2()
                .gap_3()
                .flex_shrink_0()
                .when(on, |r| r.bg(rgb(p.tint)))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(
                    self.button(
                        &k,
                        &k,
                        "",
                        if on { Some(IconName::Check) } else { None },
                        on,
                        cx,
                    )
                    .size(px(22.))
                    .p_0()
                    .justify_center()
                    .flex_shrink_0(),
                )
                .child(self.bin_art(list, id, expires));
            let mut description = col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(title(file.to_owned(), 15., p.ink).truncate());
            if !folder.is_empty() {
                description = description.child(label(short, 13., p.muted).truncate());
            }
            if on && !list {
                description = description.child(label(name, 12., p.muted));
            }
            item = item
                .child(description)
                .child(
                    label(expiry, 13., if days <= 2 { p.accent } else { p.muted })
                        .w(rems(6.5))
                        .flex_shrink_0(),
                )
                .child(
                    self.button(
                        &restore,
                        &restore,
                        "Restore",
                        Some(IconName::Undo),
                        false,
                        cx,
                    )
                    .text_color(rgb(p.accent))
                    .flex_shrink_0(),
                );
            section = section.child(item);
        }
        panel.child(section)
    }
}
