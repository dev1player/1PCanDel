//! 화면과 저장소가 함께 쓰는 데이터 구조.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug)]
pub struct Drive {
    pub id: String,
    pub name: String,
    pub total: Option<u64>,
    pub used: Option<u64>,
    pub fs: Option<String>,
}

/// `id` 는 (목록 위치 + 1), `parent_id` 도 같은 1부터 시작하는 번호다.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Folder {
    pub id: usize,
    pub parent_id: Option<usize>,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub ratio: f64,
    pub depth: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanData {
    pub id: String,
    pub drive: String,
    pub path: String,
    pub created_at: u64,
    /// 스캔에 걸린 시간 (밀리초)
    #[serde(default)]
    pub elapsed_ms: u64,
    pub processed: u64,
    pub skipped: u64,
    pub total: u64,
    pub folders: Vec<Folder>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedState {
    pub drive: String,
    pub path: String,
    pub checked: Vec<usize>,
    pub expanded: Vec<usize>,
    pub scan_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    Ko,
    En,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub lang: Lang,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            lang: Lang::Ko,
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b >= KB * KB * KB * KB {
        format!("{:.1} TB", b / (KB * KB * KB * KB))
    } else if b >= KB * KB * KB {
        format!("{:.1} GB", b / (KB * KB * KB))
    } else {
        format!("{:.1} MB", b / (KB * KB))
    }
}

/// 천 단위 구분 쉼표.
pub fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
