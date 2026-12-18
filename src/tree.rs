//! 폴더 트리: 목록 인덱스 + 보이는 줄 캐시 + 가상 스크롤 그리기.
use crate::{
    i18n::tr,
    model::{format_bytes, Lang, ScanData},
    theme::Colors,
    ui_kit,
};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, ScrollArea, Sense, Stroke, Ui, Vec2};
use std::collections::HashSet;

const ROW_H: f32 = 26.0;
const HEADER_H: f32 = 26.0;
const INDENT: f32 = 18.0;
/// 줄 왼쪽에서 이름 글자까지 (들여쓰기 제외): 체크박스 + 화살표 + 아이콘 + 여백
const NAME_X_OFFSET: f32 = 58.0;
/// 이름 오른쪽 끝에서 오른쪽 열(용량/비율)까지 필요한 너비
const NAME_CLIP_GAP: f32 = 292.0;
const SCROLLBAR_W: f32 = 12.0;

/// 글자 폭 어림값 (맑은 고딕 13px 기준: 영문 7px, 한글 등 13.5px)
fn estimate_text_w(text: &str) -> f32 {
    text.chars().map(|ch| if ch.is_ascii() { 7.0 } else { 13.5 }).sum()
}

pub struct TreeState {
    /// 목록 위치(0부터) 기준 자식 목록. 용량 큰 순서로 정렬되어 있다.
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    /// 지금 화면에 보이는 줄(목록 위치). 펼침/검색이 바뀔 때만 다시 만든다.
    visible: Vec<usize>,
    pub dirty: bool,
    filter_used: String,
    /// 보이는 줄의 이름이 잘리지 않으려면 필요한 줄 너비 (넘으면 가로 스크롤)
    needed_w: f32,
    /// 지난 프레임의 가로 스크롤 위치 (머리글을 같이 밀기 위해)
    h_offset: f32,
}

impl TreeState {
    pub fn build(scan: &ScanData) -> Self {
        let n = scan.folders.len();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut roots = Vec::new();
        for (i, f) in scan.folders.iter().enumerate() {
            match f.parent_id {
                Some(p) if p >= 1 && p - 1 < n => children[p - 1].push(i),
                Some(_) => {}
                None => roots.push(i),
            }
        }
        let sort = |list: &mut Vec<usize>| {
            list.sort_by(|&a, &b| {
                let (fa, fb) = (&scan.folders[a], &scan.folders[b]);
                fb.size
                    .cmp(&fa.size)
                    .then_with(|| fa.name.to_lowercase().cmp(&fb.name.to_lowercase()))
            })
        };
        sort(&mut roots);
        for list in children.iter_mut() {
            sort(list);
        }
        Self {
            children,
            roots,
            visible: Vec::new(),
            dirty: true,
            filter_used: String::new(),
            needed_w: 0.0,
            h_offset: 0.0,
        }
    }

    pub fn has_children(&self, index: usize) -> bool {
        !self.children[index].is_empty()
    }

    fn rebuild(&mut self, scan: &ScanData, expanded: &HashSet<usize>, filter: &str) {
        let query = filter.trim().to_lowercase();
        let relevant: Option<Vec<bool>> = if query.is_empty() {
            None
        } else {
            let mut rel = vec![false; scan.folders.len()];
            for (i, f) in scan.folders.iter().enumerate() {
                if !f.name.to_lowercase().contains(&query) {
                    continue;
                }
                let mut cur = Some(i);
                while let Some(k) = cur {
                    if rel[k] {
                        break;
                    }
                    rel[k] = true;
                    cur = scan.folders[k].parent_id.and_then(|p| p.checked_sub(1));
                }
            }
            Some(rel)
        };
        self.visible.clear();
        let mut stack: Vec<usize> = self.roots.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            if let Some(rel) = &relevant {
                if !rel[i] {
                    continue;
                }
            }
            self.visible.push(i);
            if relevant.is_some() || expanded.contains(&scan.folders[i].id) {
                stack.extend(self.children[i].iter().rev().copied());
            }
        }
        let mut needed = 0.0f32;
        for &i in &self.visible {
            let f = &scan.folders[i];
            let name_x = 12.0 + (f.depth.min(7) as f32) * INDENT + NAME_X_OFFSET;
            needed = needed.max(name_x + estimate_text_w(&f.name));
        }
        self.needed_w = needed + NAME_CLIP_GAP + 8.0;
        self.filter_used = filter.to_owned();
        self.dirty = false;
    }

    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }
}

struct Cols {
    size_right: f32,
    bar_left: f32,
    bar_w: f32,
    pct_right: f32,
    name_clip_right: f32,
}

fn cols(rect: Rect) -> Cols {
    let pct_right = rect.right() - 14.0;
    let bar_w = 110.0;
    let bar_left = pct_right - 52.0 - 10.0 - bar_w;
    let size_right = bar_left - 22.0;
    Cols {
        size_right,
        bar_left,
        bar_w,
        pct_right,
        name_clip_right: size_right - 84.0,
    }
}

#[derive(Default)]
pub struct TreeOutput {
    /// 체크/펼침 중 무엇이든 바뀌었으면 true (저장 대상)
    pub changed: bool,
    /// 체크 상태가 바뀌었으면 true
    pub checked_changed: bool,
    /// 우클릭 메뉴에서 "탐색기에서 열기"를 고른 폴더 경로
    pub open_folder: Option<String>,
}

pub fn show(
    ui: &mut Ui,
    c: &Colors,
    lang: Lang,
    scan: &ScanData,
    tree: &mut TreeState,
    checked: &mut HashSet<usize>,
    expanded: &mut HashSet<usize>,
    filter: &str,
) -> TreeOutput {
    let query_active = !filter.trim().is_empty();
    if tree.dirty || tree.filter_used != filter {
        tree.rebuild(scan, expanded, filter);
    }
    let font = FontId::proportional(13.0);

    // 열 머리글 (가로 스크롤 위치만큼 같이 민다)
    let viewport_w = ui.available_width();
    let content_w = (viewport_w - SCROLLBAR_W).max(tree.needed_w);
    let (hrect, _) = ui.allocate_exact_size(Vec2::new(viewport_w, HEADER_H), Sense::hover());
    {
        let p = ui.painter().with_clip_rect(hrect);
        p.rect_filled(hrect, 0.0, c.bg_panel_header);
        p.hline(
            hrect.x_range(),
            hrect.bottom() - 0.5,
            Stroke::new(1.0, c.border),
        );
        let virt = Rect::from_min_size(
            Pos2::new(hrect.left() - tree.h_offset, hrect.top()),
            Vec2::new(content_w, HEADER_H),
        );
        let k = cols(virt);
        let y = hrect.center().y;
        let sec = c.text_secondary;
        p.text(Pos2::new(virt.left() + 12.0, y), Align2::LEFT_CENTER, tr(lang, "폴더 이름"), font.clone(), sec);
        p.text(Pos2::new(k.size_right, y), Align2::RIGHT_CENTER, tr(lang, "용량"), font.clone(), sec);
        p.text(Pos2::new(k.bar_left, y), Align2::LEFT_CENTER, tr(lang, "전체 대비 비율"), font.clone(), sec);
    }

    if tree.visible.is_empty() {
        ui.add_space(24.0);
        let msg = if query_active {
            tr(lang, "검색어와 일치하는 폴더가 없어요.")
        } else {
            tr(lang, "집계할 폴더가 없어요.")
        };
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(msg).color(c.text_secondary));
        });
        return TreeOutput::default();
    }

    let mut toggle_expand: Option<usize> = None;
    let mut toggle_check: Option<usize> = None;
    let mut open_folder: Option<usize> = None;

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::both()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_H, tree.visible.len(), |ui, range| {
                for row in range {
                    let index = tree.visible[row];
                    let f = &scan.folders[index];
                    let is_checked = checked.contains(&f.id);
                    let has_children = tree.has_children(index);
                    let is_open = query_active || expanded.contains(&f.id);

                    let w = content_w;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, ROW_H), Sense::click());
                    let k = cols(rect);
                    let p = ui.painter();

                    if is_checked {
                        p.rect_filled(rect, 0.0, c.bg_tab_active2);
                    } else if resp.hovered() {
                        p.rect_filled(rect, 0.0, c.bg_tab_hover);
                    }

                    let indent = 12.0 + (f.depth.min(7) as f32) * INDENT;
                    let cy = rect.center().y;
                    let cb = Rect::from_min_size(
                        Pos2::new(rect.left() + indent, cy - 7.5),
                        Vec2::new(15.0, 15.0),
                    );
                    ui_kit::paint_checkbox(p, c, cb, is_checked);

                    let chev_x = cb.right() + 12.0;
                    if has_children && !query_active {
                        ui_kit::paint_chevron(p, Pos2::new(chev_x, cy), is_open, c.text_secondary);
                    }
                    let icon_left = chev_x + 9.0;
                    ui_kit::paint_folder(p, Pos2::new(icon_left, cy), c.text_secondary);

                    let name_pos = Pos2::new(icon_left + 14.0 + 8.0, cy);
                    let clip = Rect::from_min_max(
                        Pos2::new(name_pos.x, rect.top()),
                        Pos2::new(k.name_clip_right.max(name_pos.x), rect.bottom()),
                    );
                    p.with_clip_rect(clip).text(
                        name_pos,
                        Align2::LEFT_CENTER,
                        &f.name,
                        font.clone(),
                        c.text_primary,
                    );
                    p.text(
                        Pos2::new(k.size_right, cy),
                        Align2::RIGHT_CENTER,
                        format_bytes(f.size),
                        font.clone(),
                        c.text_primary,
                    );
                    let bar = Rect::from_min_size(
                        Pos2::new(k.bar_left, cy - 3.0),
                        Vec2::new(k.bar_w, 6.0),
                    );
                    let mut fraction = (f.ratio / 100.0) as f32;
                    if f.ratio > 0.0 {
                        fraction = fraction.max(0.01);
                    }
                    let fill = if f.depth > 0 { c.accent.gamma_multiply(0.6) } else { c.accent };
                    ui_kit::paint_bar(p, bar, c.bg_panel_header, fill, fraction);
                    p.text(
                        Pos2::new(k.pct_right, cy),
                        Align2::RIGHT_CENTER,
                        format!("{:.1}%", f.ratio),
                        font.clone(),
                        c.text_secondary,
                    );

                    if resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let cb_hit = cb.expand2(Vec2::new(6.0, 6.0));
                            if cb_hit.contains(pos) {
                                toggle_check = Some(index);
                            } else if has_children && !query_active && pos.x < k.name_clip_right {
                                toggle_expand = Some(index);
                            }
                        }
                    }
                    resp.context_menu(|ui| {
                        if ui.button(tr(lang, "탐색기에서 열기")).clicked() {
                            open_folder = Some(index);
                            ui.close_menu();
                        }
                    });
                    let _ = resp.on_hover_text(&f.path);
                }
            });
        tree.h_offset = area.state.offset.x;
    });

    let mut out = TreeOutput::default();
    if let Some(index) = toggle_check {
        // 하위 폴더는 건드리지 않고 이 폴더만 체크/해제한다.
        let id = scan.folders[index].id;
        if !checked.remove(&id) {
            checked.insert(id);
        }
        out.changed = true;
        out.checked_changed = true;
    }
    if let Some(index) = toggle_expand {
        let id = scan.folders[index].id;
        if !expanded.remove(&id) {
            expanded.insert(id);
        }
        tree.dirty = true;
        out.changed = true;
    }
    out.open_folder = open_folder.map(|i| scan.folders[i].path.clone());
    out
}
