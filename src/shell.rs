//! 탐색기/기본 브라우저 열기 (ShellExecuteW).
use std::{ffi::c_void, ptr::null};

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *const c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> isize;
}

fn execute(target: &str) -> bool {
    let wide: Vec<u16> = target.encode_utf16().chain([0]).collect();
    let code = unsafe { ShellExecuteW(null(), null(), wide.as_ptr(), null(), null(), 1) };
    code > 32
}

/// 폴더를 탐색기에서 연다.
pub fn open_folder(path: &str) -> Result<(), String> {
    if execute(path) {
        Ok(())
    } else {
        Err("탐색기에서 폴더를 열 수 없습니다.".into())
    }
}

/// 고정된 HTTPS 주소만 기본 브라우저로 연다.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") || !execute(url) {
        return Err("기본 브라우저를 열 수 없습니다.".into());
    }
    Ok(())
}
