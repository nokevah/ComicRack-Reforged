use super::*;
impl Library {
    pub(super) fn wizard_panel(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let step = self.wizard;
        let mut steps = row().flex_wrap().gap_2();
        for (i, t) in ["Backup", "Review", "Confirm", "Complete"]
            .iter()
            .enumerate()
        {
            steps = steps.child(
                title(
                    format!("{}   {t}", i + 1),
                    14.,
                    if step == i + 1 { p.accent } else { p.muted },
                )
                .px_4()
                .py_2()
                .rounded_md()
                .bg(rgb(if step == i + 1 { p.tint } else { p.rail })),
            );
        }
        let mut panel = col()
            .flex_shrink_0()
            .gap_4()
            .max_w(px(890.))
            .child(title("Import from ComicRack CE", 26., p.ink))
            .child(steps);
        let mut card = col()
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .p_6()
            .gap_3();
        let mut actions = row().flex_wrap();
        if step == 1 {
            let path = std::env::current_exe()
                .ok()
                .and_then(|v| v.parent().map(|p| p.join("ReforgedData").join("Migration")))
                .unwrap_or_default();
            card=card.child(title("Prepare a Backup Copy",20.,p.ink))
 .child(label("1. Scan the test comics in Manage first. Only copies in your current catalog can be matched.",15.,p.ink))
 .child(label(format!("Current catalog   ·   {} books",self.books.len()),14.,p.accent))
 .child(label("2. Copy one backup named ComicDb.xml or ComicDb.zip into the folder below. Keep the original in place.",15.,p.ink))
 .child(label(path.display().to_string(),14.,p.ink).p_3().rounded_md().bg(rgb(p.bg)))
 .child(row().child(self.button("ce-path","ce-path","Copy Folder Path",Some(IconName::FolderOpen),false,cx)))
 .child(label("3. Check the backup to see which records match. Nothing is imported at this step.",15.,p.ink));
            actions = actions.child(self.button(
                "ce-preview",
                "ce-preview",
                "Check Backup",
                None,
                true,
                cx,
            ));
        } else if let Some(v) = &self.preview {
            card = card.child(title(
                match step {
                    2 => "Review the Matches",
                    3 => "Import Into the Test Catalog?",
                    _ => "Import Complete",
                },
                21.,
                p.ink,
            ));
            let mut metrics = row().flex_wrap();
            for (k, t) in [
                ("records", "Records"),
                ("matched", "Matched"),
                ("unmatched", "Unmatched"),
                ("list_items", "List Items"),
            ] {
                metrics = metrics.child(
                    col()
                        .p_3()
                        .flex_1()
                        .min_w(px(120.))
                        .bg(rgb(p.bg))
                        .rounded_md()
                        .child(title(v[k].to_string(), 22., p.accent))
                        .child(label(t, 14., p.muted)),
                );
            }
            card = card.child(metrics);
            if step == 2 {
                card=card.child(label("Only unique filenames with compatible series, volume and issue numbers are linked. If the counts look wrong, cancel and check your scan.",15.,p.ink));
                if v["unmatched"] != 0 {
                    card = card.child(title("Unmatched Examples", 15., p.ink));
                    for file in v["unmatched_examples"].as_array().into_iter().flatten() {
                        card = card.child(label(
                            file.as_str().unwrap_or_default().to_owned(),
                            13.,
                            p.muted,
                        ));
                    }
                }
            } else if step == 3 {
                card=card.child(label("Matching records fill missing fields and mark completed books as read. Previously imported records with the same CE ID are updated.",15.,p.ink))
 .child(label("Unmatched records are archived. Incoming list definitions replace the staged list archive when present. They do not become active Smart Lists.",15.,p.ink))
 .child(label("Reforged checks the backup and catalog again before saving. Original books and the CE database stay untouched.",14.,p.muted));
            } else {
                card=card.child(label("Review your matched books in Library. Unmatched records and list definitions are stored for later reconciliation.",15.,p.ink));
            }
            if step < 4 {
                actions = actions.child(self.button("ce-back", "ce-back", "Back", None, false, cx));
                actions = actions.child(if step == 2 {
                    self.button(
                        "ce-next",
                        "ce-next",
                        "Continue to Confirmation",
                        None,
                        true,
                        cx,
                    )
                } else {
                    self.button("ce-import", "ce-import", "Import Records", None, true, cx)
                });
            }
        }
        if let Some(job) = &self.running {
            actions = row().child(title(format!("{job}…"), 15., p.accent));
        } else {
            actions = actions.child(self.button(
                "ce-cancel",
                "ce-cancel",
                if step == 4 { "Done" } else { "Cancel" },
                None,
                false,
                cx,
            ));
        }
        panel = panel.child(card.child(actions));
        panel
    }
}
