use crate::model::Folder;
#[cfg(windows)]
use std::path::Path;
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Condvar, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};
pub struct ScanResult {
    pub folders: Vec<Folder>,
    pub total: u64,
    pub processed: u64,
    pub skipped: u64,
}
#[cfg(windows)]
#[path = "scanner/windows.rs"]
mod windows;
#[cfg(windows)]
pub use windows::list_drives;
const INVALID_PATH: &str = "선택한 드라이브 내의 올바른 절대 폴더 경로를 입력해 주세요.";
const ACCESS: &str =
    "범위를 읽을 수 없습니다. 경로, 장치 연결, 잠금 또는 읽기 권한을 확인해 주세요.";
fn normalize(drive: &str, input: &str) -> Result<String, String> {
    let letters = drive.as_bytes();
    if letters.len() != 2 || !letters[0].is_ascii_alphabetic() || letters[1] != b':' {
        return Err(INVALID_PATH.into());
    }
    let root = format!("{}\\", drive.to_ascii_uppercase());
    if input.trim().is_empty() {
        return Ok(root);
    }
    let input = input.trim_start().replace('/', "\\");
    if !input
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(&root))
    {
        return Err(INVALID_PATH.into());
    }
    let mut path = root;
    for part in input[3..].split('\\').filter(|part| !part.is_empty()) {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        let device = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(*prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
        if part.ends_with(['.', ' '])
            || device
            || part
                .chars()
                .any(|c| c.is_control() || ":*?\"<>|".contains(c))
        {
            return Err(INVALID_PATH.into());
        }
        if !path.ends_with('\\') {
            path.push('\\');
        }
        path.push_str(part);
    }
    Ok(path)
}
#[cfg(windows)]
pub fn prepare(drive: &str, input: &str) -> Result<String, String> {
    let path = normalize(drive, input)?;
    let _quiet = windows::Quiet::new();
    if !windows::is_local(&path[..2]) {
        return Err("연결된 로컬 드라이브를 선택해 주세요.".into());
    }
    // Validation is repeated while scanning; reopening a path alone is not authorization.
    windows::pin(Path::new(&path)).map_err(|_| ACCESS.to_owned())?;
    Ok(path)
}
fn is_link(info: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        info.file_attributes() & 0x400 != 0 || info.file_type().is_symlink()
    }
    #[cfg(not(windows))]
    info.file_type().is_symlink()
}
struct Shared {
    folders: Vec<Folder>,
    queue: Vec<(PathBuf, Option<usize>)>,
    /// 지금 폴더를 읽고 있는 작업 스레드 수 (0 이고 큐가 비면 끝)
    active: usize,
    total: u64,
    root_failed: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 여러 스레드가 폴더 단위로 일을 나눠 읽는다.
/// 폴더당 잠금은 결과를 합칠 때 한 번뿐이고, 파일 목록 읽기는 잠금 밖에서 병렬로 진행한다.
pub fn scan<R: Fn(u64, u64) + Sync>(
    path: &str,
    cancel: &AtomicBool,
    report: R,
) -> Result<ScanResult, String> {
    #[cfg(windows)]
    let _quiet = windows::Quiet::new();
    #[cfg(windows)]
    if !path.get(..2).is_some_and(windows::is_local) {
        return Err(ACCESS.into());
    }
    // 시작 폴더는 스캔이 끝날 때까지 잡아 두어 중간에 교체되지 않게 한다.
    // (하위 폴더는 링크/정션을 따라가지 않으므로 폴더마다 다시 잡지 않는다.)
    #[cfg(windows)]
    let _root_pin = windows::pin(Path::new(path)).map_err(|_| ACCESS.to_owned())?;

    let shared = Mutex::new(Shared {
        folders: Vec::new(),
        queue: vec![(PathBuf::from(path), None)],
        active: 0,
        total: 0,
        root_failed: false,
    });
    let wake = Condvar::new();
    let processed = AtomicU64::new(0);
    let skipped = AtomicU64::new(0);
    let threads = thread::available_parallelism()
        .map_or(8, |n| n.get() * 2)
        .clamp(8, 24);
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| worker(&shared, &wake, cancel, &processed, &skipped, &report));
        }
    });

    let mut state = lock(&shared);
    if state.root_failed {
        return Err(ACCESS.into());
    }
    let mut result = ScanResult {
        folders: std::mem::take(&mut state.folders),
        total: state.total,
        processed: processed.load(Ordering::Relaxed),
        skipped: skipped.load(Ordering::Relaxed),
    };
    drop(state);
    // 자식은 항상 부모보다 뒤에 있으므로 뒤에서부터 올려 더하면 하위 합계가 된다.
    for i in (0..result.folders.len()).rev() {
        if let Some(parent) = result.folders[i].parent_id {
            result.folders[parent - 1].size = result.folders[parent - 1]
                .size
                .saturating_add(result.folders[i].size);
        }
        if result.total != 0 {
            result.folders[i].ratio = result.folders[i].size as f64 * 100.0 / result.total as f64;
        }
    }
    report(result.processed, result.skipped);
    Ok(result)
}

fn worker<R: Fn(u64, u64) + Sync>(
    shared: &Mutex<Shared>,
    wake: &Condvar,
    cancel: &AtomicBool,
    processed: &AtomicU64,
    skipped: &AtomicU64,
    report: &R,
) {
    #[cfg(windows)]
    let _quiet = windows::Quiet::new();
    #[cfg(windows)]
    let mut buffer = vec![0u64; windows::DIR_BUFFER_WORDS];
    let mut last_report = Instant::now();
    loop {
        // 1) 할 일 하나 가져오기
        let (directory, parent) = {
            let mut state = lock(shared);
            loop {
                if cancel.load(Ordering::Relaxed) {
                    wake.notify_all();
                    return;
                }
                if let Some(item) = state.queue.pop() {
                    state.active += 1;
                    break item;
                }
                if state.active == 0 {
                    wake.notify_all();
                    return;
                }
                state = wake
                    .wait_timeout(state, Duration::from_millis(50))
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .0;
            }
        };

        // 2) 잠금 없이 폴더 읽기
        #[cfg(windows)]
        let target = windows::extended(&directory);
        #[cfg(not(windows))]
        let target = directory.clone();
        let mut subdirs: Vec<(String, PathBuf)> = Vec::new();
        let mut files_size = 0u64;
        let mut seen = 0u64;
        let mut skipped_here = 0u64;
        let mut failed = false;

        // 빠른 길: 폴더 핸들에서 큰 버퍼로 한꺼번에 읽는다 (파일 이름은 만들지 않는다).
        #[cfg(windows)]
        let fast_done = windows::read_dir_fast(&target, &mut buffer, cancel, |name, attributes, size| {
            seen += 1;
            if attributes & 0x400 != 0 {
                skipped_here += 1; // 링크/정션은 따라가지 않는다
            } else if attributes & 0x10 != 0 {
                let name = windows::decode_name(name);
                let path = directory.join(&name);
                subdirs.push((name, path));
            } else {
                files_size = files_size.saturating_add(size);
            }
        })
        .is_ok();
        #[cfg(not(windows))]
        let fast_done = false;

        // 느린 길(예외 상황용): 빠른 길이 실패하면 받아 둔 값을 버리고 std 로 다시 읽는다.
        if !fast_done {
            subdirs.clear();
            files_size = 0;
            seen = 0;
            skipped_here = 0;
            match fs::read_dir(&target) {
                Err(_) => failed = true,
                Ok(entries) => {
                    for entry in entries {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        seen += 1;
                        match entry.and_then(|entry| entry.metadata().map(|info| (entry, info))) {
                            Ok((entry, info)) if !is_link(&info) && info.is_dir() => {
                                let name = entry.file_name();
                                subdirs.push((
                                    name.to_string_lossy().into_owned(),
                                    directory.join(&name),
                                ));
                            }
                            Ok((_, info)) if !is_link(&info) && info.is_file() => {
                                files_size = files_size.saturating_add(info.len());
                            }
                            _ => skipped_here += 1,
                        }
                    }
                }
            }
        }

        // 3) 결과 합치기 (폴더당 한 번만 잠금)
        {
            let mut state = lock(shared);
            state.active -= 1;
            if failed {
                if parent.is_none() {
                    state.root_failed = true;
                } else {
                    skipped_here += 1;
                }
            } else {
                state.total = state.total.saturating_add(files_size);
                let depth = match parent {
                    Some(i) => {
                        state.folders[i].size = state.folders[i].size.saturating_add(files_size);
                        state.folders[i].depth + 1
                    }
                    None => 0,
                };
                for (name, path) in subdirs {
                    let child = state.folders.len();
                    state.folders.push(Folder {
                        id: child + 1,
                        parent_id: parent.map(|i| i + 1),
                        name,
                        path: path.to_string_lossy().into_owned(),
                        size: 0,
                        ratio: 0.0,
                        depth,
                    });
                    state.queue.push((path, Some(child)));
                }
            }
        }
        wake.notify_all();
        processed.fetch_add(seen, Ordering::Relaxed);
        skipped.fetch_add(skipped_here, Ordering::Relaxed);
        if last_report.elapsed() >= Duration::from_millis(250) {
            report(
                processed.load(Ordering::Relaxed),
                skipped.load(Ordering::Relaxed),
            );
            last_report = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_paths_outside_selected_drive_and_device_syntax() {
        for path in [
            r"D:\test",
            r"C:test",
            r"C:\x\..\y",
            r"C:\x:stream",
            r"\\server\share",
            r"\\?\C:\x",
            r"C:\COM¹.txt",
            r"C:\sub.\folder",
            "C:\\space ",
        ] {
            assert!(normalize("C:", path).is_err(), "{path}");
        }
        assert_eq!(normalize("c:", "c:/사진/휴가").unwrap(), r"C:\사진\휴가");
    }
    #[test]
    fn aggregates_and_can_cancel() {
        let root = std::env::temp_dir().join(format!("candel-scan-test-{}", std::process::id()));
        fs::create_dir_all(root.join("a").join("b")).unwrap();
        fs::write(root.join("tree-root"), [0; 10]).unwrap();
        fs::write(root.join("a").join("b").join("test"), [0; 30]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("a").join("link-back")).unwrap();
        let stop = AtomicBool::new(false);
        let path = root.to_str().unwrap();
        let result = scan(path, &stop, |_, _| {}).unwrap();
        stop.store(true, Ordering::Relaxed);
        assert_eq!(scan(path, &stop, |_, _| {}).unwrap().processed, 0);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(result.total, 40);
        assert_eq!(result.folders.len(), 2);
        assert_eq!(result.folders[0].id, 1);
        assert_eq!(result.folders[0].name, "a");
        assert_eq!(PathBuf::from(&result.folders[0].path), root.join("a"));
        assert_eq!(result.folders[0].size, 30);
        assert_eq!(result.folders[0].ratio, 75.0);
        #[cfg(unix)]
        assert_eq!(result.skipped, 1);
    }
}
