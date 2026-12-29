pub mod clients;
pub mod document_form;
pub mod documents;
pub mod settings;
pub mod template;

use eframe::egui::{self, Align2, Color32, CornerRadius, Frame, Label, RichText, Sense, Stroke, Ui, Vec2};

use crate::theme::{font_bold, font_medium, font_regular, mix, Palette};

/// Общая основа баннеров: рамка, значок-кружок и текст.
fn banner_shell(
    ui: &mut Ui,
    fill: Color32,
    border: Color32,
    icon_color: Color32,
    icon_text: &str,
    icon_size: f32,
    icon_font: f32,
    text: &str,
    text_font: eframe::egui::FontId,
    text_color: Color32,
) {
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(crate::theme::pad_xy(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = crate::theme::dp(10.0, 8.0);
                let size = crate::theme::dp(icon_size, icon_size * 0.82);
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
                ui.painter().circle_filled(rect.center(), size * 0.5, icon_color);
                ui.painter().text(
                    rect.center() - Vec2::new(0.0, 0.75),
                    Align2::CENTER_CENTER,
                    icon_text,
                    font_bold(icon_font),
                    Color32::WHITE,
                );
                ui.add(Label::new(RichText::new(text).font(text_font).color(text_color)).wrap());
            });
        });
}

/// Красный баннер с сообщением об ошибке.
pub fn error_banner(ui: &mut Ui, p: &Palette, message: &str) {
    banner_shell(
        ui,
        p.danger_soft,
        mix(p.danger_soft, p.danger, 0.42),
        p.danger,
        "!",
        22.0,
        14.0,
        message,
        font_medium(13.0),
        p.danger,
    );
}

/// Жёлтый баннер-предупреждение (например, о сроке гарантийного ремонта).
pub fn warning_banner(ui: &mut Ui, p: &Palette, message: &str) {
    banner_shell(
        ui,
        p.warning_soft,
        mix(p.warning_soft, p.warning, 0.45),
        p.warning,
        "!",
        22.0,
        14.0,
        message,
        font_medium(13.0),
        p.warning,
    );
}

/// Нейтральная плашка-подсказка.
pub fn hint_banner(ui: &mut Ui, p: &Palette, message: &str) {
    banner_shell(
        ui,
        p.accent_soft,
        mix(p.accent_soft, p.accent, 0.25),
        p.accent,
        "i",
        20.0,
        13.0,
        message,
        font_regular(13.0),
        p.text,
    );
}

/// Заголовок страницы с подзаголовком и местом для кнопок справа.
pub fn page_header(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(font_bold(25.0)).color(p.text));
            if !subtitle.is_empty() {
                ui.label(RichText::new(subtitle).font(font_regular(13.0)).color(p.muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            actions(ui);
        });
    });
}

