use crate::{
    i18n::tr,
    model::{format_bytes, group_digits, Drive, Lang, SavedState, ScanData, Settings, ThemeMode},
    scanner, shell,
    store::Store,
    theme::{self, Colors},
    tree::{self, TreeState},
    ui_kit::{self, BtnKind},
};
use eframe::egui::{
    self, Align, Frame, Layout, Margin, RichText, SystemTheme, TextEdit, ViewportBuilder,
    ViewportCommand, ViewportId,
};
use wry::{
    dpi::{LogicalPosition, LogicalSize},
    Rect as WryRect, WebContext, WebView, WebViewBuilder,
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CHAT_URL: &str = "https://chatgpt.com/";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    ChatGpt,
    Gemini,
    Google,
}

const SITES: [(Site, &str, &str); 3] = [
    (Site::ChatGpt, "ChatGPT", "https://chatgpt.com/"),
    (Site::Gemini, "Gemini", "https://gemini.google.com/app"),
    (Site::Google, "Google", "https://www.google.com/"),
];

/// 지금 열려 있는 사이트(주소)에 맞춰 질문을 넣는다.
///  - Google: 바로 검색
///  - ChatGPT / Gemini: 입력창이 나타날 때까지 기다렸다가 채워 넣는다 (전송은 사용자가 직접)
fn fill_question_script(text: &str) -> String {
    let literal = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(function(text){{
  var host = location.hostname;
  if (/^(www\.)?google\.[a-z.]+$/.test(host)) {{
    location.href = location.origin + '/search?q=' + encodeURIComponent(text);
    return;
  }}
  var selectors = host.indexOf('gemini.google.com') >= 0
    ? ['rich-textarea .ql-editor', 'div.ql-editor[contenteditable="true"]', 'div[contenteditable="true"]', 'textarea']
    : ['#prompt-textarea', 'div[contenteditable="true"]', 'textarea'];
  var tries = 0;
  var timer = setInterval(function () {{
    tries++;
    var el = null;
    for (var i = 0; i < selectors.length && !el; i++) {{ el = document.querySelector(selectors[i]); }}
    if (el) {{
      clearInterval(timer);
      el.focus();
      document.execCommand('selectAll', false, null);
      document.execCommand('insertText', false, text);
    }} else if (tries > 40) {{
      clearInterval(timer);
    }}
  }}, 250);
}})({literal});"#
    )
}

const BUSY: &str = "다른 스캔이 진행 중입니다. 잠시 후 다시 시도해 주세요.";
const TASK_ERROR: &str = "작업을 완료하지 못했습니다. 다시 시도해 주세요.";
const STATE_SAVE_DELAY: Duration = Duration::from_millis(300);
const SYSTEM_THEME_POLL: Duration = Duration::from_secs(2);

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("1P CanDel")
            .with_inner_size([960.0, 640.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "1P CanDel",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
    if let Err(error) = result {
        eprintln!("1P CanDel failed to start: {error}");
    }
}

/// 진행 중인 스캔 작업. 화면 스레드와 작업 스레드가 함께 본다.
struct Job {
    id: String,
    path: Mutex<String>,
    cancel: AtomicBool,
    processed: AtomicU64,
    skipped: AtomicU64,
    finished: AtomicBool,
    result: Mutex<Option<Result<ScanData, String>>>,
}

pub struct App {
    store: Store,
    settings: Settings,
    state: SavedState,

    drives: Vec<Drive>,
    drive_error: Option<String>,
    loading_drives: bool,
    drives_rx: Option<Receiver<Result<Vec<Drive>, String>>>,

    /// 마지막으로 완료된 스캔 (취소/오류 시 이쪽으로 돌아온다)
    scan: Option<Arc<ScanData>>,
    tree: Option<TreeState>,
    checked: HashSet<usize>,
    expanded: HashSet<usize>,
    filter: String,

    booting: bool,
    boot_rx: Option<Receiver<Option<ScanData>>>,

    job: Option<Arc<Job>>,
    error: Option<String>,
    search_error: Option<String>,

    state_dirty_at: Option<Instant>,
    scan_save: Option<JoinHandle<()>>,

    webview: Option<WebView>,
    web_context: Option<WebContext>,
    webview_error: Option<String>,
    webview_rect: Option<[f32; 4]>,
    /// 마지막으로 누른 북마크 (표시용)
    site: Site,

    show_settings: bool,
    system_dark: bool,
    last_system_check: Instant,
    applied_dark: Option<bool>,
    applied_mode: Option<ThemeMode>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let (store, store_error) = match Store::open() {
            Ok(store) => (store, None),
            Err(error) => (
                Store::at(std::env::temp_dir().join("CanDel")).expect("temp dir"),
                Some(error),
            ),
        };
        let settings = store.load_settings();
        let state = store.load_state();
        let checked = state.checked.iter().copied().collect();
        let expanded = state.expanded.iter().copied().collect();

        let mut app = Self {
            store,
            settings,
            state,
            drives: Vec::new(),
            drive_error: None,
            loading_drives: false,
            drives_rx: None,
            scan: None,
            tree: None,
            checked,
            expanded,
            filter: String::new(),
            booting: true,
            boot_rx: None,
            job: None,
            error: store_error,
            search_error: None,
            state_dirty_at: None,
            scan_save: None,
            webview: None,
            web_context: None,
            webview_error: None,
            webview_rect: None,
            site: Site::ChatGpt,
            show_settings: false,
            system_dark: theme::system_is_dark(),
            last_system_check: Instant::now(),
            applied_dark: None,
            applied_mode: None,
        };
        app.load_scan_in_background(cc.egui_ctx.clone());
        app.refresh_drives(cc.egui_ctx.clone());
        app
    }

    // ---------------------------------------------------------------- 백그라운드 작업

    fn load_scan_in_background(&mut self, ctx: egui::Context) {
        let (tx, rx) = channel();
        let store = self.store.clone();
        thread::spawn(move || {
            let _ = tx.send(store.load_scan());
            ctx.request_repaint();
        });
        self.boot_rx = Some(rx);
    }

    fn refresh_drives(&mut self, ctx: egui::Context) {
        if self.loading_drives {
            return;
        }
        self.loading_drives = true;
        let (tx, rx) = channel();
        thread::spawn(move || {
            #[cfg(windows)]
            let result = scanner::list_drives();
            #[cfg(not(windows))]
            let result = Ok(Vec::new());
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.drives_rx = Some(rx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        // 저장된 마지막 스캔
        if let Some(rx) = &self.boot_rx {
            if let Ok(saved) = rx.try_recv() {
                self.boot_rx = None;
                self.booting = false;
                if let Some(scan) = saved {
                    self.adopt_loaded_scan(scan);
                }
            }
        }
        // 드라이브 목록
        if let Some(rx) = &self.drives_rx {
            if let Ok(result) = rx.try_recv() {
                self.drives_rx = None;
                self.loading_drives = false;
                match result {
                    Ok(list) => {
                        self.drives = list;
                        self.drive_error = None;
                    }
                    Err(error) => self.drive_error = Some(error),
                }
            }
        }
        // 스캔 작업
        let finished = self
            .job
            .as_ref()
            .is_some_and(|job| job.finished.load(Ordering::Acquire));
        if finished {
            let job = self.job.take().unwrap();
            let result = job.result.lock().ok().and_then(|mut r| r.take());
            if !job.cancel.load(Ordering::Relaxed) {
                match result {
                    Some(Ok(scan)) => self.finish_scan(scan),
                    Some(Err(error)) => self.error = Some(error),
                    None => self.error = Some(TASK_ERROR.into()),
                }
            }
        } else if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn adopt_loaded_scan(&mut self, scan: ScanData) {
        let tree = TreeState::build(&scan);
        if self.state.scan_id.as_deref() != Some(scan.id.as_str()) {
            // 저장된 선택이 다른 스캔의 것이면 버린다.
            self.checked.clear();
            self.expanded.clear();
            self.state.scan_id = Some(scan.id.clone());
            self.mark_state_dirty();
        } else {
            let valid: HashSet<usize> = (1..=scan.folders.len()).collect();
            self.checked.retain(|id| valid.contains(id));
            self.expanded.retain(|id| valid.contains(id));
        }
        self.tree = Some(tree);
        self.scan = Some(Arc::new(scan));
    }

    fn finish_scan(&mut self, scan: ScanData) {
        let tree = TreeState::build(&scan);
        self.checked.clear();
        self.expanded.clear();
        self.state.scan_id = Some(scan.id.clone());
        self.filter.clear();
        self.error = None;
        self.mark_state_dirty();
        let scan = Arc::new(scan);
        self.tree = Some(tree);
        self.scan = Some(scan.clone());

        // 큰 결과는 화면을 멈추지 않도록 별도 스레드에서 저장한다.
        if let Some(previous) = self.scan_save.take() {
            let _ = previous.join();
        }
        let store = self.store.clone();
        self.scan_save = Some(thread::spawn(move || {
            let _ = store.save_scan(&scan);
        }));
    }

    // ---------------------------------------------------------------- 스캔 시작/취소

    fn start_scan(&mut self, ctx: &egui::Context) {
        if self.job.is_some() {
            self.error = Some(BUSY.into());
            return;
        }
        self.error = None;
        let drive = self.state.drive.clone();
        // 경로 입력칸이 없으므로 항상 선택한 드라이브 전체를 스캔한다.
        let input = String::new();
        let created_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let id = format!("{nanos:x}-{:x}", std::process::id());
        let job = Arc::new(Job {
            id,
            path: Mutex::new(String::new()),
            cancel: AtomicBool::new(false),
            processed: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            result: Mutex::new(None),
        });
        self.job = Some(job.clone());
        let ctx = ctx.clone();
        let spawned = thread::Builder::new().name("candel-scan".into()).spawn(move || {
            let started = Instant::now();
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(windows)]
                let path = scanner::prepare(&drive, &input)?;
                #[cfg(not(windows))]
                let path = input.clone();
                if let Ok(mut shown) = job.path.lock() {
                    *shown = path.clone();
                }
                let last_repaint = Mutex::new(Instant::now());
                let result = scanner::scan(&path, &job.cancel, |processed, skipped| {
                    job.processed.store(processed, Ordering::Relaxed);
                    job.skipped.store(skipped, Ordering::Relaxed);
                    if let Ok(mut at) = last_repaint.lock() {
                        if at.elapsed() >= Duration::from_millis(200) {
                            ctx.request_repaint();
                            *at = Instant::now();
                        }
                    }
                })?;
                Ok::<ScanData, String>(ScanData {
                    id: job.id.clone(),
                    drive: drive.clone(),
                    path,
                    created_at,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    processed: result.processed,
                    skipped: result.skipped,
                    total: result.total,
                    folders: result.folders,
                })
            }))
            .unwrap_or_else(|_| Err(TASK_ERROR.into()));
            if let Ok(mut slot) = job.result.lock() {
                *slot = Some(run);
            }
            job.finished.store(true, Ordering::Release);
            ctx.request_repaint();
        });
        if spawned.is_err() {
            self.job = None;
            self.error = Some(TASK_ERROR.into());
        }
    }

    fn cancel_scan(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    // ---------------------------------------------------------------- 저장

    fn mark_state_dirty(&mut self) {
        self.state_dirty_at = Some(Instant::now());
    }

    fn snapshot_state(&self) -> SavedState {
        let mut checked: Vec<usize> = self.checked.iter().copied().collect();
        let mut expanded: Vec<usize> = self.expanded.iter().copied().collect();
        checked.sort_unstable();
        expanded.sort_unstable();
        SavedState {
            drive: self.state.drive.clone(),
            path: self.state.path.clone(),
            checked,
            expanded,
            scan_id: self.state.scan_id.clone(),
        }
    }

    fn flush_state(&mut self, ctx: &egui::Context) {
        let Some(at) = self.state_dirty_at else { return };
        let elapsed = at.elapsed();
        if elapsed < STATE_SAVE_DELAY {
            ctx.request_repaint_after(STATE_SAVE_DELAY - elapsed);
            return;
        }
        self.state_dirty_at = None;
        let snapshot = self.snapshot_state();
        let store = self.store.clone();
        thread::spawn(move || {
            let _ = store.save_state(&snapshot);
        });
    }

    fn save_settings(&self) {
        let _ = self.store.save_settings(&self.settings);
    }

    // ---------------------------------------------------------------- 테마

    fn update_theme(&mut self, ctx: &egui::Context) -> Colors {
        if self.settings.theme == ThemeMode::System {
            if self.last_system_check.elapsed() >= SYSTEM_THEME_POLL {
                self.system_dark = theme::system_is_dark();
                self.last_system_check = Instant::now();
            }
            ctx.request_repaint_after(SYSTEM_THEME_POLL);
        }
        let dark = theme::resolve_dark(self.settings.theme, self.system_dark);
        let colors = theme::colors(dark);
        if self.applied_dark != Some(dark) {
            theme::apply(ctx, &colors);
            self.applied_dark = Some(dark);
        }
        if self.applied_mode != Some(self.settings.theme) {
            // 제목 표시줄은 윈도우 기본 것을 쓰되 라이트/다크만 맞춘다.
            let system = match self.settings.theme {
                ThemeMode::System => SystemTheme::SystemDefault,
                ThemeMode::Light => SystemTheme::Light,
                ThemeMode::Dark => SystemTheme::Dark,
            };
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(system));
            self.applied_mode = Some(self.settings.theme);
        }
        colors
    }

    // ---------------------------------------------------------------- 화면

    fn lang(&self) -> Lang {
        self.settings.lang
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, c: &Colors) {
        let lang = self.lang();
        let busy = self.job.is_some();
        let ctx = ui.ctx().clone();
        let selected_drive = self.drives.iter().find(|d| d.id == self.state.drive).cloned();
        let drive_text = match &selected_drive {
            Some(d) => drive_label(d),
            None if self.loading_drives => tr(lang, "드라이브 확인 중…").to_owned(),
            None if self.drives.is_empty() => tr(lang, "선택할 드라이브 없음").to_owned(),
            None => tr(lang, "드라이브를 선택하세요").to_owned(),
        };

        let mut start = false;
        let mut cancel = false;
        let mut refresh = false;
        let mut open_settings = false;
        let mut picked: Option<String> = None;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_enabled_ui(!busy && !self.loading_drives && !self.drives.is_empty(), |ui| {
                egui::ComboBox::new("drive_combo", "")
                    .selected_text(drive_text)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for d in &self.drives {
                            let label = drive_label(d);
                            if ui
                                .selectable_label(self.state.drive == d.id, label)
                                .clicked()
                            {
                                picked = Some(d.id.clone());
                            }
                        }
                    });
            });
            if ui_kit::button(
                ui,
                c,
                tr(lang, "새로고침"),
                BtnKind::Normal,
                !busy && !self.loading_drives,
                0.0,
            )
            .clicked()
            {
                refresh = true;
            }

            if busy {
                if ui_kit::button(ui, c, tr(lang, "스캔 취소"), BtnKind::Normal, true, 100.0).clicked() {
                    cancel = true;
                }
            } else {
                let can = selected_drive.is_some() && !self.loading_drives;
                if ui_kit::button(ui, c, tr(lang, "스캔 시작"), BtnKind::Primary, can, 100.0).clicked() {
                    start = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui_kit::button(ui, c, tr(lang, "설정"), BtnKind::Normal, true, 76.0).clicked() {
                    open_settings = true;
                }
            });
        });

        if let Some(id) = picked {
            self.state.drive = id;
            self.state.path.clear();
            self.mark_state_dirty();
        }
        if refresh {
            self.refresh_drives(ctx.clone());
        }
        if start {
            self.start_scan(&ctx);
        }
        if cancel {
            self.cancel_scan();
        }
        if open_settings {
            self.show_settings = true;
        }

        // 드라이브/경로 안내 한 줄
        let note: Option<(String, bool)> = if self.loading_drives {
            Some((tr(lang, "로컬 드라이브 목록을 확인하고 있어요.").into(), false))
        } else if let Some(error) = &self.drive_error {
            Some((tr(lang, error).into(), true))
        } else if self.drives.is_empty() {
            Some((
                tr(lang, "감지된 로컬 드라이브가 없어요. 연결을 확인하고 목록을 새로고침해 주세요.").into(),
                false,
            ))
        } else if selected_drive.is_none() && !self.state.drive.is_empty() {
            Some((
                tr(lang, "이전에 선택한 드라이브가 목록에 없어요. 다른 드라이브를 선택해 주세요.").into(),
                false,
            ))
        } else {
            None
        };
        if let Some((text, is_error)) = note {
            ui.add_space(2.0);
            ui.label(RichText::new(text).color(if is_error { c.error } else { c.text_secondary }));
        }
    }

    fn metrics(&self, ui: &mut egui::Ui, c: &Colors) {
        let lang = self.lang();
        let shown = if self.job.is_some() { None } else { self.scan.as_deref() };
        let drive = self.drives.iter().find(|d| d.id == self.state.drive);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(d) = drive {
                let fs = d.fs.clone().unwrap_or_else(|| tr(lang, "파일 시스템 미확인").to_owned());
                let total = d
                    .total
                    .map(format_bytes)
                    .unwrap_or_else(|| tr(lang, "용량 미확인").to_owned());
                ui.label(RichText::new(format!("{}  ·  {}", fs, total)).color(c.text_secondary));
                ui.add_space(18.0);
            }
            let dash = "—".to_owned();
            let total = shown.map(|s| format_bytes(s.total)).unwrap_or_else(|| dash.clone());
            let folders = shown.map(|s| count_text(lang, s.folders.len() as u64)).unwrap_or_else(|| dash.clone());
            let skipped = shown.map(|s| count_text(lang, s.skipped)).unwrap_or(dash);
            ui_kit::stat(ui, c, tr(lang, "스캔 범위 용량"), &total);
            ui.add_space(18.0);
            ui_kit::stat(ui, c, tr(lang, "분석된 폴더 수"), &folders);
            ui.add_space(18.0);
            ui_kit::stat(ui, c, tr(lang, "건너뛴 항목"), &skipped);
            if let Some(scan) = shown {
                if scan.elapsed_ms > 0 {
                    ui.add_space(18.0);
                    let seconds = scan.elapsed_ms as f64 / 1000.0;
                    let text = match lang {
                        Lang::Ko => format!("{seconds:.1}초"),
                        Lang::En => format!("{seconds:.1} s"),
                    };
                    ui_kit::stat(ui, c, tr(lang, "스캔 시간"), &text);
                }
            }
        });
    }

    /// 체크한 폴더 경로로 ChatGPT 에 물어볼 문장을 만든다.
    fn chat_question(&self) -> String {
        let Some(scan) = &self.scan else { return String::new() };
        let paths: Vec<&str> = scan
            .folders
            .iter()
            .filter(|f| self.checked.contains(&f.id))
            .map(|f| f.path.as_str())
            .collect();
        let list = paths.join(", ");
        match self.lang() {
            Lang::Ko => format!("{list} 지워도 돼?"),
            Lang::En => format!("Can I delete {list}?"),
        }
    }

    /// 오른쪽 ChatGPT 입력창에 질문을 채운다. 브라우저가 없으면 클립보드에 복사하고 기본 브라우저로 연다.
    fn send_to_chat(&mut self, ctx: &egui::Context, text: String) {
        let filled = match &self.webview {
            Some(webview) => webview.evaluate_script(&fill_question_script(&text)).is_ok(),
            None => false,
        };
        if !filled {
            ctx.copy_text(text);
            if let Err(error) = shell::open_url(CHAT_URL) {
                self.search_error = Some(error);
            }
        }
    }

    fn bookmark_bar(&mut self, ui: &mut egui::Ui, c: &Colors) {
        let mut go: Option<(Site, &str)> = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (site, title, url) in SITES {
                if ui_kit::choice(ui, c, title, self.site == site, 96.0).clicked() {
                    go = Some((site, url));
                }
            }
        });
        if let Some((site, url)) = go {
            self.site = site;
            let loaded = match &self.webview {
                Some(webview) => webview.load_url(url).is_ok(),
                None => false,
            };
            if !loaded {
                if let Err(error) = shell::open_url(url) {
                    self.search_error = Some(error);
                }
            }
        }
    }

    fn browser_placeholder(&self, ui: &mut egui::Ui, c: &Colors) {
        if self.webview_error.is_some() {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.4).max(20.0));
                ui.label(
                    RichText::new(tr(
                        self.lang(),
                        "웹 브라우저를 열 수 없어요. 질문은 클립보드에 복사하고 기본 브라우저로 ChatGPT를 열어요.",
                    ))
                    .color(c.text_secondary),
                );
            });
        }
    }

    /// 오른쪽 영역에 맞춰 WebView2 자식 창을 만들고 위치/크기를 맞춘다.
    fn sync_webview(&mut self, frame: &eframe::Frame, rect: egui::Rect) {
        if rect.width() < 8.0 || rect.height() < 8.0 {
            return;
        }
        let to_wry = |r: egui::Rect| WryRect {
            position: LogicalPosition::new(r.min.x as f64, r.min.y as f64).into(),
            size: LogicalSize::new(r.width() as f64, r.height() as f64).into(),
        };
        if self.webview.is_none() && self.webview_error.is_none() {
            let dir = std::env::var_os("LOCALAPPDATA")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("CanDel")
                .join("WebView2");
            let mut context = WebContext::new(Some(dir));
            let built = WebViewBuilder::with_web_context(&mut context)
                .with_url(CHAT_URL)
                .with_bounds(to_wry(rect))
                .build_as_child(frame);
            match built {
                Ok(webview) => self.webview = Some(webview),
                Err(error) => self.webview_error = Some(error.to_string()),
            }
            self.web_context = Some(context);
        }
        if let Some(webview) = &self.webview {
            let key = [rect.min.x, rect.min.y, rect.width(), rect.height()];
            if self.webview_rect != Some(key) {
                let _ = webview.set_bounds(to_wry(rect));
                self.webview_rect = Some(key);
            }
        }
    }

    fn left_panel(&mut self, ui: &mut egui::Ui, c: &Colors) {
        let lang = self.lang();

        // 하단 버튼 (스크롤 영역보다 먼저 자리를 잡아야 맨 아래에 붙는다)
        let busy = self.job.is_some();
        let has_checked = !self.checked.is_empty() && self.scan.is_some();
        let mut ask = false;
        let mut clear = false;
        egui::TopBottomPanel::bottom("left_actions")
            .frame(Frame::none().fill(c.bg_toolbar).inner_margin(Margin::symmetric(12.0, 10.0)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui_kit::button(ui, c, "Can Delete?", BtnKind::Primary, has_checked && !busy, 110.0)
                        .clicked()
                    {
                        ask = true;
                    }
                    if ui_kit::button(
                        ui,
                        c,
                        tr(lang, "선택 해제"),
                        BtnKind::Normal,
                        !self.checked.is_empty(),
                        0.0,
                    )
                    .clicked()
                    {
                        clear = true;
                    }
                });
            });
        if clear {
            self.checked.clear();
            self.mark_state_dirty();
        }
        if ask {
            let ctx = ui.ctx().clone();
            let text = self.chat_question();
            self.send_to_chat(&ctx, text);
        }

        for (message, is_search) in [(self.error.clone(), false), (self.search_error.clone(), true)] {
            if let Some(message) = message {
                let mut dismiss = false;
                Frame::none()
                    .fill(c.bg_panel_header)
                    .stroke(egui::Stroke::new(1.0, c.error))
                    .inner_margin(Margin::symmetric(12.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr(lang, &message)).color(c.text_primary));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui_kit::button(ui, c, tr(lang, "확인"), BtnKind::Normal, true, 60.0).clicked() {
                                    dismiss = true;
                                }
                            });
                        });
                    });
                if dismiss {
                    if is_search {
                        self.search_error = None;
                    } else {
                        self.error = None;
                    }
                }
            }
        }

        if let Some(job) = self.job.clone() {
            self.scanning_view(ui, c, &job);
            return;
        }
        if self.booting {
            self.empty_view(ui, c, tr(lang, "스캔 결과를 불러오고 있어요"), "");
            return;
        }
        let Some(scan) = self.scan.clone() else {
            let title = if self.loading_drives && self.drives.is_empty() {
                tr(lang, "드라이브 목록을 불러오고 있어요")
            } else {
                tr(lang, "표시할 스캔 결과가 없어요")
            };
            self.empty_view(
                ui,
                c,
                title,
                tr(lang, "드라이브를 고르고 스캔을 시작하면 폴더별 용량을 볼 수 있어요."),
            );
            return;
        };

        // 트리 머리줄: 경로 + 검색 + 전체 접기
        let mut collapse_all = false;
        Frame::none()
            .fill(c.bg_panel)
            .inner_margin(Margin::symmetric(12.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(tr(lang, "폴더 트리"))
                            .family(theme::bold_family())
                            .color(c.text_primary),
                    );
                    ui.label(
                        RichText::new(format!("{}  ·  {}", scan.path, tr(lang, "용량이 큰 순서")))
                            .color(c.text_secondary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can_collapse = !self.expanded.is_empty() && self.filter.trim().is_empty();
                        if ui_kit::button(ui, c, tr(lang, "전체 접기"), BtnKind::Normal, can_collapse, 0.0)
                            .clicked()
                        {
                            collapse_all = true;
                        }
                        ui.add(
                            TextEdit::singleline(&mut self.filter)
                                .hint_text(tr(lang, "폴더 검색"))
                                .desired_width(200.0)
                                .vertical_align(Align::Center),
                        );
                    });
                });
                if scan.skipped > 0 {
                    ui.label(
                        RichText::new(tr(lang, "접근할 수 없는 항목이 있어 부분 집계했어요."))
                            .color(c.text_secondary),
                    );
                }
            });
        if collapse_all {
            self.expanded.clear();
            if let Some(tree) = &mut self.tree {
                tree.dirty = true;
            }
            self.mark_state_dirty();
        }

        let mut output = tree::TreeOutput::default();
        if let Some(tree) = &mut self.tree {
            output = tree::show(
                ui,
                c,
                lang,
                &scan,
                tree,
                &mut self.checked,
                &mut self.expanded,
                &self.filter,
            );
        }
        if output.changed {
            self.state_dirty_at = Some(Instant::now());
        }
        if let Some(path) = output.open_folder {
            if let Err(error) = shell::open_folder(&path) {
                self.search_error = Some(error);
            }
        }
    }

    fn empty_view(&self, ui: &mut egui::Ui, c: &Colors, title: &str, body: &str) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.32).max(40.0));
            ui.label(
                RichText::new(title)
                    .size(16.0)
                    .family(theme::bold_family())
                    .color(c.text_primary),
            );
            if !body.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(body).color(c.text_secondary));
            }
        });
    }

    fn scanning_view(&self, ui: &mut egui::Ui, c: &Colors, job: &Job) {
        let lang = self.lang();
        let path = job.path.lock().map(|p| p.clone()).unwrap_or_default();
        let processed = job.processed.load(Ordering::Relaxed);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.30).max(40.0));
            ui.label(
                RichText::new(tr(lang, "드라이브를 읽고 있어요"))
                    .size(16.0)
                    .family(theme::bold_family())
                    .color(c.text_primary),
            );
            ui.add_space(4.0);
            let shown = if path.is_empty() {
                tr(lang, "스캔을 준비하고 있어요.").to_owned()
            } else {
                path
            };
            ui.label(RichText::new(shown).color(c.text_secondary));
            ui.add_space(12.0);
            ui_kit::indeterminate_bar(ui, c, 360.0);
            ui.add_space(8.0);
            let count = match lang {
                Lang::Ko => format!("{}개 항목 확인", group_digits(processed)),
                Lang::En => format!("{} items checked", group_digits(processed)),
            };
            ui.label(RichText::new(count).color(c.text_secondary));
        });
    }

    fn settings_window(&mut self, ctx: &egui::Context, c: &Colors) {
        if !self.show_settings {
            return;
        }
        let lang = self.lang();
        let mut close = false;
        let mut theme_mode = self.settings.theme;
        let mut language = self.settings.lang;
        let id = ViewportId::from_hash_of("candel_settings");
        let builder = ViewportBuilder::default()
            .with_title(tr(lang, "설정"))
            .with_inner_size([460.0, 250.0])
            .with_resizable(false)
            .with_minimize_button(false)
            .with_maximize_button(false);
        let window_theme = match self.settings.theme {
            ThemeMode::System => SystemTheme::SystemDefault,
            ThemeMode::Light => SystemTheme::Light,
            ThemeMode::Dark => SystemTheme::Dark,
        };
        ctx.show_viewport_immediate(id, builder, |ctx, _class| {
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(window_theme));
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            egui::CentralPanel::default()
                .frame(Frame::none().fill(c.bg_panel).inner_margin(Margin::same(20.0)))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(tr(lang, "테마"))
                            .family(theme::bold_family())
                            .color(c.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (mode, label) in [
                            (ThemeMode::System, "윈도우 기본"),
                            (ThemeMode::Light, "라이트"),
                            (ThemeMode::Dark, "다크"),
                        ] {
                            if ui_kit::choice(ui, c, tr(lang, label), theme_mode == mode, 110.0).clicked() {
                                theme_mode = mode;
                            }
                        }
                    });
                    ui.add_space(18.0);
                    ui.label(
                        RichText::new(tr(lang, "언어"))
                            .family(theme::bold_family())
                            .color(c.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (value, label) in [(Lang::Ko, "한국어"), (Lang::En, "English")] {
                            if ui_kit::choice(ui, c, label, language == value, 110.0).clicked() {
                                language = value;
                            }
                        }
                    });
                    ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
                        if ui_kit::button(ui, c, tr(lang, "확인"), BtnKind::Primary, true, 84.0).clicked() {
                            close = true;
                        }
                    });
                });
        });
        if theme_mode != self.settings.theme || language != self.settings.lang {
            self.settings.theme = theme_mode;
            self.settings.lang = language;
            self.save_settings();
            ctx.request_repaint();
        }
        if close {
            self.show_settings = false;
        }
    }
}

/// 드라이브 이름(볼륨 레이블)이 없으면 드라이브 문자만 보여 준다.
fn drive_label(d: &Drive) -> String {
    if d.name.trim().is_empty() {
        d.id.clone()
    } else {
        format!("{}  {}", d.id, d.name)
    }
}

fn count_text(lang: Lang, n: u64) -> String {
    match lang {
        Lang::Ko => format!("{}개", group_digits(n)),
        Lang::En => group_digits(n),
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll(ctx);
        let c = self.update_theme(ctx);

        egui::TopBottomPanel::top("toolbar")
            .frame(Frame::none().fill(c.bg_toolbar).inner_margin(Margin::symmetric(12.0, 10.0)))
            .show(ctx, |ui| self.toolbar(ui, &c));
        egui::TopBottomPanel::top("metrics")
            .frame(Frame::none().fill(c.bg_panel_header).inner_margin(Margin::symmetric(12.0, 6.0)))
            .show(ctx, |ui| self.metrics(ui, &c));

        // 왼쪽 절반: 폴더 트리 (경계선을 끌어 조절할 수 있다)
        let total_w = ctx.screen_rect().width();
        egui::SidePanel::left("tree_panel")
            .resizable(true)
            .default_width(500.0)
            .width_range(260.0..=(total_w - 320.0).max(261.0))
            .frame(Frame::none().fill(c.bg_editor))
            .show(ctx, |ui| self.left_panel(ui, &c));

        // 오른쪽 절반: ChatGPT
        let mut browser_rect = egui::Rect::NOTHING;
        egui::CentralPanel::default()
            .frame(Frame::none().fill(c.bg_main))
            .show(ctx, |ui| {
                egui::TopBottomPanel::top("bookmarks")
                    .frame(Frame::none().fill(c.bg_toolbar).inner_margin(Margin::symmetric(12.0, 6.0)))
                    .show_inside(ui, |ui| self.bookmark_bar(ui, &c));
                browser_rect = ui.available_rect_before_wrap();
                self.browser_placeholder(ui, &c);
            });
        self.sync_webview(frame, browser_rect);

        self.settings_window(ctx, &c);
        self.flush_state(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        let _ = self.store.save_state(&self.snapshot_state());
        self.save_settings();
        if let Some(handle) = self.scan_save.take() {
            let _ = handle.join();
        }
    }
}
