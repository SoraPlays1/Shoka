//! Decides which AniList title a manga or book is. A wrong answer ends up on someone's list, so when in doubt there is none.

use super::client::{Kind, Media, Name};
use crate::util::without_volume;
use std::collections::HashSet;

/// Picks the search result that is certainly the same work.
pub fn best(kind: Kind, title: &str, author: &str, found: &[Media]) -> Option<Media> {
    let wanted = plain(title);
    if wanted.is_empty() {
        return None;
    }
    let is = |t: &Option<String>| t.as_deref().is_some_and(|t| plain(t) == wanted);
    let named = |m: &Media| is(&m.title.romaji) || is(&m.title.english) || is(&m.title.native);
    let mut same: Vec<(&Media, bool)> =
        found.iter().map(|m| (m, named(m))).filter(|(m, named)| *named || m.synonyms.iter().any(|s| plain(s) == wanted)).collect();
    // Main titles before alternative ones, then the best known.
    same.sort_by_key(|(m, named)| (!named, -m.popularity.unwrap_or(0)));

    let author = Author::new(author);
    if let Some((m, _)) = same.iter().find(|(m, _)| m.makers().any(|n| author.includes(n))) {
        return Some((*m).clone());
    }
    // Ordinary novels share titles with light novels all the time, so a book needs its author to match.
    // Comics from elsewhere share them with manga, but most don't say who made them.
    if kind == Kind::LightNovel || (kind == Kind::Comic && !author.is_unknown()) {
        return None;
    }
    let (first, named) = *same.first()?;
    let known = first.popularity.unwrap_or(0);
    let clear_lead = same.get(1).is_none_or(|(next, next_named)| (named && !next_named) || known >= 10 * next.popularity.unwrap_or(0).max(1));
    // Names are spelled in many ways, so a different one only counts against titles that few people know.
    let author_fits = author.is_unknown() || (named && known >= 1000);
    (clear_lead && author_fits).then(|| first.clone())
}

/// What to search for, best guess first. Each volume of a light novel is a book of its own, but AniList lists the series.
pub fn book_titles(title: &str, series: &str) -> Vec<String> {
    let title = without_volume(title);
    let unnumbered = title.trim_end_matches(|c: char| c.is_ascii_digit());
    let unnumbered = if unnumbered.ends_with(' ') { unnumbered.trim_end() } else { "" };
    let mut seen = HashSet::new();
    [without_volume(series), title.clone(), unnumbered.to_string()].into_iter().filter(|t| !t.is_empty() && seen.insert(t.clone())).collect()
}

/// A title reduced to what matters when comparing: letters and digits, in lower case.
fn plain(title: &str) -> String {
    title.replace('&', " and ").replace('×', "x").chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whoever the source or the book names as author, in any order and with any separators.
struct Author {
    words: HashSet<String>,
    joined: String,
}

impl Author {
    fn new(text: &str) -> Author {
        let unknown = ["", "unknown", "na", "various", "variousartists", "updating", "anonymous"].contains(&plain(text).as_str());
        let text = if unknown { "" } else { text };
        Author { words: words(text).collect(), joined: plain(text) }
    }

    fn is_unknown(&self) -> bool {
        self.words.is_empty()
    }

    fn includes(&self, name: &Name) -> bool {
        let latin = name.full.as_deref().is_some_and(|full| {
            let words: Vec<String> = words(full).collect();
            !words.is_empty() && (words.iter().all(|w| self.words.contains(w)) || self.words.contains(&words.concat()))
        });
        latin || name.native.as_deref().map(plain).is_some_and(|n| n.chars().count() >= 2 && self.joined.contains(&n))
    }
}

/// The words of a name, with long vowels written one way: "Eiichirou" and "Eiichiro" are the same person.
fn words(name: &str) -> impl Iterator<Item = String> + '_ {
    name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase().replace("ou", "o").replace("oo", "o").replace("uu", "u"))
}

#[cfg(test)]
mod tests {
    use super::super::client::{Person, Staff, StaffEdge, Titles};
    use super::*;

    fn media(id: i64, popularity: i64, titles: [&str; 2], synonyms: &[&str], makers: &[&str]) -> Media {
        let text = |t: &str| (!t.is_empty()).then(|| t.to_string());
        let edges = makers.iter().map(|n| StaffEdge { role: Some("Story".into()), node: Person { name: Name { full: text(n), native: None } } }).collect();
        Media {
            id,
            popularity: Some(popularity),
            title: Titles { romaji: text(titles[0]), english: text(titles[1]), ..Default::default() },
            synonyms: synonyms.iter().map(|s| s.to_string()).collect(),
            staff: Staff { edges },
            ..Default::default()
        }
    }
    fn pick(title: &str, author: &str, found: &[Media]) -> Option<i64> {
        best(Kind::Manga, title, author, found).map(|m| m.id)
    }

    #[test]
    fn main_titles_beat_alternative_ones() {
        let found = [media(1, 8799, ["Ao no Hako", ""], &["Blue Box"], &["Kouji Miura"]), media(2, 57765, ["Ao no Hako", "Blue Box"], &[], &["Kouji Miura"])];
        assert_eq!(pick("Blue Box", "", &found), Some(2));
        assert_eq!(pick("Blue box", "MIURA Koji", &found), Some(2));
    }

    #[test]
    fn punctuation_and_name_order_do_not_matter() {
        let found = [media(1, 88450, ["Sousou no Frieren", "Frieren: Beyond Journey’s End"], &[], &["Kanehito Yamada", "Tsukasa Abe"])];
        assert_eq!(pick("Frieren - Beyond Journey's End", "YAMADA Kanehito, ABE Tsukasa", &found), Some(1));
        assert_eq!(pick("Frieren", "YAMADA Kanehito", &found), None);
    }

    #[test]
    fn the_author_settles_shared_titles() {
        let found = [media(1, 110805, ["MONSTER", "Monster"], &[], &["Naoki Urasawa"]), media(2, 145, ["MONSTER", ""], &[], &["Eun-Jae Lee"])];
        assert_eq!(pick("Monster", "Lee Eun-jae", &found), Some(2));
        assert_eq!(pick("Monster", "Unknown", &found), Some(1));
        let close = [media(1, 300, ["Gift", ""], &[], &[]), media(2, 145, ["Gift", ""], &[], &[])];
        assert_eq!(pick("Gift", "", &close), None);
        assert_eq!(pick("Gift", "Someone Else", &close[..1]), None);
    }

    #[test]
    fn books_need_the_same_author() {
        let found = [media(1, 18142, ["Overlord", "Overlord"], &[], &["Kugane Maruyama"])];
        assert!(best(Kind::LightNovel, "Overlord", "Max Hastings", &found).is_none());
        assert!(best(Kind::LightNovel, "Overlord", "", &found).is_none());
        assert_eq!(best(Kind::LightNovel, "overlord", "Maruyama, Kugane", &found).map(|m| m.id), Some(1));
    }

    #[test]
    fn comics_go_by_their_author_if_they_name_one() {
        let found = [media(1, 110805, ["MONSTER", "Monster"], &[], &["Naoki Urasawa"])];
        let pick = |author| best(Kind::Comic, "Monster", author, &found).map(|m| m.id);
        assert_eq!((pick("Tom King"), pick("Naoki Urasawa"), pick("")), (None, Some(1), Some(1)));
    }

    #[test]
    fn book_titles_lose_their_volume() {
        assert_eq!(book_titles("Spice and Wolf, Vol. 2 (light novel)", ""), ["spice and wolf"]);
        assert_eq!(book_titles("The Undead King", "Overlord"), ["overlord", "the undead king"]);
        assert_eq!(book_titles("Overlord 3", ""), ["overlord 3", "overlord"]);
        assert_eq!(book_titles("1984", ""), ["1984"]);
    }
}
