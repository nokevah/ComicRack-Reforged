use super::*;
use reforged::smart::*;
use std::collections::{HashMap, HashSet};

type Key = (i64, String);
fn key(b: &Value) -> Key {
    (b["id"].as_i64().unwrap(), text(b, "stamp").into())
}
#[derive(Default)]
pub(super) struct Lists {
    pub queries: HashMap<String, Query>,
    pub members: HashMap<String, Vec<bool>>,
    pub editor: Option<Editor>,
    pub order: Vec<usize>,
    pub chosen: HashSet<Key>,
    anchor: Option<i64>,
}
impl Lists {
    // Compute membership alongside sidebar counts, never in a paint pass.
    pub fn refresh_members(&mut self, books: &[Value], counts: &mut HashMap<String, usize>) {
        self.members.clear();
        for (id, query) in &self.queries {
            let flags: Vec<_> = books.iter().map(|b| query.test(b)).collect();
            counts.insert(id.clone(), flags.iter().filter(|&&hit| hit).count());
            self.members.insert(id.clone(), flags);
        }
    }

    pub fn refresh_reading_at(
        &mut self,
        books: &[Value],
        i: usize,
        counts: &mut HashMap<String, usize>,
    ) {
        for (id, query) in &self.queries {
            if !query.depends_on_reading() {
                continue;
            }
            let Some(flag) = self.members.get_mut(id).and_then(|flags| flags.get_mut(i)) else {
                continue;
            };
            let hit = query.test(&books[i]);
            if *flag != hit {
                let count = counts.entry(id.clone()).or_default();
                if hit {
                    *count += 1;
                } else {
                    *count = count.saturating_sub(1);
                }
                *flag = hit;
            }
        }
    }

    pub fn clear(&mut self) {
        self.chosen.clear();
        self.anchor = None;
    }
    pub fn contains(&self, b: &Value) -> bool {
        self.chosen.contains(&key(b))
    }
    pub fn retain_visible(&mut self, books: &[Value]) {
        if self.chosen.is_empty() {
            return;
        }
        let visible: HashSet<_> = self.order.iter().map(|&i| key(&books[i])).collect();
        self.chosen.retain(|id| visible.contains(id));
    }
    pub fn select(&mut self, books: &[Value], i: usize, ctrl: bool, shift: bool) {
        let id = key(&books[i]);
        if !ctrl {
            self.chosen.clear()
        }
        if shift
            && let Some(a) = self
                .order
                .iter()
                .position(|&n| Some(key(&books[n]).0) == self.anchor)
            && let Some(b) = self.order.iter().position(|&n| n == i)
        {
            self.chosen.extend(
                self.order[a.min(b)..=a.max(b)]
                    .iter()
                    .map(|&n| key(&books[n])),
            );
        } else {
            self.anchor = Some(id.0);
            if !self.chosen.remove(&id) {
                self.chosen.insert(id);
            }
        }
    }
}
pub(super) struct Editor {
    id: Option<i64>,
    name: Entity<InputState>,
    any: bool,
    rows: Vec<(Rule, Entity<InputState>)>,
    menu: String,
    show_all: bool,
}
impl Editor {
    fn query(&self, cx: &App) -> Query {
        Query {
            any: self.any,
            groups: vec![],
            negate: false,
            rules: self
                .rows
                .iter()
                .map(|(r, v)| {
                    let mut r = r.clone();
                    if choices(&r.field).is_empty() || r.field == "Format" {
                        r.value = v.read(cx).value().trim().to_string()
                    }
                    if r.value.is_empty() && (r.op == "Is" || r.op == "Is Not") {
                        r.op.push_str(" Empty");
                    }
                    r
                })
                .collect(),
        }
    }
}
fn input(
    value: &str,
    hint: &'static str,
    w: &mut Window,
    cx: &mut Context<Library>,
) -> Entity<InputState> {
    let e = cx.new(|cx| InputState::new(w, cx).placeholder(hint));
    e.update(cx, |v, cx| v.set_value(value.to_owned(), w, cx));
    cx.subscribe(&e, |_, _, e, cx| {
        if matches!(e, InputEvent::Change) {
            cx.notify()
        }
    })
    .detach();
    e
}
impl Library {
    pub(super) fn selection_action(
        &mut self,
        k: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        self.ui.list_focus = false;
        let s = &mut self.smart;
        match k {
            "sel-all" => {
                s.chosen = s.order.iter().map(|&i| key(&self.books[i])).collect();
                s.anchor = s.order.first().map(|&i| key(&self.books[i]).0);
            }
            "sel-clear" => s.clear(),
            _ => {
                let items: Vec<_> = s
                    .order
                    .iter()
                    .map(|&i| key(&self.books[i]))
                    .filter(|id| s.chosen.contains(id))
                    .collect();
                anyhow::ensure!(
                    !items.is_empty() && items.len() == s.chosen.len(),
                    "Select issues in this view first"
                );
                let fav = k == "sel-fav" || k == "sel-unfav";
                self.db
                    .mark_books(&items, fav, matches!(k, "sel-read" | "sel-fav"))?;
                self.reload()?;
                self.status = format!("Updated {} issues", items.len());
            }
        }
        cx.notify();
        Ok(())
    }
    pub(super) fn list_action(
        &mut self,
        k: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        self.confirm = false;
        if k == "sl-new" && self.wizard > 0 {
            anyhow::bail!("Finish or cancel the import first")
        }
        if matches!(k, "sl-new" | "sl-edit" | "save") {
            let search = self.search.read(cx).value().trim().to_owned();
            let (id, n, q) = if k == "sl-edit" {
                let l = self.active().unwrap();
                (l["id"].as_i64(), text(l, "name"), Query::from_list(l)?)
            } else if k == "save" {
                (
                    None,
                    search.as_str(),
                    Query {
                        any: false,
                        groups: vec![],
                        negate: false,
                        rules: vec![Rule::new("Search", &search)],
                    },
                )
            } else {
                (
                    None,
                    "",
                    Query {
                        any: false,
                        groups: vec![],
                        negate: false,
                        rules: vec![Rule::new("Format", "CBR")],
                    },
                )
            };
            if let Some(id)=id && !q.flat_editor_supported() {
                return self.edit_filters(id,q,w,cx);
            }
            anyhow::ensure!(
                q.flat_editor_supported(),
                "This list needs the Advanced Rules editor. Its rules are unchanged."
            );
            self.smart.editor = Some(Editor {
                id,
                name: input(n, "List name", w, cx),
                any: q.any,
                show_all: q
                    .rules
                    .iter()
                    .any(|r| !FIELDS[..18].contains(&r.field.as_str())),
                rows: q
                    .rules
                    .into_iter()
                    .map(|r| {
                        let e = input(&r.value, "Value", w, cx);
                        (r, e)
                    })
                    .collect(),
                menu: String::new(),
            });
            return Ok(());
        }
        let Some(ed) = &mut self.smart.editor else {
            return Ok(());
        };
        let menu = std::mem::take(&mut ed.menu);
        match k {
            "sl-cancel" => self.smart.editor = None,
            "sl-save" => {
                let id = self
                    .db
                    .save_rules(ed.id, &ed.name.read(cx).value(), &ed.query(cx))?;
                self.smart.editor = None;
                self.smart.clear();
                self.selected = None;
                self.detail = false;
                self.drawer.editing=None;
                self.clear_drawer(w,cx);
                self.drawer.open=false;
                self.scope = format!("list:{id}");
                self.tab = 0;
                self.search.update(cx, |e, cx| e.set_value("", w, cx));
                self.reload()?;
                self.status = "Smart List saved".into();
            }
            "sl-all" | "sl-any" => ed.any = k == "sl-any",
            "sl-add" => {
                anyhow::ensure!(ed.rows.len() < 32, "Up to 32 rules");
                ed.rows
                    .push((Rule::new("Publisher", ""), input("", "Value", w, cx)))
            }
            _ => {
                let mut parts = k.split(':');
                let action = parts.next().unwrap();
                let i = parts.next().unwrap().parse::<usize>()?;
                if action == "sl-remove" {
                    if ed.rows.len() > 1 {
                        ed.rows.remove(i);
                    }
                    return Ok(());
                }
                let Some(value) = parts.next() else {
                    if menu != k {
                        ed.menu = k.into()
                    }
                    return Ok(());
                };
                let (r, e) = &mut ed.rows[i];
                match action {
                    "sl-field" => {
                        *r = Rule::new(value, choices(value).first().copied().unwrap_or(""));
                        e.update(cx, |v, cx| v.set_value(r.value.clone(), w, cx));
                    }
                    "sl-op" => r.op = value.into(),
                    _ => {
                        r.value = value.into();
                        e.update(cx, |v, cx| v.set_value(value.to_owned(), w, cx));
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn list_editor(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let ed = self.smart.editor.as_ref().unwrap();
        let q = ed.query(cx);
        let valid = q.valid();
        let preview: Vec<_> = self.books.iter().filter(|b| valid && q.test(b)).collect();
        let mut panel = col()
            .gap_3()
            .w_full()
            .flex_shrink_0()
            .child(
                row()
                    .flex_wrap()
                    .child(title(
                        if ed.id.is_some() {
                            "Edit Smart List"
                        } else {
                            "New Smart List"
                        },
                        24.,
                        p.ink,
                    ))
                    .child(div().flex_1())
                    .child(self.button("sl-cancel", "sl-cancel", "Cancel", None, false, cx))
                    .child(self.button("sl-save", "sl-save", "Save Smart List", None, true, cx)),
            )
            .child(
                row()
                    .child(title("List Name", 14., p.ink))
                    .child(div().flex_1().child(Input::new(&ed.name).id("sl-name"))),
            );
        let mut rules = col()
            .gap_3()
            .p_4()
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.line))
            .rounded_lg()
            .child(
                row()
                    .flex_wrap()
                    .child(title("Match", 15., p.ink))
                    .child(self.button("sl-all", "sl-all", "All Rules", None, !ed.any, cx))
                    .child(self.button("sl-any", "sl-any", "Any Rule", None, ed.any, cx))
                    .child(div().flex_1())
                    .child(
                        gpui_kit::component::checkbox::Checkbox::new("sl-show")
                            .checked(ed.show_all)
                            .on_change(cx.listener(|s, on: &bool, _, cx| {
                                if let Some(ed) = &mut s.smart.editor {
                                    ed.show_all = *on;
                                }
                                cx.notify()
                            })),
                    )
                    .child(label("Show All Fields", 14., p.ink)),
            );
        for (i, (r, e)) in ed.rows.iter().enumerate() {
            let mut line = row().flex_wrap().items_start();
            let mut options = row().flex_wrap();
            let fields = if ed.show_all { FIELDS } else { &FIELDS[..18] };
            for (action, heading, caption, values) in [
                ("sl-field", "Field", &r.field, fields),
                ("sl-op", "Condition", &r.op, operators(&r.field)),
                ("sl-value", "Value", &r.value, choices(&r.field)),
            ] {
                let id = format!("{action}:{i}");
                let mut slot = col().gap_1().child(label(heading, 12., p.muted));
                if action == "sl-value" {
                    slot = slot.flex_1().min_w(px(175.));
                    if r.op.ends_with("Empty") {
                        line =
                            line.child(slot.child(label("No value needed", 14., p.muted).mt_1()));
                        continue;
                    }
                    if values.is_empty() {
                        slot = slot.child(Input::new(e).id(SharedString::from(id)));
                        if matches!(r.op.as_str(), "Is" | "Is Not")
                            && e.read(cx).value().trim().is_empty()
                        {
                            slot = slot.child(label(
                                if r.op == "Is" {
                                    "Matches empty values"
                                } else {
                                    "Matches filled values"
                                },
                                12.,
                                p.accent,
                            ))
                        }
                        line = line.child(slot);
                        continue;
                    }
                } else {
                    slot = slot.w(px(184.));
                }
                if values.len() == 1 {
                    line = line.child(slot.child(label(caption.clone(), 14., p.ink)));
                    continue;
                }
                let format = action == "sl-value" && r.field == "Format";
                let btn = self.button(
                    &id,
                    &id,
                    if format {
                        "Formats".to_owned()
                    } else {
                        caption.clone()
                    },
                    Some(IconName::ChevronDown),
                    ed.menu == id,
                    cx,
                );
                if format {
                    slot = slot.child(
                        row()
                            .flex_wrap()
                            .child(div().flex_1().min_w(px(80.)).child(
                                Input::new(e).id(SharedString::from(format!("sl-format:{i}"))),
                            ))
                            .child(btn),
                    );
                } else {
                    slot = slot.child(btn);
                }
                line = line.child(slot);
                if ed.menu == id {
                    for &v in values {
                        let k = format!("{id}:{v}");
                        options = options.child(self.button(&k, &k, v, None, caption == v, cx))
                    }
                }
            }
            if ed.rows.len() > 1 {
                let k = format!("sl-remove:{i}");
                line = line.child(
                    col()
                        .gap_1()
                        .child(label(" ", 12., p.muted))
                        .child(self.button(&k, &k, "Remove", None, false, cx)),
                );
            }
            rules = rules.child(line);
            if ed.menu.ends_with(&format!(":{i}")) {
                rules = rules.child(options.p_2().bg(rgb(p.bg)).rounded_md().on_mouse_down_out(
                    cx.listener(|s, _, _, cx| {
                        if let Some(ed) = &mut s.smart.editor {
                            ed.menu.clear();
                            cx.notify();
                        }
                    }),
                ));
            }
        }
        rules = rules.child(
            row()
                .child(self.button(
                    "sl-add",
                    "sl-add",
                    "Add Rule",
                    Some(IconName::Plus),
                    false,
                    cx,
                ))
                .child(label(
                    if ed.any {
                        "One matching rule is enough."
                    } else {
                        "Every rule must match."
                    },
                    13.,
                    p.muted,
                )),
        );
        panel = panel
            .child(rules)
            .child(row().child(title("Preview", 17., p.ink)).child(label(
                if valid {
                    format!(
                        "{} of {} issues · showing up to 6",
                        preview.len(),
                        self.books.len()
                    )
                } else {
                    "Enter a value for each comparison".into()
                },
                14.,
                p.accent,
            )));
        for b in preview.iter().take(6) {
            panel = panel.child(
                row()
                    .child(label(name(b), 14., p.ink).flex_1().truncate())
                    .child(label(text(b, "format").to_owned(), 13., p.muted)),
            )
        }
        panel
    }
}

#[core::prelude::v1::test]
fn grouped_membership_tracks_reading_transitions() {
    let mut lists = Lists::default();
    let rule = Rule {
        field: "Reading".into(),
        op: "Has value".into(),
        value: "In progress".into(),
    };
    let child = Query {
        rules: vec![rule],
        ..Query::default()
    };
    lists.queries.insert(
        "sample".into(),
        Query {
            groups: vec![child],
            ..Query::default()
        },
    );
    let mut counts = HashMap::new();
    let mut books = [serde_json::json!({"progress":0,"read":false})];
    lists.refresh_members(&books, &mut counts);
    for (page, done, expected) in [(1, false, 1), (2, false, 1), (3, true, 0)] {
        books[0] = serde_json::json!({"progress":page,"read":done});
        lists.refresh_reading_at(&books, 0, &mut counts);
        assert_eq!(counts["sample"], expected);
        assert_eq!(lists.members["sample"][0], expected == 1);
    }
}
