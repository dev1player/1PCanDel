//! 플랫 컨트롤 (UI_Sample 의 DrawFlatButtonBase / UiDrawCheckBox / FlatScrollbar 규칙):
//! 모서리 0, 1px 테두리, hover/pressed 는 색만 바꾼다. 색은 Colors 에서만 가져온다.
use crate::theme::Colors;
use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
};

pub const CONTROL_H: f32 = 28.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Normal,
    Primary,
}

fn shift(c: Color32, d: i32) -> Color32 {
    let f = |v: u8| (v as i32 + d).clamp(0, 255) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// 플랫 버튼. `min_w` 보다 글자가 넓으면 글자에 맞춘다.
pub fn button(ui: &mut Ui, c: &Colors, text: &str, kind: BtnKind, enabled: bool, min_w: f32) -> Response {
    let font = FontId::proportional(13.0);
    let text_color = match (kind, enabled) {
        (BtnKind::Primary, true) => Color32::WHITE,
        (_, true) => c.text_primary,
        (_, false) => c.text_secondary,
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, text_color);
    let width = (galley.size().x + 24.0).max(min_w);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CONTROL_H), sense);

    let hover = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, border) = match (kind, enabled) {
        (BtnKind::Primary, true) => {
            let bg = if pressed {
                shift(c.accent, -24)
            } else if hover {
                shift(c.accent, 18)
            } else {
                c.accent
            };
            (bg, c.accent)
        }
        _ => {
            let bg = if pressed {
                c.close_hover_bg
            } else if hover {
                c.bg_tab_hover
            } else {
                c.bg_control
            };
            (bg, c.border)
        }
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, bg);
    painter.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0, border));
    let pos = rect.center() - galley.size() / 2.0;
    painter.galley(Pos2::new(pos.x.round(), pos.y.round()), galley, text_color);
    resp
}

/// 라디오처럼 하나만 선택되는 칸. 선택되면 accent 테두리 + 왼쪽 accent 막대(탭 선택 표시와 같은 모양).
pub fn choice(ui: &mut Ui, c: &Colors, text: &str, selected: bool, min_w: f32) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, c.text_primary);
    let width = (galley.size().x + 28.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CONTROL_H), Sense::click());
    let bg = if selected {
        c.bg_tab_active2
    } else if resp.hovered() {
        c.bg_tab_hover
    } else {
        c.bg_control
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, bg);
    painter.rect_stroke(
        rect.shrink(0.5),
        0.0,
        Stroke::new(1.0, if selected { c.accent } else { c.border }),
    );
    if selected {
        let bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + 3.0),
            Pos2::new(rect.left() + 4.0, rect.bottom() - 3.0),
        );
        painter.rect_filled(bar, 0.0, c.accent);
    }
    let pos = rect.center() - galley.size() / 2.0;
    painter.galley(Pos2::new(pos.x.round(), pos.y.round()), galley, c.text_primary);
    resp
}

/// 체크박스 (15px, 모서리 3, 체크 표시는 흰색 2px 선).
pub fn paint_checkbox(painter: &Painter, c: &Colors, rect: Rect, checked: bool) {
    let fill = if checked { c.accent } else { c.bg_control };
    let border = if checked { c.accent } else { c.border };
    painter.rect_filled(rect, 3.0, fill);
    painter.rect_stroke(rect.shrink(0.5), 3.0, Stroke::new(1.0, border));
    if checked {
        let o = rect.min;
        let stroke = Stroke::new(2.0, Color32::WHITE);
        let p = |x: f32, y: f32| Pos2::new(o.x + x, o.y + y);
        painter.line_segment([p(3.0, 7.5), p(6.0, 10.5)], stroke);
        painter.line_segment([p(6.0, 10.5), p(11.5, 4.0)], stroke);
    }
}

/// 트리 펼침 화살표 (닫힘 ">" / 열림 "v").
pub fn paint_chevron(painter: &Painter, center: Pos2, expanded: bool, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    let p = |x: f32, y: f32| Pos2::new(center.x + x, center.y + y);
    if expanded {
        painter.line_segment([p(-4.0, -2.0), p(0.0, 2.0)], stroke);
        painter.line_segment([p(0.0, 2.0), p(4.0, -2.0)], stroke);
    } else {
        painter.line_segment([p(-2.0, -4.0), p(2.0, 0.0)], stroke);
        painter.line_segment([p(2.0, 0.0), p(-2.0, 4.0)], stroke);
    }
}

/// 윤곽선만 있는 평평한 폴더 아이콘 (14 x 11).
pub fn paint_folder(painter: &Painter, left_center: Pos2, color: Color32) {
    let top = left_center.y - 5.5;
    let tab = Rect::from_min_size(Pos2::new(left_center.x, top), Vec2::new(6.0, 3.0));
    let body = Rect::from_min_size(Pos2::new(left_center.x, top + 2.0), Vec2::new(14.0, 9.0));
    painter.rect_filled(tab, 0.0, color);
    painter.rect_stroke(body.shrink(0.5), 0.0, Stroke::new(1.0, color));
}

/// 모서리 없는 얇은 막대 (비율 / 진행 표시).
pub fn paint_bar(painter: &Painter, rect: Rect, track: Color32, fill: Color32, fraction: f32) {
    painter.rect_filled(rect, 0.0, track);
    let w = (rect.width() * fraction.clamp(0.0, 1.0)).round();
    if w > 0.0 {
        let filled = Rect::from_min_size(rect.min, Vec2::new(w, rect.height()));
        painter.rect_filled(filled, 0.0, fill);
    }
}

/// 진행률을 모를 때 쓰는 좌우로 흐르는 막대.
pub fn indeterminate_bar(ui: &mut Ui, c: &Colors, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let chunk = rect.width() * 0.3;
    let travel = rect.width() - chunk;
    let phase = (t * 0.9).fract();
    let tri = if phase < 0.5 { phase * 2.0 } else { (1.0 - phase) * 2.0 };
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, c.bg_panel_header);
    let x = rect.left() + travel * tri;
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(chunk, rect.height())),
        0.0,
        c.accent,
    );
    ui.ctx().request_repaint();
}

pub fn text_at(painter: &Painter, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32) {
    painter.text(pos, align, text, font, color);
}

/// 라벨(보조색) + 값(굵게) 한 쌍을 한 줄에 그린다.
pub fn stat(ui: &mut Ui, c: &Colors, label: &str, value: &str) {
    ui.label(egui::RichText::new(label).color(c.text_secondary));
    ui.label(
        egui::RichText::new(value)
            .color(c.text_primary)
            .family(crate::theme::bold_family()),
    );
}
