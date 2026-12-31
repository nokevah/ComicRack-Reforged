use super::*;
use std::collections::HashMap;
pub const DEFAULTS: [&str; 2] = [
    "{publisher}/{series} ({volume})",
    "{series} ({volume}) #{issue:03}",
];
pub const LAYOUTS: [(&str, [&str; 2]); 6] = [
    ("Publisher & Run", DEFAULTS),
    (
        "Publisher › Series › Volume",
        [
            "{publisher}/{series}/{volume}",
            "{series} #{issue:03} ({year})",
        ],
    ),
    (
        "Series & Run",
        ["{series} ({volume})", "{series} #{issue:03} ({year})"],
    ),
    (
        "Series › Year",
        ["{series}/{year}", "{series} ({volume}) #{issue:03}"],
    ),
    (
        "Year › Publisher",
        ["{year}/{publisher}", "{series} ({volume}) #{issue:03}"],
    ),
    ("Publisher & Series", ["{publisher}/{series}", "{series} #{issue:03}"]),
];
fn expand(pattern: &str, b: &Value, errors: &mut Vec<String>) -> String {
    let mut name = String::new();
    let mut pair = pattern.split('{');
    name.push_str(pair.next().unwrap());
    for part in pair {
        let Some((token, end)) = part.split_once('}') else {
            errors.push("Unclosed token".into());
            continue;
        };
        let key = match token {
            "publisher" => "pub",
            "volume" => "vol",
            "issue:03" => "issue",
            "issue" | "series" | "year" | "title" | "writer" => token,
            _ => {
                errors.push(format!("Unknown token {token}"));
                name.push_str(end);
                continue;
            }
        };
        let mut value = match &b[key] {
            Value::String(v) => v.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        if value.trim().is_empty() || value == "?" {
            errors.push(format!("Missing {token}"));
            value = "_".into();
        }
        if token == "issue:03" {
            if let Ok(n) = value.parse::<u32>() {
                value = format!("{n:03}");
            }
        }
        name.push_str(&value.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "-"));
        name.push_str(end);
    }
    let base = name.split('.').next().unwrap().trim().to_ascii_uppercase();
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|', '}'])
        || name.chars().any(char::is_control)
        || matches!(base.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && base.as_bytes()[3].is_ascii_digit())
        || name.encode_utf16().count() > 250
    {
        errors.push("Invalid Windows name".into());
    }
    name
}
pub fn plan(books: &[Value], folders: &str, filename: &str) -> Vec<Value> {
    let mut counts = HashMap::new();
    let mut results = vec![];
    for book in books {
        let mut errors = vec![];
        let mut path = vec![];
        if !folders.is_empty() {
            for part in folders.split(['/', '\\']) {
                path.push(expand(part, book, &mut errors));
            }
        }
        let name = expand(filename, book, &mut errors);
        path.push(format!(
            "{}.{}",
            name,
            book["file"]
                .as_str()
                .unwrap_or("")
                .rsplit('.')
                .next()
                .unwrap_or("cbz")
        ));
        let to = path.join("\\");
        *counts.entry(to.to_lowercase()).or_insert(0) += 1;
        results.push(json!({"from":book["relative"],"to":to,"warnings":errors}));
    }
    for row in &mut results {
        if counts[&row["to"].as_str().unwrap().to_lowercase()] > 1 {
            row["warnings"]
                .as_array_mut()
                .unwrap()
                .push(json!("Duplicate destination"));
        }
    }
    results
}
impl Store {
    pub fn templates(&self) -> Result<[String; 2]> {
        let raw: String = self.0.query_row(
            "SELECT coalesce((SELECT value FROM settings WHERE key='templates'),'')",
            [],
            |r| r.get(0),
        )?;
        if raw.is_empty() {
            return Ok(DEFAULTS.map(String::from));
        }
        Ok(serde_json::from_str(&raw)?)
    }
    pub fn save_templates(&self, folders: &str, name: &str) -> Result<()> {
        ensure!(
            !name.trim().is_empty() && folders.len() + name.len() < 512,
            "Check template length"
        );
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES('templates',?1)",
            [json!([folders, name]).to_string()],
        )?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview() {
        let book = json!({"series":"A:B","issue":1,"pub":"X","vol":"2024","file":"x.cbr"});
        let v = plan(&[book.clone(), book.clone()], DEFAULTS[0], DEFAULTS[1]);
        assert_eq!(v[0]["to"], r"X\A-B (2024)\A-B (2024) #001.cbr");
        assert_eq!(v[1]["warnings"][0], "Duplicate destination");
        assert!(
            !plan(&[book], "../", "{title}")[0]["warnings"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
