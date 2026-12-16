//! `preferences.sqlite`: `app_settings` (key/value text) and `library_item_prefs`.

use crate::Result;
use crate::db::{Db, rekey_uids};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdentifySource {
    #[default]
    Wiki,
    Metron,
    Comicinfo,
}

impl IdentifySource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wiki => "wiki",
            Self::Metron => "metron",
            Self::Comicinfo => "comicinfo",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Wiki, Self::Metron, Self::Comicinfo]
            .into_iter()
            .find(|v| v.as_str() == s)
    }
}

const METRON_KEY: &str = "metronApiKey";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub output_dirs: Vec<String>,
    pub api_url: String,
    pub download_dir: String,
    pub identify_source: IdentifySource,
    pub rescan_on_startup: bool,
    pub rotating_fetch: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            output_dirs: vec![],
            api_url: String::new(),
            download_dir: String::new(),
            identify_source: IdentifySource::Wiki,
            rescan_on_startup: false,
            rotating_fetch: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPref {
    pub uid: String,
    pub pref_publisher: String,
    pub recursive: bool,
    pub pref_cover: String,
}

pub struct Preferences {
    db: Db,
}

impl Preferences {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Db::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Db::open_in_memory()?)
    }

    fn init(db: Db) -> Result<Self> {
        db.conn().execute_batch(
            "CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE IF NOT EXISTS library_item_prefs (
                uid TEXT PRIMARY KEY, pref_publisher TEXT, recursive INTEGER, pref_cover TEXT);",
        )?;
        migrate_wiki_search(&db)?;
        Ok(Self { db })
    }

    fn value(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .conn()
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                [key],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    pub fn metron_key(&self) -> Result<Option<String>> {
        Ok(self.value(METRON_KEY)?.filter(|k| !k.is_empty()))
    }

    pub fn set_metron_key(&self, key: Option<&str>) -> Result<()> {
        let c = self.db.conn();
        match key {
            Some(key) => c.execute(
                "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![METRON_KEY, key],
            )?,
            None => c.execute("DELETE FROM app_settings WHERE key = ?1", [METRON_KEY])?,
        };
        Ok(())
    }

    pub fn get_app_settings(&self) -> Result<AppSettings> {
        let c = self.db.conn();
        let mut stmt = c.prepare("SELECT key, value FROM app_settings")?;
        let mut values = std::collections::HashMap::new();
        for row in stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })? {
            let (k, v) = row?;
            values.insert(k, v.unwrap_or_default());
        }
        let d = AppSettings::default();
        Ok(AppSettings {
            // JS: `values.outputDirs ? JSON.parse(..) : default` (empty string is falsy).
            output_dirs: match values.get("outputDirs").filter(|v| !v.is_empty()) {
                Some(v) => serde_json::from_str(v)?,
                None => d.output_dirs,
            },
            api_url: values.get("apiUrl").cloned().unwrap_or(d.api_url),
            download_dir: values.get("downloadDir").cloned().unwrap_or(d.download_dir),
            identify_source: values
                .get("identifySource")
                .and_then(|v| IdentifySource::parse(v))
                .unwrap_or(d.identify_source),
            rescan_on_startup: values
                .get("rescanOnStartup")
                .map_or(d.rescan_on_startup, |v| v == "true"),
            rotating_fetch: values
                .get("rotatingFetch")
                .map_or(d.rotating_fetch, |v| v == "true"),
        })
    }

    /// Merge known keys from a JSON object. Unknown keys and nulls are ignored.
    pub fn update_app_settings(&self, partial: &Map<String, Value>) -> Result<AppSettings> {
        {
            let c = self.db.conn();
            for (key, value) in partial {
                if !matches!(
                    key.as_str(),
                    "outputDirs"
                        | "apiUrl"
                        | "downloadDir"
                        | "identifySource"
                        | "rescanOnStartup"
                        | "rotatingFetch"
                ) {
                    continue;
                }
                if key == "identifySource"
                    && value.as_str().and_then(IdentifySource::parse).is_none()
                {
                    continue;
                }
                let stored = match value {
                    Value::Null => continue,
                    _ if key == "outputDirs" => value.to_string(),
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                c.execute(
                    "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, stored],
                )?;
            }
        }
        self.get_app_settings()
    }

    pub fn get_library_pref(&self, uid: &str) -> Result<Option<LibraryPref>> {
        let c = self.db.conn();
        Ok(c.query_row(
            "SELECT uid, pref_publisher, recursive, pref_cover FROM library_item_prefs WHERE uid = ?1",
            [uid],
            row_to_pref,
        )
        .optional()?)
    }

    pub fn get_all_library_prefs(&self) -> Result<Vec<LibraryPref>> {
        let c = self.db.conn();
        let mut stmt =
            c.prepare("SELECT uid, pref_publisher, recursive, pref_cover FROM library_item_prefs")?;
        let rows = stmt
            .query_map([], row_to_pref)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn rekey_library_prefs(&self, pairs: &[(String, String)]) -> Result<()> {
        rekey_uids(&self.db.conn(), "library_item_prefs", pairs)
    }

    pub fn upsert_library_pref(
        &self,
        uid: &str,
        pref_publisher: Option<String>,
        recursive: Option<bool>,
        pref_cover: Option<String>,
    ) -> Result<LibraryPref> {
        let base = self.get_library_pref(uid)?.unwrap_or(LibraryPref {
            uid: uid.to_string(),
            pref_publisher: String::new(),
            recursive: false,
            pref_cover: String::new(),
        });
        let merged = LibraryPref {
            uid: uid.to_string(),
            pref_publisher: pref_publisher.unwrap_or(base.pref_publisher),
            recursive: recursive.unwrap_or(base.recursive),
            pref_cover: pref_cover.unwrap_or(base.pref_cover),
        };
        self.db.conn().execute(
            "INSERT INTO library_item_prefs (uid, pref_publisher, recursive, pref_cover) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(uid) DO UPDATE SET pref_publisher = excluded.pref_publisher,
                recursive = excluded.recursive, pref_cover = excluded.pref_cover",
            params![merged.uid, merged.pref_publisher, merged.recursive as i64, merged.pref_cover],
        )?;
        Ok(merged)
    }
}

fn migrate_wiki_search(db: &Db) -> Result<()> {
    db.conn().execute(
        "INSERT OR IGNORE INTO app_settings (key, value)
         SELECT 'identifySource', CASE
             WHEN EXISTS (SELECT 1 FROM app_settings WHERE key = 'wikiSearch' AND value = 'true') THEN 'wiki'
             WHEN EXISTS (SELECT 1 FROM app_settings) THEN 'comicinfo'
             ELSE 'wiki'
         END",
        [],
    )?;
    Ok(())
}

fn row_to_pref(r: &rusqlite::Row<'_>) -> rusqlite::Result<LibraryPref> {
    Ok(LibraryPref {
        uid: r.get(0)?,
        pref_publisher: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        recursive: r.get::<_, Option<i64>>(2)?.unwrap_or(0) != 0,
        pref_cover: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn defaults_then_partial_updates() {
        let p = Preferences::open_in_memory().unwrap();
        assert_eq!(p.get_app_settings().unwrap(), AppSettings::default());
        let s = p
            .update_app_settings(&obj(json!({"apiUrl": "https://x.test/", "identifySource": "comicinfo", "bogus": 1, "downloadDir": null})))
            .unwrap();
        assert_eq!(s.api_url, "https://x.test/");
        assert_eq!(s.identify_source, IdentifySource::Comicinfo);
        assert!(!s.rescan_on_startup);
        assert_eq!(s.download_dir, "");
        let s = p
            .update_app_settings(&obj(json!({"outputDirs": ["C:\\a", "C:\\b"]})))
            .unwrap();
        assert_eq!(s.output_dirs, vec!["C:\\a", "C:\\b"]);
    }

    #[test]
    fn settings_serialize_as_camel_case() {
        let v = serde_json::to_value(AppSettings::default()).unwrap();
        assert_eq!(
            v,
            json!({"outputDirs": [], "apiUrl": "", "downloadDir": "", "identifySource": "wiki", "rescanOnStartup": false, "rotatingFetch": false})
        );
    }

    #[test]
    fn wiki_search_toggle_migrates_to_a_source() {
        let source_after = |rows: &str| {
            let db = Db::open_in_memory().unwrap();
            db.conn()
                .execute_batch(&format!(
                    "CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT); {rows}"
                ))
                .unwrap();
            Preferences::init(db)
                .unwrap()
                .get_app_settings()
                .unwrap()
                .identify_source
        };
        let row = |k: &str, v: &str| format!("INSERT INTO app_settings VALUES ('{k}', '{v}');");
        assert_eq!(source_after(""), IdentifySource::Wiki);
        assert_eq!(
            source_after(&row("wikiSearch", "true")),
            IdentifySource::Wiki
        );
        assert_eq!(
            source_after(&row("wikiSearch", "false")),
            IdentifySource::Comicinfo
        );
        assert_eq!(source_after(&row("apiUrl", "x")), IdentifySource::Comicinfo);
        let chosen = row("wikiSearch", "false") + &row("identifySource", "metron");
        assert_eq!(source_after(&chosen), IdentifySource::Metron);
    }

    #[test]
    fn library_pref_merge() {
        let p = Preferences::open_in_memory().unwrap();
        assert_eq!(p.get_library_pref("u").unwrap(), None);
        let a = p
            .upsert_library_pref("u", Some("DC".into()), None, None)
            .unwrap();
        assert_eq!((a.pref_publisher.as_str(), a.recursive), ("DC", false));
        let b = p.upsert_library_pref("u", None, Some(true), None).unwrap();
        assert_eq!((b.pref_publisher.as_str(), b.recursive), ("DC", true));
        assert_eq!(p.get_all_library_prefs().unwrap().len(), 1);
    }
}
