//! Finds a site's own way of leaving out 18+ titles among the filters it offers.
//!
//! Every site has different filters, so this only accepts ones whose meaning is beyond doubt. For all others, Shoka looks at the
//! tags of each title instead.

use super::{list, text};
use crate::adult::is_adult_tag;
use crate::sources::BrowseKind;
use serde_json::{json, Value};

pub const QUERY: &str = "query ($id: LongString!) { source(id: $id) { filters { __typename ... on HeaderFilter { name } ... on SelectFilter { name values }
    ... on SortFilter { name values } ... on TriStateFilter { name } ... on GroupFilter { name filters { __typename ... on CheckBoxFilter { name } ... on TriStateFilter { name } } } } } }";

pub struct OwnFilter {
    changes: Vec<Value>,
    popular: Option<Value>,
    latest: Option<Value>,
    /// Some sites forget about filters as soon as there is something to search for.
    not_with_text: bool,
}

impl OwnFilter {
    pub fn find(filters: &Value) -> Option<OwnFilter> {
        let mut found = OwnFilter { changes: vec![], popular: None, latest: None, not_with_text: false };
        let mut sure = false;
        for (position, filter) in list(filters).enumerate() {
            let name = text(&filter["name"]);
            let values: Vec<String> = list(&filter["values"]).map(|v| text(v).to_lowercase()).collect();
            match filter["__typename"].as_str().unwrap_or_default() {
                "HeaderFilter" => found.not_with_text |= name.to_lowercase().contains("ignor"),
                "SelectFilter" if asks_for_adult(&name) => {
                    let no: Vec<usize> = (0..values.len()).filter(|i| says_no(&values[*i])).collect();
                    if let [no] = no[..] {
                        found.changes.push(json!({ "position": position, "selectState": no }));
                        sure = true;
                    }
                }
                "SelectFilter" if ["sort", "sort by", "order", "order by"].contains(&name.to_lowercase().as_str()) => {
                    let change = |i| json!({ "position": position, "selectState": i });
                    found.popular = found.popular.or(pick(&values, POPULAR).map(change));
                    found.latest = found.latest.or(pick(&values, LATEST).map(change));
                }
                "SortFilter" => {
                    let change = |i| json!({ "position": position, "sortState": { "index": i, "ascending": false } });
                    found.popular = found.popular.or(pick(&values, POPULAR).map(change));
                    found.latest = found.latest.or(pick(&values, LATEST).map(change));
                }
                "TriStateFilter" if is_adult_tag(&name) => found.changes.push(json!({ "position": position, "triState": "EXCLUDE" })),
                "GroupFilter" => {
                    let options: Vec<(String, bool)> = list(&filter["filters"]).map(|o| (text(&o["name"]), o["__typename"] == "TriStateFilter")).collect();
                    // Ratings, such as safe, suggestive and erotica, cover every title of a site. A list of genres doesn't.
                    let ratings = options.iter().any(|(name, _)| name.eq_ignore_ascii_case("safe")) && options.iter().any(|(name, _)| is_adult_tag(name));
                    for (i, (name, tri_state)) in options.iter().enumerate() {
                        let mut change = json!({ "position": i });
                        match (is_adult_tag(name), tri_state) {
                            (true, true) => change["triState"] = "EXCLUDE".into(),
                            (adult, false) if ratings => change["checkBoxState"] = (!adult).into(),
                            _ => continue,
                        }
                        found.changes.push(json!({ "position": position, "groupChange": change }));
                    }
                    sure |= ratings;
                }
                _ => {}
            }
        }
        sure.then_some(found)
    }

    /// The question for the engine that gives one page without 18+ titles. `None` if this kind can't be asked that way.
    pub fn input(&self, source: &str, kind: BrowseKind, search: &str, page: u32) -> Option<Value> {
        let search = if kind == BrowseKind::Search { search.trim() } else { "" };
        if self.not_with_text && !search.is_empty() {
            return None;
        }
        let order = match kind {
            BrowseKind::Popular => &self.popular,
            BrowseKind::Latest => &self.latest,
            BrowseKind::Search => &None,
        };
        let filters: Vec<&Value> = self.changes.iter().chain(order).collect();
        Some(json!({ "source": source, "type": "SEARCH", "query": search, "page": page, "filters": filters }))
    }
}

const POPULAR: &[&str] = &["popular", "follow", "most view", "views", "subscribe", "bookmark"];
const LATEST: &[&str] =
    &["latest update", "chapter upload", "latest upload", "latest chapter", "latest release", "last update", "recently update", "latest", "updated"];

/// The first value that fits, going by the words that fit best.
fn pick(values: &[String], words: &[&str]) -> Option<usize> {
    words.iter().find_map(|w| values.iter().position(|v| v.contains(w)))
}

/// "Adult content" or "Show NSFW", but not "Hide NSFW", where "no" would mean the opposite.
fn asks_for_adult(name: &str) -> bool {
    let name = name.to_lowercase();
    let about = name.trim_start_matches("show ").trim_start_matches("include ").trim_end_matches('?').trim();
    is_adult_tag(about)
        && !["hide", "exclud", "without", "remove", "block", "no ", "non", "filter", "ocultar", "excluir", "genre", "tag"].iter().any(|w| about.contains(w))
}

fn says_no(value: &str) -> bool {
    ["false", "no", "hide", "exclude", "off", "safe", "sfw", "non-adult", "not adult"].contains(&value.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(name: &str, values: &[&str]) -> Value {
        json!({ "__typename": "SelectFilter", "name": name, "values": values })
    }
    fn group(name: &str, kind: &str, options: &[&str]) -> Value {
        json!({ "__typename": "GroupFilter", "name": name, "filters": options.iter().map(|o| json!({ "__typename": kind, "name": o })).collect::<Vec<_>>() })
    }
    fn asked(filters: &Value, kind: BrowseKind, search: &str) -> Option<Value> {
        Some(OwnFilter::find(filters)?.input("7", kind, search, 2)?["filters"].take())
    }

    #[test]
    fn uses_a_switch_and_leaves_out_tags() {
        let filters = json!([
            select("Sort", &["Best Match", "Alphabet", "Popularity", "Subscribers", "Recently Added", "Latest Updates"]),
            select("Official Translation", &["Any", "True", "False"]),
            select("Adult Content", &["Any", "True", "False"]),
            { "__typename": "TextFilter" },
            group("Tags", "TriStateFilter", &["Action", "Adult", "Mature", "Smut"]),
        ]);
        let clean = [
            json!({ "position": 2, "selectState": 2 }),
            json!({ "position": 4, "groupChange": { "position": 1, "triState": "EXCLUDE" } }),
            json!({ "position": 4, "groupChange": { "position": 3, "triState": "EXCLUDE" } }),
        ];
        let with = |order: usize| Some(json!([clean[0], clean[1], clean[2], { "position": 0, "selectState": order }]));
        assert_eq!(asked(&filters, BrowseKind::Popular, ""), with(2));
        assert_eq!(asked(&filters, BrowseKind::Latest, ""), with(5));
        assert_eq!(asked(&filters, BrowseKind::Search, "love"), Some(json!(clean)));
        let input = OwnFilter::find(&filters).unwrap().input("7", BrowseKind::Popular, "left over", 2).unwrap();
        assert_eq!((&input["type"], &input["query"], &input["page"]), (&json!("SEARCH"), &json!(""), &json!(2)));
    }

    #[test]
    fn uses_ratings() {
        let filters = json!([
            group("Content rating", "CheckBoxFilter", &["Safe", "Suggestive", "Erotica", "Pornographic"]),
            { "__typename": "SortFilter", "name": "Sort", "values": ["Alphabetic", "Chapter uploaded at", "Number of follows", "Content info updated at"] },
        ]);
        let rating = |i: usize, on: bool| json!({ "position": 0, "groupChange": { "position": i, "checkBoxState": on } });
        let sort = |i: usize| json!({ "position": 1, "sortState": { "index": i, "ascending": false } });
        let ratings = [rating(0, true), rating(1, true), rating(2, false), rating(3, false)];
        assert_eq!(asked(&filters, BrowseKind::Search, "x"), Some(json!(ratings)));
        assert_eq!(asked(&filters, BrowseKind::Popular, "").unwrap()[4], sort(2));
        assert_eq!(asked(&filters, BrowseKind::Latest, "").unwrap()[4], sort(1));
    }

    #[test]
    fn does_not_guess() {
        for filters in [
            json!([]),
            json!(null),
            // Leaving out a few genres says nothing about titles that lack them, and many sites can't even do that.
            json!([group("Genres", "TriStateFilter", &["Action", "Adult", "Smut"])]),
            json!([group("Genres", "CheckBoxFilter", &["Action", "Adult", "Smut"])]),
            // "No" would show them.
            json!([select("Hide NSFW", &["Yes", "No"])]),
            json!([select("NSFW", &["Everything", "Only NSFW"])]),
            json!([select("Adult genre", &["No", "Hentai"])]),
            json!([select("Status", &["Any", "False"])]),
        ] {
            assert!(OwnFilter::find(&filters).is_none(), "{filters}");
        }
    }

    #[test]
    fn some_sites_forget_filters_while_searching() {
        let filters = json!([{ "__typename": "HeaderFilter", "name": "NOTE: Ignored if using text search!" }, select("Adult", &["All", "Yes", "No"])]);
        assert!(asked(&filters, BrowseKind::Search, "love").is_none());
        assert!(asked(&filters, BrowseKind::Search, " ").is_some());
        assert!(asked(&filters, BrowseKind::Popular, "").is_some());
    }
}
