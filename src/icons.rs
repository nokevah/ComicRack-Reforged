use super::appearance::mix;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn render(svg: &str, size: u32) -> Vec<u8> {
    let tree = resvg::usvg::Tree::from_str(svg, &Default::default()).expect("embedded SVG");
    let mut pix = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pix.as_mut(),
    );
    pix.encode_png().unwrap()
}
pub fn palette_button(c: u32) -> Arc<gpui_kit::Image> {
    glyph(include_str!("../assets/palette.svg"), c)
}
pub fn settings_button(c: u32) -> Arc<gpui_kit::Image> {
    glyph(include_str!("../assets/settings.svg"), c)
}
fn glyph(source: &str, c: u32) -> Arc<gpui_kit::Image> {
    let svg = source.replace("currentColor", &format!("#{c:06x}"));
    Arc::new(gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Png,
        render(&svg, 60),
    ))
}
fn tile(c: u32) -> String {
    include_str!("../assets/Anvil-B2-icon.svg")
        .replace("#1365b1", &format!("#{:06x}", mix(c, 0xffffff, 5)))
        .replace("#0b3460", &format!("#{:06x}", mix(c, 0, 48)))
        .replace("#a2c2e0", &format!("#{:06x}", mix(c, 0xffffff, 65)))
}
#[derive(Default)]
pub struct Icons([isize; 2], Option<desktop::Worker>);
impl Icons {
    pub fn apply(&mut self, w: &gpui_kit::Window, c: u32) -> anyhow::Result<()> {
        if cfg!(test) {
            return Ok(());
        }
        if let RawWindowHandle::Win32(win) = HasWindowHandle::window_handle(w)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?
            .as_raw()
        {
            self.install(win.hwnd.get(), c)?;
            if self.1.is_none() {
                self.1 = Some(desktop::Worker::start()?);
            }
            self.1.as_mut().unwrap().set(c)?;
        }
        Ok(())
    }
    fn install(&mut self, hwnd: isize, c: u32) -> anyhow::Result<()> {
        let svg = tile(c);
        for (slot, (kind, size)) in self.0.iter_mut().zip([(ICON_SMALL, 32), (ICON_BIG, 64)]) {
            let bytes = render(&svg, size);
            // Windows copies the PNG resource. Only release handles we created,
            // never the original shared executable icon returned by WM_SETICON.
            unsafe {
                let icon = CreateIconFromResourceEx(
                    bytes.as_ptr(),
                    bytes.len() as _,
                    1,
                    0x30000,
                    size as _,
                    size as _,
                    0,
                );
                if icon.is_null() {
                    return Err(std::io::Error::last_os_error().into());
                }
                SendMessageW(hwnd as _, WM_SETICON, kind as _, icon as isize);
                if *slot != 0 {
                    DestroyIcon(*slot as _);
                }
                *slot = icon as isize;
            }
        }
        Ok(())
    }
}
impl Drop for Icons {
    fn drop(&mut self) {
        for h in self.0 {
            if h != 0 {
                unsafe {
                    DestroyIcon(h as _);
                }
            }
        }
    }
}
#[test]
fn windows_icon_changes() {
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        let mut icons = Icons::default();
        for c in [0x095fae, 0x880010, 0x303339] {
            let old = icons.0;
            icons.install(hwnd as isize, c).unwrap();
            for kind in [ICON_SMALL, ICON_BIG] {
                let h = SendMessageW(hwnd, WM_GETICON, kind as _, 0);
                assert_eq!(h, icons.0[kind as usize]);
                assert_ne!(h, old[kind as usize]);
            }
        }
        assert_ne!(render(&tile(0x880010), 32), render(&tile(0x303339), 32));
        DestroyWindow(hwnd);
    }
}

pub mod desktop {
    use super::{render, tile};
    use anyhow::Result;
    use std::{
        os::windows::ffi::OsStringExt,
        path::{Path, PathBuf},
        sync::mpsc,
        thread,
    };
    use windows::{
        Win32::{System::Com::*, UI::Shell::*},
        core::{HSTRING, Interface},
    };

    // Serialize shell updates off the UI thread. Skip superseded palette clicks.
    pub struct Worker {
        tx: Option<mpsc::Sender<u32>>,
        task: Option<thread::JoinHandle<()>>,
        last: Option<u32>,
    }
    impl Worker {
        pub fn start() -> Result<Self> {
            let (tx, rx) = mpsc::channel();
            let task = thread::Builder::new()
                .name("desktop-icon".into())
                .spawn(move || {
                    while let Ok(first) = rx.recv() {
                        let colour = rx.try_iter().last().unwrap_or(first);
                        if let Err(e) = sync(colour) {
                            eprintln!("Desktop icon unavailable: {e}");
                        }
                    }
                })?;
            Ok(Self {
                tx: Some(tx),
                task: Some(task),
                last: None,
            })
        }
        pub fn set(&mut self, c: u32) -> Result<()> {
            if self.last != Some(c) {
                self.tx.as_ref().unwrap().send(c)?;
                self.last = Some(c);
            }
            Ok(())
        }
    }
    impl Drop for Worker {
        fn drop(&mut self) {
            self.tx.take();
            if let Some(task) = self.task.take() {
                let _ = task.join();
            }
        }
    }

    fn ico(colour: u32) -> Vec<u8> {
        let svg = tile(colour);
        let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
        let mut bytes = vec![0u8; 6 + 16 * sizes.len()];
        bytes[2] = 1;
        bytes[4] = sizes.len() as u8;
        for (i, size) in sizes.into_iter().enumerate() {
            let png = render(&svg, size);
            let offset = bytes.len() as u32;
            let j = 6 + i * 16;
            // ICO represents 256 pixels with a zero dimension.
            bytes[j..j + 8].copy_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
            bytes[j + 8..j + 12].copy_from_slice(&(png.len() as u32).to_le_bytes());
            bytes[j + 12..j + 16].copy_from_slice(&offset.to_le_bytes());
            bytes.extend(png);
        }
        bytes
    }
    fn path(buf: &[u16]) -> PathBuf {
        let len = buf.iter().position(|&n| n == 0).unwrap_or(buf.len());
        std::ffi::OsString::from_wide(&buf[..len]).into()
    }
    fn apartment<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        let result = work();
        unsafe {
            CoUninitialize();
        }
        result
    }
    pub fn sync(colour: u32) -> Result<()> {
        apartment(|| unsafe {
            let dir = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
            let desktop = path(dir.as_wide());
            CoTaskMemFree(Some(dir.0.cast()));
            update(
                &desktop.join("ComicRack Reforged.lnk"),
                &std::env::current_exe()?,
                colour,
            )
        })
    }
    fn update(link: &Path, exe: &Path, colour: u32) -> Result<()> {
        if !link.is_file() {
            return Ok(());
        }
        let file = HSTRING::from(link.as_os_str());
        unsafe {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let persist: IPersistFile = shell.cast()?;
            persist.Load(&file, STGM_READWRITE)?;
            let mut buf = vec![0u16; 32768];
            shell.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
            if path(&buf).canonicalize().ok().as_ref() != Some(&exe.canonicalize()?) {
                return Ok(());
            }
            let cache = exe.with_file_name("DesktopIcons");
            std::fs::create_dir_all(&cache)?;
            // Distinct filenames prevent Explorer from reusing a stale colour.
            let icon = cache.join(format!("Reforged-{colour:06x}.ico"));
            let mut index = 0;
            shell.GetIconLocation(&mut buf, &mut index)?;
            if icon.is_file() && path(&buf) == icon && index == 0 {
                return Ok(());
            }
            if !icon.is_file() {
                let temp = icon.with_extension("tmp");
                std::fs::write(&temp, ico(colour))?;
                std::fs::rename(temp, &icon)?;
            }
            shell.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
            persist.Save(&file, true)?;
            SHChangeNotify(
                SHCNE_UPDATEITEM,
                SHCNF_PATHW,
                Some(file.as_ptr().cast()),
                None,
            );
        }
        Ok(())
    }

    #[test]
    fn follows_only_own_shortcut() -> Result<()> {
        apartment(|| unsafe {
            let dir = tempfile::tempdir()?;
            let link = dir.path().join("test.lnk");
            let exe = dir.path().join("test.exe");
            std::fs::write(&exe, [])?;
            let file = HSTRING::from(link.as_os_str());
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell.SetPath(&HSTRING::from(exe.as_os_str()))?;
            shell.cast::<IPersistFile>()?.Save(&file, true)?;
            for colour in [0x850101, 0x095fae, 0x850101] {
                update(&link, &exe, colour)?;
                let check: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                check.cast::<IPersistFile>()?.Load(&file, STGM_READ)?;
                let mut buf = vec![0u16; 1024];
                let mut index = -1;
                check.GetIconLocation(&mut buf, &mut index)?;
                let bytes = std::fs::read(path(&buf))?;
                assert_eq!(bytes, ico(colour));
                assert_eq!(bytes[4], 9);
                assert_eq!(index, 0);
            }
            let before = std::fs::read(&link)?;
            update(&link, &std::env::current_exe()?, 0x112233)?;
            assert_eq!(before, std::fs::read(link)?);
            Ok(())
        })
    }
}
