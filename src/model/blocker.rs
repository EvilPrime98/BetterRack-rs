use reqwest::Url;

use super::address;

const SETTINGS_PAGE: &str = "/dashboard.html";
const BLOCK_PAGE: &str = "/strictblock.html";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Navigation {
    Allow,
    Blocked(String),
    Cancel,
}

pub fn settings_url(extension: &str) -> String {
    format!("chrome-extension://{extension}{SETTINGS_PAGE}")
}

pub fn navigation(url: &str, blocker_id: Option<&str>) -> Navigation {
    if address::is_web_url(url) {
        return Navigation::Allow;
    }
    let (Some(blocker_id), Ok(url)) = (blocker_id, Url::parse(url)) else {
        return Navigation::Cancel;
    };
    let Some(host) = url.host_str() else {
        return Navigation::Cancel;
    };
    if url.scheme() != "chrome-extension" {
        return Navigation::Cancel;
    }
    match url.path() {
        SETTINGS_PAGE if host == blocker_id => Navigation::Allow,
        BLOCK_PAGE if host == blocker_id || is_guid(host) => url
            .fragment()
            .filter(|target| address::is_web_url(target))
            .map_or(Navigation::Cancel, |target| {
                Navigation::Blocked(target.to_string())
            }),
        _ => Navigation::Cancel,
    }
}

pub fn newer_runtime_needed(manifest: &str, runtime: &str) -> Option<u32> {
    let major = |version: &str| version.split('.').next()?.trim().parse::<u32>().ok();
    let manifest: serde_json::Value = serde_json::from_str(manifest).ok()?;
    let needed = major(manifest.get("minimum_chrome_version")?.as_str()?)?;
    (major(runtime)? < needed).then_some(needed)
}

fn is_guid(host: &str) -> bool {
    host.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && host.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "abcdefghijklmnopabcdefghijklmnop";
    const GUID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

    fn check(url: &str) -> Navigation {
        navigation(url, Some(ID))
    }

    #[test]
    fn the_block_page_carries_the_blocked_address() {
        for host in [ID, GUID] {
            for target in [
                "https://ads.example/",
                "http://ads.example/a?b=1&c=%20#d",
                "https://ads.example/#/e",
            ] {
                assert_eq!(
                    check(&format!(
                        "chrome-extension://{host}/strictblock.html#{target}"
                    )),
                    Navigation::Blocked(target.to_string()),
                    "{host} {target}"
                );
            }
        }
    }

    #[test]
    fn a_block_page_without_a_web_address_is_cancelled() {
        for rest in [
            "",
            "#",
            "#javascript:alert(1)",
            "#file:///c:/a",
            "?https://a.com",
        ] {
            let url = format!("chrome-extension://{ID}/strictblock.html{rest}");
            assert_eq!(check(&url), Navigation::Cancel, "{url}");
        }
    }

    #[test]
    fn only_the_installed_settings_pages_are_allowed() {
        let settings = settings_url(ID);
        for url in [settings.clone(), format!("{settings}#filters")] {
            assert_eq!(check(&url), Navigation::Allow, "{url}");
            assert_eq!(navigation(&url, None), Navigation::Cancel, "{url}");
        }
        for url in [
            settings_url(GUID),
            settings_url("ponmlkjihgfedcbaponmlkjihgfedcba"),
            format!("chrome-extension://{ID}/popup.html"),
            format!("chrome-extension://{ID}/a/dashboard.html"),
            format!("chrome-extension://{ID}/"),
            "chrome-extension://other/strictblock.html#https://a.com".to_string(),
            format!("file://{ID}/dashboard.html"),
            "about:blank".to_string(),
            "data:text/html,hi".to_string(),
        ] {
            assert_eq!(check(&url), Navigation::Cancel, "{url}");
        }
    }

    #[test]
    fn web_pages_load_with_or_without_the_blocker() {
        for url in [
            "https://a.com/strictblock.html#https://b.com",
            "http://a.com",
        ] {
            assert_eq!(check(url), Navigation::Allow);
            assert_eq!(navigation(url, None), Navigation::Allow);
        }
    }

    #[test]
    fn old_runtimes_are_refused() {
        let manifest = r#"{"minimum_chrome_version":"122.0"}"#;
        assert_eq!(newer_runtime_needed(manifest, "121.0.2277.128"), Some(122));
        for runtime in ["122.0.0.0", "158.0.4370.45", "122.0.2365.46 beta", ""] {
            assert_eq!(newer_runtime_needed(manifest, runtime), None, "{runtime}");
        }
        assert_eq!(newer_runtime_needed("{}", "90.0"), None);
        assert_eq!(newer_runtime_needed("not json", "90.0"), None);
    }
}
