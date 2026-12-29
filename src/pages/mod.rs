pub mod clients;
pub mod document_form;
pub mod documents;
pub mod settings;
pub mod template;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Frame, Label, Margin, RichText, Sense, Stroke, Ui, Vec2};

use crate::theme::{font_bold, font_medium, font_regular, mix, Palette};

/// Красный баннер с сообщением об ошибке.
pub fn error_banner(ui: &mut Ui, p: &Palette, message: &str) {
    Frame::NONE
        .fill(p.danger_soft)
        .stroke(Stroke::new(1.0_f32, mix(p.danger_soft, p.danger, 0.42)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 11.0, p.danger);
                ui.painter().text(
                    rect.center() - Vec2::new(0.0, 0.75),
                    Align2::CENTER_CENTER,
                    "!",
                    FontId::new(14.0, crate::theme::family_bold()),
                    Color32::WHITE,
                );
                ui.add(
                    Label::new(
                        RichText::new(message)
                            .font(font_medium(13.0))
                            .color(p.danger),
                    )
                    .wrap(),
                );
            });
        });
}

/// Жёлтый баннер-предупреждение (например, о сроке гарантийного ремонта).
pub fn warning_banner(ui: &mut Ui, p: &Palette, message: &str) {
    Frame::NONE
        .fill(p.warning_soft)
        .stroke(Stroke::new(1.0_f32, mix(p.warning_soft, p.warning, 0.45)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 11.0, p.warning);
                ui.painter().text(
                    rect.center() - Vec2::new(0.0, 0.75),
                    Align2::CENTER_CENTER,
                    "!",
                    FontId::new(14.0, crate::theme::family_bold()),
                    Color32::WHITE,
                );
                ui.add(
                    Label::new(
                        RichText::new(message)
                            .font(font_medium(13.0))
                            .color(p.warning),
                    )
                    .wrap(),
                );
            });
        });
}

/// Нейтральная плашка-подсказка.
pub fn hint_banner(ui: &mut Ui, p: &Palette, message: &str) {
    Frame::NONE
        .fill(p.accent_soft)
        .stroke(Stroke::new(1.0_f32, mix(p.accent_soft, p.accent, 0.25)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 10.0, p.accent);
                ui.painter().text(
                    rect.center() - Vec2::new(0.0, 0.75),
                    Align2::CENTER_CENTER,
                    "i",
                    FontId::new(13.0, crate::theme::family_bold()),
                    p.on_accent,
                );
                ui.add(
                    Label::new(
                        RichText::new(message)
                            .font(font_regular(13.0))
                            .color(p.text),
                    )
                    .wrap(),
                );
            });
        });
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

