use std::net::Ipv4Addr;

use reqwest::Url;

const SEARCH_URL: &str = "https://duckduckgo.com/";

const OPAQUE_SCHEMES: [&str; 10] = [
    "about",
    "blob",
    "chrome",
    "data",
    "edge",
    "file",
    "javascript",
    "mailto",
    "tel",
    "view-source",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    Empty,
    Load(String),
    Blocked,
}

pub fn is_web_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

pub fn resolve(input: &str) -> Address {
    let text = input.trim();
    if text.is_empty() {
        return Address::Empty;
    }
    let spaced = text.contains(char::is_whitespace);
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Url::parse(text).map_or_else(|_| search(text), |u| Address::Load(u.into()));
    }
    let other_scheme = !spaced
        && lower.split_once(':').is_some_and(|(scheme, rest)| {
            OPAQUE_SCHEMES.contains(&scheme) || (is_scheme(scheme) && rest.starts_with("//"))
        });
    if other_scheme || is_file_path(text) {
        return Address::Blocked;
    }
    if !spaced
        && let Some(prefix) = implied_scheme(text)
        && let Ok(url) = Url::parse(&format!("{prefix}{text}"))
    {
        return Address::Load(url.into());
    }
    search(text)
}

pub fn start_url(api_url: &str) -> String {
    let origin = br_core::store::derive_store_origin(api_url);
    if is_web_url(&origin) {
        origin
    } else {
        SEARCH_URL.to_string()
    }
}

fn search(query: &str) -> Address {
    let url = Url::parse_with_params(SEARCH_URL, [("q", query)]).expect("valid constant url");
    Address::Load(url.into())
}

fn is_scheme(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
}

fn is_file_path(text: &str) -> bool {
    let b = text.as_bytes();
    let drive = b.len() > 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    drive || text.starts_with('\\') || text.starts_with('/')
}

fn implied_scheme(text: &str) -> Option<&'static str> {
    let authority = text.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return None;
    }
    if authority.starts_with('[') {
        return authority.contains(']').then_some("http://");
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => (host, true),
        Some(_) => return None,
        None => (authority, false),
    };
    if host.eq_ignore_ascii_case("localhost") || host.parse::<Ipv4Addr>().is_ok() {
        return Some("http://");
    }
    let labels: Vec<&str> = host.strip_suffix('.').unwrap_or(host).split('.').collect();
    let well_formed = labels.iter().all(|l| {
        !l.is_empty()
            && l.chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    });
    if !well_formed {
        return None;
    }
    let top = labels.last()?;
    if labels.len() == 1 {
        return port.then_some("http://");
    }
    (top.starts_with("xn--") || (top.chars().count() > 1 && top.chars().all(char::is_alphabetic)))
        .then_some("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(url: &str) -> Address {
        Address::Load(url.to_string())
    }

    #[test]
    fn urls_load() {
        assert_eq!(
            resolve(" https://a.com/x?y=1 "),
            load("https://a.com/x?y=1")
        );
        assert_eq!(resolve("HTTP://A.com"), load("http://a.com/"));
        assert_eq!(
            resolve("example.com/page"),
            load("https://example.com/page")
        );
        assert_eq!(resolve("localhost:3000"), load("http://localhost:3000/"));
        assert_eq!(resolve("192.168.1.10/a"), load("http://192.168.1.10/a"));
        assert_eq!(resolve("[::1]:8080"), load("http://[::1]:8080/"));
        assert_eq!(resolve("nas:5000"), load("http://nas:5000/"));
    }

    #[test]
    fn other_text_is_searched() {
        for text in [
            "batman",
            "batman year one",
            "vol.2",
            "2.5",
            "re:zero",
            "data: structures",
            "me@example.com",
            "what is example.com",
        ] {
            let Address::Load(url) = resolve(text) else {
                panic!("{text} was not searched");
            };
            assert!(
                url.starts_with("https://duckduckgo.com/?q="),
                "{text}: {url}"
            );
        }
        assert_eq!(resolve("a & b"), load("https://duckduckgo.com/?q=a+%26+b"));
    }

    #[test]
    fn non_web_addresses_are_blocked() {
        for text in [
            "file:///c:/windows",
            "javascript:alert(1)",
            "about:blank",
            "data:text/html,hi",
            "ftp://host/file",
            "steam://run/1",
            r"C:\Users\me\comic.cbz",
            r"\\server\share",
            "/home/me",
        ] {
            assert_eq!(resolve(text), Address::Blocked, "{text}");
        }
        assert_eq!(resolve("   "), Address::Empty);
    }

    #[test]
    fn start_page_is_the_store_site() {
        assert_eq!(
            start_url("https://example.com/wp-json/wp/v2"),
            "https://example.com"
        );
        assert_eq!(start_url(""), SEARCH_URL);
        assert_eq!(start_url("ftp://example.com"), SEARCH_URL);
    }
}
