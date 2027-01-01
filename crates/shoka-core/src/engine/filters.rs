//! Makes sense of the filters a site offers: which ones leave out 18+ titles, which ones are its genres, and how to order the result.
//!
//! Every site has different filters, so this only accepts ones whose meaning is beyond doubt. Where nothing surely leaves out 18+
//! titles, Shoka looks at the tags of each title instead.

use super::{list, text};
use crate::adult::{is_adult_tag, plain};
use crate::error::{Error, Result};
use crate::sources::{BrowseKind, GenreGroup, Genres};
use serde_json::{json, Value};

/// `default` has a different type for each kind of filter, so each needs a name of its own.
pub const QUERY: &str = "query ($id: LongString!) { source(id: $id) { filters { __typename ... on HeaderFilter { name }
    ... on SelectFilter { name values chosen: default } ... on SortFilter { name values } ... on TriStateFilter { name }
    ... on GroupFilter { name filters { __typename ... on CheckBoxFilter { name ticked: default } ... on TriStateFilter { name } } } } } }";

#[derive(Default)]
pub struct Filters {
    /// Leaves out 18+ titles, if the site surely can.
    clean: Option<Vec<Value>>,
    genres: Vec<Group>,
    popular: Option<Value>,
    latest: Option<Value>,
    /// Some sites forget about filters as soon as there is something to search for.
    not_with_text: bool,
}

struct Group {
    name: String,
    /// The name of each genre, and what to change to get only that one.
    genres: Vec<(String, Vec<Value>)>,
}

/// What to ask a site for, when a plain list won't do.
#[derive(Debug, PartialEq)]
pub struct Ask {
    pub search: String,
    pub changes: Vec<Value>,
    /// Whether the site leaves out 18+ titles by itself this way.
    pub clean: bool,
}

impl Filters {
    pub fn read(filters: &Value) -> Filters {
        let mut found = Filters::default();
        let mut clean = vec![];
        let mut sure = false;
        for (position, filter) in list(filters).enumerate() {
            let name = text(&filter["name"]);
            let values: Vec<String> = list(&filter["values"]).map(|v| text(v).to_lowercase()).collect();
            match filter["__typename"].as_str().unwrap_or_default() {
                "HeaderFilter" => found.not_with_text |= name.to_lowercase().contains("ignor"),
                "SelectFilter" if asks_for_adult(&name) => {
                    let no: Vec<usize> = (0..values.len()).filter(|i| says_no(&values[*i])).collect();
                    if let [no] = no[..] {
                        clean.push(json!({ "position": position, "selectState": no }));
                        sure = true;
                    }
                }
                "SelectFilter" if ["sort", "sort by", "order", "order by"].contains(&name.to_lowercase().as_str()) => {
                    let change = |i| json!({ "position": position, "selectState": i });
                    found.popular = found.popular.or(pick(&values, POPULAR).map(change));
                    found.latest = found.latest.or(pick(&values, LATEST).map(change));
                }
                "SelectFilter" => {
                    // What is chosen to begin with stands for all of them.
                    let all = filter["chosen"].as_u64().unwrap_or(0) as usize;
                    let genres = list(&filter["values"]).map(label).enumerate().filter(|(i, _)| *i != all);
                    found.add_genres(name, genres.map(|(i, genre)| (genre, vec![json!({ "position": position, "selectState": i })])).collect());
                }
                "SortFilter" => {
                    let change = |i| json!({ "position": position, "sortState": { "index": i, "ascending": false } });
                    found.popular = found.popular.or(pick(&values, POPULAR).map(change));
                    found.latest = found.latest.or(pick(&values, LATEST).map(change));
                }
                "TriStateFilter" if is_adult_tag(&name) => clean.push(json!({ "position": position, "triState": "EXCLUDE" })),
                "GroupFilter" => {
                    let options: Vec<(usize, String, &Value)> = list(&filter["filters"]).enumerate().map(|(i, o)| (i, label(&o["name"]), o)).collect();
                    let change = |i: usize, key: &str, to: Value| json!({ "position": position, "groupChange": { "position": i, key: to } });
                    // Ratings, such as safe, suggestive and erotica, cover every title of a site. A list of genres doesn't.
                    let ratings = options.iter().any(|(_, name, _)| name.eq_ignore_ascii_case("safe")) && options.iter().any(|(_, name, _)| is_adult_tag(name));
                    sure |= ratings;
                    let ticked: Vec<usize> = options.iter().filter(|(.., o)| o["ticked"] == true).map(|(i, ..)| *i).collect();
                    let mut genres = vec![];
                    for (i, name, option) in options {
                        match (option["__typename"].as_str().unwrap_or_default(), is_adult_tag(&name)) {
                            ("TriStateFilter", adult) => {
                                if adult {
                                    clean.push(change(i, "triState", "EXCLUDE".into()));
                                }
                                genres.push((name, vec![change(i, "triState", "INCLUDE".into())]));
                            }
                            ("CheckBoxFilter", adult) => {
                                if ratings {
                                    clean.push(change(i, "checkBoxState", (!adult).into()));
                                }
                                let others = ticked.iter().filter(|t| **t != i).map(|t| change(*t, "checkBoxState", false.into()));
                                genres.push((name, others.chain([change(i, "checkBoxState", true.into())]).collect()));
                            }
                            _ => {}
                        }
                    }
                    if !ratings {
                        found.add_genres(name, genres);
                    }
                }
                _ => {}
            }
        }
        found.clean = sure.then_some(clean);
        found
    }

    fn add_genres(&mut self, name: String, mut genres: Vec<(String, Vec<Value>)>) {
        if !lists_genres(&name, &genres.iter().map(|g| g.0.as_str()).collect::<Vec<_>>()) {
            return;
        }
        genres.retain(|(genre, _)| !key(genre).is_empty() && !ANY.contains(&key(genre).as_str()));
        // The same one may come twice, even in two groups.
        let mut seen: Vec<String> = self.genres.iter().flat_map(|g| &g.genres).map(|g| key(&g.0)).collect();
        genres.retain(|(genre, _)| {
            let new = !seen.contains(&key(genre));
            seen.push(key(genre));
            new
        });
        if !genres.is_empty() {
            self.genres.push(Group { name, genres });
        }
    }

    pub fn genres(&self) -> Genres {
        let groups = self.genres.iter().map(|g| GenreGroup { name: g.name.clone(), genres: g.genres.iter().map(|g| g.0.clone()).collect() });
        Genres { groups: groups.collect(), latest: self.latest.is_some(), search: !self.not_with_text }
    }

    /// How to get one page of a genre, or of everything that isn't 18+. `None` if a plain list is as good.
    pub fn ask(&self, kind: BrowseKind, search: &str, genre: Option<&str>, clean: bool) -> Result<Option<Ask>> {
        let search = if kind == BrowseKind::Search { search.trim() } else { "" };
        let usable = search.is_empty() || !self.not_with_text;
        let clean = self.clean.as_ref().filter(|_| clean && usable);
        let genre = match genre {
            Some(name) => Some(&self.genres.iter().flat_map(|g| &g.genres).find(|g| usable && key(&g.0) == key(name)).ok_or(Error::NoGenre)?.1),
            None => None,
        };
        if genre.is_none() && clean.is_none() {
            return Ok(None);
        }
        let order = match kind {
            BrowseKind::Popular => &self.popular,
            BrowseKind::Latest => &self.latest,
            BrowseKind::Search => &None,
        };
        // Later changes win, so leaving out 18+ titles comes after the genre.
        let changes = genre.into_iter().flatten().chain(clean.into_iter().flatten()).chain(order).cloned().collect();
        Ok(Some(Ask { search: search.into(), changes, clean: clean.is_some() }))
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

/// Genres most sites have. A few of them together give away what a list is for, whatever it's called.
#[rustfmt::skip]
const USUAL: &[&str] = &[
    "action", "adventure", "comedy", "drama", "ecchi", "fantasy", "harem", "historical", "horror", "isekai", "josei", "martialarts", "mecha", "mystery",
    "psychological", "romance", "schoollife", "scifi", "seinen", "shoujo", "shounen", "sliceoflife", "sports", "supernatural", "thriller", "tragedy",
];

/// What lists of genres are called, as [`key`] writes it.
#[rustfmt::skip]
const GENRE_LISTS: &[&str] = &[
    "genre", "genres", "genrelist", "genrefilter", "genresfilter", "tag", "tags", "theme", "themes",
    "genero", "generos", "generi", "genere", "etiquetas", "temas", "жанр", "жанры", "жанри", "теги", "gatunek", "gatunki", "tur", "turler", "theloai",
    "التصنيف", "التصنيفات", "تصنيف", "تصنيفات", "ジャンル", "タグ", "장르", "태그", "题材", "題材", "标签", "標籤",
];

/// These can just as well be manga, manhwa and manhua, but there are only a few of those.
#[rustfmt::skip]
const CATEGORY_LISTS: &[&str] = &[
    "category", "categories", "categoria", "categorias", "categorie", "kategori", "kategorie", "kategorien", "kategoriler", "分类", "分類", "类型", "類型", "หมวดหมู่",
];

/// Not genres, but ways of saying that it doesn't matter.
const ANY: &[&str] = &["all", "any", "none", "select", "todos", "todas", "tous", "toutes", "все", "الكل", "全部", "tatca", "semua", "tumu", "wszystkie"];

fn lists_genres(name: &str, options: &[&str]) -> bool {
    let low = plain(name);
    if ["exclu", "without", "ignore", "hide", "block"].iter().any(|w| low.contains(w)) {
        return false;
    }
    let name = key(name);
    options.iter().filter(|o| USUAL.contains(&key(o).as_str())).count() >= 3
        || (options.len() > 1 && GENRE_LISTS.contains(&name.as_str()))
        || (options.len() >= 8 && CATEGORY_LISTS.contains(&name.as_str()))
}

/// Sites don't agree on "Sci-Fi", "Sci fi" and "SciFi", or on "Boys' Love" and "Boy's Love".
fn key(genre: &str) -> String {
    plain(genre).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The name of an option without the number of titles some sites put behind it, as in "Action (41)".
fn label(option: &Value) -> String {
    let name = text(option);
    let counted = name.strip_suffix(')').and_then(|n| n.rsplit_once('(')).filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == ','));
    counted.map_or(name.as_str(), |(name, _)| name).trim().to_string()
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
        Filters::read(filters).ask(kind, search, None, true).unwrap().map(|a| a.changes.into())
    }
    fn genre(filters: &Value, kind: BrowseKind, search: &str, genre: &str) -> Option<Value> {
        Filters::read(filters).ask(kind, search, Some(genre), false).ok().map(|a| a.unwrap().changes.into())
    }
    fn names(filters: &Value) -> Vec<(String, Vec<String>)> {
        Filters::read(filters).genres().groups.into_iter().map(|g| (g.name, g.genres)).collect()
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
        let ask = |search: &str, clean| Filters::read(&filters).ask(BrowseKind::Popular, search, None, clean).unwrap();
        assert_eq!(ask("left over", true).unwrap().search, "");
        assert_eq!(ask("", false), None);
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
            assert!(asked(&filters, BrowseKind::Popular, "").is_none(), "{filters}");
        }
    }

    #[test]
    fn some_sites_forget_filters_while_searching() {
        let filters = json!([{ "__typename": "HeaderFilter", "name": "NOTE: Ignored if using text search!" }, select("Adult", &["All", "Yes", "No"])]);
        assert!(asked(&filters, BrowseKind::Search, "love").is_none());
        assert!(asked(&filters, BrowseKind::Search, " ").is_some());
        assert!(asked(&filters, BrowseKind::Popular, "").is_some());
    }
    #[test]
    fn asks_for_one_genre() {
        let filters = json!([
            { "__typename": "SelectFilter", "name": "Sort By", "values": ["Default", "Latest Update", "Popular"], "chosen": 0 },
            group("Genre", "TriStateFilter", &["Action (41)", "Sci-Fi", "Adult"]),
            group("Publication demographic", "CheckBoxFilter", &["None", "Shounen", "Seinen", "Josei"]),
            group("Tags", "CheckBoxFilter", &["Sci fi", "Time Travel (1,204)"]),
        ]);
        let expected =
            [("Genre", vec!["Action", "Sci-Fi", "Adult"]), ("Publication demographic", vec!["Shounen", "Seinen", "Josei"]), ("Tags", vec!["Time Travel"])];
        assert_eq!(names(&filters), expected.map(|(name, genres)| (name.to_string(), genres.into_iter().map(String::from).collect::<Vec<_>>())));
        let include = json!({ "position": 1, "groupChange": { "position": 1, "triState": "INCLUDE" } });
        assert_eq!(genre(&filters, BrowseKind::Popular, "", "scifi"), Some(json!([include, { "position": 0, "selectState": 2 }])));
        assert_eq!(genre(&filters, BrowseKind::Latest, "", "Sci-Fi"), Some(json!([include, { "position": 0, "selectState": 1 }])));
        assert_eq!(genre(&filters, BrowseKind::Search, "robots", "Sci-Fi"), Some(json!([include])));
        let tick = json!([{ "position": 3, "groupChange": { "position": 1, "checkBoxState": true } }]);
        assert_eq!(genre(&filters, BrowseKind::Search, "", "time travel"), Some(tick));
        assert_eq!(genre(&filters, BrowseKind::Popular, "", "Cooking"), None);
    }

    #[test]
    fn a_genre_can_go_with_leaving_out_adult_titles() {
        let filters = json!([select("Adult Content", &["Any", "True", "False"]), group("Tags", "TriStateFilter", &["Action", "Smut"])]);
        let ask = Filters::read(&filters).ask(BrowseKind::Popular, "", Some("Action"), true).unwrap().unwrap();
        let change = |i: usize, to: &str| json!({ "position": 1, "groupChange": { "position": i, "triState": to } });
        assert_eq!(ask.changes, [change(0, "INCLUDE"), json!({ "position": 0, "selectState": 2 }), change(1, "EXCLUDE")]);
        assert!(ask.clean);
    }

    #[test]
    fn finds_genres_by_any_name() {
        let first = |filter: Value| names(&json!([filter])).first().map(|(_, genres)| genres.join(" "));
        assert_eq!(first(select("Category", &["ALL", "Action", "Comedy", "Romance"])).unwrap(), "Action Comedy Romance");
        assert_eq!(first(select("التصنيف", &["الكل", "أكشن", "كوميديا"])).unwrap(), "أكشن كوميديا");
        assert_eq!(first(group("Thể loại", "CheckBoxFilter", &["Hành động", "Hài hước"])).unwrap(), "Hành động Hài hước");
        for other in [
            select("Category", &["All", "Manga", "Manhwa", "Manhua"]),
            select("Genre condition", &["or", "and"]),
            select("Status", &["All", "Ongoing", "Completed"]),
            group("Exclude genres", "CheckBoxFilter", &["Action", "Comedy", "Romance"]),
            group("Content rating", "CheckBoxFilter", &["Safe", "Suggestive", "Erotica"]),
            group("Genres", "SelectFilter", &["Included", "Excluded"]),
        ] {
            assert_eq!(first(other.clone()), None, "{other}");
        }
    }

    #[test]
    fn one_genre_means_none_of_the_others() {
        let mut filters = json!([group("Genres", "CheckBoxFilter", &["Action", "Comedy", "Romance"])]);
        filters[0]["filters"][0]["ticked"] = true.into();
        let tick = |i: usize, on: bool| json!({ "position": 0, "groupChange": { "position": i, "checkBoxState": on } });
        assert_eq!(genre(&filters, BrowseKind::Popular, "", "Comedy"), Some(json!([tick(0, false), tick(1, true)])));
        assert_eq!(genre(&filters, BrowseKind::Popular, "", "Action"), Some(json!([tick(0, true)])));
    }

    #[test]
    fn says_when_a_genre_cannot_be_searched_in() {
        let filters = json!([{ "__typename": "HeaderFilter", "name": "NOTE: Ignored if using text search!" }, select("Genre", &["All", "Action", "Drama"])]);
        let genres = Filters::read(&filters).genres();
        assert!(!genres.search && !genres.latest);
        assert_eq!(genre(&filters, BrowseKind::Search, "love", "Drama"), None);
        assert!(genre(&filters, BrowseKind::Popular, "love", "Drama").is_some());
    }
}
