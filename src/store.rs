//! 로컬 저장소: %LOCALAPPDATA%\CanDel 아래 JSON 파일 3개.
//!  - settings.json : 테마/언어
//!  - state.json    : 드라이브·경로·체크·펼침 상태 (작아서 자주 저장)
//!  - scan.json     : 마지막으로 완료된 스캔 결과 (스캔이 끝날 때만 저장)
use crate::model::{SavedState, ScanData, Settings};
use serde::{de::DeserializeOwned, Serialize};
use std::{fs, io::Write, path::PathBuf};

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
}

pub const STORE_ERROR: &str = "스캔 결과와 설정을 저장하는 로컬 저장소를 사용할 수 없습니다.";

fn io_error(_: impl std::fmt::Display) -> String {
    STORE_ERROR.into()
}

impl Store {
    pub fn open() -> Result<Self, String> {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self::at(base.join("CanDel"))
    }

    pub fn at(dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&dir).map_err(io_error)?;
        Ok(Self { dir })
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let bytes = fs::read(self.dir.join(name)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<(), String> {
        let bytes = serde_json::to_vec(value).map_err(io_error)?;
        let tmp = self.dir.join(format!("{name}.tmp"));
        let mut file = fs::File::create(&tmp).map_err(io_error)?;
        file.write_all(&bytes).map_err(io_error)?;
        file.flush().map_err(io_error)?;
        drop(file);
        // 임시 파일에 다 쓴 뒤 교체하므로, 도중에 꺼져도 이전 파일이 남는다.
        fs::rename(&tmp, self.dir.join(name)).map_err(io_error)
    }

    pub fn load_settings(&self) -> Settings {
        self.read("settings.json").unwrap_or_default()
    }
    pub fn load_state(&self) -> SavedState {
        self.read("state.json").unwrap_or_default()
    }
    pub fn load_scan(&self) -> Option<ScanData> {
        self.read("scan.json")
    }
    pub fn save_settings(&self, value: &Settings) -> Result<(), String> {
        self.write("settings.json", value)
    }
    pub fn save_state(&self, value: &SavedState) -> Result<(), String> {
        self.write("state.json", value)
    }
    pub fn save_scan(&self, value: &ScanData) -> Result<(), String> {
        self.write("scan.json", value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_latest_scan_and_selection_after_reopen() {
        let dir = std::env::temp_dir().join(format!("candel-test-{}", std::process::id()));
        let scan = |id: &str| ScanData {
            id: id.into(),
            drive: "C:".into(),
            path: "C:\\".into(),
            created_at: 1,
            elapsed_ms: 0,
            processed: 2,
            skipped: 0,
            total: 0,
            folders: vec![],
        };
        let state = SavedState {
            drive: "C:".into(),
            checked: vec![2],
            scan_id: Some("second".into()),
            ..Default::default()
        };
        {
            let store = Store::at(dir.clone()).unwrap();
            store.save_scan(&scan("first")).unwrap();
            store.save_scan(&scan("second")).unwrap();
            store.save_state(&state).unwrap();
        }
        let store = Store::at(dir.clone()).unwrap();
        let loaded_scan = store.load_scan().unwrap();
        let loaded_state = store.load_state();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(loaded_scan.id, "second");
        assert_eq!(loaded_state.checked, vec![2]);
        assert_eq!(loaded_state.scan_id.as_deref(), Some("second"));
    }
}
