use chrono::Local;
use eframe::egui::{
    self, pos2, Align, Align2, Color32, ComboBox, CornerRadius, CursorIcon, Frame, Label, Layout,
    Margin, Response, RichText, ScrollArea, Sense, Shadow, Stroke, TextEdit, Ui, Vec2,
};

use crate::app::{App, ConfirmState, Page, ToastKind};
use crate::models::{
    format_money, parse_hex_color, rgb_to_hex, DocStatus, DocumentWithClient, PrintTemplate,
};
use crate::pages::{hint_banner, page_header};
use crate::receipt;
use crate::theme::{font_bold, font_medium, font_regular, font_semibold, mix, Palette};
use crate::widgets::{self, Btn, BtnKind};

const PAPER: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const INK: Color32 = Color32::from_rgb(0x17, 0x20, 0x33);
const INK_MUTED: Color32 = Color32::from_rgb(0x56, 0x63, 0x78);
const INK_FAINT: Color32 = Color32::from_rgb(0x7B, 0x88, 0x9C);
const PAPER_LINE: Color32 = Color32::from_rgb(0xDF, 0xE6, 0xEF);
const PAPER_SOFT: Color32 = Color32::from_rgb(0xF5, 0xF7, 0xFB);

const COLOR_PRESETS: [(&str, &str); 6] = [
    ("#1D4ED8", "Синий"),
    ("#0F766E", "Бирюзовый"),
    ("#B45309", "Янтарный"),
    ("#BE123C", "Бордовый"),
    ("#6D28D9", "Фиолетовый"),
    ("#1F2937", "Графит"),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.palette;
    let mut draft = app.template_draft.clone();
    let saved = app.template.clone();
    let dirty = draft != saved;
    let preview_doc = app.preview_doc();
    let docs_list: Vec<(i64, String)> = app
        .docs
        .iter()
        .map(|d| (d.doc.id, d.doc.number.clone()))
        .collect();

    let mut save_clicked = false;
    let mut reset_clicked = false;
    let mut pdf_clicked = false;
    let mut back_clicked = false;
    let mut preview_selection: Option<i64> = None;
    let mut copied: Option<String> = None;

    if widgets::back_link(ui, &p, "Назад в настройки").clicked() {
        back_clicked = true;
    }
    ui.add_space(crate::theme::vs(4.0));

    page_header(
        ui,
        &p,
        "Печатная форма",
        "Оформите шаблон квитанции — изменения сразу видны в предпросмотре",
        |ui| {
            let save_resp = ui.add_enabled(
                dirty,
                Btn::new("Сохранить шаблон", BtnKind::Primary, &p),
            );
            if save_resp.clicked() {
                save_clicked = true;
            }
            if !dirty {
                save_resp.on_disabled_hover_text("Все изменения шаблона сохранены");
            }
            let reset_resp = ui.add_enabled(
                draft != PrintTemplate::default(),
                Btn::new("Сбросить", BtnKind::Secondary, &p),
            );
            if reset_resp.clicked() {
                reset_clicked = true;
            }
            if draft == PrintTemplate::default() {
                reset_resp.on_disabled_hover_text("Установлены стандартные значения");
            }
            let pdf_btn = ui.add(Btn::new("Открыть PDF", BtnKind::Tint, &p));
            if pdf_btn.clicked() {
                pdf_clicked = true;
            }
            pdf_btn.on_hover_text("Сформировать PDF с текущими настройками и открыть для печати");
        },
    );

    ui.add_space(crate::theme::vs(14.0));

    // Переменные для предпросмотра (с учётом организации из черновика шаблона).
    let today = Local::now().date_naive();
    let mut vars: Vec<(&'static str, String)> = receipt::receipt_variables(&preview_doc, today);
    let org_name = receipt::render_plain(draft.org_name.trim(), &vars);
    vars.push(("org_name", org_name.clone()));
    let org_req = receipt::render_plain(draft.org_requisites.trim(), &vars);
    vars.push(("org_requisites", org_req.clone()));
    let org_contact = receipt::render_plain(draft.org_contact.trim(), &vars);
    vars.push(("org_contact", org_contact.clone()));

    let draft_for_preview = draft.clone();
    let avail_h = ui.available_height();
    let total_w = ui.available_width();
    let gap = 20.0;
    let left_w = (total_w * 0.42).clamp(380.0, 520.0);
    let right_w = (total_w - left_w - gap).max(320.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Левая колонка: поля шаблона.
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, avail_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(left_w);
                draw_fields(ui, &p, &mut draft, dirty, &mut copied);
            },
        );

        // Правая колонка: живой предпросмотр.
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, avail_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(right_w);
                draw_preview(
                    ui,
                    &p,
                    &draft_for_preview,
                    &preview_doc,
                    &vars,
                    &docs_list,
                    &mut preview_selection,
                );
            },
        );
    });

    // Применяем изменения после отрисовки.
    app.template_draft = draft.clone();
    if let Some(id) = preview_selection {
        app.template_preview_doc = Some(id);
    }
    if let Some(token) = copied {
        app.push_toast(
            ToastKind::Info,
            format!("Переменная {token} скопирована в буфер обмена"),
        );
    }
    if back_clicked {
        app.request_nav(Page::Settings);
    }
    if save_clicked {
        app.save_template();
    }
    if reset_clicked {
        app.confirm = Some(ConfirmState::reset_template());
    }
    if pdf_clicked {
        let dc = preview_selection
            .and_then(|id| app.docs.iter().find(|d| d.doc.id == id).cloned())
            .unwrap_or_else(|| app.preview_doc());
        app.open_print_pdf(&dc, &draft);
    }
}

// ---------------------------------------------------------------------------
// Левая колонка — редактор шаблона
// ---------------------------------------------------------------------------

fn draw_fields(
    ui: &mut Ui,
    p: &Palette,
    draft: &mut PrintTemplate,
    dirty: bool,
    copied: &mut Option<String>,
) {
    ScrollArea::vertical()
        .id_salt("template_fields_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Отступ справа под всплывающую полосу прокрутки.
            ui.set_width((ui.available_width() - 18.0).max(200.0));

            if dirty {
                hint_banner(
                    ui,
                    p,
                    "Есть несохранённые изменения шаблона. Нажмите «Сохранить шаблон», чтобы применять их при печати.",
                );
                ui.add_space(crate::theme::vs(12.0));
            }

            // --- Организация ---
            widgets::card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_heading(ui, p, "Организация");
                ui.add_space(crate::theme::vs(2.0));
                ui.add(
                    Label::new(
                        RichText::new("Шапка квитанции: название, реквизиты и контакты исполнителя.")
                            .font(font_regular(12.0))
                            .color(p.faint),
                    )
                    .wrap(),
                );
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_text(
                    ui,
                    p,
                    "Название организации",
                    true,
                    "tpl_org_name",
                    &mut draft.org_name,
                    "Например: Сервисный центр «РемМастер»",
                );
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_text(
                    ui,
                    p,
                    "Реквизиты",
                    false,
                    "tpl_org_requisites",
                    &mut draft.org_requisites,
                    "ИНН, КПП, ОГРН, юридический адрес",
                );
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_text(
                    ui,
                    p,
                    "Контакты",
                    false,
                    "tpl_org_contact",
                    &mut draft.org_contact,
                    "Телефон, сайт, e-mail",
                );
            });

            ui.add_space(crate::theme::vs(12.0));

            // --- Текст документа ---
            widgets::card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_heading(ui, p, "Текст документа");
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_text(
                    ui,
                    p,
                    "Заголовок квитанции",
                    true,
                    "tpl_doc_title",
                    &mut draft.doc_title,
                    "Например: Квитанция о приёме товара в ремонт",
                );
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_area(
                    ui,
                    p,
                    "Вводный текст",
                    false,
                    "tpl_intro_text",
                    &mut draft.intro_text,
                    "Текст под заголовком квитанции",
                    3,
                );
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_area(
                    ui,
                    p,
                    "Условия приёма и выполнения работ",
                    false,
                    "tpl_terms_text",
                    &mut draft.terms_text,
                    "Каждый пункт — с новой строки",
                    6,
                );
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_area(
                    ui,
                    p,
                    "Текст в подвале",
                    false,
                    "tpl_footer_text",
                    &mut draft.footer_text,
                    "Заключительная строка внизу квитанции",
                    2,
                );
            });

            ui.add_space(crate::theme::vs(12.0));

            // --- Подписи ---
            widgets::card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_heading(ui, p, "Подписи сторон");
                ui.add_space(crate::theme::vs(10.0));
                ui.columns(2, |cols| {
                    widgets::field_text(
                        &mut cols[0],
                        p,
                        "Подпись заказчика",
                        false,
                        "tpl_sig_client",
                        &mut draft.signature_client,
                        "Товар сдал (Заказчик)",
                    );
                    widgets::field_text(
                        &mut cols[1],
                        p,
                        "Подпись исполнителя",
                        false,
                        "tpl_sig_executor",
                        &mut draft.signature_executor,
                        "Товар принял (Исполнитель)",
                    );
                });
            });

            ui.add_space(crate::theme::vs(12.0));

            // --- Оформление ---
            widgets::card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_heading(ui, p, "Оформление");
                ui.add_space(crate::theme::vs(10.0));

                widgets::form_label(ui, p, "Цвет акцента", false);
                ui.add_space(crate::theme::vs(6.0));
                let mut rgb = draft.accent_rgb();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let pick = ui
                        .color_edit_button_srgb(&mut rgb)
                        .on_hover_text("Открыть палитру цветов");
                    if pick.changed() {
                        draft.accent_hex = rgb_to_hex(rgb);
                    }
                    let mut hex = draft.accent_hex.clone();
                    let edit = ui.add(
                        TextEdit::singleline(&mut hex)
                            .id_salt("tpl_accent_hex")
                            .font(font_medium(13.0))
                            .text_color(p.text)
                            .background_color(p.input)
                            .margin(crate::theme::pad_xy(10, 7))
                            .char_limit(9)
                            .desired_width(96.0),
                    );
                    if edit.changed() {
                        draft.accent_hex = hex;
                    }
                    ui.label(
                        RichText::new("HEX")
                            .font(font_regular(12.0))
                            .color(p.faint),
                    );
                });
                ui.add_space(crate::theme::vs(8.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (hex, name) in COLOR_PRESETS {
                        if color_swatch(ui, p, hex, &draft.accent_hex, name).clicked() {
                            draft.accent_hex = hex.to_string();
                        }
                    }
                });
                if parse_hex_color(&draft.accent_hex).is_none() {
                    ui.add_space(crate::theme::vs(4.0));
                    ui.label(
                        RichText::new(
                            "HEX-код должен состоять из 6 цифр и букв, например #1D4ED8. Пока используется цвет по умолчанию.",
                        )
                        .font(font_regular(11.5))
                        .color(p.warning),
                    );
                }

                ui.add_space(crate::theme::vs(14.0));
                widgets::form_label(ui, p, "Размер шрифта", false);
                ui.add_space(crate::theme::vs(6.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add_enabled(
                            draft.font_size > 8,
                            Btn::new("−", BtnKind::Secondary, p).compact().min_width(30.0),
                        )
                        .clicked()
                    {
                        draft.font_size = draft.font_size.saturating_sub(1).max(8);
                    }
                    ui.label(
                        RichText::new(format!("{} pt", draft.font_size))
                            .font(font_semibold(14.0))
                            .color(p.text),
                    );
                    if ui
                        .add_enabled(
                            draft.font_size < 15,
                            Btn::new("+", BtnKind::Secondary, p).compact().min_width(30.0),
                        )
                        .clicked()
                    {
                        draft.font_size = (draft.font_size + 1).min(15);
                    }
                    ui.label(
                        RichText::new("базовый кегль текста, 8–15 pt")
                            .font(font_regular(12.0))
                            .color(p.faint),
                    );
                });
            });

            ui.add_space(crate::theme::vs(12.0));

            // --- Переменные ---
            widgets::card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_heading(ui, p, "Переменные шаблона");
                ui.add_space(crate::theme::vs(2.0));
                ui.add(
                    Label::new(
                        RichText::new(
                            "Вставляйте {{имя}} в любое текстовое поле — при печати переменная заменится данными документа. Нажмите на строку, чтобы скопировать её в буфер обмена.",
                        )
                        .font(font_regular(12.0))
                        .color(p.faint),
                    )
                    .wrap(),
                );
                ui.add_space(crate::theme::vs(8.0));
                for (name, desc) in receipt::TEMPLATE_VARIABLES {
                    let token = format!("{{{{{name}}}}}");
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 25.0),
                        Sense::click(),
                    );
                    let hovered = resp.hovered();
                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        if hovered {
                            painter.rect_filled(rect, CornerRadius::same(6), p.card_alt);
                        }
                        painter.text(
                            pos2(rect.left() + 6.0, rect.center().y - 0.5),
                            Align2::LEFT_CENTER,
                            token.as_str(),
                            font_medium(12.0),
                            p.accent,
                        );
                        let desc_x = rect.left() + 172.0;
                        let max_w = (rect.right() - desc_x - 6.0).max(20.0);
                        let mut job = egui::text::LayoutJob::simple(
                            (*desc).to_string(),
                            font_regular(12.0),
                            p.muted,
                            max_w,
                        );
                        job.wrap.max_rows = 1;
                        job.wrap.overflow_character = Some('…');
                        let galley = painter.layout_job(job);
                        painter.galley(
                            pos2(desc_x, rect.center().y - galley.size().y * 0.5),
                            galley,
                            p.muted,
                        );
                    }
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Скопировать переменную в буфер обмена");
                    if resp.clicked() {
                        ui.ctx().copy_text(token.clone());
                        *copied = Some(token);
                    }
                }
            });

            ui.add_space(crate::theme::vs(8.0));
        });
}

fn color_swatch(
    ui: &mut Ui,
    p: &Palette,
    hex: &str,
    current_hex: &str,
    label: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{label} · {hex}"));
    if ui.is_rect_visible(rect) {
        let (r, g, b) = parse_hex_color(hex).unwrap_or((29, 78, 216));
        let col = Color32::from_rgb(r, g, b);
        let active = parse_hex_color(current_hex) == Some((r, g, b));
        let painter = ui.painter();
        let center = rect.center();
        painter.circle_filled(center, 10.5, col);
        if active {
            painter.circle_stroke(center, 12.5, Stroke::new(2.0_f32, p.accent));
        } else if resp.hovered() {
            painter.circle_stroke(center, 12.5, Stroke::new(1.5_f32, p.border_strong));
        }
    }
    resp
}

// ---------------------------------------------------------------------------
// Правая колонка — предпросмотр
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_preview(
    ui: &mut Ui,
    p: &Palette,
    draft: &PrintTemplate,
    dc: &DocumentWithClient,
    vars: &[(&'static str, String)],
    docs: &[(i64, String)],
    selection: &mut Option<i64>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new("Предпросмотр")
                .font(font_semibold(15.5))
                .color(p.text),
        );
        ui.label(
            RichText::new("A4 · обновляется сразу")
                .font(font_regular(12.0))
                .color(p.muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if docs.is_empty() {
                widgets::badge(ui, "Демонстрационный пример", p.muted, p.card_alt);
            } else {
                ComboBox::from_id_salt("tpl_preview_doc")
                    .selected_text(
                        RichText::new(format!("Документ № {}", dc.doc.number))
                            .font(font_medium(12.5))
                            .color(p.text),
                    )
                    .width(210.0)
                    .show_ui(ui, |ui| {
                        for (id, number) in docs {
                            if ui
                                .selectable_label(
                                    dc.doc.id == *id,
                                    format!("Документ № {number}"),
                                )
                                .clicked()
                            {
                                *selection = Some(*id);
                            }
                        }
                    });
            }
        });
    });
    ui.add_space(8.0);

    let col_w = ui.available_width();
    ScrollArea::vertical()
        .id_salt("template_preview_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail = (col_w - 16.0).max(200.0);
            ui.set_width(avail);
            let paper_w = (col_w - 38.0).clamp(300.0, 700.0);
            let pad = 28.0_f32;
            let inner_w = paper_w - pad * 2.0;
            ui.allocate_ui_with_layout(
                Vec2::new(avail, 10.0),
                Layout::top_down(Align::Center),
                |ui| {
                    ui.set_width(avail);
                    Frame::NONE
                        .fill(PAPER)
                        .corner_radius(CornerRadius::same(8))
                        .shadow(Shadow {
                            offset: [0, 10],
                            blur: 28,
                            spread: 0,
                            color: Color32::from_black_alpha(if p.dark { 130 } else { 38 }),
                        })
                        .inner_margin(Margin::same(pad as i8))
                        .show(ui, |ui| {
                            // Frame наследует направление раскладки родителя,
                            // поэтому явно переходим к вертикальной колонке.
                            ui.vertical(|ui| {
                                ui.set_width(inner_w);
                                draw_paper(ui, draft, vars, dc, inner_w);
                            });
                        });
                },
            );
            ui.add_space(14.0);
        });
}

fn accent_rule(ui: &mut Ui, width: f32, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 2.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(1), accent);
}

fn paper_line(ui: &mut Ui, width: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, color);
}

fn paper_section_title(ui: &mut Ui, text: &str, accent: Color32, f: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (bar, _) = ui.allocate_exact_size(Vec2::new(3.0, f * 1.0), Sense::hover());
        ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
        ui.label(
            RichText::new(text)
                .font(font_semibold(f * 0.9))
                .color(INK),
        );
    });
}

fn paper_card(
    ui: &mut Ui,
    width: f32,
    fill: Color32,
    stroke: Color32,
    add: impl FnOnce(&mut Ui),
) {
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            // Карточка часто вызывается внутри horizontal_top — задаём
            // собственную вертикальную раскладку содержимого.
            ui.vertical(|ui| {
                ui.set_width((width - 22.0).max(40.0));
                add(ui);
            });
        });
}

fn paper_kv(ui: &mut Ui, label: &str, value: &str, f: f32, value_color: Color32) {
    ui.label(
        RichText::new(label)
            .font(font_regular(f * 0.78))
            .color(INK_FAINT),
    );
    ui.add(
        Label::new(
            RichText::new(value)
                .font(font_medium(f * 0.93))
                .color(value_color),
        )
        .wrap(),
    );
    ui.add_space(4.0);
}

fn paper_money_card(
    ui: &mut Ui,
    width: f32,
    label: &str,
    value: &str,
    f: f32,
    fill: Color32,
    border: Color32,
    label_color: Color32,
    value_color: Color32,
) {
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((width - 22.0).max(40.0));
                ui.set_min_height(42.0);
                ui.add(
                    Label::new(
                        RichText::new(label)
                            .font(font_medium(f * 0.6))
                            .color(label_color),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
                ui.add(
                    Label::new(
                        RichText::new(value)
                            .font(font_bold(f * 1.02))
                            .color(value_color),
                    )
                    .wrap(),
                );
            });
        });
}

fn paper_detail_row(
    ui: &mut Ui,
    label: &str,
    value: &str,
    f: f32,
    label_w: f32,
    value_w: f32,
) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.allocate_ui_with_layout(
            Vec2::new(label_w, 10.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.set_width(label_w);
                ui.add(
                    Label::new(
                        RichText::new(label)
                            .font(font_regular(f * 0.86))
                            .color(INK_MUTED),
                    )
                    .wrap(),
                );
            },
        );
        ui.allocate_ui_with_layout(
            Vec2::new(value_w, 10.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.set_width(value_w);
                ui.add(
                    Label::new(
                        RichText::new(value)
                            .font(font_medium(f * 0.88))
                            .color(INK),
                    )
                    .wrap(),
                );
            },
        );
    });
}

fn signature_block(ui: &mut Ui, width: f32, caption: &str, f: f32) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 10.0),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.set_width(width);
            ui.add_space(14.0);
            paper_line(ui, (width * 0.86).max(40.0), Color32::from_rgb(0x94, 0xA3, 0xB8));
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(caption)
                        .font(font_medium(f * 0.9))
                        .color(INK),
                )
                .wrap(),
            );
            ui.label(
                RichText::new("Подпись / расшифровка")
                    .font(font_regular(f * 0.78))
                    .color(INK_FAINT),
            );
        },
    );
}

fn draw_paper(
    ui: &mut Ui,
    draft: &PrintTemplate,
    vars: &[(&'static str, String)],
    dc: &DocumentWithClient,
    w: f32,
) {
    let f = (draft.font_size as f32) * 1.2;
    let [ar, ag, ab] = draft.accent_rgb();
    let accent = Color32::from_rgb(ar, ag, ab);
    let accent_soft = mix(accent, Color32::WHITE, 0.90);
    let accent_border = mix(accent, Color32::WHITE, 0.62);

    let val = |key: &str| -> String {
        vars.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let rp = |text: &str| receipt::render_plain(text, vars);

    let org_name = rp(draft.org_name.trim());
    let org_req = rp(draft.org_requisites.trim());
    let org_contact = rp(draft.org_contact.trim());
    let doc_title = rp(draft.doc_title.trim());
    let number = val("doc_number");

    // ------------------------------------------------------------------
    // Шапка организации
    // ------------------------------------------------------------------
    let badge_w = (f * 9.6).clamp(88.0, 130.0);
    let left_w = (w - badge_w - 12.0).max(80.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 10.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(left_w);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    Label::new(
                        RichText::new(org_name.as_str())
                            .font(font_bold(f * 1.38))
                            .color(INK),
                    )
                    .wrap(),
                );
                if !org_req.is_empty() {
                    ui.add(
                        Label::new(
                            RichText::new(org_req.as_str())
                                .font(font_regular(f * 0.84))
                                .color(INK_MUTED),
                        )
                        .wrap(),
                    );
                }
                if !org_contact.is_empty() {
                    ui.add(
                        Label::new(
                            RichText::new(org_contact.as_str())
                                .font(font_regular(f * 0.84))
                                .color(INK_MUTED),
                        )
                        .wrap(),
                    );
                }
            },
        );
        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
            Frame::NONE
                .fill(accent_soft)
                .stroke(Stroke::new(1.0_f32, accent_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("КВИТАНЦИЯ №")
                                .font(font_semibold(f * 0.64))
                                .color(accent),
                        );
                        ui.label(
                            RichText::new(number.as_str())
                                .font(font_bold(f * 1.15))
                                .color(accent),
                        );
                    });
                });
        });
    });

    ui.add_space(10.0);
    accent_rule(ui, w, accent);
    ui.add_space(10.0);

    // ------------------------------------------------------------------
    // Заголовок
    // ------------------------------------------------------------------
    ui.label(
        RichText::new(format!(
            "Документ № {} от {}",
            number,
            val("accepted_date_short")
        ))
        .font(font_medium(f * 0.8))
        .color(INK_MUTED),
    );
    ui.add_space(2.0);
    ui.add(
        Label::new(
            RichText::new(doc_title.as_str())
                .font(font_bold(f * 1.72))
                .color(INK),
        )
        .wrap(),
    );
    // Подпись под заголовком — только у квитанции с заявкой на доставку (забор у клиента).
    if dc.doc.status == DocStatus::PickupRequested {
        ui.add_space(2.0);
        ui.label(
            RichText::new("Экземпляр для сервисного центра")
                .font(font_semibold(f * 0.82))
                .color(accent),
        );
    }
    ui.add_space(8.0);

    let intro = rp(draft.intro_text.trim());
    if !intro.is_empty() {
        for line in intro.lines() {
            if line.trim().is_empty() {
                ui.add_space(4.0);
            } else {
                ui.add(
                    Label::new(
                        RichText::new(line.trim())
                            .font(font_regular(f * 0.93))
                            .color(INK_MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
            }
        }
        ui.add_space(8.0);
    }

    // ------------------------------------------------------------------
    // Заказчик и приёмка
    // ------------------------------------------------------------------
    let gap = 8.0;
    let cw = (w - gap) / 2.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        paper_card(ui, cw, PAPER_SOFT, PAPER_LINE, |ui| {
            ui.label(
                RichText::new("ЗАКАЗЧИК")
                    .font(font_semibold(f * 0.74))
                    .color(accent),
            );
            ui.add_space(5.0);
            paper_kv(ui, "ФИО", &val("client_fio"), f, INK);
            paper_kv(ui, "Телефон", &val("client_phone"), f, INK);
            ui.label(
                RichText::new("Адрес")
                    .font(font_regular(f * 0.78))
                    .color(INK_FAINT),
            );
            ui.add(
                Label::new(
                    RichText::new(val("client_address"))
                        .font(font_medium(f * 0.93))
                        .color(INK),
                )
                .wrap(),
            );
        });
        paper_card(ui, cw, PAPER_SOFT, PAPER_LINE, |ui| {
            ui.label(
                RichText::new("ПРИЁМКА")
                    .font(font_semibold(f * 0.74))
                    .color(accent),
            );
            ui.add_space(5.0);
            paper_kv(ui, "Дата приёма", &val("accepted_date_short"), f, INK);
            paper_kv(ui, "Дата диагностики", &val("diagnostics_date"), f, INK);
            let warranty = val("is_warranty") == "да";
            paper_kv(
                ui,
                "Тип ремонта",
                &val("repair_type"),
                f,
                if warranty { accent } else { INK },
            );
            ui.label(
                RichText::new("Статус")
                    .font(font_regular(f * 0.78))
                    .color(INK_FAINT),
            );
            ui.add_space(2.0);
            Frame::NONE
                .fill(accent_soft)
                .corner_radius(CornerRadius::same(99))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(val("status"))
                                .font(font_semibold(f * 0.8))
                                .color(accent),
                        )
                        .selectable(false),
                    );
                });
        });
    });

    ui.add_space(12.0);

    // ------------------------------------------------------------------
    // Гарантия (только для гарантийного приёма)
    // ------------------------------------------------------------------
    for (show_flag, title, keys) in [
        (
            "is_warranty",
            "ГАРАНТИЯ",
            [
                ("Дата продажи", "sale_date"),
                ("Срок гарантии", "warranty_months"),
                ("Окончание гарантии", "warranty_end_date"),
            ],
        ),
        (
            "pickup",
            "ДОСТАВКА",
            [
                ("Адрес забора", "pickup_address"),
                ("Дата и время забора", "pickup_when"),
                ("Экспедитор", "courier"),
            ],
        ),
    ] {
        if val(show_flag) == "да" {
            paper_card(ui, w, PAPER_SOFT, PAPER_LINE, |ui| {
                ui.label(
                    RichText::new(title)
                        .font(font_semibold(f * 0.74))
                        .color(accent),
                );
                ui.add_space(5.0);
                let inner_w = (w - 22.0).max(60.0);
                let wgap = 8.0;
                let col_w = ((inner_w - wgap * 2.0) / 3.0).max(40.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = wgap;
                    for (label, key) in keys {
                        ui.allocate_ui_with_layout(
                            Vec2::new(col_w, 10.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_width(col_w);
                                ui.label(
                                    RichText::new(label)
                                        .font(font_regular(f * 0.72))
                                        .color(INK_FAINT),
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(val(key))
                                            .font(font_medium(f * 0.9))
                                            .color(INK),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                    }
                });
            });
            ui.add_space(12.0);
        }
    }

    // ------------------------------------------------------------------
    // Изделие
    // ------------------------------------------------------------------
    paper_section_title(ui, "Изделие, принятое в ремонт", accent, f);
    ui.add_space(6.0);
    Frame::NONE
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, PAPER_LINE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width((w - 26.0).max(40.0));
            let inner = (w - 26.0).max(40.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                Frame::NONE
                    .fill(accent_soft)
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("1")
                                .font(font_semibold(f * 0.82))
                                .color(accent),
                        );
                    });
                ui.allocate_ui_with_layout(
                    Vec2::new((inner - 38.0).max(40.0), 10.0),
                    Layout::left_to_right(Align::TOP),
                    |ui| {
                        ui.set_width((inner - 38.0).max(40.0));
                        ui.add(
                            Label::new(
                                RichText::new(val("item_name"))
                                    .font(font_semibold(f * 1.0))
                                    .color(INK),
                            )
                            .wrap(),
                        );
                    },
                );
            });
            ui.add_space(6.0);
            paper_line(ui, inner, PAPER_LINE);
            ui.add_space(6.0);
            let label_w = (inner * 0.32).clamp(70.0, 130.0);
            let value_w = (inner - label_w - 8.0).max(40.0);
            paper_detail_row(ui, "Серийный номер", &val("serial_number"), f, label_w, value_w);
            ui.add_space(3.0);
            paper_detail_row(ui, "Комплектация", &val("completeness"), f, label_w, value_w);
        });

    ui.add_space(10.0);

    // ------------------------------------------------------------------
    // Неисправность и состояние
    // ------------------------------------------------------------------
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        paper_card(ui, cw, PAPER_SOFT, PAPER_LINE, |ui| {
            ui.label(
                RichText::new("ЗАЯВЛЕННАЯ НЕИСПРАВНОСТЬ")
                    .font(font_semibold(f * 0.72))
                    .color(accent),
            );
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(val("defect"))
                        .font(font_regular(f * 0.9))
                        .color(INK),
                )
                .wrap(),
            );
        });
        paper_card(ui, cw, PAPER_SOFT, PAPER_LINE, |ui| {
            ui.label(
                RichText::new("ВНЕШНЕЕ СОСТОЯНИЕ")
                    .font(font_semibold(f * 0.72))
                    .color(accent),
            );
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(val("condition"))
                        .font(font_regular(f * 0.9))
                        .color(INK),
                )
                .wrap(),
            );
        });
    });

    ui.add_space(12.0);

    // ------------------------------------------------------------------
    // Оплата: в квитанции о приёме показывается только предоплата (если есть)
    // ------------------------------------------------------------------
    if dc.doc.prepayment > 0.0001 {
        paper_section_title(ui, "Оплата", accent, f);
        ui.add_space(6.0);
        let mw = (w - 12.0) / 3.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            paper_money_card(
                ui,
                mw,
                "ПРЕДОПЛАТА",
                &val("prepayment"),
                f,
                Color32::WHITE,
                PAPER_LINE,
                INK_MUTED,
                INK,
            );
        });
    }

    // ------------------------------------------------------------------
    // Таблица дополнительных услуг (если они есть в документе)
    // ------------------------------------------------------------------
    let extra_items = dc.doc.printable_extra_items();
    if !extra_items.is_empty() {
        ui.add_space(8.0);
        Frame::NONE
            .fill(Color32::WHITE)
            .stroke(Stroke::new(1.0_f32, PAPER_LINE))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                let inner = (w - 26.0).max(40.0);
                ui.set_width(inner);
                ui.label(
                    RichText::new("ДОПОЛНИТЕЛЬНЫЕ УСЛУГИ")
                        .font(font_semibold(f * 0.72))
                        .color(accent),
                );
                ui.add_space(4.0);
                for (i, item) in extra_items.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(
                            Label::new(
                                RichText::new(format!("{}. {}", i + 1, item.name))
                                    .font(font_medium(f * 0.86))
                                    .color(INK),
                            )
                            .truncate(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format_money(item.amount))
                                    .font(font_semibold(f * 0.86))
                                    .color(INK),
                            );
                        });
                    });
                }
                ui.add_space(3.0);
                paper_line(ui, inner, PAPER_LINE);
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Итого доп. услуг")
                            .font(font_semibold(f * 0.86))
                            .color(accent),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(val("extra_services"))
                                .font(font_semibold(f * 0.86))
                                .color(accent),
                        );
                    });
                });
            });
    }

    // ------------------------------------------------------------------
    // Примечания
    // ------------------------------------------------------------------
    let notes = rp(dc.doc.notes.trim());
    if !notes.is_empty() {
        ui.add_space(10.0);
        paper_card(ui, w, PAPER_SOFT, PAPER_LINE, |ui| {
            ui.label(
                RichText::new("ПРИМЕЧАНИЯ")
                    .font(font_semibold(f * 0.72))
                    .color(accent),
            );
            ui.add_space(4.0);
            for line in notes.lines() {
                ui.add(
                    Label::new(
                        RichText::new(line.trim())
                            .font(font_regular(f * 0.9))
                            .color(INK),
                    )
                    .wrap(),
                );
            }
        });
    }

    // ------------------------------------------------------------------
    // Условия
    // ------------------------------------------------------------------
    let terms = rp(draft.terms_text.trim());
    if !terms.is_empty() {
        ui.add_space(12.0);
        paper_section_title(ui, "Условия приёма и выполнения работ", accent, f);
        ui.add_space(5.0);
        for line in terms.lines() {
            if line.trim().is_empty() {
                ui.add_space(4.0);
            } else {
                ui.add(
                    Label::new(
                        RichText::new(line.trim())
                            .font(font_regular(f * 0.88))
                            .color(INK_MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
            }
        }
    }

    // ------------------------------------------------------------------
    // Подписи
    // ------------------------------------------------------------------
    ui.add_space(14.0);
    let sig_gap = 16.0;
    let sig_w = (w - sig_gap) / 2.0;
    let sig_client = rp(draft.signature_client.trim());
    let sig_executor = rp(draft.signature_executor.trim());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = sig_gap;
        signature_block(ui, sig_w, &sig_client, f);
        signature_block(ui, sig_w, &sig_executor, f);
    });

    // ------------------------------------------------------------------
    // Подвал
    // ------------------------------------------------------------------
    let footer = rp(draft.footer_text.trim());
    if !footer.is_empty() {
        ui.add_space(14.0);
        paper_line(ui, w, PAPER_LINE);
        ui.add_space(6.0);
        let meta_w = (f * 13.5).clamp(110.0, 170.0);
        let text_w = (w - meta_w - 10.0).max(60.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.allocate_ui_with_layout(
                Vec2::new(text_w, 10.0),
                Layout::left_to_right(Align::TOP),
                |ui| {
                    ui.set_width(text_w);
                    ui.add(
                        Label::new(
                            RichText::new(footer.as_str())
                                .font(font_regular(f * 0.8))
                                .color(INK_MUTED),
                        )
                        .wrap(),
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                ui.add(
                    Label::new(
                        RichText::new(format!("Сформирован: {}", val("today_short")))
                            .font(font_regular(f * 0.76))
                            .color(INK_FAINT),
                    )
                    .wrap(),
                );
            });
        });
    }
}
