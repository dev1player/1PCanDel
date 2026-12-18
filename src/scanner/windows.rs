use crate::model::Drive;
use std::{
    ffi::{c_void, OsString},
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
};
#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetThreadErrorMode() -> u32;
    fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32;
    fn QueryDosDeviceW(name: *const u16, target: *mut u16, len: u32) -> u32;
    fn GetDiskFreeSpaceExW(
        root: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn GetVolumeInformationW(
        root: *const u16,
        name: *mut u16,
        name_len: u32,
        serial: *mut u32,
        max_component: *mut u32,
        flags: *mut u32,
        filesystem: *mut u16,
        fs_len: u32,
    ) -> i32;
}
pub struct Quiet(Option<u32>);
impl Quiet {
    pub fn new() -> Self {
        unsafe {
            let old = GetThreadErrorMode();
            Self((SetThreadErrorMode(old | 1, null_mut()) != 0).then_some(old))
        }
    }
}
impl Drop for Quiet {
    fn drop(&mut self) {
        if let Some(old) = self.0 {
            unsafe {
                SetThreadErrorMode(old, null_mut());
            }
        }
    }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
fn decode(value: &[u16]) -> Option<String> {
    let len = value
        .iter()
        .position(|&item| item == 0)
        .unwrap_or(value.len());
    (len != 0).then(|| String::from_utf16_lossy(&value[..len]))
}
fn kind(id: &str) -> Option<&'static str> {
    let root = wide(&format!("{id}\\"));
    let label = match unsafe { GetDriveTypeW(root.as_ptr()) } {
        2 => "이동식 디스크",
        3 => "로컬 디스크",
        5 => "광학 드라이브",
        6 => "RAM 디스크",
        _ => return None,
    };
    // Path aliases (SUBST) must not bypass the checks on each physical ancestor.
    let mut target = [0; 1024];
    let name = wide(id);
    let size = unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
    decode(&target[..size as usize]).filter(|value| value.starts_with("\\Device\\"))?;
    Some(label)
}
pub fn is_local(id: &str) -> bool {
    kind(id).is_some()
}

pub fn extended(path: &Path) -> PathBuf {
    let mut full = OsString::from("\\\\?\\");
    full.push(path);
    full.into()
}
pub fn list_drives() -> Result<Vec<Drive>, String> {
    let _quiet = Quiet::new();
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err("드라이브 목록을 읽을 수 없습니다. 목록을 새로고침해 주세요.".into());
    }
    let mut drives = Vec::new();
    for i in 0..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let id = format!("{}:", char::from(b'A' + i));
        let Some(_) = kind(&id) else {
            continue;
        };
        let root = wide(&format!("{id}\\"));
        let (mut total, mut free) = (0, 0);
        let usage =
            unsafe { GetDiskFreeSpaceExW(root.as_ptr(), null_mut(), &mut total, &mut free) != 0 };
        let (mut name, mut filesystem) = ([0; 261], [0; 261]);
        let volume = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                null_mut(),
                null_mut(),
                null_mut(),
                filesystem.as_mut_ptr(),
                filesystem.len() as u32,
            ) != 0
        };
        drives.push(Drive {
            id,
            name: volume
                .then(|| decode(&name))
                .flatten()
                .unwrap_or_default(),
            total: usage.then_some(total),
            used: usage.then_some(total.saturating_sub(free)),
            fs: volume.then(|| decode(&filesystem)).flatten(),
        });
    }
    Ok(drives)
}
pub fn pin(path: &Path) -> io::Result<Vec<File>> {
    let mut parts = path.components();
    let (Some(Component::Prefix(prefix)), Some(Component::RootDir)) = (parts.next(), parts.next())
    else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let id = prefix
        .as_os_str()
        .to_str()
        .ok_or(io::ErrorKind::InvalidInput)?;
    let bytes = id.as_bytes();
    if bytes.len() != 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Extended paths avoid Windows silently trimming names ending in a period/space.
    let mut current = PathBuf::from(format!("\\\\?\\{id}\\"));
    let mut files = vec![open_pinned(&current)?];
    for part in parts {
        let Component::Normal(part) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        current.push(part);
        files.push(open_pinned(&current)?);
    }
    Ok(files)
}
fn open_pinned(path: &Path) -> io::Result<File> {
    // READ_ATTRIBUTES, OPEN_REPARSE_POINT and BACKUP_SEMANTICS, without write/delete sharing.
    let handle = OpenOptions::new()
        .access_mode(0x80)
        .share_mode(1)
        .custom_flags(0x0020_0000 | 0x0200_0000)
        .open(path)?;
    let attrs = handle.metadata()?.file_attributes();
    if attrs & 0x400 != 0 || attrs & 0x10 == 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(handle)
}

// ---------------------------------------------------------------------------------------------
// 빠른 폴더 목록 읽기
//
// std::fs::read_dir 는 항목마다 이름 문자열을 만들어 돌려준다. 파일이 수백만 개면 그 할당만으로도
// 오래 걸린다. 여기서는 폴더 핸들을 열어 GetFileInformationByHandleEx(FileFullDirectoryInfo) 로
// 256KB 씩 한꺼번에 받고, 버퍼 안에서 크기/속성만 읽는다. 이름은 하위 폴더일 때만 문자열로 바꾼다.
// 이 정보는 디렉터리 항목에 이미 들어 있어서 파일마다 따로 조회할 필요가 없고, 관리자 권한도 필요 없다.
// ---------------------------------------------------------------------------------------------
#[link(name = "kernel32")]
extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *mut c_void,
        disposition: u32,
        flags: u32,
        template: *mut c_void,
    ) -> isize;
    fn GetFileInformationByHandleEx(handle: isize, class: i32, info: *mut c_void, size: u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
    fn GetLastError() -> u32;
}

const FILE_LIST_DIRECTORY: u32 = 0x0001;
const FILE_SHARE_ALL: u32 = 0x0007;
const OPEN_EXISTING: u32 = 3;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FULL_DIRECTORY_INFO: i32 = 14;
const FILE_FULL_DIRECTORY_RESTART_INFO: i32 = 15;
const ERROR_NO_MORE_FILES: u32 = 18;
/// FILE_FULL_DIR_INFO 에서 이름 앞까지의 크기 (EaSize 까지)
const ENTRY_HEADER: usize = 68;

/// 8바이트 정렬이 필요한 버퍼 (256KB). 작업 스레드마다 하나씩 쓴다.
pub const DIR_BUFFER_WORDS: usize = 32 * 1024;

struct Handle(isize);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "unexpected directory buffer")
}

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// 폴더 안의 항목마다 `visit(이름(UTF-16LE 바이트), 속성, 크기)` 를 부른다. ("." 와 ".." 는 건너뜀)
/// 폴더를 열 수 없거나 읽다가 실패하면 Err — 호출한 쪽에서 이미 받은 값은 버리고 느린 방법으로 다시 읽는다.
pub fn read_dir_fast(
    path: &Path,
    buffer: &mut [u64],
    cancel: &AtomicBool,
    mut visit: impl FnMut(&[u8], u32, u64),
) -> io::Result<()> {
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let raw = unsafe {
        CreateFileW(
            name.as_ptr(),
            FILE_LIST_DIRECTORY,
            FILE_SHARE_ALL,
            null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        )
    };
    if raw == -1 {
        return Err(io::Error::last_os_error());
    }
    let handle = Handle(raw);
    let capacity = buffer.len() * 8;
    let mut class = FILE_FULL_DIRECTORY_RESTART_INFO;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let ok = unsafe {
            GetFileInformationByHandleEx(handle.0, class, buffer.as_mut_ptr() as *mut c_void, capacity as u32)
        };
        class = FILE_FULL_DIRECTORY_INFO;
        if ok == 0 {
            let code = unsafe { GetLastError() };
            if code == ERROR_NO_MORE_FILES {
                return Ok(());
            }
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        let bytes: &[u8] =
            unsafe { std::slice::from_raw_parts(buffer.as_ptr() as *const u8, capacity) };
        let mut offset = 0usize;
        loop {
            if offset + ENTRY_HEADER > capacity {
                return Err(invalid());
            }
            let next = read_u32(bytes, offset) as usize;
            let size = i64::from_le_bytes([
                bytes[offset + 40],
                bytes[offset + 41],
                bytes[offset + 42],
                bytes[offset + 43],
                bytes[offset + 44],
                bytes[offset + 45],
                bytes[offset + 46],
                bytes[offset + 47],
            ]);
            let attributes = read_u32(bytes, offset + 56);
            let name_len = read_u32(bytes, offset + 60) as usize;
            let start = offset + ENTRY_HEADER;
            let end = start + name_len;
            if end > capacity {
                return Err(invalid());
            }
            let entry_name = &bytes[start..end];
            let dot = entry_name == &[b'.', 0][..] || entry_name == &[b'.', 0, b'.', 0][..];
            if !dot {
                visit(entry_name, attributes, size.max(0) as u64);
            }
            if next == 0 {
                break;
            }
            offset += next;
        }
    }
}

/// UTF-16LE 바이트 → 문자열 (하위 폴더 이름용)
pub fn decode_name(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod fast_tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn fast_reader_matches_std() {
        let root = std::env::temp_dir().join(format!("candel-fast-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("한글 폴더").join("sub")).unwrap();
        std::fs::write(root.join("a.bin"), vec![0u8; 1234]).unwrap();
        std::fs::write(root.join("b.bin"), vec![0u8; 100]).unwrap();
        std::fs::write(root.join("한글 폴더").join("c.bin"), vec![0u8; 7]).unwrap();

        let mut buffer = vec![0u64; DIR_BUFFER_WORDS];
        let stop = AtomicBool::new(false);
        let (mut dirs, mut files, mut total) = (Vec::new(), 0usize, 0u64);
        read_dir_fast(&root, &mut buffer, &stop, |name, attrs, size| {
            if attrs & 0x10 != 0 {
                dirs.push(decode_name(name));
            } else {
                files += 1;
                total += size;
            }
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(dirs, vec!["한글 폴더".to_string()]);
        assert_eq!(files, 2);
        assert_eq!(total, 1334);
    }
}
