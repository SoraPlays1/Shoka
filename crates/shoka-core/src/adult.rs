//! Tells whether something is 18+ from the words sites use for it. Sites differ in what they call it and in which language, and
//! when in doubt the answer is yes: a filter that lets one through is worse than one that hides a title too many.

/// Parts of words that only turn up in tags for 18+ titles. Compared without accents.
#[rustfmt::skip]
const STEMS: &[&str] = &[
    "hentai", "eroti", "eroty", "porn", "nsfw", "smut", "lolicon", "shotacon", "ahegao", "uncensored", "censura", "explicit", "nudity",
    "sexual content", "sexual violence", "sexual abuse", "borderline h",
    // Other languages
    "хентай", "эроти", "ероти", "порно", "для взрослых", "для дорослих", "yetiskin", "doroslych", "erwachsene", "nguoi lon", "khoa than", "dewasa",
    "هنتاي", "هنتاى", "للكبار", "بالغين", "إباحي", "اباحي", "成人", "色情", "情色", "限制级", "限制級", "エロ", "アダルト", "ヘンタイ", "성인", "에로", "ผู้ใหญ่",
];

/// Whole tags that 18+ sites use to describe what happens in a title.
#[rustfmt::skip]
const ACTS: &[&str] = &[
    "sex", "group sex", "sex toys", "anal", "anal sex", "oral sex", "blowjob", "handjob", "footjob", "paizuri", "nakadashi", "creampie", "gangbang",
    "threesome", "masturbation", "defloration", "impregnation", "mind break", "rape", "futanari", "big breasts", "huge breasts", "large breasts",
    "big boobs", "big ass", "big penis", "sole female", "sole male", "females only", "males only", "loli hentai", "bdsm",
];

const ADULT: &[&str] = &["adult", "adults", "adulte", "adultes", "adulto", "adultos", "adulta", "adultas", "adulti"];
/// What may stand next to "adult" without changing what it means. "Young adult" and "adult cast" are something else.
#[rustfmt::skip]
const BESIDE_ADULT: &[&str] = &[
    "content", "contents", "contenu", "contenido", "conteudo", "contenuto", "only", "for", "para", "pour", "per", "the", "and", "rating", "rated", "warning",
    "theme", "themes", "genre", "manga", "manhwa", "manhua", "webtoon", "webtoons", "comic", "comics", "mature", "yes", "true",
];

/// Whether a genre or tag says a title is 18+. "Mature" and "Ecchi" don't: sites put them on Berserk and Dandadan.
pub fn is_adult_tag(tag: &str) -> bool {
    let tag = plain(tag);
    let words: Vec<&str> = tag.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    has_age_mark(&tag)
        || STEMS.iter().any(|s| tag.contains(s))
        || ACTS.contains(&words.join(" ").as_str())
        || (words.iter().any(|w| ADULT.contains(w)) && words.iter().all(|w| ADULT.contains(w) || BESIDE_ADULT.contains(w)))
}

/// Whether a title says so itself. Titles are names, so only marks nobody would put in one by accident count.
pub fn is_adult_title(title: &str) -> bool {
    let title = plain(title);
    has_age_mark(&title) || title.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "uncensored" | "nsfw"))
}

/// Whether a site's name says that all of it is 18+. Many lists of extensions only tell "none" from "some".
pub fn is_adult_site(name: &str) -> bool {
    let name = plain(name);
    has_age_mark(&name)
        || ["hentai", "porn", "xxx", "nsfw", "doujin", "smut", "eroti", "lewd", "adult"].iter().any(|w| name.contains(w))
        || numbers(&name).any(|(_, n, _)| n == "18")
}

/// "18+", "+18", "R18", "R-19" and the like.
fn has_age_mark(text: &str) -> bool {
    numbers(text).any(|(before, n, after)| {
        let before = before.trim_end();
        let rated = before.trim_end_matches(['-', ' ']).strip_suffix('r').is_some_and(|rest| !rest.ends_with(char::is_alphanumeric));
        matches!(n, "18" | "19" | "21") && (after.trim_start().starts_with(['+', '禁', '금', '⁺']) || before.ends_with('+') || (rated && n != "21"))
    })
}

/// Every number in a text, with what comes before and after it.
fn numbers(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + text[from..].find(|c: char| c.is_ascii_digit())?;
        let end = text[start..].find(|c: char| !c.is_ascii_digit()).map_or(text.len(), |n| start + n);
        from = end;
        Some((&text[..start], &text[start..end], &text[end..]))
    })
}

/// Lowercase and without the accents of languages written in Latin letters.
pub(crate) fn plain(text: &str) -> String {
    let fold = |c: char| match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ạ' | 'ả' | 'ấ'..='ặ' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' | 'ẹ'..='ệ' => 'e',
        'ì'..='ï' | 'ī' | 'ı' | 'ỉ' | 'ị' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ō' | 'ő' | 'ơ' | 'ọ'..='ợ' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' | 'ư' | 'ụ'..='ự' => 'u',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ý' | 'ÿ' | 'ỳ'..='ỹ' => 'y',
        'ł' => 'l',
        'đ' => 'd',
        '＋' => '+',
        c => c,
    };
    // An accent can also be a character of its own, after the letter.
    text.trim().to_lowercase().chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).map(fold).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_sites_call_it() {
        for tag in [
            "Adult",
            "adult",
            " Adults ",
            "Adult Content",
            "Content rating: Adult",
            "Adults Only",
            "For Adults",
            "Mature, Adult",
            "Smut",
            "Hentai",
            "NSFW",
            "18+",
            "+18",
            "19+",
            "R18",
            "R-18",
            "r-19",
            "Maduro (+18)",
            "Truyện Tranh 18+",
            "Erotica",
            "Content rating: Erotica",
            "Content rating: Pornographic",
            "Lolicon",
            "Shotacon",
            "Sexual violence",
            "Nudity",
            "Clasificación: Erótico",
            "Clasificación: Pornográfico",
            "Classificação: Pornográfico",
            "Рейтинг контента: Эротический",
            "Рейтинг контента: Порнографический",
            "Adulte",
            "Adulto",
            "Contenido adulto",
            "Conteúdo adulto",
            "Érotique",
            "Хентай",
            "Для взрослых",
            "Yetişkin",
            "Dla dorosłych",
            "Người lớn",
            "Khỏa thân",
            "Dewasa",
            "هنتاي",
            "للكبار فقط",
            "للبالغين",
            "成人",
            "成人向け",
            "エロ",
            "18禁",
            "19금",
            "성인",
            "ผู้ใหญ่",
            "Sole Female",
            "nakadashi",
            "Erotica (18＋)",
        ] {
            assert!(is_adult_tag(tag), "{tag}");
        }
        // The same word with its accents as characters of their own.
        assert!(is_adult_tag("Ero\u{301}tico"));
    }

    #[test]
    fn leaves_everything_else_alone() {
        for tag in [
            "",
            "Romance",
            "Young Adult",
            "Adult Cast",
            "Adult Couples",
            "Mature",
            "Ecchi",
            "Seinen",
            "Josei",
            "Harem",
            "Yaoi",
            "Yuri",
            "Boy's Love",
            "Gore",
            "Doujinshi",
            "Loli",
            "Sexy",
            "Unisex",
            "Heroine",
            "Heroic",
            "Neurotic",
            "Analysis",
            "Essex",
            "Bisexual",
            "Safe",
            "Content rating: Safe",
            "Content rating: Suggestive",
            "Clasificación: Sugestivo",
            "16+",
            "13+",
            "118+",
            "2018",
            "1918+",
            "Year 18",
            "R15",
            "For 18 days",
            "Shounen",
            "مغامرات",
            "少年",
            "소년",
        ] {
            assert!(!is_adult_tag(tag), "{tag}");
        }
    }

    #[test]
    fn titles_only_count_when_marked() {
        for title in ["Secret Class (18+)", "[R-19] Something", "Night Shift Uncensored", "+19 Something"] {
            assert!(is_adult_title(title), "{title}");
        }
        for title in ["The Hentai Prince and the Stony Cat", "Our Adult Life", "Area 88", "Chapter 18", "Sex Education 101", "Over 18 Years", "Star 18"] {
            assert!(!is_adult_title(title), "{title}");
        }
    }

    #[test]
    fn some_sites_say_it_in_their_name() {
        assert!(["HentaiFox", "Manhwa18", "Manga 18FX", "Doujins", "XXX Toons", "Porn Comics"].iter().all(|n| is_adult_site(n)));
        assert!(!["MangaDex", "Weeb Central", "Thunder Scans", "Manga 1800", "Zeroscans"].iter().any(|n| is_adult_site(n)));
    }
}
