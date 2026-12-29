use std::hash::Hash;

use chrono::{Datelike, Local, NaiveDate};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Layout, Response,
    RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, Widget,
};

use crate::models::{
    accept_date_input, date_input_status, format_date_short, mask_phone, normalize_date_input,
    normalize_phone, parse_ru_date, quick_date_presets, system_date_separator, DateInputStatus,
    DocStatus,
};
use crate::theme::{font_medium, font_regular, font_semibold, mix, Palette};

// ---------------------------------------------------------------------------
// Каркасы
// ---------------------------------------------------------------------------

pub fn card_frame(p: &Palette) -> Frame {
    Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(crate::theme::dp(14.0, 12.0) as u8))
        .inner_margin(crate::theme::pad(18))
}

// ---------------------------------------------------------------------------
// Заголовки и подписи
// ---------------------------------------------------------------------------

pub fn section_heading(ui: &mut Ui, p: &Palette, title: &str) {
    ui.label(RichText::new(title).font(font_semibold(16.0)).color(p.text));
}

pub fn form_label(ui: &mut Ui, p: &Palette, label: &str, required: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(RichText::new(label).font(font_medium(12.5)).color(p.muted));
        if required {
            ui.label(RichText::new("*").font(font_semibold(13.0)).color(p.danger));
        }
    });
}

// ---------------------------------------------------------------------------
// Кнопки
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Ghost,
    Tint,
    Danger,
    DangerSolid,
}

pub struct Btn<'a> {
    label: &'a str,
    kind: BtnKind,
    palette: Palette,
    min_width: f32,
    height: f32,
    font_size: f32,
    pad_x: f32,
    radius: u8,
}

impl<'a> Btn<'a> {
    pub fn new(label: &'a str, kind: BtnKind, p: &Palette) -> Self {
        Self {
            label,
            kind,
            palette: *p,
            min_width: 0.0,
            height: crate::theme::dp(38.0, 32.0),
            font_size: 13.5,
            pad_x: crate::theme::dp(16.0, 12.0),
            radius: crate::theme::dp(9.0, 8.0) as u8,
        }
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub fn small(mut self) -> Self {
        self.height = crate::theme::dp(31.0, 27.0);
        self.font_size = 12.5;
        self.pad_x = crate::theme::dp(11.0, 9.0);
        self.radius = crate::theme::dp(8.0, 7.0) as u8;
        self
    }

    pub fn compact(mut self) -> Self {
        self.height = crate::theme::dp(27.0, 24.0);
        self.font_size = 12.0;
        self.pad_x = crate::theme::dp(9.0, 7.5);
        self.radius = crate::theme::dp(7.0, 6.0) as u8;
        self
    }
}

impl Widget for Btn<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = self.palette;
        let enabled = ui.is_enabled();
        let (fill, hover, pressed, stroke, stroke_hover, fg) = match self.kind {
            BtnKind::Primary => (
                p.accent,
                p.accent_hover,
                p.accent_pressed,
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
                p.on_accent,
            ),
            BtnKind::Secondary => (
                p.card_alt,
                mix(p.card_alt, p.text, 0.08),
                mix(p.card_alt, p.accent, 0.16),
                p.border,
                p.border_strong,
                p.text,
            ),
            BtnKind::Ghost => (
                Color32::TRANSPARENT,
                p.card_alt,
                mix(p.card_alt, p.accent, 0.18),
                Color32::TRANSPARENT,
                p.border,
                p.muted,
            ),
            BtnKind::Tint => (
                p.accent_soft,
                mix(p.accent_soft, p.accent, 0.16),
                mix(p.accent_soft, p.accent, 0.27),
                mix(p.accent_soft, p.accent, 0.28),
                mix(p.accent, p.accent_soft, 0.25),
                p.accent,
            ),
            BtnKind::Danger => (
                p.danger_soft,
                mix(p.danger_soft, p.danger, 0.15),
                mix(p.danger_soft, p.danger, 0.26),
                mix(p.danger_soft, p.danger, 0.32),
                mix(p.danger_soft, p.danger, 0.55),
                p.danger,
            ),
            BtnKind::DangerSolid => (
                p.danger,
                mix(p.danger, Color32::WHITE, 0.12),
                mix(p.danger, Color32::BLACK, 0.12),
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
                Color32::WHITE,
            ),
        };

        let (fill, hover, pressed, stroke, stroke_hover, fg) = if enabled {
            (fill, hover, pressed, stroke, stroke_hover, fg)
        } else {
            let dim = |c: Color32| mix(c, p.card, 0.60);
            (dim(fill), dim(fill), dim(fill), dim(stroke), dim(stroke), dim(fg))
        };

        let font = font_medium(self.font_size);
        let galley = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), font, fg);
        let width = (galley.size().x + self.pad_x * 2.0)
            .max(self.min_width)
            .max(1.0);
        let desired = Vec2::new(width.ceil(), self.height);
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(desired, sense);

        if ui.is_rect_visible(rect) {
            let is_down = enabled && response.is_pointer_button_down_on();
            let is_hover = enabled && response.hovered();
            let bg = if is_down {
                pressed
            } else if is_hover {
                hover
            } else {
                fill
            };
            let mut border = if is_hover { stroke_hover } else { stroke };
            if response.has_focus() {
                border = p.accent;
            }
            let painter = ui.painter();
            if bg != Color32::TRANSPARENT || border != Color32::TRANSPARENT {
                painter.rect(
                    rect,
                    CornerRadius::same(self.radius),
                    bg,
                    Stroke::new(1.0_f32, border),
                    StrokeKind::Inside,
                );
            }
            let text_pos = rect.center() - galley.size() * 0.5;
            // Оптическое центрирование по высоте (шрифт имеет небольшой верхний вынос).
            let text_pos = egui::pos2(text_pos.x.round(), (text_pos.y - 0.5).round());
            painter.galley(text_pos, galley, fg);
        }

        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

/// Ссылка-возврат («Назад…»): стрелка и текст выровнены по центру по вертикали.
pub fn back_link(ui: &mut Ui, p: &Palette, label: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_medium(12.5), p.muted);
    let arrow_w = 15.0_f32;
    let gap = 7.0_f32;
    let w = (arrow_w + gap + galley.size().x + 14.0).ceil();
    let h = crate::theme::dp(30.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let painter = ui.painter();
        if hovered {
            painter.rect_filled(rect, CornerRadius::same(8), p.card_alt);
        }
        let color = if hovered { p.text } else { p.muted };
        let cy = rect.center().y;
        let ax = rect.left() + 8.0;
        let stroke = Stroke::new(1.6_f32, color);
        painter.line_segment([egui::pos2(ax, cy), egui::pos2(ax + arrow_w, cy)], stroke);
        painter.line_segment([egui::pos2(ax, cy), egui::pos2(ax + 5.0, cy - 5.0)], stroke);
        painter.line_segment([egui::pos2(ax, cy), egui::pos2(ax + 5.0, cy + 5.0)], stroke);
        let text_pos = egui::pos2(
            ax + arrow_w + gap,
            cy - galley.size().y * 0.5 - 0.5,
        );
        painter.galley(text_pos, galley, color);
    }
    response
}

// ---------------------------------------------------------------------------
// Значки статусов
// ---------------------------------------------------------------------------

/// Компактный бейдж-«таблетка» с фиксированной высотой: не растягивается
/// в горизонтальных раскладках с выравниванием по центру.
pub fn badge(ui: &mut Ui, label: &str, fg: Color32, bg: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_medium(12.0), fg);
    let h = (galley.size().y + crate::theme::dp(5.0, 3.5))
        .max(crate::theme::dp(20.0, 18.0))
        .round();
    let w = (galley.size().x + crate::theme::dp(18.0, 14.0)).ceil();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let radius = (h * 0.5).round().clamp(0.0, 255.0) as u8;
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(radius), bg);
        let pos = rect.center() - galley.size() * 0.5 - Vec2::new(0.0, 0.5);
        painter.galley(pos, galley, fg);
    }
    response
}

pub fn status_badge(ui: &mut Ui, p: &Palette, status: DocStatus) -> Response {
    let (fg, bg) = p.status_colors(status);
    badge(ui, status.label(), fg, bg)
}

pub fn count_badge(ui: &mut Ui, p: &Palette, count: usize) -> Response {
    badge(ui, &count.to_string(), p.muted, p.card_alt)
}

// ---------------------------------------------------------------------------
// Переключатель
// ---------------------------------------------------------------------------

pub fn switch(ui: &mut Ui, p: &Palette, on: &mut bool) -> Response {
    let desired = Vec2::new(42.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let t = if *on { 1.0 } else { 0.0 };
        let track = mix(p.border_strong, p.accent, t);
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(12), track);
        let r = 9.0;
        let cx = if *on { rect.right() - 3.0 - r } else { rect.left() + 3.0 + r };
        let center = egui::pos2(cx, rect.center().y);
        painter.circle_filled(center + Vec2::new(0.0, 1.0), r, Color32::from_black_alpha(35));
        painter.circle_filled(center, r, Color32::WHITE);
    }
    response
}

// ---------------------------------------------------------------------------
// Поля ввода
// ---------------------------------------------------------------------------

pub fn text_input(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
) -> Response {
    ui.add(
        TextEdit::singleline(value)
            .id_salt(id_salt)
            .font(font_regular(14.0))
            .text_color(p.text)
            .background_color(p.input)
            .hint_text(RichText::new(hint).font(font_regular(14.0)).color(p.faint))
            .margin(crate::theme::pad_xy(12, 10))
            .desired_width(f32::INFINITY),
    )
}

pub fn text_area(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
    rows: usize,
) -> Response {
    ui.add(
        TextEdit::multiline(value)
            .id_salt(id_salt)
            .font(font_regular(14.0))
            .text_color(p.text)
            .background_color(p.input)
            .hint_text(RichText::new(hint).font(font_regular(14.0)).color(p.faint))
            .margin(crate::theme::pad(10))
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    )
}

// ---------------------------------------------------------------------------
// Телефон с маской
// ---------------------------------------------------------------------------

/// Поле телефона с маской +7 (XXX) XXX-XX-XX: цифры форматируются по мере ввода,
/// начальные 7/8 отбрасываются. Неполный номер после ухода из поля подсвечивается.
pub fn phone_input(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
) -> Response {
    let base_id = ui.make_persistent_id(("phone_input", id_salt));
    let resp = ui.add(
        TextEdit::singleline(value)
            .id_salt(base_id)
            .font(font_regular(14.0))
            .text_color(p.text)
            .background_color(p.input)
            .hint_text(RichText::new(hint).font(font_regular(14.0)).color(p.faint))
            .margin(crate::theme::pad_xy(12, 10))
            .char_limit(18)
            .desired_width(f32::INFINITY),
    );
    if resp.changed() {
        let masked = mask_phone(value);
        if *value != masked {
            *value = masked;
            // Курсор — в конец, чтобы цифры дописывались после разделителей маски.
            let end = value.chars().count();
            if let Some(mut state) = TextEdit::load_state(ui.ctx(), resp.id) {
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(end),
                )));
                TextEdit::store_state(ui.ctx(), resp.id, state);
            }
        }
    }
    // Проверка полноты номера — после ухода из поля (не мешает вводу).
    let invalid = !value.trim().is_empty()
        && normalize_phone(value).is_none()
        && !resp.has_focus();
    if invalid {
        ui.painter().rect_stroke(
            resp.rect.expand(1.0),
            CornerRadius::same(7),
            Stroke::new(1.4_f32, p.danger),
            StrokeKind::Outside,
        );
        ui.add(
            egui::Label::new(
                RichText::new("Введите номер полностью: +7 (999) 123-45-67")
                    .font(font_regular(11.5))
                    .color(p.danger),
            )
            .wrap(),
        );
    }
    resp
}

/// Поле телефона с подписью сверху (маска +7 (XXX) XXX-XX-XX).
pub fn field_phone(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    required: bool,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
        form_label(ui, p, label, required);
        phone_input(ui, p, id_salt, value, hint)
    })
    .inner
}

// ---------------------------------------------------------------------------
// Выпадающий список (селект)
// ---------------------------------------------------------------------------

/// Вариант выпадающего списка: значение, подпись и цвет текста.
pub struct SelectOption<T> {
    pub value: T,
    pub label: String,
    pub color: Color32,
}

/// Выпадающий список (селект): поле с текущим значением и стрелкой, по клику
/// открывается список вариантов. Возвращает `Some(новое значение)`, если
/// пользователь выбрал другой пункт.
pub fn select<T: Copy + PartialEq>(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    selected: T,
    options: &[SelectOption<T>],
) -> Option<T> {
    let base_id = ui.make_persistent_id(("select", id_salt));
    let popup_id = base_id.with("popup");
    let width = ui.available_width().max(80.0);
    let height = picker_height();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let open = ui.memory(|m| m.is_popup_open(popup_id));
    if resp.clicked() {
        if open {
            ui.memory_mut(|m| m.close_popup());
        } else {
            ui.memory_mut(|m| m.open_popup(popup_id));
        }
    }
    let selected_opt = options.iter().find(|o| o.value == selected);
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let stroke = if open {
            p.accent
        } else if hovered {
            mix(p.border, p.accent, 0.45)
        } else {
            p.border
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(6),
            p.input,
            Stroke::new(1.0_f32, stroke),
            StrokeKind::Inside,
        );
        if let Some(opt) = selected_opt {
            painter.text(
                egui::pos2(rect.left() + crate::theme::dp(12.0, 10.0), rect.center().y - 0.5),
                egui::Align2::LEFT_CENTER,
                &opt.label,
                font_medium(13.5),
                opt.color,
            );
        }
        // Стрелка-шеврон справа (при открытом списке развёрнута вверх).
        let cx = rect.right() - 15.0;
        let cy = rect.center().y;
        let ac = if open || hovered { p.accent } else { p.muted };
        let sw = Stroke::new(1.6_f32, ac);
        if open {
            painter.line_segment(
                [egui::pos2(cx - 4.5, cy + 2.0), egui::pos2(cx, cy - 2.5)],
                sw,
            );
            painter.line_segment(
                [egui::pos2(cx, cy - 2.5), egui::pos2(cx + 4.5, cy + 2.0)],
                sw,
            );
        } else {
            painter.line_segment(
                [egui::pos2(cx - 4.5, cy - 2.5), egui::pos2(cx, cy + 2.0)],
                sw,
            );
            painter.line_segment(
                [egui::pos2(cx, cy + 2.0), egui::pos2(cx + 4.5, cy - 2.5)],
                sw,
            );
        }
    }

    let mut chosen: Option<T> = None;
    let close = egui::popup::PopupCloseBehavior::CloseOnClickOutside;
    // Список открывается вниз, а если там не хватает места до края видимой
    // области — вверх, чтобы панель списка целиком помещалась в окне.
    let est_height = options.len() as f32 * crate::theme::dp(34.0, 30.0) + crate::theme::dp(24.0, 18.0);
    let screen = ui.ctx().screen_rect();
    let space_below = screen.bottom() - resp.rect.bottom();
    let space_above = resp.rect.top() - screen.top();
    let above_or_below = if space_below >= est_height || space_below >= space_above {
        egui::AboveOrBelow::Below
    } else {
        egui::AboveOrBelow::Above
    };
    if let Some(picked) = egui::popup::popup_above_or_below_widget(
        ui,
        popup_id,
        &resp,
        above_or_below,
        close,
        |ui| {
        ui.set_min_width((width - 16.0).max(60.0));
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut picked: Option<T> = None;
        let row_h = crate::theme::dp(32.0, 28.0);
        for opt in options {
            let row_w = ui.available_width();
            let (r, rr) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());
            let rr = rr.on_hover_cursor(CursorIcon::PointingHand);
            if ui.is_rect_visible(r) {
                let is_sel = opt.value == selected;
                let hov = rr.hovered();
                let painter = ui.painter();
                if is_sel {
                    painter.rect(
                        r,
                        CornerRadius::same(7),
                        p.accent_soft,
                        Stroke::new(1.0_f32, mix(p.accent_soft, p.accent, 0.45)),
                        StrokeKind::Inside,
                    );
                } else if hov {
                    painter.rect(
                        r,
                        CornerRadius::same(7),
                        p.card_alt,
                        Stroke::new(1.0_f32, p.border),
                        StrokeKind::Inside,
                    );
                }
                painter.text(
                    egui::pos2(r.left() + crate::theme::dp(10.0, 8.0), r.center().y - 0.5),
                    egui::Align2::LEFT_CENTER,
                    &opt.label,
                    font_medium(13.0),
                    opt.color,
                );
            }
            if rr.clicked() {
                picked = Some(opt.value);
            }
        }
        picked
        },
    ) {
        chosen = picked;
    }
    if chosen.is_some() {
        ui.memory_mut(|m| m.close_popup());
    }
    chosen
}

// ---------------------------------------------------------------------------
// Ввод даты с календарём
// ---------------------------------------------------------------------------

const MONTHS_NOMINATIVE: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];

fn paint_calendar_icon(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let body = egui::Rect::from_center_size(center + Vec2::new(0.0, 1.5), Vec2::new(16.0, 14.0));
    painter.rect_stroke(
        body,
        CornerRadius::same(3),
        Stroke::new(1.6_f32, color),
        StrokeKind::Inside,
    );
    let line_y = body.top() + 4.5;
    painter.line_segment(
        [
            egui::pos2(body.left() + 0.8, line_y),
            egui::pos2(body.right() - 0.8, line_y),
        ],
        Stroke::new(1.4_f32, color),
    );
    for dx in [-4.0_f32, 4.0] {
        painter.line_segment(
            [
                egui::pos2(center.x + dx, body.top() - 3.0),
                egui::pos2(center.x + dx, body.top() + 1.8),
            ],
            Stroke::new(1.6_f32, color),
        );
    }
    painter.circle_filled(egui::pos2(body.center().x, body.center().y + 2.4), 1.9, color);
}

/// Поле ввода даты в формате ДД.ММ.ГГГГ с кнопкой-календарём.
/// Дату можно ввести с клавиатуры или выбрать в календаре. При вводе работает
/// маска и проверка допустимости даты; после завершения ввода год из двух цифр
/// дополняется до четырёх (01.01.26 → 01.01.2026).
pub fn date_input(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
) -> Response {
    let base_id = ui.make_persistent_id(("date_input", id_salt));
    let popup_id = base_id.with("popup");
    let view_id = base_id.with("view");
    let sep = system_date_separator();
    let hint_text = if sep == '.' {
        hint.to_string()
    } else {
        hint.replace('.', &sep.to_string())
    };
    let mut picked = false;
    let mut error_msg: Option<String> = None;

    let mut edit_resp = ui
        .horizontal(|ui| {
            let gap_x = crate::theme::dp(6.0, 4.0);
            ui.spacing_mut().item_spacing.x = gap_x;
            let btn_w = crate::theme::dp(40.0, 34.0);
            let btn_h = picker_height();
            // desired_width у TextEdit — это ширина текстовой области без полей (12+12),
            // поэтому вычитаем и их, чтобы поле вместе с кнопкой точно влезло в колонку.
            let margin_x = if crate::theme::compact() { 16.0_f32 } else { 24.0_f32 };
            let edit_w = (ui.available_width() - btn_w - gap_x - margin_x).max(40.0);
            let before = value.clone();
            let mut te = ui.add(
                TextEdit::singleline(value)
                    .id_salt(base_id.with("text"))
                    .font(font_regular(14.0))
                    .text_color(p.text)
                    .background_color(p.input)
                    .hint_text(
                        RichText::new(hint_text.as_str())
                            .font(font_regular(14.0))
                            .color(p.faint),
                    )
                    .margin(crate::theme::pad_xy(12, 10))
                    .char_limit(10)
                    .desired_width(edit_w),
            );
            // Маска ввода даты: из любого ввода остаются только цифры (до 8),
            // разделители расставляются автоматически: 01012026 → 01.01.2026.
            // Невозможные даты (32.13.2026, 31.02.2026) отсекаются сразу.
            if te.changed() {
                let accepted = accept_date_input(&before, value, sep);
                if *value != accepted {
                    *value = accepted;
                    // После автоформатирования переносим курсор в конец,
                    // чтобы следующие цифры дописывались после разделителей.
                    let end = value.chars().count();
                    if let Some(mut state) = TextEdit::load_state(ui.ctx(), te.id) {
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                            egui::text::CCursor::new(end),
                        )));
                        TextEdit::store_state(ui.ctx(), te.id, state);
                    }
                }
            }
            // Завершение ввода (ушли из поля или нажали Enter): год из двух цифр
            // дополняется до четырёх: 01.01.26 → 01.01.2026.
            let finished = te.lost_focus();
            if finished {
                let normalized = normalize_date_input(value, sep);
                if *value != normalized {
                    *value = normalized;
                    te.mark_changed();
                    error_msg = None;
                }
            }
            // Валидация: недописанная дата подсвечивается после ухода из поля,
            // некорректная — всегда.
            match date_input_status(value) {
                DateInputStatus::Invalid => {
                    error_msg = Some("Некорректная дата".to_string());
                }
                DateInputStatus::Incomplete if !te.has_focus() => {
                    error_msg = Some(format!("Введите дату полностью: ДД{sep}ММ{sep}ГГГГ"));
                }
                _ => {}
            }
            if error_msg.is_some() {
                ui.painter().rect_stroke(
                    te.rect.expand(1.0),
                    CornerRadius::same(7),
                    Stroke::new(1.4_f32, p.danger),
                    StrokeKind::Outside,
                );
            }
            let (rect, btn_resp) = ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
            let btn_resp = btn_resp.on_hover_cursor(CursorIcon::PointingHand);
            if ui.is_rect_visible(rect) {
                let hovered = btn_resp.hovered();
                let open = ui.memory(|m| m.is_popup_open(popup_id));
                let fill = if open || hovered { p.accent_soft } else { p.input };
                let stroke = if open || hovered {
                    mix(p.accent_soft, p.accent, 0.45)
                } else {
                    p.border
                };
                ui.painter().rect(
                    rect,
                    CornerRadius::same(6),
                    fill,
                    Stroke::new(1.0_f32, stroke),
                    StrokeKind::Inside,
                );
                paint_calendar_icon(
                    ui.painter(),
                    rect.center(),
                    if open || hovered { p.accent } else { p.muted },
                );
            }
            let btn_resp = btn_resp.on_hover_text("Выбрать дату в календаре");
            if btn_resp.clicked() {
                let open = ui.memory(|m| m.is_popup_open(popup_id));
                if open {
                    ui.memory_mut(|m| m.close_popup());
                } else {
                    let base = parse_ru_date(value).unwrap_or_else(|| Local::now().date_naive());
                    ui.memory_mut(|m| {
                        m.data.insert_temp(view_id, (base.year(), base.month()));
                        m.open_popup(popup_id);
                    });
                }
            }
            let close = egui::popup::PopupCloseBehavior::CloseOnClickOutside;
            // Календарь раскрывается вниз, а если до нижнего края окна не хватает
            // места — вверх, чтобы панель с шаблонами быстрого ввода не обрезалась.
            let est_height = crate::theme::dp(430.0, 370.0);
            let screen = ui.ctx().screen_rect();
            let space_below = screen.bottom() - btn_resp.rect.bottom();
            let space_above = btn_resp.rect.top() - screen.top();
            let above_or_below = if space_below >= est_height || space_below >= space_above {
                egui::AboveOrBelow::Below
            } else {
                egui::AboveOrBelow::Above
            };
            if let Some(changed) = egui::popup::popup_above_or_below_widget(
                ui,
                popup_id,
                &btn_resp,
                above_or_below,
                close,
                |ui| calendar_ui(ui, p, view_id, value),
            ) {
                if changed {
                    picked = true;
                }
            }
            te
        })
        .inner;
    if picked {
        ui.memory_mut(|m| m.close_popup());
        edit_resp.mark_changed();
        error_msg = None;
    }
    if let Some(msg) = error_msg {
        ui.add(
            egui::Label::new(RichText::new(msg).font(font_regular(11.5)).color(p.danger))
                .wrap(),
        );
    }
    edit_resp
}

fn calendar_ui(ui: &mut Ui, p: &Palette, view_id: Id, value: &mut String) -> bool {
    let today = Local::now().date_naive();
    let selected = parse_ru_date(value);
    let mut view: (i32, u32) = ui.data(|d| d.get_temp::<(i32, u32)>(view_id)).unwrap_or_else(|| {
        let base = selected.unwrap_or(today);
        (base.year(), base.month())
    });
    let mut picked = false;
    ui.set_width(crate::theme::dp(248.0, 226.0));

    // Заголовок: переключение месяца.
    ui.horizontal(|ui| {
        if ui
            .add(Btn::new("‹", BtnKind::Ghost, p).compact().min_width(28.0))
            .clicked()
        {
            if view.1 == 1 {
                view = (view.0 - 1, 12);
            } else {
                view.1 -= 1;
            }
        }
        ui.allocate_ui_with_layout(
            Vec2::new(crate::theme::dp(178.0, 158.0), crate::theme::dp(28.0, 25.0)),
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} {}",
                        MONTHS_NOMINATIVE[(view.1 - 1) as usize],
                        view.0
                    ))
                    .font(font_semibold(13.5))
                    .color(p.text),
                );
            },
        );
        if ui
            .add(Btn::new("›", BtnKind::Ghost, p).compact().min_width(28.0))
            .clicked()
        {
            if view.1 == 12 {
                view = (view.0 + 1, 1);
            } else {
                view.1 += 1;
            }
        }
    });
    ui.add_space(crate::theme::vs(6.0));

    // Дни недели (неделя с понедельника).
    let cell = Vec2::new(crate::theme::dp(32.0, 29.0), crate::theme::dp(28.0, 25.0));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, wd) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"].iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(Vec2::new(cell.x, crate::theme::dp(20.0, 17.0)), Sense::hover());
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                *wd,
                font_medium(11.0),
                if i >= 5 { p.faint } else { p.muted },
            );
        }
    });

    let first = NaiveDate::from_ymd_opt(view.0, view.1, 1);
    let (offset, days_in_month) = match first {
        Some(d) => {
            let next = if view.1 == 12 {
                NaiveDate::from_ymd_opt(view.0 + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(view.0, view.1 + 1, 1)
            };
            let count = next.map(|n| (n - d).num_days()).unwrap_or(30);
            (d.weekday().num_days_from_monday() as i64, count)
        }
        None => (0, 30),
    };

    for row in 0..6 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for col in 0..7usize {
                let idx = row * 7 + col as i64 - offset;
                let date = if (0..days_in_month).contains(&idx) {
                    NaiveDate::from_ymd_opt(view.0, view.1, (idx + 1) as u32)
                } else {
                    None
                };
                let sense = if date.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let (rect, resp) = ui.allocate_exact_size(cell, sense);
                if let Some(date) = date {
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    let is_selected = selected == Some(date);
                    let is_today = date == today;
                    let is_weekend = col >= 5;
                    let painter = ui.painter();
                    if is_selected {
                        painter.rect_filled(rect.shrink(1.5), CornerRadius::same(7), p.accent);
                    } else if resp.hovered() {
                        painter.rect_filled(rect.shrink(1.5), CornerRadius::same(7), p.accent_soft);
                    } else if is_today {
                        painter.rect_stroke(
                            rect.shrink(1.5),
                            CornerRadius::same(7),
                            Stroke::new(1.2_f32, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    let color = if is_selected {
                        p.on_accent
                    } else if is_weekend {
                        p.muted
                    } else {
                        p.text
                    };
                    painter.text(
                        rect.center() - Vec2::new(0.0, 0.5),
                        egui::Align2::CENTER_CENTER,
                        date.day().to_string(),
                        font_medium(12.5),
                        color,
                    );
                    if resp.clicked() {
                        *value = format_date_short(date);
                        picked = true;
                    }
                }
            }
        });
    }

    ui.add_space(crate::theme::vs(6.0));
    // Шаблоны быстрого ввода: сегодня, завтра, типовые сроки диагностики/ремонта,
    // начало следующего месяца. Наведение показывает конкретную дату.
    ui.label(
        RichText::new("Быстрый ввод")
            .font(font_medium(11.0))
            .color(p.faint),
    );
    ui.add_space(crate::theme::vs(2.0));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for preset in quick_date_presets(today) {
            if ui
                .add(Btn::new(preset.label, BtnKind::Tint, p).compact())
                .on_hover_text(format_date_short(preset.date))
                .clicked()
            {
                *value = format_date_short(preset.date);
                view = (preset.date.year(), preset.date.month());
                picked = true;
            }
        }
    });
    ui.add_space(crate::theme::vs(4.0));
    ui.label(
        RichText::new(if let Some(d) = selected {
            format!("Выбрано: {}", format_date_short(d))
        } else {
            "Дата не выбрана".to_string()
        })
        .font(font_regular(11.0))
        .color(p.faint),
    );
    ui.memory_mut(|m| m.data.insert_temp(view_id, view));
    picked
}

// ---------------------------------------------------------------------------
// Поля только для чтения и согласованные высоты
// ---------------------------------------------------------------------------

/// Высота стандартного однострочного поля ввода (как у `text_input`):
/// высота строки шрифта плюс вертикальные внутренние поля. Нужна, чтобы поля
/// только для чтения (итоги, авто-значения) стояли с полями ввода на одной линии.
pub fn input_height(ui: &Ui) -> f32 {
    let font = font_regular(14.0);
    let pad = crate::theme::pad_xy(12, 10);
    ui.fonts(|f| f.row_height(&font)) + (pad.top + pad.bottom) as f32
}

/// Высота «высоких» полей строки: выпадающего списка, кнопки календаря и
/// поля-значения даты. В обычном режиме 40.5, в компактном — пропорционально меньше.
pub fn picker_height() -> f32 {
    crate::theme::dp(40.5, 32.8)
}

/// Поле только для чтения (итог, авто-значение): рисуется с той же высотой и
/// отступами текста, что и поле ввода, поэтому стоит с ним на одной линии.
#[allow(clippy::too_many_arguments)]
pub fn readonly_field(
    ui: &mut Ui,
    text: &str,
    font: FontId,
    color: Color32,
    height: f32,
    fill: Color32,
    stroke: Color32,
    radius: u8,
) -> Response {
    let pad = crate::theme::pad_xy(12, 10);
    let width = ui.available_width().max(20.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(radius),
            fill,
            Stroke::new(1.0_f32, stroke),
            StrokeKind::Inside,
        );
        let clip = rect.shrink2(Vec2::new(2.0, 0.0)).intersect(ui.clip_rect());
        painter.with_clip_rect(clip).text(
            egui::pos2(rect.left() + pad.left as f32, rect.center().y - 0.5),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            color,
        );
    }
    response
}

/// Поле с подписью сверху. Возвращает Response самого поля ввода.
pub fn field_text(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    required: bool,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
        form_label(ui, p, label, required);
        text_input(ui, p, id_salt, value, hint)
    })
    .inner
}

pub fn field_area(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    required: bool,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
    rows: usize,
) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
        form_label(ui, p, label, required);
        text_area(ui, p, id_salt, value, hint, rows)
    })
    .inner
}

// ---------------------------------------------------------------------------
// Аватар с инициалами
// ---------------------------------------------------------------------------

pub fn initials(name: &str) -> String {
    let mut parts = name
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().next().unwrap_or(' ').to_uppercase().collect::<String>());
    let first = parts.next().unwrap_or_else(|| "?".to_string());
    let second = parts.next().unwrap_or_default();
    format!("{first}{second}")
}

pub fn avatar(ui: &mut Ui, p: &Palette, name: &str, radius: f32) {
    let text = initials(name);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.0), Sense::hover());
    let painter = ui.painter();
    painter.circle_filled(rect.center(), radius, p.accent_soft);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        crate::theme::font_semibold(radius * 0.72),
        p.accent,
    );
}

/// Рисует фирменный знак (используется в сайдбаре).
pub fn brand_mark(ui: &mut Ui, p: &Palette, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let r = CornerRadius::same((size * 0.28).round().clamp(0.0, 255.0) as u8);
    painter.rect_filled(rect, r, p.accent);
    painter.text(
        rect.center() - Vec2::new(0.0, 1.0),
        egui::Align2::CENTER_CENTER,
        "Р",
        crate::theme::font_bold(size * 0.52),
        Color32::WHITE,
    );
}

// ---------------------------------------------------------------------------
// Мелкие помощники
// ---------------------------------------------------------------------------

pub fn hsep(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .line_segment([rect.left_center(), rect.right_center()], Stroke::new(1.0_f32, p.border));
}

/// Отрисовывает одну строку текста с обрезкой и многоточием. Возвращает прямоугольник текста.
pub fn paint_text_ellipsis(
    painter: &egui::Painter,
    pos: egui::Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> egui::Rect {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, max_width.max(8.0));
    job.wrap.max_rows = 1;
    job.wrap.overflow_character = Some('…');
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    let rect = egui::Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

/// Скруглённая «таблетка»-фильтр. Возвращает Response с признаком клика.
pub fn chip(ui: &mut Ui, p: &Palette, label: &str, count: usize, active: bool) -> Response {
    let (fill, hover, stroke, fg, count_fg) = if active {
        (
            p.accent_soft,
            mix(p.accent_soft, p.accent, 0.14),
            mix(p.accent_soft, p.accent, 0.48),
            p.accent,
            p.accent,
        )
    } else {
        (
            p.card,
            p.card_alt,
            p.border,
            p.muted,
            p.faint,
        )
    };
    let font = font_medium(12.5);
    let count_font = font_semibold(11.5);
    let painter = ui.painter();
    let label_galley = painter.layout_no_wrap(label.to_owned(), font.clone(), fg);
    let count_text = count.to_string();
    let count_galley = painter.layout_no_wrap(count_text, count_font, count_fg);
    let pad_x = crate::theme::dp(12.0, 9.0);
    let gap_x = crate::theme::dp(6.0, 4.0);
    let height = crate::theme::dp(32.0, 26.0);
    let width = pad_x + label_galley.size().x + gap_x + count_galley.size().x + pad_x;
    let desired = Vec2::new(width.ceil(), height);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if response.is_pointer_button_down_on() {
            mix(hover, p.accent, 0.12)
        } else if response.hovered() {
            hover
        } else {
            fill
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same((height * 0.5).round() as u8),
            bg,
            Stroke::new(1.0_f32, if response.hovered() && !active { p.border_strong } else { stroke }),
            StrokeKind::Inside,
        );
        let cy = rect.center().y;
        painter.galley(
            egui::pos2(rect.left() + pad_x, cy - label_galley.size().y * 0.5 - 0.5),
            label_galley.clone(),
            fg,
        );
        painter.galley(
            egui::pos2(rect.left() + pad_x + label_galley.size().x + gap_x, cy - count_galley.size().y * 0.5 - 0.5),
            count_galley,
            count_fg,
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Компактная строка клиента для списка на странице «Клиенты» и выбора клиента
/// в форме документа (без аватара-иконки).
pub fn client_row(
    ui: &mut Ui,
    p: &Palette,
    client: &crate::models::Client,
    docs_count: usize,
    selected: bool,
    width: f32,
) -> Response {
    let height = crate::theme::dp(68.0, 56.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    let painter = ui.painter();
    let bg = if selected {
        p.accent_soft
    } else if hovered {
        p.card_alt
    } else {
        Color32::TRANSPARENT
    };
    let border = if selected {
        mix(p.accent_soft, p.accent, 0.42)
    } else if hovered {
        p.border
    } else {
        Color32::TRANSPARENT
    };
    painter.rect(
        rect,
        CornerRadius::same(10),
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let left_pad = crate::theme::dp(14.0, 10.0);
    let text_x = rect.left() + left_pad;
    let badge_w = crate::theme::dp(34.0, 30.0);
    let max_w = (rect.width() - left_pad - badge_w - crate::theme::dp(14.0, 10.0)).max(40.0);
    paint_text_ellipsis(
        painter,
        egui::pos2(text_x, rect.top() + crate::theme::dp(9.0, 6.0)),
        &client.full_name,
        crate::theme::font_semibold(13.5),
        p.text,
        max_w,
    );
    let phone = if client.phone.trim().is_empty() {
        "Телефон не указан"
    } else {
        client.phone.trim()
    };
    paint_text_ellipsis(
        painter,
        egui::pos2(text_x, rect.top() + crate::theme::dp(29.0, 22.0)),
        phone,
        crate::theme::font_medium(12.0),
        if selected { p.accent } else { p.muted },
        max_w,
    );
    let address = if client.address.trim().is_empty() {
        "Адрес не указан"
    } else {
        client.address.trim()
    };
    paint_text_ellipsis(
        painter,
        egui::pos2(text_x, rect.top() + crate::theme::dp(47.0, 37.0)),
        address,
        crate::theme::font_regular(11.5),
        p.faint,
        max_w,
    );

    // Счётчик документов.
    let pill_h = crate::theme::dp(22.0, 19.0);
    let pill_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - crate::theme::dp(12.0, 9.0) - badge_w * 0.5, rect.center().y),
        Vec2::new(badge_w, pill_h),
    );
    let pill_bg = if selected { p.card } else { p.card_alt };
    painter.rect_filled(pill_rect, CornerRadius::same((pill_h * 0.5).round() as u8), pill_bg);
    painter.text(
        pill_rect.center() - Vec2::new(0.0, 0.5),
        egui::Align2::CENTER_CENTER,
        docs_count.to_string(),
        crate::theme::font_semibold(11.5),
        if selected { p.accent } else { p.muted },
    );

    response.on_hover_text(format!("Документов приёма: {docs_count}"))
}

/// Поле поиска фиксированной ширины (для панелей инструментов).
pub fn search_input(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl Hash,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    ui.add(
        TextEdit::singleline(value)
            .id_salt(id_salt)
            .font(font_regular(13.5))
            .text_color(p.text)
            .background_color(p.input)
            .hint_text(RichText::new(hint).font(font_regular(13.5)).color(p.faint))
            .margin(crate::theme::pad_xy(12, 8))
            .desired_width(width),
    )
}
