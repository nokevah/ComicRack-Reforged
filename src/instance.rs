//! Windows session-wide guard, independent of installation folder and version.
//! The CLI never takes the GUI mutex.
use std::{ffi::c_void, ptr::null_mut};
type Handle = *mut c_void;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attrs: Handle, owner: i32, name: *const u16) -> Handle;
    fn GetLastError() -> u32;
    fn CloseHandle(h: Handle) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
    fn IsIconic(h: Handle) -> i32;
    fn ShowWindowAsync(h: Handle, cmd: i32) -> i32;
    fn SetForegroundWindow(h: Handle) -> i32;
}
pub struct Instance(Handle);
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn acquire() -> std::io::Result<Option<Instance>> {
    let name: Vec<_> = "Local\\ComicRackReforged.Desktop\0"
        .encode_utf16()
        .collect();
    // The handle keeps the named object alive until this GUI exits, even on a crash.
    let (handle, code) = unsafe {
        let h = CreateMutexW(null_mut(), 0, name.as_ptr());
        (h, GetLastError())
    };
    if handle.is_null() {
        return Err(std::io::Error::from_raw_os_error(code as i32));
    }
    let guard = Instance(handle);
    if code != 183 {
        return Ok(Some(guard));
    }
    let title: Vec<_> = "ComicRack Reforged\0".encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            if IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, 9);
            }
            SetForegroundWindow(hwnd);
        }
    }
    Ok(None)
}
