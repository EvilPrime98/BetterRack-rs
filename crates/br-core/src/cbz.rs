use std::fs::File;
use std::io::{BufWriter, Cursor, Seek, Write};
use std::path::Path;
use std::sync::LazyLock;

use image::ImageFormat;
use quick_xml::escape::escape;
use regex::Regex;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::download::in_flight;
use crate::error::{CoreError, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Issue {
    pub series: Option<String>,
    pub number: Option<String>,
    pub year: Option<String>,
    pub title: Option<String>,
    pub web: Option<String>,
}

pub fn parse_heading(heading: &str) -> Issue {
    const YEAR: &str = r"\(\s*(?P<year>(?:19|20)\d\d)\s*(?:[-–]\s*(?:(?:19|20)\d\d)?\s*)?\)";
    static NUMBERED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"^(?P<series>.+?)\s*(?:{YEAR})?\s*#\s*(?P<number>-?\d+(?:\.\d+)?[A-Za-z]*)\b"
        ))
        .expect("valid pattern")
    });
    static DATED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"^(?P<series>.+?)\s*{YEAR}")).expect("valid pattern")
    });

    let heading = heading.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(found) = NUMBERED
        .captures(&heading)
        .or_else(|| DATED.captures(&heading))
    else {
        return Issue::default();
    };
    let field = |name: &str| found.name(name).map(|m| m.as_str().to_string());
    Issue {
        series: field("series"),
        number: field("number"),
        year: field("year"),
        title: Some(found[0].to_string()),
        web: None,
    }
}

pub fn page_extension(data: &[u8]) -> Option<&'static str> {
    match image::guess_format(data).ok()? {
        ImageFormat::Jpeg => Some("jpg"),
        ImageFormat::Png => Some("png"),
        ImageFormat::WebP => Some("webp"),
        ImageFormat::Gif => Some("gif"),
        ImageFormat::Bmp => Some("bmp"),
        _ => None,
    }
}

fn comic_info_xml(issue: &Issue) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo>\n");
    for (tag, value) in [
        ("Series", &issue.series),
        ("Number", &issue.number),
        ("Year", &issue.year),
        ("Title", &issue.title),
        ("Web", &issue.web),
    ] {
        if let Some(value) = value {
            let value: String = value.chars().filter(|c| !c.is_control()).collect();
            xml.push_str(&format!("  <{tag}>{}</{tag}>\n", escape(value.as_str())));
        }
    }
    xml.push_str("</ComicInfo>\n");
    xml
}

pub fn write(path: &Path, pages: &[Vec<u8>], issue: &Issue) -> Result<()> {
    let part = &in_flight(path);
    let written = File::create(part)
        .map_err(CoreError::from)
        .and_then(|file| write_archive(BufWriter::new(file), pages, issue))
        .and_then(|()| std::fs::rename(part, path).map_err(CoreError::from));
    if written.is_err() {
        let _ = std::fs::remove_file(part);
    }
    written
}

pub fn bytes(pages: &[Vec<u8>], issue: &Issue) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    write_archive(Cursor::new(&mut data), pages, issue)?;
    Ok(data)
}

fn write_archive(out: impl Write + Seek, pages: &[Vec<u8>], issue: &Issue) -> Result<()> {
    if pages.is_empty() {
        return Err(CoreError::Invalid("there are no pages".into()));
    }
    let failed = |e: zip::result::ZipError| CoreError::Invalid(format!("zip error: {e}"));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let width = pages.len().to_string().len().max(3);
    let mut zip = ZipWriter::new(out);
    for (i, page) in pages.iter().enumerate() {
        let number = i + 1;
        let extension = page_extension(page)
            .ok_or_else(|| CoreError::Invalid(format!("page {number} is not an image")))?;
        zip.start_file(format!("{number:0width$}.{extension}"), options)
            .map_err(failed)?;
        zip.write_all(page)?;
    }
    zip.start_file("ComicInfo.xml", options).map_err(failed)?;
    zip.write_all(comic_info_xml(issue).as_bytes())?;
    zip.finish().map_err(failed)?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;
    use crate::comic_info;

    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 0, 0];
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn parsed(heading: &str) -> [Option<String>; 4] {
        let i = parse_heading(heading);
        [i.series, i.number, i.year, i.title]
    }

    fn some(values: [&str; 4]) -> [Option<String>; 4] {
        values.map(|v| (!v.is_empty()).then(|| v.to_string()))
    }

    #[test]
    fn headings() {
        for (heading, expected) in [
            (
                " Thor (2026-) #802 ",
                ["Thor", "802", "2026", "Thor (2026-) #802"],
            ),
            (
                "Thor (2026-) #802 - Read Online | Site",
                ["Thor", "802", "2026", "Thor (2026-) #802"],
            ),
            (
                "X-Men (1991-2001) #-1",
                ["X-Men", "-1", "1991", "X-Men (1991-2001) #-1"],
            ),
            ("Saga #1.5", ["Saga", "1.5", "", "Saga #1.5"]),
            (
                "Spider-Man (Miles) (2022) #7AU",
                [
                    "Spider-Man (Miles)",
                    "7AU",
                    "2022",
                    "Spider-Man (Miles) (2022) #7AU",
                ],
            ),
            (
                "Thor Annual (2026)",
                ["Thor Annual", "", "2026", "Thor Annual (2026)"],
            ),
            ("Just a page title", ["", "", "", ""]),
            ("#4", ["", "", "", ""]),
            ("", ["", "", "", ""]),
        ] {
            assert_eq!(parsed(heading), some(expected), "{heading:?}");
        }
    }

    fn entries(path: &Path) -> Vec<(String, Vec<u8>)> {
        let mut zip = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index(i).unwrap();
                let mut data = Vec::new();
                entry.read_to_end(&mut data).unwrap();
                (entry.name().to_string(), data)
            })
            .collect()
    }

    #[test]
    fn writes_numbered_pages_and_escaped_info_over_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.cbz");
        std::fs::write(&path, "old").unwrap();
        let issue = Issue {
            series: Some("Tom & <Jerry>".into()),
            web: Some("https://example.com/?a=1&b=2".into()),
            ..Issue::default()
        };
        write(&path, &[JPEG.to_vec(), PNG.to_vec()], &issue).unwrap();

        let entries = entries(&path);
        let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["001.jpg", "002.png", "ComicInfo.xml"]);
        assert_eq!(entries[1].1, PNG);
        let info = comic_info::parse(std::str::from_utf8(&entries[2].1).unwrap()).unwrap();
        assert_eq!(info.text("Series"), Some("Tom & <Jerry>"));
        assert_eq!(info.text("Web"), Some("https://example.com/?a=1&b=2"));
        assert_eq!(info.text("Number"), None);
    }

    #[test]
    fn a_bad_page_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.cbz");
        let pages = [JPEG.to_vec(), b"<html>expired</html>".to_vec()];
        assert!(write(&path, &pages, &Issue::default()).is_err());
        assert!(write(&path, &[], &Issue::default()).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
