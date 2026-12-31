use crate::archive;
use anyhow::{Result, ensure};
use rayon::prelude::*;
use serde_json::Value;
use std::{
    fs,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, PathBuf, Prefix},
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        folder: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
}
fn kind(path: &Path) -> u32 {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return 0;
    };
    match prefix.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => 4,
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let root = [letter as u16, 58, 92, 0];
            // SAFETY: NUL-terminated drive root lives through the call.
            unsafe { GetDriveTypeW(root.as_ptr()) }
        }
        _ => 0,
    }
}
pub(crate) fn capacity(path: &Path) -> u64 {
    if kind(path) != 3 {
        return 0;
    }
    let buf: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut bytes = 0;
    // SAFETY: live UTF-16 buffer, writable result and two optional null outputs.
    if unsafe {
        GetDiskFreeSpaceExW(
            buf.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        0
    } else {
        bytes
    }
}
pub fn choose(request: &str, network: bool, available: u64, required: u64) -> Result<&'static str> {
    Ok(match request {
        "direct" => "direct",
        "auto" if !network || available < required => "direct",
        "auto" => "pipeline",
        "pipeline" | "local" => {
            ensure!(
                available >= required,
                "Staging needs {required} bytes free on a fixed local temp drive. Use Auto or Direct."
            );
            if request == "local" {
                "local"
            } else {
                "pipeline"
            }
        }
        _ => anyhow::bail!("Expected auto, direct, local or pipeline"),
    })
}
pub struct Task {
    pub input: PathBuf,
    pub output: PathBuf,
    pub fields: Option<Value>,
}
impl Task {
    fn convert(&self, src: &Path, dst: &Path) -> Result<usize> {
        if let Some(f) = &self.fields {
            archive::publish(src, dst, f)
        } else {
            archive::convert(src, dst)
        }
    }
    fn stage(&self) -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join(self.input.file_name().unwrap());
        ensure!(
            fs::copy(&self.input, src)? == self.input.metadata()?.len(),
            "Short download"
        );
        Ok(dir)
    }
    fn local(&self, dir: &tempfile::TempDir) -> Result<usize> {
        self.convert(
            &dir.path().join(self.input.file_name().unwrap()),
            &dir.path().join("out.cbz.tmp"),
        )
    }
    fn upload(&self, dir: &tempfile::TempDir, pages: usize) -> Result<usize> {
        use std::io::{Read, Write};
        let mut temp = tempfile::NamedTempFile::new_in(self.output.parent().unwrap())?;
        let mut file = fs::File::open(dir.path().join("out.cbz.tmp"))?;
        let mut buf = vec![0; 1024 * 1024];
        let mut crc = crc32fast::Hasher::new();
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            crc.update(&buf[..n]);
            temp.write_all(&buf[..n])?;
        }
        temp.as_file().sync_all()?;
        let mut check = crc32fast::Hasher::new();
        let mut saved = fs::File::open(temp.path())?;
        loop {
            let n = saved.read(&mut buf)?;
            if n == 0 {
                break;
            }
            check.update(&buf[..n]);
        }
        ensure!(
            saved.metadata()?.len() == file.metadata()?.len() && crc.finalize() == check.finalize(),
            "Upload mismatch"
        );
        drop(saved);
        temp.persist_noclobber(&self.output)?;
        Ok(pages)
    }
}
pub fn plan(
    request: &str,
    src: &Path,
    dst: &Path,
    workers: usize,
    max_input: u64,
) -> Result<&'static str> {
    let network = kind(src) == 4 || kind(dst) == 4;
    let free = if request == "direct" || (request == "auto" && !network) {
        0
    } else {
        capacity(&std::env::temp_dir())
    };
    // Reserve up to the unpacked limit plus headers per worker, and 1 GiB headroom.
    let reserve = max_input
        .saturating_add(4_300_000_000)
        .saturating_mul(workers as u64)
        .saturating_add(1 << 30);
    choose(request, network, free, reserve)
}
pub fn execute(
    tasks: Vec<Result<Task>>,
    mode: &str,
    workers: usize,
    report: impl Fn(usize) + Sync,
) -> Vec<Result<usize>> {
    if mode != "local" {
        return tasks
            .into_par_iter()
            .enumerate()
            .map(|(i, t)| {
                let result = t.and_then(|t| {
                    if mode == "pipeline" {
                        let dir = t.stage()?;
                        t.upload(&dir, t.local(&dir)?)
                    } else {
                        t.convert(&t.input, &t.output)
                    }
                });
                report(i);
                result
            })
            .collect();
    }
    let mut all = vec![];
    let mut iter = tasks.into_iter().enumerate();
    loop {
        let batch: Vec<_> = iter.by_ref().take(workers).collect();
        if batch.is_empty() {
            break;
        }
        let downloaded: Vec<_> = batch
            .into_par_iter()
            .map(|(i, r)| (i, r.and_then(|t| Ok((t.stage()?, t)))))
            .collect();
        let ready: Vec<_> = downloaded
            .into_par_iter()
            .map(|(i, r)| (i, r.and_then(|(dir, t)| Ok((t.local(&dir)?, dir, t)))))
            .collect();
        let done: Vec<_> = ready
            .into_par_iter()
            .map(|(i, r)| {
                let result = r.and_then(|(n, dir, t)| t.upload(&dir, n));
                report(i);
                result
            })
            .collect();
        all.extend(done);
    }
    all
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routing() -> Result<()> {
        assert_eq!(kind(Path::new(r"\\server\share\input")), 4);
        assert_eq!(kind(Path::new(r"\\?\UNC\server\share")), 4);
        assert_eq!(choose("auto", false, 500, 100)?, "direct");
        assert_eq!(choose("auto", true, 500, 100)?, "pipeline");
        assert_eq!(choose("auto", true, 5, 100)?, "direct");
        assert_eq!(choose("direct", true, 500, 100)?, "direct");
        assert!(choose("local", false, 10, 100).is_err());
        Ok(())
    }
}
