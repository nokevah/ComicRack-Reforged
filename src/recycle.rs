use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Basket {
    selected: BTreeSet<(bool, i64, i64)>,
    pub(super) confirm: bool,
}
impl Library {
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
        entries.sort_by_cached_key(|(kind, name, _)| (*kind, name.to_lowercase()));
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
                .child(label(format!("{n} selected"), 14., p.ink));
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
        for (kind, name, key) in entries {
            if last != kind {
                panel = panel.child(title(kind, 14., p.accent).mt_2().mb_1());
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
            panel = panel.child(
                row()
                    .px_1()
                    .flex_shrink_0()
                    .bg(rgb(if on { p.tint } else { p.panel }))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        self.button(&k, &k, if on { "Deselect" } else { "Select" }, None, on, cx)
                            .w(px(90.)),
                    )
                    .child(label(name, 13., p.ink).flex_1().min_w_0().truncate())
                    .child(label(format!("{days}d left"), 13., p.muted).w(px(68.)))
                    .child(self.button(
                        &restore,
                        &restore,
                        "Restore",
                        Some(IconName::Undo),
                        false,
                        cx,
                    )),
            );
        }
        panel
    }
}
