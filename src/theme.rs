use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    Shadow, Stroke, Style, TextStyle, Visuals,
};

use crate::models::{DocStatus, ThemeMode};

pub const FAMILY_MEDIUM: &str = "NotoMedium";
pub const FAMILY_SEMIBOLD: &str = "NotoSemiBold";
pub const FAMILY_BOLD: &str = "NotoBold";

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_alt: Color32,
    pub input: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub info: Color32,
    pub overlay: Color32,
    pub shadow: Shadow,
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8)
}

/// Смешивает два цвета: t = 0 → a, t = 1 → b.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8 };
    Color32::from_rgba_unmultiplied(
        ch(a.r(), b.r()),
        ch(a.g(), b.g()),
        ch(a.b(), b.b()),
        ch(a.a(), b.a()),
    )
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: rgb(0x0D1017),
            sidebar: rgb(0x11151E),
            card: rgb(0x151A24),
            card_alt: rgb(0x1B2130),
            input: rgb(0x0F131C),
            border: rgb(0x252D3D),
            border_strong: rgb(0x36425A),
            text: rgb(0xE9EEF7),
            muted: rgb(0x8E9BB2),
            faint: rgb(0x647189),
            accent: rgb(0x5B8DFF),
            accent_hover: rgb(0x79A2FF),
            accent_pressed: rgb(0x4677EA),
            accent_soft: rgb(0x1C2A4A),
            on_accent: Color32::WHITE,
            success: rgb(0x3DD68C),
            success_soft: rgb(0x143329),
            warning: rgb(0xF5B955),
            warning_soft: rgb(0x3A2E18),
            danger: rgb(0xFF7A86),
            danger_soft: rgb(0x3D1F26),
            info: rgb(0x67B7FF),
            overlay: Color32::from_rgba_unmultiplied(4, 7, 12, 190),
            shadow: Shadow { offset: [0, 14], blur: 38, spread: 0, color: Color32::from_black_alpha(110) },
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: rgb(0xF2F4F8),
            sidebar: rgb(0xFFFFFF),
            card: rgb(0xFFFFFF),
            card_alt: rgb(0xF7F9FC),
            input: rgb(0xF8FAFD),
            border: rgb(0xE0E6EF),
            border_strong: rgb(0xC7D1E0),
            text: rgb(0x172033),
            muted: rgb(0x65738B),
            faint: rgb(0x909DB2),
            accent: rgb(0x2F66F0),
            accent_hover: rgb(0x2557D8),
            accent_pressed: rgb(0x1D48BC),
            accent_soft: rgb(0xE9EFFF),
            on_accent: Color32::WHITE,
            success: rgb(0x12865A),
            success_soft: rgb(0xE0F4EB),
            warning: rgb(0xB06A08),
            warning_soft: rgb(0xFBF0D9),
            danger: rgb(0xD33B4A),
            danger_soft: rgb(0xFBE6E8),
            info: rgb(0x1C72CF),
            overlay: Color32::from_rgba_unmultiplied(15, 23, 42, 105),
            shadow: Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_rgba_unmultiplied(15, 23, 42, 28) },
        }
    }

    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    pub fn mode(&self) -> ThemeMode {
        if self.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }

    /// Цвет текста и мягкая подложка для статуса документа.
    pub fn status_colors(&self, status: DocStatus) -> (Color32, Color32) {
        if self.dark {
            match status {
                DocStatus::PickupRequested => (rgb(0x5FD4E8), rgb(0x12303A)),
                DocStatus::Accepted => (rgb(0x7AB8FF), rgb(0x172B45)),
                DocStatus::Diagnostics => (rgb(0xB9A2FF), rgb(0x2A2348)),
                DocStatus::Repair => (rgb(0xF7BC5C), rgb(0x3A2E18)),
                DocStatus::WaitingParts => (rgb(0xFF9D66), rgb(0x3E2619)),
                DocStatus::Ready => (rgb(0x4ADE9C), rgb(0x14352A)),
                DocStatus::Issued => (rgb(0xA7B3C7), rgb(0x242B38)),
                DocStatus::Canceled => (rgb(0xFF8A95), rgb(0x3F2027)),
            }
        } else {
            match status {
                DocStatus::PickupRequested => (rgb(0x0E7490), rgb(0xDFF3F7)),
                DocStatus::Accepted => (rgb(0x1A67C4), rgb(0xE4F0FC)),
                DocStatus::Diagnostics => (rgb(0x6444C8), rgb(0xEFEAFC)),
                DocStatus::Repair => (rgb(0xA96507), rgb(0xFBF0D9)),
                DocStatus::WaitingParts => (rgb(0xBC5415), rgb(0xFCEBDD)),
                DocStatus::Ready => (rgb(0x0F7F55), rgb(0xE0F4EB)),
                DocStatus::Issued => (rgb(0x4E5D75), rgb(0xEDF0F5)),
                DocStatus::Canceled => (rgb(0xC83242), rgb(0xFBE6E8)),
            }
        }
    }
}

pub fn family_regular() -> FontFamily {
    FontFamily::Proportional
}

pub fn family_medium() -> FontFamily {
    FontFamily::Name(FAMILY_MEDIUM.into())
}

pub fn family_semibold() -> FontFamily {
    FontFamily::Name(FAMILY_SEMIBOLD.into())
}

pub fn family_bold() -> FontFamily {
    FontFamily::Name(FAMILY_BOLD.into())
}

pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, family_regular())
}

pub fn font_medium(size: f32) -> FontId {
    FontId::new(size, family_medium())
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, family_semibold())
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, family_bold())
}

fn register_font(
    fonts: &mut FontDefinitions,
    name: &str,
    bytes: &'static [u8],
    fallback: &[String],
) -> Vec<String> {
    fonts
        .font_data
        .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    let mut list = vec![name.to_owned()];
    list.extend(fallback.iter().cloned());
    list
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let default_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let regular = register_font(
        &mut fonts,
        "NotoRegular",
        include_bytes!("../assets/fonts/NotoSans-Regular.ttf"),
        &default_prop,
    );
    let medium = register_font(
        &mut fonts,
        "NotoMedium",
        include_bytes!("../assets/fonts/NotoSans-Medium.ttf"),
        &default_prop,
    );
    let semibold = register_font(
        &mut fonts,
        "NotoSemiBold",
        include_bytes!("../assets/fonts/NotoSans-SemiBold.ttf"),
        &default_prop,
    );
    let bold = register_font(
        &mut fonts,
        "NotoBold",
        include_bytes!("../assets/fonts/NotoSans-Bold.ttf"),
        &default_prop,
    );
    let mono = register_font(
        &mut fonts,
        "NotoRegularMono",
        include_bytes!("../assets/fonts/NotoSans-Regular.ttf"),
        &default_mono,
    );
    let mono_medium = register_font(
        &mut fonts,
        "NotoMediumMono",
        include_bytes!("../assets/fonts/NotoSans-Medium.ttf"),
        &default_mono,
    );

    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name(FAMILY_MEDIUM.into()), medium);
    fonts.families.insert(FontFamily::Name(FAMILY_SEMIBOLD.into()), semibold);
    fonts.families.insert(FontFamily::Name(FAMILY_BOLD.into()), bold);
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts
        .families
        .insert(FontFamily::Name("NotoMediumMono".into()), mono_medium);

    ctx.set_fonts(fonts);
}

/// Применяет палитру и базовую типографику. Возвращает палитру для дальнейшего использования.
pub fn apply_theme(ctx: &Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut visuals = if p.dark { Visuals::dark() } else { Visuals::light() };

    visuals.dark_mode = p.dark;
    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = p.shadow;
    visuals.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 105 } else { 26 }),
    };
    visuals.faint_bg_color = p.card_alt;
    visuals.extreme_bg_color = p.input;
    visuals.code_bg_color = p.card_alt;
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.danger;
    visuals.striped = false;
    visuals.selection.bg_fill = if p.dark {
        Color32::from_rgba_unmultiplied(91, 141, 255, 92)
    } else {
        Color32::from_rgba_unmultiplied(47, 102, 240, 70)
    };
    visuals.selection.stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.noninteractive.bg_fill = p.card;
    visuals.widgets.noninteractive.weak_bg_fill = p.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = p.input;
    visuals.widgets.inactive.weak_bg_fill = p.card_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = p.card_alt;
    visuals.widgets.hovered.weak_bg_fill = p.card_alt;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = p.card_alt;
    visuals.widgets.open.weak_bg_fill = p.card_alt;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);
    visuals.widgets.open.expansion = 0.0;

    ctx.set_visuals(visuals);

    let text_styles = [
        (TextStyle::Heading, font_semibold(26.0)),
        (TextStyle::Body, font_regular(14.0)),
        (TextStyle::Button, font_medium(14.0)),
        (TextStyle::Small, font_regular(12.0)),
        (TextStyle::Monospace, font_regular(13.0)),
    ];
    ctx.style_mut(|style: &mut Style| {
        style.text_styles = text_styles.into_iter().collect();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.interact_size = egui::vec2(40.0, 36.0);
        style.spacing.window_margin = Margin::same(18);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.combo_width = 180.0;
        style.spacing.indent = 18.0;
        style.animation_time = 0.10;
        style.interaction.tooltip_delay = 0.35;
    });

    p
}
