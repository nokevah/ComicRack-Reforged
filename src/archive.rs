use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::{
    collections::HashSet,
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

struct Entry {
    name: String,
    size: u64,
    crc: u32,
    index: usize,
}
fn image_file(n: &str) -> bool {
    matches!(
        n.rsplit('.').next().unwrap_or("").to_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif"
    )
}
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains([':', '\0', '\r', '\n'])
        && name
            .split('/')
            .all(|s| !matches!(s, "" | "." | "..") && !s.ends_with([' ', '.']))
}
fn seven(path: &Path, op: &str) -> Command {
    let mut c = Command::new(r"C:\Program Files\7-Zip\7z.exe");
    c.creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .args([op, "-sccUTF-8", "-p-", "-bd", "-spd"]);
    if op == "l" {
        c.args(["-slt", "-ba"]);
    } else {
        c.arg("-so");
    }
    c.arg("--").arg(path);
    c
}
fn rar_index(path: &Path) -> Result<Vec<Entry>> {
    let mut cmd = seven(path, "l");
    // Auto-detection also handles RAR5.
    let out = cmd
        .output()
        .context("Install 7-Zip x64 in Program Files for CBR")?;
    ensure!(out.status.success(), "7-Zip could not list CBR");
    let list = String::from_utf8(out.stdout)?.replace("\r\n", "\n");
    let mut entries = vec![];
    for block in list.trim().split("\n\n") {
        let get = |key: &str| {
            block
                .lines()
                .find_map(|l| l.strip_prefix(key))
                .unwrap_or("")
        };
        if get("Folder = ") == "+" || get("Attributes = ").starts_with('D') {
            continue;
        }
        ensure!(get("Encrypted = ") != "+", "Encrypted CBR");
        entries.push(Entry {
            name: get("Path = ").replace('\\', "/"),
            size: get("Size = ").parse()?,
            crc: u32::from_str_radix(get("CRC = "), 16).context("CBR requires per-file CRC")?,
            index: entries.len(),
        });
    }
    Ok(entries)
}
type Zip = ZipArchive<BufReader<File>>;
struct Archive<'a> {
    path: &'a Path,
    zip: Option<Zip>,
    entries: Vec<Entry>,
    pages: usize,
}
fn bounded(r: impl Read, e: &Entry, max: u64) -> Result<Vec<u8>> {
    ensure!(e.size <= max, "Entry too large");
    let mut v = Vec::with_capacity(e.size as usize);
    r.take(e.size + 1).read_to_end(&mut v)?;
    ensure!(
        v.len() as u64 == e.size && crc32fast::hash(&v) == e.crc,
        "Corrupt {}",
        e.name
    );
    Ok(v)
}
impl<'a> Archive<'a> {
    fn open(path: &'a Path) -> Result<Self> {
        let mut magic = [0; 4];
        File::open(path)?.read_exact(&mut magic)?;
        let (zip, entries) = if &magic == b"Rar!" {
            (None, rar_index(path)?)
        } else {
            let mut z = ZipArchive::new(BufReader::new(File::open(path)?))?;
            ensure!(z.len() <= 12000, "Too many entries");
            let mut es = vec![];
            for i in 0..z.len() {
                let f = z.by_index_raw(i)?;
                if f.is_dir() {
                    continue;
                }
                ensure!(
                    !f.is_symlink() && !f.encrypted(),
                    "Linked or encrypted member"
                );
                es.push(Entry {
                    name: f.name().replace('\\', "/"),
                    size: f.size(),
                    crc: f.crc32(),
                    index: i,
                });
            }
            (Some(z), es)
        };
        let mut names = HashSet::new();
        let mut total = 0;
        ensure!(entries.len() <= 12000, "Too many files");
        for e in &entries {
            ensure!(
                safe_name(&e.name) && names.insert(e.name.to_lowercase()),
                "Invalid or duplicate member {}",
                e.name
            );
            ensure!(e.size <= 256 * 1024 * 1024, "Oversized file");
            total += e.size;
        }
        ensure!(total < 4_000_000_000, "Archive exceeds 4 GB safety limit");
        let pages = entries.iter().filter(|e| image_file(&e.name)).count();
        ensure!(pages > 0, "No supported pages");
        Ok(Self {
            path,
            zip,
            entries,
            pages,
        })
    }
    fn read(&mut self, i: usize, max: u64) -> Result<Vec<u8>> {
        let e = &self.entries[i];
        ensure!(e.size <= max, "Entry too large");
        if let Some(z) = &mut self.zip {
            return bounded(z.by_index(e.index)?, e, max);
        }
        let mut child = seven(self.path, "e")
            .arg(e.name.replace('/', "\\"))
            .stdout(Stdio::piped())
            .spawn()?;
        let data = bounded(child.stdout.take().unwrap(), e, max);
        let status = child.wait()?;
        ensure!(status.success(), "7-Zip failed reading {}", e.name);
        data
    }
}
static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+").unwrap());
static FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(.*?)(?:\s+\((\d{4})\))?\s+#?(\d+(?:\.\d+)?[a-z]?)(?:\s+(?:Facsimile|Cover\s+\w+))?(?:\s*\(|\s*$)").unwrap()
});
fn natural(name: &str) -> String {
    NUM.replace_all(&name.to_lowercase(), |c: &regex::Captures| {
        format!("{:0>18}", &c[0])
    })
    .into_owned()
}
fn page_indices(a: &Archive<'_>) -> Vec<usize> {
    let mut pages: Vec<_> = a
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| image_file(&e.name))
        .map(|(i, _)| i)
        .collect();
    pages.sort_by_cached_key(|&i| natural(&a.entries[i].name));
    pages
}
fn scaled_image(cover: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(cover)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let image = reader.decode()?;
    let thumb = if image.width() <= width && image.height() <= height {
        image.into_rgb8()
    } else {
        image.thumbnail(width, height).to_rgb8()
    };
    let mut bytes = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 87).encode_image(&thumb)?;
    Ok(bytes)
}
pub fn page_image(path: &Path, index: usize,thumbnail:bool) -> Result<Vec<u8>> {
    let mut archive = Archive::open(path)?;
    let page = *page_indices(&archive).get(index).context("Page unavailable")?;
    let bytes = archive.read(page, 64 << 20)?;
    if thumbnail { scaled_image(bytes,168,230) } else { scaled_image(bytes, 1800, 2600) }
}
pub fn inspect(path: &Path, relative: &Path) -> Result<(Value, Vec<u8>)> {
    let mut a = Archive::open(path)?;
    let pages = page_indices(&a);
    let xml = a
        .entries
        .iter()
        .position(|e| {
            e.name
                .rsplit('/')
                .next()
                .unwrap()
                .eq_ignore_ascii_case("ComicInfo.xml")
        })
        .map(|i| a.read(i, 4 << 20))
        .transpose()?
        .unwrap_or_default();
    let doc = roxmltree::Document::parse(std::str::from_utf8(&xml).unwrap_or("")).ok();
    let field = |key: &str| {
        doc.as_ref()
            .and_then(|d| d.root_element().children().find(|n| n.has_tag_name(key)))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let front = doc
        .as_ref()
        .and_then(|d| {
            d.descendants()
                .find(|n| n.has_tag_name("Page") && n.attribute("Type") == Some("FrontCover"))
        })
        .and_then(|n| n.attribute("Image"))
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    let cover = a.read(*pages.get(front).unwrap_or(&pages[0]), 64 << 20)?;
    let bytes = scaled_image(cover, 480, 760)?;
    let stem = path.file_stem().unwrap().to_string_lossy();
    let caps = FILE.captures(&stem);
    let cap = |i| caps.as_ref().and_then(|c| c.get(i)).map(|m| m.as_str());
    let folder = relative.parent().unwrap();
    let year = field("Year")
        .or_else(|| comic_info::year(&stem))
        .unwrap_or("");
    let issue = field("Number").or_else(|| cap(3)).unwrap_or("?");
    let guess = cap(1).unwrap_or_else(|| stem.split(" (").next().unwrap_or(&stem));
    let series = guess.split(" (Vol. ").next().unwrap_or(guess);
    let parent = folder
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str());
    let publisher = match folder.file_name().and_then(|v| v.to_str()).unwrap_or("") {
        t if t.ends_with(" DC Week") => "DC Comics",
        t if t.ends_with(" Marvel Week") => "Marvel",
        t if t.ends_with(" Image Week") => "Image Comics",
        t if t.ends_with(" Week") => "Other",
        t => [Some(t), parent]
            .into_iter()
            .flatten()
            .find(|s| crate::publishers::FIVE.contains(&crate::publishers::publisher(s).as_str()))
            .unwrap_or("Other"),
    };
    let mut book = json!({"file":path.file_name().unwrap().to_string_lossy(),"series":field("Series").unwrap_or(series),
 "title":field("Title").unwrap_or(""),"writer":field("Writer").unwrap_or(""),"vol":field("Volume").or_else(||cap(2)).unwrap_or(""),
 "year":year,"issue":issue.parse::<u32>().map(|n|json!(n)).unwrap_or_else(|_|json!(issue)),
 "pub":field("Publisher").unwrap_or(publisher),
 "folder":folder.file_name().and_then(|v|v.to_str()).unwrap_or("Inbox"),"pages":a.pages.to_string(),"mb":(path.metadata()?.len() as f64/10485.76).round()/100.,
 "format":if a.zip.is_some(){"CBZ"}else{"CBR"},"metadata":doc.as_ref().is_some_and(|d|d.root_element().has_tag_name("ComicInfo")),"relative":relative});
    for &(tag,key) in EDITABLE {
        if book.get(key).is_none() && let Some(v)=field(tag){ book[key]=json!(v); }
    }
    Ok((book, bytes))
}
#[path = "comic_info.rs"]
mod comic_info;
pub(crate) use comic_info::{EDITABLE, validate_metadata};
// Stored ZIP entries use a local and central header, each carrying the filename.
pub(crate) fn estimated_cbz(path: &Path) -> Result<u64> {
    let archive = Archive::open(path)?;
    Ok(22 + archive.entries.iter().map(|e| e.size + 76 + 2 * e.name.len() as u64).sum::<u64>())
}
pub fn convert(path: &Path, output: &Path) -> Result<usize> {
    write_cbz(path, output, None)
}
pub fn publish(path: &Path, output: &Path, fields: &Value) -> Result<usize> {
    write_cbz(path, output, Some(fields))
}
fn write_cbz(path: &Path, output: &Path, metadata: Option<&Value>) -> Result<usize> {
    ensure!(!output.exists(), "Destination already exists");
    let mut a = Archive::open(path)?;
    let mut replace = None;
    let mut generated = vec![];
    if let Some(fields) = metadata {
        let mut pages = vec![];
        for (i, e) in a.entries.iter().enumerate() {
            if e.name
                .rsplit('/')
                .next()
                .unwrap()
                .eq_ignore_ascii_case("ComicInfo.xml")
            {
                ensure!(replace.replace(i).is_none(), "Multiple ComicInfo files");
            } else if image_file(&e.name) {
                ensure!(
                    !e.name
                        .split('/')
                        .any(|s| s == "__MACOSX" || s.starts_with("._")),
                    "Review Mac resource forks"
                );
                pages.push((natural(&e.name), e.size));
            }
        }
        pages.sort_by(|a, b| a.0.cmp(&b.0));
        ensure!(
            pages.windows(2).all(|w| w[0].0 != w[1].0),
            "Ambiguous page order"
        );
        let xml = match replace {
            Some(i) => a.read(i, 4 << 20)?,
            None => b"<ComicInfo/>".to_vec(),
        };
        generated = comic_info::build(
            path,
            &xml,
            fields,
            &pages.into_iter().map(|v| v.1).collect::<Vec<_>>(),
        )?;
    }
    let mut tmp = tempfile::Builder::new()
        .prefix("cbz-")
        .tempfile_in(output.parent().unwrap())?;
    {
        let mut writer = ZipWriter::new(BufWriter::with_capacity(512 * 1024, tmp.as_file_mut()));
        let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut stream = if a.zip.is_none() {
            Some(seven(path, "e").stdout(Stdio::piped()).spawn()?)
        } else {
            None
        };
        let result = (|| -> Result<()> {
            let mut buf = vec![0u8; 256 * 1024];
            for (i, e) in a.entries.iter().enumerate() {
                if Some(i) != replace {
                    writer.start_file(&e.name, opt)?;
                }
                let mut crc = crc32fast::Hasher::new();
                let mut copy = |r: &mut dyn Read| -> Result<()> {
                    let mut left = e.size;
                    while left > 0 {
                        let n = left.min(buf.len() as u64) as usize;
                        r.read_exact(&mut buf[..n])?;
                        crc.update(&buf[..n]);
                        if Some(i) != replace {
                            writer.write_all(&buf[..n])?;
                        }
                        left -= n as u64;
                    }
                    Ok(())
                };
                if let Some(z) = &mut a.zip {
                    let mut f = z.by_index(e.index)?;
                    copy(&mut f)?;
                    ensure!(f.read(&mut buf[..1])? == 0, "Invalid ZIP size");
                } else {
                    copy(stream.as_mut().unwrap().stdout.as_mut().unwrap())?;
                }
                ensure!(crc.finalize() == e.crc, "Source CRC failed: {}", e.name);
            }
            if let Some(c) = &mut stream {
                ensure!(
                    c.stdout.as_mut().unwrap().read(&mut buf[..1])? == 0,
                    "Unexpected RAR data"
                );
            }
            Ok(())
        })();
        if let Some(mut c) = stream {
            if result.is_err() {
                let _ = c.kill();
            }
            let status = c.wait()?;
            if !status.success() && result.is_ok() {
                bail!("7-Zip failed")
            }
        }
        result?;
        if metadata.is_some() {
            writer.start_file("ComicInfo.xml", opt)?;
            writer.write_all(&generated)?;
        }
        writer.finish()?.flush()?;
    }
    tmp.as_file().sync_all()?;
    {
        let mut check = ZipArchive::new(BufReader::new(File::open(tmp.path())?))?;
        if let Some(i) = replace {
            a.entries.remove(i);
        }
        if metadata.is_some() {
            a.entries.push(Entry {
                name: "ComicInfo.xml".into(),
                crc: crc32fast::hash(&generated),
                size: generated.len() as u64,
                index: 0,
            });
        }
        ensure!(check.len() == a.entries.len(), "Missing entries");
        for (i, e) in a.entries.iter().enumerate() {
            let mut f = check.by_index(i)?;
            ensure!(
                f.name() == e.name
                    && f.crc32() == e.crc
                    && std::io::copy(&mut f, &mut std::io::sink())? == e.size,
                "Output verification failed"
            );
        }
    }
    tmp.persist_noclobber(output)?;
    Ok(a.pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn make(p: &Path, name: &str) -> Result<()> {
        let mut z = ZipWriter::new(File::create(p)?);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        z.start_file(name, options)?;
        z.write_all(include_bytes!("../assets/icon.png"))?;
        z.start_file("ComicInfo.xml", options)?;
        z.write_all(b"<ComicInfo><Series>Series</Series><Number>5A</Number><Volume>2022</Volume></ComicInfo>")?;
        z.finish()?;
        Ok(())
    }
    #[test]
    fn read_only_location_relinks_only_a_verified_set() -> Result<()> {
        let db = crate::Store::fixture();
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("Series");
        let new = temp.path().join("Moved");
        std::fs::create_dir(&source)?;
        make(&source.join("First.cbz"),"cover.png")?;
        make(&source.join("Second.cbz"),"cover.png")?;
        let inbox = db.folder()?;
        let progress = |_: usize, _: usize, _: &str| {};
        db.scan_library(&source,&progress)?;
        assert_eq!(db.folder()?,inbox);
        let books = db.call("books",&[])?;
        let id = books[0]["id"].to_string();
        db.call("favorite",&[id.clone(),"true".into()])?;
        assert!(db.publisher_preview(&db.rules()?)?.is_empty());
        assert!(db.scan_library(temp.path(),&progress).is_err());
        std::fs::rename(&source,&new)?;
        assert!(db.scan_library(&source,&progress).is_err());
        let second = new.join("Second.cbz");
        let backup = temp.path().join("safe");
        std::fs::rename(&second,&backup)?;
        assert!(db.relink_library(&source,&new,&progress).is_err());
        let mut bytes = std::fs::read(&backup)?;
        bytes[0] ^= 1;
        std::fs::write(&second,bytes)?;
        std::fs::File::options().write(true).open(&second)?.set_modified(backup.metadata()?.modified()?)?;
        assert!(db.relink_library(&source,&new,&progress).is_err());
        assert_eq!(db.call("books",&[])?[0]["path"],books[0]["path"]);
        std::fs::remove_file(&second)?;
        std::fs::rename(backup,&second)?;
        assert_eq!(db.relink_library(&source,&new,&progress)?["relinked"],2);
        let after = db.call("books",&[])?;
        assert_eq!(after[0]["id"].to_string(),id);
        assert_eq!(after[0]["favorite"],true);
        assert_eq!(db.scan_library(&new,&progress)?["cached"],2);
        db.detach_library(&new)?;
        assert!(second.exists());
        assert!(db.call("books",&[])?.as_array().unwrap().is_empty());
        db.scan_library(&new,&progress)?;
        assert_eq!(db.call("books",&[])?[0]["favorite"],true);
        Ok(())
    }

    #[test]
    fn pinned_locations_preserve_siblings_and_scope_publisher_cleanup() -> Result<()> {
        let root = crate::catalog::data()?;
        crate::catalog::directory(&root)?;
        let inbox = root.join("Inbox");
        crate::catalog::directory(&inbox)?;
        let dir = tempfile::tempdir_in(&inbox)?;
        let open = || crate::Store::init(rusqlite::Connection::open(dir.path().join("test.db"))?, "[]");
        let db = open()?;
        let a = dir.path().join("Run");
        let b = dir.path().join("Run2");
        std::fs::create_dir(&a)?;
        std::fs::create_dir(&b)?;
        make(&a.join("First.cbz"), "cover.png")?;
        make(&b.join("Second.cbz"), "cover.png")?;
        let report = |_: usize, _: usize, _: &str| {};
        db.scan(Some(&a), &report)?;
        let first = db.call("books", &[])?[0]["id"].clone();
        db.keep_current_location(true)?;
        assert_eq!(db.scan(Some(&b), &report)?["indexed"], 1);
        db.keep_current_location(true)?;
        drop(db);
        let db = open()?;
        assert_eq!(db.library_locations()?, vec![a.clone(), b.clone()]);
        let offline = dir.path().join("offline");
        std::fs::rename(&a, &offline)?;
        assert!(db.scan(Some(&a), &report).is_err());
        assert_eq!(db.scan(None, &report)?["cached"], 1);
        assert_eq!(db.call("books", &[])?.as_array().unwrap().len(), 2);
        std::fs::rename(&offline, &a)?;
        assert!(db.inactive_books()?.contains(&first.as_i64().unwrap()));
        assert_eq!(db.publisher_preview(&db.rules()?)?.len(), 1);
        assert!(db.scan(Some(dir.path()), &report).is_err());
        assert_eq!(db.folder()?, b);
        assert_eq!(db.scan(Some(&a), &report)?["cached"], 1);
        assert_eq!(db.call("books", &[])?[0]["id"], first);
        db.keep_current_location(false)?;
        assert_eq!(db.scan(Some(&b), &report)?["cached"], 1);
        assert_eq!(db.call("books", &[])?.as_array().unwrap().len(), 1);
        assert!(a.join("First.cbz").is_file());
        Ok(())
    }

    #[test]
    fn watched_inbox_and_reversible_conversion() -> Result<()> {
        let db = crate::Store::fixture();
        let root = crate::catalog::data()?;
        crate::catalog::directory(&root)?;
        let inbox = root.join("Inbox");
        crate::catalog::directory(&inbox)?;
        let dir = tempfile::tempdir_in(&inbox)?;
        let folder = dir.path();
        let src = folder.join("Sample.cbr");
        let dst = src.with_extension("cbz");
        let report = |_: usize, _: usize, _: &str| {};
        assert!(!db.watching());
        db.set_watching(true)?;
        db.scan(Some(folder), &report)?;
        assert!(db.import_changes()?.is_none());
        make(&src,"cover.png")?;
        assert!(db.import_changes()?.is_some());
        db.scan(None, &report)?;
        assert!(db.import_changes()?.is_none());
        let id=db.call("books",&[])?[0]["id"].as_i64().unwrap();
        let stamp=crate::catalog::fingerprint(&src)?;
        let comparison=db.compare_copies(&[(id,stamp.clone())],&report)?;
        assert_eq!(comparison["comparison"][id.to_string()]["digest"].as_str().unwrap().len(),64);
        assert!(db.compare_copies(&[(id,"different".into())],&report).is_err());
        assert!(db.issue_page(id,&stamp,0)?.starts_with(&[255,216]));
        assert!(db.issue_page(id,&stamp,1).is_err());
        assert!(db.issue_page(id,"old",0).is_err());
        let place = r#"{"page":0,"bookmarks":[0]}"#;
        db.save_reading_settings(id,&stamp,place)?;
        assert!(db.save_reading_settings(id,"old","{}").is_err());
        assert_eq!(db.reading_settings(id)?,place);
        assert!(db.save_progress(id,"old",place,true).is_err());
        assert_eq!(db.call("books",&[])?[0]["read"],false);
        db.save_progress(id,&stamp,r#"{"page":3,"bookmarks":[1]}"#,true)?;
        assert_eq!(db.call("books",&[])?[0]["read"],true);
        db.mark_books(&[(id,stamp.clone())],false,false)?;
        let state:serde_json::Value=serde_json::from_str(&db.reading_settings(id)?)?;
        assert_eq!(state["page"],0);
        assert_eq!(state["bookmarks"][0],1);
        let bytes=std::fs::read(&src)?;
        std::fs::write(&dst,b"conflict")?;
        assert_eq!(db.convert_in_place(&[id],&report)?["converted"],0);
        assert_eq!(std::fs::read(&dst)?,b"conflict");
        std::fs::rename(&dst,folder.join("unrelated.txt"))?;
        assert_eq!(db.convert_in_place(&[id],&report)?["converted"],1);
        assert!(db.import_changes()?.is_none());
        assert_eq!(db.call("books",&[])?[0]["id"],id);
        let record=db.removed()?[0].0;
        assert!(record<0 && !src.exists() && dst.exists());
        db.restore_book(record)?;
        assert_eq!(std::fs::read(&src)?,bytes);
        assert!(dst.exists() && db.import_changes()?.is_some());
        Ok(())
    }
    #[test]
    fn original_policies_and_estimate() -> Result<()> {
        use crate::Original::*;
        for policy in [Keep,Delete,Recycle] {
            let db=crate::Store::fixture();
            db.set_original_policy(policy)?;
            assert_eq!(db.original_policy(),policy);
            let root=crate::catalog::data()?;
            crate::catalog::directory(&root)?;
            let inbox=root.join("Inbox");
            crate::catalog::directory(&inbox)?;
            let dir=tempfile::tempdir_in(&inbox)?;
            let src=dir.path().join("Original.cbr");
            let dst=src.with_extension("cbz");
            let report=|_:usize,_:usize,_:&str| {};
            make(&src,"cover.png")?;
            let original=std::fs::read(&src)?;
            db.scan(Some(dir.path()),&report)?;
            let id=db.call("books",&[])?[0]["id"].as_i64().unwrap();
            let space=db.conversion_space(&[id])?;
            assert_eq!(space.source,original.len() as u64);
            assert_eq!(space.needed(policy),space.output);
            std::fs::write(&dst,b"existing file")?;
            assert_eq!(db.conversion_space(&[id])?.skipped,1);
            assert_eq!(db.convert_with_policy(&[id],policy,&report)?["converted"],0);
            assert_eq!(std::fs::read(&src)?,original);
            std::fs::rename(&dst,dir.path().join("conflict.txt"))?;
            assert_eq!(db.convert_with_policy(&[id],policy,&report)?["converted"],1);
            assert_eq!(dst.metadata()?.len(),space.output);
            assert_eq!(src.exists(),policy==Keep);
            assert!(db.import_changes()?.is_none());
            db.scan(None,&report)?;
            assert_eq!(db.call("books",&[])?.as_array().unwrap().len(),1);
            if policy==Recycle {db.restore_book(db.removed()?[0].0)?;}
            assert!(db.removed()?.is_empty());
            if policy!=Delete {assert_eq!(std::fs::read(&src)?,original);}
        }
        Ok(())
    }
    #[test]
    fn repack_and_no_clobber() -> Result<()> {
        let d = tempfile::tempdir()?;
        let src = d.path().join("original.zip");
        let out = d.path().join("result.cbz");
        make(&src, "nested/page 1.png")?;
        let (book, cover) = inspect(&src, Path::new("X/Y/test.zip"))?;
        assert_eq!(book["issue"], "5A");
        assert_eq!(book["vol"], "2022");
        assert!(cover.starts_with(&[255, 216]));
        assert_eq!(convert(&src, &out)?, 1);
        let bytes = std::fs::read(&out)?;
        assert!(convert(&src, &out).is_err());
        assert_eq!(bytes, std::fs::read(&out)?);
        Ok(())
    }
    #[test]
    fn reject_bad_archive() -> Result<()> {
        let d = tempfile::tempdir()?;
        let src = d.path().join("original.zip");
        let out = d.path().join("result.cbz");
        make(&src, "../page.jpg")?;
        assert!(convert(&src, &out).is_err());
        make(&src, "page.jpg")?;
        let mut bytes = std::fs::read(&src)?;
        bytes[155] ^= 1;
        std::fs::write(&src, bytes)?;
        assert!(convert(&src, &out).is_err());
        assert!(!out.exists());
        assert_eq!(d.path().read_dir()?.count(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod metadata_integration {
    use super::*;
    #[test]
    fn nested_xml_and_natural_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for duplicate in [true, false] {
            let src = dir.path().join("Demo #1.cbz");
            let output = dir.path().join("out.cbz");
            let mut zip = ZipWriter::new(File::create(&src)?);
            let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (name, data) in [
                ("folder/10.jpg", "ten"),
                ("folder/2.jpg", "second"),
                (
                    "folder/COMICINFO.xml",
                    "<ComicInfo><Number>1A</Number></ComicInfo>",
                ),
                ("extra.txt", "extra"),
            ] {
                zip.start_file(name, opt)?;
                zip.write_all(data.as_bytes())?;
            }
            if duplicate {
                zip.start_file("ComicInfo.xml", opt)?;
                zip.write_all(b"<ComicInfo/>")?;
            }
            drop(zip.finish()?);
            let result = publish(&src, &output, &Value::Null);
            if duplicate {
                assert!(result.is_err() && !output.exists());
                continue;
            }
            assert_eq!(result?, 2);
            let mut checked = ZipArchive::new(File::open(output)?)?;
            assert_eq!(checked.len(), 4);
            assert!(checked.by_name("folder/COMICINFO.xml").is_err());
            let mut xml = String::new();
            checked.by_name("ComicInfo.xml")?.read_to_string(&mut xml)?;
            assert!(
                xml.contains("<Number>1A</Number>") && xml.contains("Image=\"0\" ImageSize=\"6\"")
            );
        }
        Ok(())
    }
}

#[test]
fn issue_number_after_numeric_titles() {
    for (filename, title, num) in [
        (
            "Vampire on Aisle 6 01 (of 03) (2026)",
            "Vampire on Aisle 6",
            "01",
        ),
        ("Cruel Kingdom 2 004 (2026)", "Cruel Kingdom 2", "004"),
        (
            "Gargoyles - Winter Special 2026 001 (2026)",
            "Gargoyles - Winter Special 2026",
            "001",
        ),
    ] {
        let m = FILE.captures(filename).unwrap();
        assert_eq!(&m[1], title);
        assert_eq!(&m[3], num);
    }
}

pub(crate) fn cover_resolution(path:&Path)->Result<(u32,u32)>{
    let mut archive=Archive::open(path)?;
    let index=*page_indices(&archive).first().context("Missing cover")?;
    let bytes=archive.read(index,64<<20)?;
    Ok(image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?.into_dimensions()?)
}
