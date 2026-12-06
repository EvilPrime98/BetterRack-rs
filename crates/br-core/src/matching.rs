use crate::comic_info::ComicInfo;
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hints {
    pub series: String,
    pub number: Option<String>,
    pub year: Option<u32>,
    pub cv_id: Option<u64>,
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

static EXTENSION: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\.(cbz|cbr|cb7|cbt)$"));
static YEAR: LazyLock<Regex> =
    LazyLock::new(|| regex(r"[(\[][^()\[\]]*?\b((?:19|20)\d{2})\b[^()\[\]]*[)\]]"));
static BRACKETED: LazyLock<Regex> = LazyLock::new(|| regex(r"\([^()]*\)|\[[^\[\]]*\]|\{[^{}]*\}"));
static VOLUME: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(v|vol\.?|volume)\s*\d+\b"));
static OF_TOTAL: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bof\s+\d+\b"));
static NUMBER: LazyLock<Regex> = LazyLock::new(|| regex(r"^#?(\d+(?:\.\d+)?[A-Za-z]?)$"));
static CV_URL: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)comicvine\.gamespot\.com/\S*?4000-(\d+)"));
static CV_NOTE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\[(?:CVDB|Issue ID )(\d+)\]"));

pub fn normalize_number(number: &str) -> String {
    let number = number.trim().trim_start_matches('#');
    let stripped = number.trim_start_matches('0');
    if stripped.starts_with(|c: char| c.is_ascii_digit()) {
        stripped.to_lowercase()
    } else if number.starts_with('0') {
        format!("0{stripped}").to_lowercase()
    } else {
        number.to_lowercase()
    }
}

pub fn parse_file_name(name: &str) -> Hints {
    let name = EXTENSION.replace(name, "");
    let year = YEAR
        .captures_iter(&name)
        .last()
        .and_then(|c| c[1].parse().ok());
    let mut text = BRACKETED.replace_all(&name, " ").replace('_', " ");
    if !text.trim().contains(' ') {
        text = text.replace('.', " ");
    }
    let text = VOLUME.replace_all(&text, " ");
    let text = OF_TOTAL.replace_all(&text, " ");
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let at = tokens
        .iter()
        .rposition(|t| t.starts_with('#') && NUMBER.is_match(t))
        .or_else(|| tokens.iter().rposition(|t| NUMBER.is_match(t)))
        .filter(|&i| i > 0);
    let series = tokens[..at.unwrap_or(tokens.len())]
        .join(" ")
        .trim_matches([' ', '-', ',', '.'])
        .to_string();
    Hints {
        series,
        number: at.map(|i| normalize_number(tokens[i])),
        year,
        cv_id: None,
    }
}

fn comic_vine_id(info: &ComicInfo) -> Option<u64> {
    let capture = |regex: &Regex, key: &str| {
        info.text(key)
            .and_then(|v| regex.captures(v))
            .and_then(|c| c[1].parse().ok())
    };
    capture(&CV_URL, "Web").or_else(|| {
        let notes = info.text("Notes")?.to_lowercase();
        let comic_vine =
            notes.contains("[cvdb") || notes.contains("comic vine") || notes.contains("comicvine");
        comic_vine.then(|| capture(&CV_NOTE, "Notes")).flatten()
    })
}

pub fn hints(file_name: &str, info: Option<&ComicInfo>) -> Hints {
    let mut out = parse_file_name(file_name);
    let Some(info) = info else {
        return out;
    };
    let text = |key: &str| info.text(key).filter(|v| !v.is_empty());
    if let Some(series) = text("Series") {
        out.series = series.to_string();
    }
    if let Some(number) = text("Number") {
        out.number = Some(normalize_number(number));
    }
    if let Ok(year @ 1900..) = u32::try_from(info.int("Year", -1)) {
        out.year = Some(year);
    }
    out.cv_id = comic_vine_id(info);
    out
}

pub fn normalize_name(name: &str) -> String {
    let mut text = String::new();
    for c in name.nfkd().filter(|c| !is_combining_mark(*c)) {
        if c == '&' {
            text.push_str(" and ");
        } else if c.is_alphanumeric() {
            text.extend(c.to_lowercase());
        } else if !matches!(c, '\'' | '’') {
            text.push(' ');
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.split_first() {
        Some((&"the", rest)) if !rest.is_empty() => rest.join(" "),
        _ => words.join(" "),
    }
}

pub fn search_words(series: &str) -> String {
    let words: Vec<&str> = series
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric) && !w.eq_ignore_ascii_case("and"))
        .collect();
    match words.split_first() {
        Some((first, rest)) if first.eq_ignore_ascii_case("the") && !rest.is_empty() => {
            rest.join(" ")
        }
        _ => words.join(" "),
    }
}

impl Hints {
    pub fn fits(&self, series: &str, number: &str, years: &[u32]) -> bool {
        normalize_name(series) == normalize_name(&self.series)
            && self
                .number
                .as_ref()
                .is_none_or(|n| *n == normalize_number(number))
            && self.year.is_none_or(|y| years.contains(&y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(name: &str) -> (String, Option<String>, Option<u32>) {
        let h = parse_file_name(name);
        (h.series, h.number, h.year)
    }

    fn expect(
        series: &str,
        number: Option<&str>,
        year: Option<u32>,
    ) -> (String, Option<String>, Option<u32>) {
        (series.into(), number.map(Into::into), year)
    }

    #[test]
    fn file_names() {
        for (name, series, number, year) in [
            (
                "Immortal Hulk 001 (2018).cbz",
                "Immortal Hulk",
                Some("1"),
                Some(2018),
            ),
            (
                "Saga #54 (2018) (Digital) (Zone-Empire).cbr",
                "Saga",
                Some("54"),
                Some(2018),
            ),
            ("100 Bullets 05.cbz", "100 Bullets", Some("5"), None),
            (
                "Spider-Man 2099 001 (1992).cbz",
                "Spider-Man 2099",
                Some("1"),
                Some(1992),
            ),
            (
                "Batman v2 000 (June 2012).cbz",
                "Batman",
                Some("0"),
                Some(2012),
            ),
            ("Batman_Vol._3_050.5.cbz", "Batman", Some("50.5"), None),
            ("Kingdom.Come.02.of.04.cbz", "Kingdom Come", Some("2"), None),
            ("Saga 001 - Chapter One.cbz", "Saga", Some("1"), None),
            ("Hellboy.cbz", "Hellboy", None, None),
            ("1985.cbz", "1985", None, None),
        ] {
            assert_eq!(parsed(name), expect(series, number, year), "{name}");
        }
    }

    #[test]
    fn comic_info_terms_win_and_missing_ones_come_from_the_file_name() {
        let info = crate::comic_info::parse(
            "<ComicInfo><Series>The Sandman</Series><Notes>Tagged with ComicTagger using info from Comic Vine. [Issue ID 77]</Notes></ComicInfo>",
        )
        .unwrap();
        let h = hints("sandman 008 (1989).cbz", Some(&info));
        assert_eq!(
            (h.series.as_str(), h.number.as_deref(), h.year, h.cv_id),
            ("The Sandman", Some("8"), Some(1989), Some(77))
        );
        let other = crate::comic_info::parse(
            "<ComicInfo><Notes>Tagged using info from Metron. [Issue ID 77]</Notes></ComicInfo>",
        )
        .unwrap();
        assert_eq!(hints("a 1.cbz", Some(&other)).cv_id, None);
        let url = crate::comic_info::parse(
            "<ComicInfo><Web>https://comicvine.gamespot.com/saga-1/4000-123/</Web></ComicInfo>",
        )
        .unwrap();
        assert_eq!(hints("a 1.cbz", Some(&url)).cv_id, Some(123));
    }

    #[test]
    fn candidates_must_match_name_number_and_year() {
        let h = parse_file_name("The Amazing Spider-Man 001 (2018).cbz");
        assert!(h.fits("Amazing Spider-Man", "1", &[2018]));
        assert!(!h.fits("Amazing Spider-Man", "1", &[2014]));
        assert!(!h.fits("Amazing Spider-Man", "2", &[2018]));
        assert!(!h.fits("Amazing Spider-Man Annual", "1", &[2018]));
        assert_eq!(
            normalize_name("Pokémon & Friends: Part's"),
            "pokemon and friends parts"
        );
        assert_eq!(
            search_words("The Batman - Black and White"),
            "Batman Black White"
        );
    }
}
