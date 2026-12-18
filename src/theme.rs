//! UI_Sample 의 UiTheme.h(ThemeColors) 와 같은 색표 + egui 플랫 스타일 적용.
use crate::model::ThemeMode;
use eframe::egui::{
    self, epaint::Shadow, style::ScrollStyle, Color32, FontData, FontDefinitions, FontFamily,
    FontId, Rounding, Stroke, TextStyle, Visuals,
};
use std::{ffi::c_void, path::PathBuf};

#[derive(Clone, Copy)]
pub struct Colors {
    pub dark: bool,
    pub bg_main: Color32,
    pub bg_toolbar: Color32,
    pub bg_tab_active: Color32,
    pub bg_tab_active2: Color32,
    pub bg_tab_hover: Color32,
    pub bg_panel: Color32,
    pub bg_panel_header: Color32,
    pub bg_editor: Color32,
    pub bg_control: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub close_hover_bg: Color32,
    pub error: Color32,
}

pub fn colors(dark: bool) -> Colors {
    let rgb = |r, g, b| Color32::from_rgb(r, g, b);
    if dark {
        Colors {
            dark,
            bg_main: rgb(30, 30, 30),
            bg_toolbar: rgb(37, 37, 38),
            bg_tab_active: rgb(45, 45, 48),
            bg_tab_active2: rgb(55, 55, 58),
            bg_tab_hover: rgb(52, 52, 56),
            bg_panel: rgb(37, 37, 38),
            bg_panel_header: rgb(48, 48, 52),
            bg_editor: rgb(28, 28, 30),
            bg_control: rgb(45, 45, 48),
            text_primary: rgb(235, 235, 235),
            text_secondary: rgb(165, 165, 165),
            border: rgb(68, 68, 72),
            accent: rgb(0, 122, 204),
            close_hover_bg: rgb(75, 75, 80),
            error: rgb(185, 45, 45),
        }
    } else {
        Colors {
            dark,
            bg_main: rgb(243, 243, 243),
            bg_toolbar: rgb(248, 248, 248),
            bg_tab_active: rgb(255, 255, 255),
            bg_tab_active2: rgb(225, 240, 250),
            bg_tab_hover: rgb(220, 220, 220),
            bg_panel: rgb(246, 246, 246),
            bg_panel_header: rgb(230, 230, 234),
            bg_editor: rgb(255, 255, 255),
            bg_control: rgb(255, 255, 255),
            text_primary: rgb(25, 25, 25),
            text_secondary: rgb(100, 100, 100),
            border: rgb(204, 204, 204),
            accent: rgb(0, 103, 192),
            close_hover_bg: rgb(210, 210, 215),
            error: rgb(196, 43, 28),
        }
    }
}

/// 윈도우 앱 테마(라이트/다크). 레지스트리에서 읽는다.
#[cfg(windows)]
pub fn system_is_dark() -> bool {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let sub = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value: u32 = 1;
    let mut size: u32 = 4;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut c_void,
            &mut size,
        )
    };
    status == 0 && value == 0
}
#[cfg(not(windows))]
pub fn system_is_dark() -> bool {
    false
}

pub fn resolve_dark(mode: ThemeMode, system_dark: bool) -> bool {
    match mode {
        ThemeMode::System => system_dark,
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    }
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// 맑은 고딕(UI) / Consolas(고정폭) 를 윈도우 폰트 폴더에서 읽어 등록한다.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let dir = PathBuf::from(windir).join("Fonts");
    let mut load = |key: &str, file: &str| -> bool {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) => {
                fonts
                    .font_data
                    .insert(key.to_owned(), FontData::from_owned(bytes));
                true
            }
            Err(_) => false,
        }
    };
    let malgun = load("malgun", "malgun.ttf");
    let malgun_bold = load("malgunbd", "malgunbd.ttf");
    let consolas = load("consolas", "consola.ttf");

    if malgun {
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "malgun".into());
    }
    let mono = fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default();
    if malgun {
        mono.push("malgun".into());
    }
    if consolas {
        mono.insert(0, "consolas".into());
    }
    let mut bold: Vec<String> = Vec::new();
    if malgun_bold {
        bold.push("malgunbd".into());
    }
    bold.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(bold_family(), bold);
    ctx.set_fonts(fonts);
}

/// 모든 모서리 0, 그림자 없음, 1px 테두리 — 윈도우 기본 플랫 스타일.
pub fn apply(ctx: &egui::Context, c: &Colors) {
    let mut v = if c.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = c.bg_main;
    v.window_fill = c.bg_panel;
    v.extreme_bg_color = c.bg_control;
    v.faint_bg_color = c.bg_panel;
    v.code_bg_color = c.bg_control;
    v.window_stroke = Stroke::new(1.0, c.border);
    v.window_rounding = Rounding::ZERO;
    v.menu_rounding = Rounding::ZERO;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.selection.bg_fill = c.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, c.accent);
    v.hyperlink_color = c.accent;
    v.override_text_color = None;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c.bg_panel;
    w.noninteractive.weak_bg_fill = c.bg_panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, c.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, c.text_primary);

    w.inactive.bg_fill = c.bg_control;
    w.inactive.weak_bg_fill = c.bg_control;
    w.inactive.bg_stroke = Stroke::new(1.0, c.border);
    w.inactive.fg_stroke = Stroke::new(1.0, c.text_primary);

    w.hovered.bg_fill = c.bg_tab_hover;
    w.hovered.weak_bg_fill = c.bg_tab_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, c.border);
    w.hovered.fg_stroke = Stroke::new(1.0, c.text_primary);

    w.active.bg_fill = c.close_hover_bg;
    w.active.weak_bg_fill = c.close_hover_bg;
    w.active.bg_stroke = Stroke::new(1.0, c.accent);
    w.active.fg_stroke = Stroke::new(1.0, c.text_primary);

    w.open.bg_fill = c.bg_control;
    w.open.weak_bg_fill = c.bg_control;
    w.open.bg_stroke = Stroke::new(1.0, c.accent);
    w.open.fg_stroke = Stroke::new(1.0, c.text_primary);

    for wv in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        wv.rounding = Rounding::ZERO;
        wv.expansion = 0.0;
    }

    let theme = if c.dark { egui::Theme::Dark } else { egui::Theme::Light };
    // 앱이 고른 테마를 egui 의 활성 테마로 고정한다 (OS 테마가 바뀌어도 스타일이 풀리지 않게).
    ctx.set_theme(theme);
    let mut style = (*ctx.style_of(theme)).clone();
    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.combo_height = 260.0;
    let mut scroll = ScrollStyle::solid();
    scroll.bar_width = 12.0;
    style.spacing.scroll = scroll;
    style.text_styles = [
        (TextStyle::Heading, FontId::new(16.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style_of(theme, style);
}
