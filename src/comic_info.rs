use super::*;
use std::collections::HashMap;

const ORDER: &str = "Title Series Number Count Volume AlternateSeries AlternateNumber AlternateCount Summary Notes Year Month Day Writer Penciller Inker Colorist Letterer CoverArtist Editor Publisher Imprint Genre Tags Web PageCount LanguageISO Format BlackAndWhite Manga Characters Teams Locations ScanInformation StoryArc StoryArcNumber SeriesGroup AgeRating Pages CommunityRating MainCharacterOrTeam Review";
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#9;")
}
pub(super) fn build(path: &Path, xml: &[u8], fields: &Value, pages: &[u64]) -> Result<Vec<u8>> {
    let text = std::str::from_utf8(xml)?.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).context("Invalid ComicInfo.xml")?;
    let root = doc.root_element();
    ensure!(
        root.has_tag_name("ComicInfo") && root.tag_name().namespace().is_none(),
        "Unsupported ComicInfo root"
    );
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo");
    for ns in root.namespaces() {
        let prefix = ns.name().context("Unsupported default namespace")?;
        out += &format!(" xmlns:{prefix}=\"{}\"", escaped(ns.uri()));
    }
    for a in root.attributes() {
        out.push(' ');
        out += &text[a.range()];
    }
    out += ">\n";
    let mut tags = HashMap::new();
    let mut present = HashSet::new();
    let mut extra = String::new();
    let mut attrs = vec![String::new(); pages.len()];
    let mut seen = HashSet::new();
    let mut cover = false;
    let mut first_type = false;
    for node in root.children().filter(|n| n.is_element()) {
        let key = node.tag_name().name();
        if node.tag_name().namespace().is_some() || !ORDER.split_whitespace().any(|k| k == key) {
            extra += &text[node.range()];
            continue;
        }
        ensure!(present.insert(key), "Duplicate {key}");
        tags.insert(key, text[node.range()].to_string());
        if key == "Pages" {
            ensure!(node.attributes().len() == 0, "Unsupported Pages attributes");
            for page in node.children().filter(|n| n.is_element()) {
                ensure!(
                    page.has_tag_name("Page") && !page.children().any(|c| c.is_element()),
                    "Unsupported page data"
                );
                let i = page
                    .attribute("Image")
                    .context("Missing page index")?
                    .parse::<usize>()?;
                ensure!(
                    i < pages.len() && seen.insert(i),
                    "Invalid or duplicate page index"
                );
                for a in page.attributes() {
                    if a.name() == "Type" && a.namespace().is_none() {
                        first_type |= i == 0;
                        ensure!(
                            a.value() != "Deleted",
                            "Review deleted pages before publishing"
                        );
                        if a.value() == "FrontCover" {
                            ensure!(!cover, "Multiple front covers");
                            cover = true;
                        }
                    }
                    if a.namespace().is_some() || !matches!(a.name(), "Image" | "ImageSize") {
                        attrs[i].push(' ');
                        if a.namespace().is_none() && a.name() == "DoublePage" {
                            let value = match a.value().trim().to_ascii_lowercase().as_str() {
                                "0" | "false" => "false",
                                "1" | "true" => "true",
                                _ => anyhow::bail!("Invalid DoublePage flag on page {i}"),
                            };
                            attrs[i] += &format!(r#"DoublePage="{value}""#);
                        } else {
                            attrs[i] += &text[a.range()];
                        }
                    }
                }
            }
        } else if node.text().is_none_or(|s| {
            s.trim().is_empty() || (matches!(key, "Volume" | "Year") && s.trim() == "-1")
        }) && node.attributes().len() == 0
            && !node.children().any(|n| n.is_element())
        {
            tags.remove(key);
        }
    }
    let stem = path.file_stem().unwrap().to_string_lossy();
    let caps = FILE.captures(&stem);
    let cap = |i| caps.as_ref()?.get(i).map(|m| m.as_str());
    let year = year(&stem);
    if let Some(patch) = fields.get("overrides") {
        validate_metadata(patch)?;
        for (tag, _) in EDITABLE {
            if let Some(value) = patch[*tag].as_str() {
                tags.insert(*tag, format!("<{tag}>{}</{tag}>", escaped(value)));
            }
        }
    }
    for (tag, k, fallback) in [
        ("Series", "series", cap(1)),
        ("Number", "issue", cap(3)),
        ("Year", "year", year),
        ("Volume", "vol", None),
        ("Title", "title", None),
        ("Writer", "writer", None),
        ("Publisher", "pub", None),
    ] {
        if tags.contains_key(tag) {
            continue;
        }
        if let Some(s) = fields[k]
            .as_str()
            .or(fallback)
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "?")
        {
            if matches!(tag, "Year" | "Volume") {
                ensure!(s.parse::<i32>().is_ok(), "Invalid {tag}");
            }
            let value = if tag == "Number" && fields[k].is_null() {
                s.parse::<u32>()
                    .map(|v| v.to_string())
                    .unwrap_or_else(|_| s.into())
            } else {
                s.into()
            };
            tags.insert(tag, format!("<{tag}>{}</{tag}>", escaped(&value)));
        }
    }
    tags.insert(
        "PageCount",
        format!("<PageCount>{}</PageCount>", pages.len()),
    );
    let mut list = String::from("<Pages>\n");
    for (i, size) in pages.iter().enumerate() {
        if i == 0 && !cover && !first_type {
            attrs[i] += " Type=\"FrontCover\"";
        }
        list += &format!(
            "    <Page Image=\"{i}\" ImageSize=\"{size}\"{}/>\n",
            attrs[i]
        );
    }
    list += "  </Pages>";
    tags.insert("Pages", list);
    for key in ORDER.split_whitespace() {
        if let Some(t) = tags.get(key) {
            out += &format!("  {t}\n");
        }
    }
    out += &extra;
    out += "</ComicInfo>\n";
    ensure!(out.len() <= 4 << 20, "Output XML too large");
    roxmltree::Document::parse(&out)?;
    Ok(out.into_bytes())
}

pub(super) fn year(stem: &str) -> Option<&str> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((19\d\d|20\d\d)\)").unwrap());
    DATE.captures_iter(stem).last()?.get(1).map(|m| m.as_str())
}
pub(crate) const EDITABLE: &[(&str, &str)] = &[
    ("Series", "series"),
    ("Number", "issue"),
    ("Title", "title"),
    ("Year", "year"),
    ("Volume", "vol"),
    ("Publisher", "pub"),
    ("Writer", "writer"),
    ("Penciller", "penciller"),
    ("Inker", "inker"),
    ("Letterer", "letterer"),
    ("Colorist", "colorist"),
    ("CoverArtist", "cover_artist"),
    ("Editor", "editor"),
    ("Summary", "summary"),
    ("StoryArc", "story_arc"),
    ("Web", "web"),
    ("Month", "month"),
    ("Day", "day"),
    ("Genre", "genre"),
    ("Characters", "characters"),
    ("Teams", "teams"),
    ("Locations", "locations"),
    ("Imprint", "imprint"),
    ("Count", "count"),
];
pub(crate) fn validate_metadata(fields: &Value) -> Result<()> {
    for (key, value) in fields.as_object().context("Expected a JSON object")? {
        ensure!(
            EDITABLE.iter().any(|(tag, _)| tag == key),
            "Unsupported metadata field {key}"
        );
        let s = value.as_str().context("Use string values for metadata")?;
        ensure!(
            !s.trim().is_empty() && s.trim() == s,
            "Empty or padded value for {key}"
        );
        let max = match key.as_str() {
            "Month" => 12,
            "Day" => 31,
            "Year" => 9999,
            "Count" | "Volume" => i32::MAX,
            _ => 0,
        };
        if max > 0 {
            ensure!((1..=max).contains(&s.parse::<i32>()?), "Invalid {key}");
        }
        roxmltree::Document::parse(&format!("<v>{}</v>", escaped(s)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render(xml: &str, data: Value) -> Result<String> {
        Ok(String::from_utf8(build(
            Path::new("Hornsby & Halo 018 (2026).cbr"),
            xml.as_bytes(),
            &data,
            &[123, 456],
        )?)?)
    }
    #[test]
    fn filename_and_page_table() -> Result<()> {
        let out = render("<ComicInfo/>", Value::Null)?;
        assert!(out.contains("Hornsby &amp; Halo") && out.contains("<Number>18</Number>"));
        assert!(out.contains("<Year>2026</Year>") && !out.contains("Volume"));
        assert!(out.contains("Image=\"0\" ImageSize=\"123\" Type=\"FrontCover\""));
        assert!(out.contains("<PageCount>2</PageCount>"));
        Ok(())
    }
    #[test]
    fn legacy_double_page_flags() -> Result<()> {
        let xml = r#"<ComicInfo><Pages><Page Image="0" DoublePage="False"/><Page Image="1" DoublePage="True"/></Pages></ComicInfo>"#;
        let out = render(xml, Value::Null)?;
        assert!(out.contains(r#"DoublePage="false""#));
        assert!(out.contains(r#"DoublePage="true""#));
        assert_eq!(render(&out, Value::Null)?, out);
        assert!(render(&xml.replace("False", "Maybe"), Value::Null).is_err());
        Ok(())
    }
    #[test]
    fn merge_and_reexport() -> Result<()> {
        let xml = r#"<ComicInfo xmlns:ext="urn:test" ext:key="A"><Title>Original</Title><Series>Source</Series><Number>5A</Number><PageCount>99</PageCount><Pages><Page Image="1" Type="FrontCover" DoublePage="true" Bookmark="A &amp; B" ImageSize="1"/></Pages><ext:Field>Custom</ext:Field></ComicInfo>"#;
        let out = render(
            xml,
            json!({"series":"Other","writer":"Zoë & Co.","notes":"private","rating":"5","overrides":{"Title":"<Revised>","Volume":"2025"}}),
        )?;
        assert!(
            out.contains("<Series>Source</Series>")
                && out.contains("<Title>&lt;Revised&gt;</Title>")
        );
        assert!(
            out.contains("<Writer>Zoë &amp; Co.</Writer>") && out.contains("<Number>5A</Number>")
        );
        assert!(out.contains("<ext:Field>Custom</ext:Field>") && !out.contains("private"));
        assert!(out.contains("Bookmark=\"A &amp; B\"") && out.contains("DoublePage=\"true\""));
        assert_eq!(out.matches("FrontCover").count(), 1);
        assert_eq!(render(&out, Value::Null)?, out);
        Ok(())
    }
    #[test]
    fn reject_invalid_or_ambiguous() {
        for xml in [
            "<Wrong/>",
            "<ComicInfo>",
            "<ComicInfo><Title/><Title>B</Title></ComicInfo>",
            "<ComicInfo><Pages><Page Image='2'/></Pages></ComicInfo>",
            "<ComicInfo><Pages><Page Image='0' Type='Deleted'/></Pages></ComicInfo>",
            "<ComicInfo><Pages><Page Image='0'/><Page Image='0'/></Pages></ComicInfo>",
        ] {
            assert!(render(xml, Value::Null).is_err());
        }
        for patch in [
            json!({"PageCount":"4"}),
            json!({"Title":"\u{1}"}),
            json!({"Year":"abc"}),
            json!({"Month":"13"}),
        ] {
            assert!(validate_metadata(&patch).is_err());
        }
    }
}
