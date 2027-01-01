use super::*;
use reforged::virtual_tags::Tag;

pub(super) struct Editor {
    id: i64,
    pub(super) name: Entity<InputState>,
    caption: Entity<InputState>,
    error: String,
}
impl Editor {
    fn draft(&self, cx: &App) -> Tag {
        Tag {
            id: self.id,
            name: self.name.read(cx).value().trim().into(),
            format: self.caption.read(cx).value().trim().into(),
            enabled: true,
        }
    }
}
impl Library {
    pub(super) fn tag_action(
        &mut self,
        action: &str,
        arg: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        match action {
            "fd-tag-new" | "fd-tag-edit" => {
                let old = if action == "fd-tag-edit" {
                    Some(&self.drawer.tags.defs[&arg.parse::<i64>()?])
                } else {
                    None
                };
                let name = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder("Tag name")
                        .default_value(old.map(|t| t.name.clone()).unwrap_or_default())
                });
                let caption = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder("Template")
                        .default_value(
                            old.map(|t| t.format.clone())
                                .unwrap_or_else(|| "{Publisher} · {Year}".to_owned()),
                        )
                });
                for input in [&name, &caption] {
                    cx.subscribe(input, |s, _, _: &InputEvent, cx| {
                        if let Some(e) = s.drawer.tag_editor.as_mut() {
                            e.error.clear();
                        }
                        cx.notify()
                    })
                    .detach();
                }
                name.update(cx, |v, cx| v.focus(w, cx));
                self.drawer.tag_editor = Some(Editor {
                    id: old.map_or(0, |t| t.id),
                    name,
                    caption,
                    error: String::new(),
                });
                return Ok(());
            }
            "fd-tag-cancel" => self.drawer.tag_editor = None,
            "fd-tag-toggle" | "fd-tag-save" => {
                let tag = if action == "fd-tag-save" {
                    let Some(e) = &self.drawer.tag_editor else {
                        return Ok(());
                    };
                    let mut tag = e.draft(cx);
                    if let Some(old) = self.drawer.tags.defs.get(&tag.id) {
                        tag.enabled = old.enabled;
                    }
                    tag
                } else {
                    let mut tag = self.drawer.tags.defs[&arg.parse::<i64>()?].clone();
                    tag.enabled = !tag.enabled;
                    tag
                };
                if let Err(err) = self.db.save_tag(tag) {
                    if let Some(e) = self.drawer.tag_editor.as_mut() {
                        e.error = err.to_string();
                    } else {
                        self.status = err.to_string();
                    }
                    return Ok(());
                }
                self.drawer.tag_editor = None;
                self.reload()?;
                self.status = "Virtual Tags updated".into();
            }
            _ => anyhow::bail!("Unknown tag action"),
        }
        w.focus(&self.grid_focus, cx);
        Ok(())
    }

    pub(super) fn tag_controls(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let tags = &self.drawer.tags;
        let mut panel = col().gap_2().pb_2().flex_shrink_0();
        if let Some(edit) = &self.drawer.tag_editor {
            let mut sample = edit.draft(cx);
            if sample.id == 0 {
                sample.id = tags.defs.keys().next_back().copied().unwrap_or(0) + 1;
            }
            if sample.name.is_empty() {
                sample.name = format!("New tag {}", sample.id);
            }
            let id = sample.id;
            let preview = match tags.with_tag(sample) {
                Err(e) => e.to_string(),
                Ok(compiled) => {
                    let mut sample_books = self
                        .selected
                        .and_then(|i| self.books.get(i))
                        .into_iter()
                        .chain(self.books.iter().take(64));
                    sample_books
                        .find_map(|b| compiled.values(b).remove(&id))
                        .unwrap_or_else(|| "No value in sample. Check for missing fields.".into())
                }
            };
            panel=panel.child(col().gap_2().p_2().bg(rgb(p.bg)).rounded_md()
                .child(title(if edit.id==0{"New virtual tag"}else{"Edit virtual tag"},15.,p.ink))
                .child(Input::new(&edit.name).id("vt-name"))
                .child(label("Template",13.,p.muted))
                .child(Input::new(&edit.caption).id("vt-caption"))
                .child(label("Use {Series}, {Issue}, {Year}, {Publisher}, {Reading}, {Read Percentage}% or {Custom:Storage Box}.",13.,p.muted).whitespace_normal())
                .when(!tags.defs.is_empty(),|b|b.child(label("Reference another tag by number, e.g. {Tag:1}.",13.,p.muted).whitespace_normal()))
                .child(label("Preview",13.,p.muted))
                .child(title(preview,14.,p.ink).whitespace_normal())
                .when(!edit.error.is_empty(),|b|b.child(label(edit.error.clone(),13.,p.accent).whitespace_normal()))
                .child(row().justify_end()
                    .child(self.button("fd-tag-cancel","fd-tag-cancel","Cancel",None,false,cx))
                    .child(self.button("fd-tag-save","fd-tag-save","Save tag",None,true,cx))));
        }
        for (&id, t) in &tags.defs {
            panel = panel.child(
                label(
                    format!(
                        "#{id}  {}{}",
                        t.name,
                        if t.enabled { "" } else { " (disabled)" }
                    ),
                    13.,
                    p.muted,
                )
                .whitespace_normal(),
            );
        }
        panel
    }
}
