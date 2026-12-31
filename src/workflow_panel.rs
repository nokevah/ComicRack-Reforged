use super::*;
use reforged::workflow::{Batch, Recipe};
use std::collections::BTreeMap;

pub(super) struct Workspace {
    base: Entity<InputState>,
    name: Entity<InputState>,
    recipe: Recipe,
    pub(super) saved: BTreeMap<String, Recipe>,
    target: usize,
    list: Option<String>,
    title: String,
    books: Vec<Value>,
    pub(super) preview: Option<(Batch, Vec<Value>)>,
    pub result: Option<Value>,
    pub message: String,
}
const TOKENS: [(&str, &str); 12] = [
    ("Publisher", "{publisher}"),
    ("Series", "{series}"),
    ("Volume", "{volume}"),
    ("Issue", "{issue}"),
    ("Issue 003", "{issue:03}"),
    ("Year", "{year}"),
    ("Title", "{title}"),
    ("Writer", "{writer}"),
    ("Subfolder", "/"),
    ("Space", " "),
    ("Dash", " - "),
    ("Clear", ""),
];
fn pieces(s: &str) -> Vec<&str> {
    let mut rest = s;
    let mut out = vec![];
    while let Some((before, token)) = rest.split_once('{') {
        let Some((key, tail)) = token.split_once('}') else {
            break;
        };
        if !before.is_empty() {
            out.push(before);
        }
        out.push(&rest[before.len()..before.len() + key.len() + 2]);
        rest = tail;
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}
impl Workspace {
    pub fn new(w: &mut Window, cx: &mut Context<Library>) -> Self {
        let base = cx.new(|cx| InputState::new(w, cx).placeholder("Folder inside import folder"));
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("Profile name"));
        for e in [&base, &name] {
            cx.subscribe(e, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
        }
        Self {
            base,
            name,
            recipe: Recipe::default(),
            saved: Default::default(),
            books: vec![],
            preview: None,
            result: None,
            message: String::new(),
            list: None,
            title: String::new(),
            target: 0,
        }
    }
}
impl Library {
    fn load_recipe(&mut self, r: Recipe, w: &mut Window, cx: &mut Context<Self>) {
        self.flow
            .base
            .update(cx, |q, cx| q.set_value(r.base.clone(), w, cx));
        for (q, val) in self.patterns.iter().zip(&r.patterns) {
            q.update(cx, |q, cx| q.set_value(val.clone(), w, cx));
        }
        self.flow.recipe = r;
    }
    fn recipe(&self, cx: &App) -> Recipe {
        Recipe {
            base: self.flow.base.read(cx).value().trim().to_string(),
            patterns: self
                .patterns
                .each_ref()
                .map(|e| e.read(cx).value().to_string()),
            ..self.flow.recipe.clone()
        }
    }
    pub(super) fn open_flow(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(self.running.is_none(), "Finish the current task first");
        let list = if k == "flow-auto" {
            Some(self.scope.clone())
        } else {
            None
        };
        let title = if let Some(key) = &list {
            anyhow::ensure!(self.smart.queries.contains_key(key), "Choose a Smart List");
            format!("Automation · {}", list_caption(self.active().unwrap()))
        } else if k == "flow-write" {
            "Write Metadata".into()
        } else {
            "Quick Organize".into()
        };
        let books = self
            .books
            .iter()
            .filter(|b| {
                if let Some(key) = &list {
                    self.smart.queries[key].test(b)
                } else if k == "organize" {
                    true
                } else {
                    self.smart.contains(b)
                }
            })
            .cloned()
            .collect();
        self.flow.saved = self.db.recipes()?;
        if let Some(default) = self.flow.saved.get_mut("profile:Default") {
            default.patterns = self.db.templates()?;
        }
        self.flow.list = list;
        self.flow.title = title;
        self.flow.books = books;
        self.flow.result = None;
        self.flow.preview = None;
        self.flow.message.clear();
        self.flow.target = 0;
        self.flow.name.update(cx, |q, cx| q.set_value("", w, cx));
        let mut r = Recipe {
            patterns: self.db.templates()?,
            ..Default::default()
        };
        if let Some(saved) = self.flow.saved.get("profile:Default") {
            r.base = saved.base.clone();
        }
        if let Some(key) = &self.flow.list {
            if let Some(saved) = self.flow.saved.get(key) {
                r = saved.clone();
            } else {
                r.write = true;
            }
        } else if k == "flow-write" {
            r.write = true;
            r.organize = false;
        }
        self.load_recipe(r, w, cx);
        self.tab = 2;
        self.ui.info = false;
        self.sort_open = false;
        self.detail = false;
        self.vine_open = false;
        self.reviewing = false;
        self.organizing = true;
        self.exporting = false;
        self.smart.editor = None;
        self.activity = false;
        if k == "flow-quick"
            || k == "flow-write"
            || self
                .flow
                .list
                .as_ref()
                .is_some_and(|key| self.flow.saved.contains_key(key))
                && !self.flow.books.is_empty()
        {
            self.flow_action("flow-preview", w, cx)?;
        }
        Ok(())
    }
    pub(super) fn flow_action(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if matches!(k, "flow-quick" | "flow-write" | "flow-auto") {
            return self.open_flow(k, w, cx);
        }
        anyhow::ensure!(self.running.is_none(), "Finish the current task first");
        self.flow.message.clear();
        let mut r = self.recipe(cx);
        let key = self.flow.list.clone();
        match k {
            "flow-retry" => {
                let retry = self
                    .flow
                    .result
                    .as_ref()
                    .and_then(|v| v["retry"].as_array())
                    .ok_or_else(|| anyhow::anyhow!("No skipped issues"))?;
                let books: Vec<_> = self
                    .books
                    .iter()
                    .filter(|b| retry.contains(&b["id"]))
                    .cloned()
                    .collect();
                anyhow::ensure!(!books.is_empty(), "Skipped issues no longer available");
                self.flow.books = books;
                self.flow.title = "Retry Skipped".into();
                self.flow.list = None;
                self.flow.result = None;
                self.flow.message =
                    "Choose a layout, then preview the skipped comics again.".into();
            }
            "flow-edit" => {
                self.flow.preview = None;
                self.flow.result = None;
            }
            "flow-convert" => self.flow.recipe.convert = !r.convert,
            "flow-scrape" => self.flow.recipe.scrape = !r.scrape,
            "flow-xml" => self.flow.recipe.write = !r.write,
            "flow-move" => self.flow.recipe.organize = !r.organize,
            "flow-folder" => self.flow.target = 0,
            "flow-filename" => self.flow.target = 1,
            "flow-preview" => {
                let batch = self.db.batch(r, self.flow.books.clone())?;
                let rows = batch.preview.clone();
                self.flow.preview = Some((batch, rows));
            }
            "flow-run" => {
                let (batch, _) = self
                    .flow
                    .preview
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Preview first"))?;
                anyhow::ensure!(batch.recipe == r, "Preview again after changes");
                anyhow::ensure!(
                    !r.scrape
                        || !batch.books.iter().any(|b| matches!(
                            b["matching_status"].as_str(),
                            Some("New" | "Saved for Later")
                        ))
                        || self.vine["ready"] == true && !self.demo,
                    "Connect live Comic Vine first"
                );
                self.start(Job::Workflow(batch.clone()), cx);
            }
            "flow-save" | "flow-unlink" => {
                let key = key.ok_or_else(|| anyhow::anyhow!("Choose a list"))?;
                self.db
                    .save_recipe(&key, (k == "flow-save").then_some(&r))?;
                self.flow.saved = self.db.recipes()?;
                self.flow.message = if k == "flow-save" {
                    "Automation saved to this Smart List"
                } else {
                    "Automation removed"
                }
                .into();
            }
            "flow-profile" | "flow-delete-profile" | "save-patterns" => {
                let name = self.flow.name.read(cx).value().trim().to_string();
                let key = if k == "save-patterns" {
                    "profile:Default".to_owned()
                } else {
                    anyhow::ensure!(
                        !name.is_empty() && name != "Default",
                        "Enter a custom profile name"
                    );
                    format!("profile:{name}")
                };
                r.organize = true;
                r.convert = false;
                r.scrape = false;
                r.write = false;
                self.db
                    .save_recipe(&key, (k != "flow-delete-profile").then_some(&r))?;
                if k == "save-patterns" {
                    self.db.save_templates(&r.patterns[0], &r.patterns[1])?;
                }
                self.flow.saved = self.db.recipes()?;
                self.flow.message = if k == "flow-delete-profile" {
                    "Profile removed"
                } else {
                    "Naming profile saved"
                }
                .into();
            }
            _ if k.starts_with("flow-load:") => {
                let name = &k[10..];
                let saved = &self.flow.saved[&format!("profile:{name}")];
                r.base = saved.base.clone();
                r.patterns = saved.patterns.clone();
                self.load_recipe(r, w, cx);
                self.flow
                    .name
                    .update(cx, |q, cx| q.set_value(name.to_owned(), w, cx));
            }
            _ if k.starts_with("flow-add:") || k.starts_with("flow-remove:") => {
                let i = self.flow.target;
                let n = k.split_once(':').unwrap().1.parse::<usize>()?;
                let mut s = r.patterns[i].clone();
                if k.starts_with("flow-add:") {
                    let val = TOKENS[n].1;
                    if val.is_empty() {
                        s.clear()
                    } else {
                        if val.starts_with('{') && s.ends_with('}') {
                            s.push(' ');
                        }
                        s.push_str(val);
                    }
                } else {
                    let mut parts = pieces(&s);
                    if n < parts.len() {
                        parts.remove(n);
                    }
                    s = parts.concat();
                }
                self.patterns[i].update(cx, |q, cx| q.set_value(s, w, cx));
            }
            _ => anyhow::bail!("Unknown workflow action"),
        }
        Ok(())
    }
    pub(super) fn workflow_panel(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let f = &self.flow;
        let r = self.recipe(cx);
        let btn = |key: &'static str, caption: &'static str, on: bool| {
            self.button(key, key, caption, None, on, cx)
        };
        let mut body = col().gap_3().flex_shrink_0();
        let mut head = row()
            .flex_wrap()
            .child(title(f.title.clone(), 22., p.ink))
            .child(label(format!("{} comics", f.books.len()), 14., p.muted))
            .child(div().flex_1());
        if !f.message.is_empty() {
            body = body.child(title(f.message.clone(), 14., p.accent));
        }
        if let Some(result) = &f.result {
            body = body
                .child(head.child(self.button("flow-done", "Library", "Library", None, false, cx)))
                .child(title(text(result, "workflow").to_owned(), 16., p.ink));
            if result["retry"]
                .as_array()
                .is_some_and(|ids| !ids.is_empty())
            {
                body = body.child(row().child(btn("flow-retry", "Retry Skipped", true)));
            }
            if self.review_count() > 0 {
                body = body.child(row().child(btn("queue-open", "Manual Matching", true)));
            }
            for err in result["errors"].as_array().into_iter().flatten() {
                body = body.child(label(
                    err.as_str().unwrap_or_default().to_owned(),
                    13.,
                    p.muted,
                ));
            }
            return body;
        }
        if let Some((batch, rows)) = &f.preview {
            if self.running.is_some() {
                return body.child(head).child(title(
                    "Working… See Activity for progress.",
                    16.,
                    p.accent,
                ));
            }
            let ready = rows.iter().filter(|row| row["warning"].is_null()).count();
            head = head
                .child(btn("flow-edit", "Edit Steps", false))
                .child(self.button("flow-cancel", "Library", "Cancel", None, false, cx));
            if ready > 0 {
                head = head.child(btn("flow-run", "Run Now", true));
            }
            body=body.child(head).child(title(format!("{ready} eligible   ·   {} skipped   ·   Existing destinations are protected",rows.len()-ready),14.,p.ink))
                .child(label(format!("Working folder  {}",batch.root.display()),13.,p.muted));
            if r.convert {
                body=body.child(label(format!("CBRs convert in place. Verified originals go to the Recycle Bin for {} days.",self.db.retention()),14.,p.accent));
            }
            if r.scrape {
                body=body.child(label("Live Comic Vine lookup. Only matched issues continue to writing or organizing.",14.,p.accent));
            }
            if r.write {
                body=body.child(label("Replaces ComicInfo.xml inside the CBZ with verified output. Saved edits take priority over Comic Vine.",14.,p.accent));
            }
            if r.organize {
                body = body.child(label(
                    format!(
                        "Move and rename under {} using {}  /  {}",
                        r.base, r.patterns[0], r.patterns[1]
                    ),
                    14.,
                    p.accent,
                ));
            }
            for item in rows {
                let mut line = col()
                    .gap_1()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(label(text(item, "file").to_owned(), 13., p.muted));
                if let Some(reason) = item["warning"].as_str() {
                    line = line.child(title(format!("Skipped · {reason}"), 14., p.ink));
                } else {
                    line = line.child(title(
                        format!("{}    {}", text(item, "steps"), text(item, "to")),
                        14.,
                        p.accent,
                    ));
                }
                body = body.child(line.flex_shrink_0());
            }
            return body;
        }
        if let Some(key) = &f.list {
            if f.saved.contains_key(key) {
                head = head.child(btn("flow-unlink", "Remove Automation", false));
            }
            head = head.child(btn("flow-save", "Save Automation", false));
        } else {
            head = head
                .child(btn("pref-filter", "Publisher Checklist", false))
                .child(btn("save-patterns", "Save as Default", false));
        }
        body = body.child(head.child(btn("flow-preview", "Preview Changes", true)));
        let mut steps = row().flex_wrap().child(title("Steps", 14., p.ink));
        for (key, caption, on) in [
            ("flow-convert", "Convert to CBZ", r.convert),
            ("flow-scrape", "Scrape Metadata", r.scrape),
            ("flow-xml", "Write Metadata", r.write),
            ("flow-move", "Quick Organize", r.organize),
        ] {
            steps = steps.child(btn(key, caption, on));
        }
        body = body.child(steps).child(label(
            "Select steps to run from left to right. Each run uses the comics in this preview.",
            13.,
            p.muted,
        ));
        if !r.organize {
            return body;
        }
        let mut profiles = row().flex_wrap().child(title("Profiles", 14., p.ink));
        for key in f.saved.keys() {
            if let Some(name) = key.strip_prefix("profile:") {
                let k = format!("flow-load:{name}");
                profiles = profiles.child(self.button(
                    &k,
                    &k,
                    name.to_owned(),
                    None,
                    f.saved[key].patterns == r.patterns && f.saved[key].base == r.base,
                    cx,
                ));
            }
        }
        profiles = profiles
            .child(
                div()
                    .w(px(178.))
                    .child(Input::new(&f.name).id("profile-name")),
            )
            .child(btn("flow-profile", "Save Profile", false));
        if f.saved
            .contains_key(&format!("profile:{}", f.name.read(cx).value().trim()))
            && f.name.read(cx).value() != "Default"
        {
            profiles = profiles.child(btn("flow-delete-profile", "Delete Profile", false));
        }
        body = body.child(profiles).child(self.layout_choices(cx));
        let mut builder = col().gap_2().p_3().rounded_lg().bg(rgb(p.panel));
        builder = builder.child(
            row()
                .child(title("Destination inside import folder", 14., p.ink))
                .child(div().flex_1().child(Input::new(&f.base).id("flow-base"))),
        );
        for (i, (key, caption, id)) in [
            ("flow-folder", "Folders", "folders"),
            ("flow-filename", "Filename", "filename"),
        ]
        .into_iter()
        .enumerate()
        {
            builder = builder.child(
                row()
                    .child(btn(key, caption, i == f.target).w(px(110.)))
                    .child(div().flex_1().child(Input::new(&self.patterns[i]).id(id))),
            );
        }
        let mut chips = row().flex_wrap().child(title(
            if f.target == 0 { "Folders" } else { "Filename" },
            14.,
            p.ink,
        ));
        for (i, part) in pieces(&r.patterns[f.target]).iter().enumerate() {
            let k = format!("flow-remove:{i}");
            let name = TOKENS
                .iter()
                .find(|t| t.1 == *part)
                .map(|t| t.0)
                .unwrap_or(part);
            chips = chips.child(
                self.button(&k, &k, format!("{name}  ×"), None, true, cx)
                    .py_1(),
            );
        }
        let mut add = row().flex_wrap().child(label("Add", 13., p.muted));
        for (i, (caption, val)) in TOKENS.iter().enumerate() {
            if f.target == 1 && *val == "/" {
                continue;
            }
            let k = format!("flow-add:{i}");
            add = add.child(self.button(&k, &k, *caption, None, false, cx).py_1());
        }
        builder = builder.child(chips).child(add);
        if let Some(first) = f.books.first() {
            let example = r.plan(std::slice::from_ref(first));
            builder = builder.child(title(text(&example[0], "to").to_owned(), 15., p.accent));
            for warning in example[0]["warnings"].as_array().unwrap() {
                builder = builder.child(label(warning.as_str().unwrap().to_owned(), 13., p.muted));
            }
        }
        body.child(builder)
    }
}
