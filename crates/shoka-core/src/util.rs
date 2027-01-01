use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Orders names the way people do: "Chapter 2" before "Chapter 10", ignoring case.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (x, y) = (take_digits(&mut a), take_digits(&mut b));
                let (tx, ty) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let ord = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty)).then_with(|| x.len().cmp(&y.len()));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut out = String::new();
    while let Some(c) = it.next_if(|c| c.is_ascii_digit()) {
        out.push(c);
    }
    out
}

/// The chapter number in a file or folder name: the number after "ch"/"chapter" if there is one, else the last number.
pub fn chapter_number(name: &str) -> Option<f64> {
    let numbers = numbers(name);
    let marked = numbers.iter().find(|(_, before)| ["chapter", "ch", "الفصل", "فصل"].iter().any(|w| before.ends_with(w)));
    marked.or(numbers.last()).map(|n| n.0)
}

/// The volume number in a name like "Series v03" or "Series, Vol. 3 (Digital)".
pub fn volume_number(name: &str) -> Option<f64> {
    numbers(name).into_iter().find(|(_, before)| volume_marker(before).is_some()).map(|n| n.0)
}

/// Whether a file holds a whole volume, so that its number doesn't count chapters.
pub fn is_volume(name: &str) -> bool {
    volume_number(name).is_some() && chapter_number(name) == volume_number(name)
}

/// The text before a word like "vol", if that is how `before` ends.
pub fn volume_marker(before: &str) -> Option<&str> {
    let without = |word: &str| {
        let (rest, end) = before.split_at_checked(before.len().checked_sub(word.len())?)?;
        end.eq_ignore_ascii_case(word).then_some(rest)
    };
    ["volume", "vol", "v", "المجلد", "مجلد"].into_iter().find_map(without).filter(|rest| !rest.ends_with(char::is_alphanumeric))
}

/// A book's title without its volume number or anything in brackets: "Series, Vol. 3 (light novel)" becomes "series".
pub fn without_volume(title: &str) -> String {
    let mut depth = 0;
    let open: String = title
        .chars()
        .filter(|c| {
            depth += i32::from(matches!(c, '(' | '['));
            let keep = depth <= 0;
            depth -= i32::from(matches!(c, ')' | ']'));
            keep
        })
        .collect();
    let cut = numbers(&open).into_iter().find_map(|(_, before)| volume_marker(&before).map(String::from));
    cut.unwrap_or_else(|| open.to_lowercase()).trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '!' | '?')).to_string()
}

/// Every number in a name, with the lower-case text before it.
fn numbers(name: &str) -> Vec<(f64, String)> {
    let chars: Vec<char> = name.to_lowercase().chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || (chars[i] == '.' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit()))) {
            i += 1;
        }
        if let Ok(value) = chars[start..i].iter().collect::<String>().parse() {
            let before: String = chars[..start].iter().collect();
            found.push((value, before.trim_end_matches([' ', '.', '_', '-', '#']).to_string()));
        }
    }
    found
}

/// Every run of digits in a text, with what comes before and after it.
pub fn digit_runs(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + text[from..].find(|c: char| c.is_ascii_digit())?;
        let end = text[start..].find(|c: char| !c.is_ascii_digit()).map_or(text.len(), |n| start + n);
        from = end;
        Some((&text[..start], &text[start..end], &text[end..]))
    })
}

pub fn has_extension(path: &Path, any_of: &[&str]) -> bool {
    path.extension().is_some_and(|e| any_of.iter().any(|ext| e.eq_ignore_ascii_case(ext)))
}

/// Turns any title into a name that is safe for a file or folder on Windows, macOS and Linux.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = cleaned.chars().take(100).collect();
    out = out.trim_matches(['.', ' ']).to_string();
    let stem = out.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if out.is_empty() {
        "Untitled".into()
    } else if reserved {
        format!("_{out}")
    } else {
        out
    }
}

/// `dir/stem.ext`, or `dir/stem (2).ext` and so on if that is taken.
pub fn free_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{stem} ({n}).{ext}"))).find(|p| !p.exists()).unwrap()
}

pub fn image_mime(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// Works out an image's type from its first bytes, for pages that arrive without a file name.
pub fn sniff_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some(("jpg", "image/jpeg")),
        [0x89, b'P', b'N', b'G', ..] => Some(("png", "image/png")),
        [b'G', b'I', b'F', b'8', ..] => Some(("gif", "image/gif")),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(("webp", "image/webp")),
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', ..] => Some(("avif", "image/avif")),
        [b'B', b'M', ..] => Some(("bmp", "image/bmp")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_numbers_naturally() {
        let mut names = vec!["Chapter 10", "chapter 2", "Chapter 1", "Chapter 02 extra", "10.png", "9.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["9.png", "10.png", "Chapter 1", "chapter 2", "Chapter 02 extra", "Chapter 10"]);
    }

    #[test]
    fn finds_chapter_numbers() {
        assert_eq!(chapter_number("Vol. 3 Ch. 12.5 - The 100 Steps"), Some(12.5));
        assert_eq!(chapter_number("Series v02 007"), Some(7.0));
        assert_eq!(chapter_number("الفصل 14"), Some(14.0));
        assert_eq!(chapter_number("Prologue"), None);
    }

    #[test]
    fn tells_volumes_from_chapters() {
        assert!(is_volume("Frieren v03"));
        assert!(is_volume("Frieren Vol. 3"));
        assert!(!is_volume("Series v02 007"));
        assert!(!is_volume("Vol. 3 Ch. 12.5"));
        assert!(!is_volume("Chapter 3"));
        assert!(!is_volume("Rev 3"));
        assert_eq!(volume_number("Spice and Wolf, Vol. 12 (light novel)"), Some(12.0));
    }

    #[test]
    fn takes_volumes_out_of_titles() {
        assert_eq!(without_volume("Spice and Wolf, Vol. 1 (light novel)"), "spice and wolf");
        assert_eq!(without_volume("Overlord Volume 3: The Bloody Valkyrie"), "overlord");
        assert_eq!(without_volume("86--EIGHTY-SIX, Vol. 2"), "86--eighty-six");
        assert_eq!(without_volume("KONOSUBA!"), "konosuba!");
    }

    #[test]
    fn makes_names_safe() {
        assert_eq!(safe_name("Fate/Zero: Part 1?"), "Fate Zero Part 1");
        assert_eq!(safe_name("..\\..\\evil"), "evil");
        assert_eq!(safe_name("con"), "_con");
        assert_eq!(safe_name("???"), "Untitled");
        assert_eq!(safe_name("كتاب الأدب"), "كتاب الأدب");
    }
}
