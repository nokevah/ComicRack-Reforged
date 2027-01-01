use super::*;
use reforged::{Category, MatchInfo, Search};

pub(super) struct Results {
    pub query: String,
    pub order: Vec<usize>,
    search: Search,
    matches: Vec<MatchInfo>,
    counts: [usize; Category::ALL.len()],
}

impl Results {
    pub fn new(query: &str, books: &[Value]) -> Self {
        let search = Search::new(query);
        let mut counts = [0; Category::ALL.len()];
        // Score independent books in parallel on large collections. Fold in library
        // order so ties and overlapping category counts stay deterministic.
        let evaluate = |book: &Value| search.explain(book);
        let scores: Vec<_> = if books.len() >= 4096 {
            use rayon::prelude::*;
            books.par_iter().with_min_len(256).map(evaluate).collect()
        } else {
            books.iter().map(evaluate).collect()
        };
        let mut matches = vec![MatchInfo::default(); books.len()];
        let mut ranked = Vec::new();
        for (i, result) in scores.into_iter().enumerate() {
            if let Some((score, info)) = result {
                matches[i] = info;
                for group in Category::ALL {
                    if info.has(group) {
                        counts[group as usize] += 1;
                    }
                }
                ranked.push((std::cmp::Reverse(score), i));
            }
        }
        ranked.sort_unstable();
        let order = ranked.into_iter().map(|(_, i)| i).collect();
        Self {
            query: query.into(),
            search,
            matches,
            counts,
            order,
        }
    }

    pub fn count(&self, group: Category) -> usize {
        self.counts[group as usize]
    }

    pub fn includes(&self, i: usize, group: Option<Category>) -> bool {
        group.is_none_or(|g| self.matches[i].has(g))
    }
}

impl Library {
    pub(super) fn match_filters(&self, results: &Results, cx: &Context<Self>) -> Div {
        let mut filters = row().flex_wrap().gap_1().mb_2().flex_shrink_0();
        for group in std::iter::once(None).chain(Category::ALL.into_iter().map(Some)) {
            let (name, count) = group.map_or(("All", results.order.len()), |g| {
                (g.label(), results.count(g))
            });
            if count == 0 {
                continue;
            }
            let active = group == self.match_group;
            let p = self.palette();
            let id = format!("match-{name}");
            filters = filters.child(
                row()
                    .id(SharedString::from(id))
                    .test_support()
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if active { p.accent } else { p.line }))
                    .bg(rgb(if active { p.tint } else { p.panel }))
                    .hover(move |d| d.bg(rgb(p.tint)).border_color(rgb(p.accent)))
                    .child(title(name, 13., if active { p.accent } else { p.ink }))
                    .child(label(
                        count.to_string(),
                        12.,
                        if active { p.accent } else { p.muted },
                    ))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if s.match_group != group {
                            s.match_group = group;
                            s.selected = None;
                            s.smart.clear();
                            s.sort_open = false;
                            cx.notify();
                        }
                    })),
            );
        }
        filters
    }

    pub(super) fn match_caption(&self, i: usize, selected: bool, tile: f32) -> Div {
        let mut caption = col().w_full().min_w_0();
        if self.scope != "Search Results" || self.tab != 0 {
            return caption;
        }
        let Some(results) = &self.search_hits else {
            return caption;
        };
        let info = results.matches[i];
        let group = self.match_group.or(info.primary);
        let label_for = |g| match g {
            Category::Series if info.exact_series => "Exact series",
            Category::Creator => "Creator",
            Category::Character => "Character",
            Category::Team => "Team",
            Category::Tag => "Tag",
            _ => g.label(),
        };
        let mut reason = group.map_or("Exclusion only", label_for).to_owned();
        if self.list_view || tile >= 154. {
            for g in Category::ALL {
                if Some(g) != group && info.has(g) {
                    reason.push_str("  ·  ");
                    reason.push_str(label_for(g));
                }
            }
        } else if info.count() > 1 {
            reason.push_str(&format!("  +{}", info.count() - 1));
        }
        let p = self.palette();
        let accent = if selected { 0xffffff } else { p.accent };
        caption = caption.child(
            title(reason, 12., accent)
                .w_full()
                .truncate()
                .line_height(px(17.)),
        );
        // Uniform rows reserve the same line even for hits without prose.
        if results.count(Category::Description) > 0
            && self.match_group.is_none_or(|g| g == Category::Description)
        {
            let mut line = div()
                .w_full()
                .h(px(18.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(rgb(if selected { 0xffffff } else { p.muted }))
                .truncate();
            if info.has(Category::Description)
                && let Some((text, range)) = results.search.excerpt(
                    &self.books[i],
                    if self.list_view {
                        22
                    } else {
                        (tile / 24.) as usize
                    },
                )
            {
                line = line.child(StyledText::new(text).with_highlights([(
                    range,
                    HighlightStyle {
                        color: Some(rgb(accent).into()),
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    },
                )]));
            }
            caption = caption.child(line);
        }
        caption
    }
}

#[cfg(test)]
mod tests {
    use super::Results;
    use reforged::Category;
    #[test]
    fn overlapping_filters_keep_unique_records_and_sorted_order() {
        let books = [
            serde_json::json!({"series":"League","characters":"Nova","summary":"Meet Nova"}),
            serde_json::json!({"series":"Nova","characters":"Nova","writer":"Nova","editor":"Nova"}),
            serde_json::json!({"series":"Other","summary":"Nova"}),
        ];
        let results = Results::new("nova", &books);
        assert_eq!(results.order, [1, 0, 2]);
        assert_eq!(results.count(Category::Creator), 1);
        assert_eq!(results.count(Category::Description), 2);
        let hits: Vec<_> = results
            .order
            .iter()
            .copied()
            .filter(|&i| results.includes(i, Some(Category::Character)))
            .collect();
        assert_eq!(hits, [1, 0]);
    }
}

#[cfg(test)]
#[core::prelude::v1::test]
fn parallel_search_preserves_ties_categories_and_exclusions() {
    let mut books = vec![serde_json::json!({"series":"Nova","writer":"Nova","issue":1}); 4100];
    books[0]["issue"] = 2.into();
    books[1] = serde_json::json!({"summary":"A nova appears."});
    let results = Results::new("nova -#2", &books);
    assert_eq!(results.order.len(), 4099);
    assert_eq!(results.order[0], 2);
    assert_eq!(results.order.last(), Some(&1));
    assert_eq!(results.count(Category::Series), 4098);
    assert_eq!(results.count(Category::Description), 1);
}
