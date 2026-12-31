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

// An exact provider run wins. Keep unlinked runs separate from known volumes.
pub(super) fn update(books: &mut [Value]) {
    let mut runs = std::collections::HashMap::new();
    for (i, b) in books.iter_mut().enumerate() {
        b["on_deck"] = false.into();
        let Ok(n) = issue(b).trim().parse::<f64>() else {
            continue;
        };
        if !n.is_finite() {
            continue;
        }
        let key = if let Some(id) = b["comicvine"]["volume"].as_i64() {
            format!("cv/{id}")
        } else {
            let series = text(b, "series").trim();
            if series.is_empty() {
                continue;
            }
            format!("{series}|{}|{}", text(b, "pub"), b["vol"]).to_lowercase()
        };
        runs.entry(key).or_insert_with(Vec::new).push((n, i));
    }
    for run in runs.values_mut() {
        if run.iter().any(|&(_, i)| partial(&books[i])) {
            continue;
        }
        run.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(&(last, _)) = run.iter().rev().find(|&&(_, i)| books[i]["read"] == true)
            && let Some(&(_, next)) = run.iter().find(|&&(n, _)| n > last)
        {
            books[next]["on_deck"] = true.into();
        }
    }
}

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
        let Some(book) = self
            .books
            .iter_mut()
            .find(|x| x["id"] == b.id && text(x, "stamp") == b.stamp)
        else {
            return;
        };
        let was_partial = partial(book);
        let was_read = book["read"] == true;
        book["progress"] = b.place.page.into();
        book["read"] = done.into();
        // Most page turns only move the indicator. Rebuild shelves only at transitions.
        if was_partial == partial(book) && done == was_read {
            return;
        }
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
        if done != was_read {
            for (id, query) in &self.smart.queries {
                self.counts.insert(
                    id.clone(),
                    self.books.iter().filter(|x| query.test(x)).count(),
                );
            }
        }
    }
}
