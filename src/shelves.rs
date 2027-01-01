use super::*;

pub(super) fn partial(b: &Value) -> bool {
    b["read"] == false && b["progress"].as_u64().unwrap_or(0) > 0
}
pub(super) fn position(b: &Value) -> String {
    format!(
        "{} / {}",
        b["progress"].as_u64().unwrap_or(0).saturating_add(1),
        text(b, "pages")
    )
}

pub(super) use reforged::smart::update_on_deck as update;

#[cfg(test)]
#[core::prelude::v1::test]
fn next_per_volume() {
    use serde_json::json;
    let mut books: Vec<_> = [("10", 1), ("2", 1), ("1", 1), ("3", 2), ("1", 2)]
        .into_iter()
        .map(|(n, v)| json!({"series":"Fort Psycho","issue":n,"vol":v,"read":n=="1"}))
        .collect();
    update(&mut books);
    assert_eq!(books[1]["on_deck"], true);
    assert_eq!(books[3]["on_deck"], true);
    assert_eq!(books[0]["on_deck"], false);
    books[1]["progress"] = 2.into();
    update(&mut books);
    assert!(partial(&books[1]));
    assert_eq!(books[1]["on_deck"], false);
    books[1]["read"] = true.into();
    update(&mut books);
    assert_eq!(books[0]["on_deck"], true);
}

impl Library {
    pub(super) fn sync_progress(&mut self, b: &reader::Book, done: bool) {
        let Some(index) = self
            .books
            .iter()
            .position(|x| x["id"] == b.id && text(x, "stamp") == b.stamp)
        else {
            return;
        };
        let book = &mut self.books[index];
        let percent = reforged::smart::read_percentage(book);
        let was_partial = partial(book);
        let was_read = book["read"] == true;
        book["progress"] = b.place.page.into();
        book["read"] = done.into();
        self.drawer.tags.apply(book);
        // Most page turns only move the indicator. Rebuild shelves only at transitions.
        if was_partial == partial(book) && done == was_read {
            if percent != reforged::smart::read_percentage(book) {
                self.drawer.progress_changed();
                self.smart
                    .refresh_reading_at(&self.books, index, &mut self.counts);
            }
            return;
        }
        self.drawer.invalidate();
        self.collection.invalidate_dashboard();
        update(&mut self.books);
        for scope in ["On Deck", "Keep Reading", "Unread"] {
            self.counts.insert(
                scope.to_owned(),
                self.books
                    .iter()
                    .filter(|x| Library::matches_scope(scope, x))
                    .count(),
            );
        }
        if self.smart.queries.values().any(|q| q.depends_on_deck()) {
            self.smart.refresh_members(&self.books, &mut self.counts);
            return;
        }
        self.smart
            .refresh_reading_at(&self.books, index, &mut self.counts);
    }
}
