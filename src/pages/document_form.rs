use chrono::Local;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Label, Layout, RichText, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};

use crate::app::{App, ClientFormState, DocClientPanel, DocFormState, ExtraItemDraft, Page};
use crate::models::{
    auto_diagnostics_dots, auto_warranty_end_dots, completeness_needs_details, format_date_short,
    format_file_size, format_money, iso_to_dots, parse_money, parse_ru_date,
    system_date_separator, today_iso, warranty_alert_at, warranty_extension, Attachment,
    AttachmentKind, Client, DocStatus, DocumentWithClient, DEFAULT_WARRANTY_MONTHS,
    MAX_WARRANTY_MONTHS, WARRANTY_REPAIR_MAX_DAYS,
};
use crate::pages::{error_banner, warning_banner};
use crate::theme::{font_medium, font_regular, font_semibold, mix, Palette};
use crate::widgets::{self, Btn, BtnKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormAction {
    Back,
    Save { print_after: bool },
    SelectClient(i64),
    CreateClientInline,
    SaveClientInline,
    Delete,
    ExportPdf,
    AttachPhotos,
    AttachDocs,
    OpenAttachment(usize),
    DeleteAttachment(usize),
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.palette;
    let Some(mut form) = app.doc_form.take() else {
        app.page = Page::Documents;
        return;
    };
    let mut action: Option<FormAction> = None;
    // Встроенная панель выбора/создания клиента (забираем из App на время отрисовки).
    let mut client_panel = std::mem::take(&mut app.doc_client_panel);

    let clients = &app.clients;
    let docs = &app.docs;
    let attachments = &app.attachments;
    let known_couriers = &app.known_couriers;
    let diagnostics_days = app.diagnostics_days;
    let warn_days = app.warranty_warning_days;
    let has_saved_id = form.id.is_some();

    // Автоматический расчёт даты диагностики: дата приёма + срок из настроек.
    if !form.diagnostics_manual {
        form.diagnostics_text = auto_diagnostics_dots(&form.accepted_at, diagnostics_days);
    }
    // Автоматический расчёт даты окончания гарантии: дата продажи + срок гарантии.
    if form.is_warranty && !form.warranty_end_manual {
        form.warranty_end_text = auto_warranty_end_dots(&form.sale_date, &form.warranty_months_text);
    }
    // Предупреждение о сроке гарантийного ремонта (с учётом изменений в форме).
    let form_alert = parse_ru_date(&form.accepted_at).and_then(|accepted| {
        warranty_alert_at(
            &accepted.format("%Y-%m-%d").to_string(),
            form.is_warranty,
            form.status,
            Local::now().date_naive(),
            warn_days,
        )
    });

    ScrollArea::vertical()
        .id_salt("document_form_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Отступ справа, чтобы всплывающая полоса прокрутки не перекрывала карточки и кнопки.
            let content_w = (ui.available_width() - 16.0).max(320.0);
            ui.set_width(content_w);

            if widgets::back_link(ui, &p, "Назад к документам").clicked() {
                action = Some(FormAction::Back);
            }
            ui.add_space(crate::theme::vs(6.0));

            // Заголовок.
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let title = if form.id.is_some() {
                        format!("Документ № {}", form.number.trim())
                    } else {
                        "Новый документ приёма".to_string()
                    };
                    ui.label(
                        RichText::new(title)
                            .font(crate::theme::font_bold(24.0))
                            .color(p.text),
                    );
                    let subtitle = if form.id.is_some() {
                        format!(
                            "Принят {} · тип ремонта: {}",
                            if form.accepted_at.trim().is_empty() {
                                "—"
                            } else {
                                form.accepted_at.trim()
                            },
                            if form.is_warranty { "гарантийный" } else { "платный" }
                        )
                    } else {
                        "Заполните сведения о клиенте, изделии, гарантии и стоимости работ"
                            .to_string()
                    };
                    ui.label(
                        RichText::new(subtitle)
                            .font(font_regular(13.0))
                            .color(p.muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::status_badge(ui, &p, form.status);
                });
            });

            ui.add_space(crate::theme::vs(14.0));

            if let Some(err) = form.error.clone() {
                error_banner(ui, &p, &err);
                ui.add_space(crate::theme::vs(12.0));
            }
            if let Some(alert) = form_alert {
                let text = alert.full_text();
                if alert.overdue {
                    error_banner(ui, &p, &text);
                } else {
                    warning_banner(ui, &p, &text);
                }
                ui.add_space(crate::theme::vs(12.0));
            }
            // Комплектация указана обобщённо («полная») — предупреждаем, что нужно расписать состав.
            if completeness_needs_details(&form.completeness) {
                warning_banner(
                    ui,
                    &p,
                    "В комплектации указано «полная» — распишите, что именно передано вместе с изделием: блок питания, кабели, чехол, документы и т. п.",
                );
                ui.add_space(crate::theme::vs(12.0));
            }

            // Строка 1: клиент и параметры документа.
            let client = form
                .client_id
                .and_then(|id| clients.iter().find(|c| c.id == id))
                .cloned();
            let client_docs = form
                .client_id
                .map(|id| docs.iter().filter(|d| d.doc.client_id == id).count())
                .unwrap_or(0);
            ui.columns(2, |cols| {
                cols[0].set_width(cols[0].available_width());
                cols[1].set_width(cols[1].available_width());
                client_card(
                    &mut cols[0],
                    &p,
                    client.as_ref(),
                    client_docs,
                    clients,
                    docs,
                    &mut client_panel,
                    &mut action,
                );
                document_card(&mut cols[1], &p, &mut form, diagnostics_days);
            });

            ui.add_space(crate::theme::vs(12.0));

            // Строка 2: изделие.
            widgets::card_frame(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_heading(ui, &p, "Изделие и неисправность");
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_text(
                    ui,
                    &p,
                    "Наименование изделия",
                    true,
                    "doc_item_name",
                    &mut form.item_name,
                    "Например: Ноутбук ASUS VivoBook 15 X513EA",
                );
                ui.add_space(crate::theme::vs(10.0));
                ui.columns(2, |cols| {
                    widgets::field_text(
                        &mut cols[0],
                        &p,
                        "Серийный номер / IMEI",
                        false,
                        "doc_serial",
                        &mut form.serial_number,
                        "Если указан на корпусе или в документах",
                    );
                    cols[1].vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                        widgets::field_text(
                            ui,
                            &p,
                            "Комплектация",
                            false,
                            "doc_completeness",
                            &mut form.completeness,
                            "Что передано вместе с изделием",
                        );
                        if completeness_needs_details(&form.completeness) {
                            ui.label(
                                RichText::new(
                                    "Укажите комплектацию подробно: что именно передано (блок питания, кабели, документы и т. п.)",
                                )
                                .font(font_medium(11.5))
                                .color(p.warning),
                            );
                        }
                    });
                });
                ui.add_space(crate::theme::vs(10.0));
                ui.columns(2, |cols| {
                    widgets::field_area(
                        &mut cols[0],
                        &p,
                        "Заявленная неисправность",
                        false,
                        "doc_defect",
                        &mut form.defect,
                        "Со слов клиента: что не работает, при каких обстоятельствах проявляется",
                        3,
                    );
                    widgets::field_area(
                        &mut cols[1],
                        &p,
                        "Внешнее состояние при приёме",
                        false,
                        "doc_condition",
                        &mut form.condition_note,
                        "Царапины, сколы, потёртости, следы залития",
                        3,
                    );
                });
                ui.add_space(crate::theme::vs(10.0));
                widgets::field_area(
                    ui,
                    &p,
                    "Примечания",
                    false,
                    "doc_notes",
                    &mut form.notes,
                    "Дополнительные договорённости, например: «Согласовать стоимость по телефону»",
                    2,
                );
            });

            ui.add_space(crate::theme::vs(12.0));

            // Строка 3: гарантия.
            warranty_card(ui, &p, &mut form);

            ui.add_space(crate::theme::vs(12.0));

            // Строка 3б: заявка на доставку техники в ремонт с адреса клиента.
            pickup_card(
                ui,
                &p,
                &mut form,
                client.as_ref().map(|c| c.address.as_str()),
                known_couriers,
            );

            ui.add_space(crate::theme::vs(12.0));

            // Строка 4: стоимость и таблица дополнительных услуг.
            cost_card(ui, &p, &mut form);

            ui.add_space(crate::theme::vs(12.0));

            // Строка 4б: выдача из ремонта и продление гарантии.
            issue_card(ui, &p, &mut form);

            ui.add_space(crate::theme::vs(12.0));

            // Строка 5: вложения.
            attachments_card(ui, &p, has_saved_id, attachments, &mut action);

            ui.add_space(crate::theme::vs(18.0));
            let dirty = form.is_dirty();
            let is_existing = form.id.is_some();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if is_existing {
                    if ui.add(Btn::new("Удалить", BtnKind::Danger, &p)).clicked() {
                        action = Some(FormAction::Delete);
                    }
                    let export = ui.add_enabled(
                        !dirty,
                        Btn::new("Экспорт PDF", BtnKind::Secondary, &p),
                    );
                    if export.clicked() {
                        action = Some(FormAction::ExportPdf);
                    }
                    if dirty {
                        export.on_hover_text("Сохраните документ, чтобы экспортировать изменения");
                    } else {
                        let hint = match form.status {
                            DocStatus::Issued => {
                                "Сохранить акт выдачи из ремонта в PDF-файл (A4, одна страница)"
                            }
                            DocStatus::PickupRequested => {
                                "Сохранить квитанцию о приёме с распиской экспедитора в PDF-файл (A4, два листа)"
                            }
                            _ => "Сохранить квитанцию о приёме в PDF-файл (A4, одна страница)",
                        };
                        export.on_hover_text(hint);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add(Btn::new("Сохранить", BtnKind::Primary, &p).min_width(114.0))
                        .clicked()
                    {
                        action = Some(FormAction::Save { print_after: false });
                    }
                    if ui
                        .add(Btn::new("Сохранить и напечатать", BtnKind::Tint, &p))
                        .on_hover_text(
                            "Сохранить документ и открыть PDF по статусу: квитанцию о приёме, квитанцию с распиской экспедитора («Оформлена заявка») или акт выдачи из ремонта («Выдан»)",
                        )
                        .clicked()
                    {
                        action = Some(FormAction::Save { print_after: true });
                    }
                    if ui.add(Btn::new("Отмена", BtnKind::Secondary, &p)).clicked() {
                        action = Some(FormAction::Back);
                    }
                });
            });
            ui.add_space(crate::theme::vs(10.0));
        });

    // Возвращаем форму и панель клиента на место, затем выполняем действие.
    let saved_id = form.id;
    app.doc_form = Some(form);
    app.doc_client_panel = client_panel;
    match action {
        Some(FormAction::Back) => app.request_back_from_form(),
        Some(FormAction::Save { print_after }) => app.save_document(print_after),
        Some(FormAction::SelectClient(id)) => app.doc_select_client_inline(id),
        Some(FormAction::CreateClientInline) => app.doc_create_client_inline(),
        Some(FormAction::SaveClientInline) => app.doc_update_client_inline(),
        Some(FormAction::Delete) => app.request_delete_current_document(),
        Some(FormAction::ExportPdf) => {
            if let Some(id) = saved_id {
                if let Some(dc) = app.docs.iter().find(|d| d.doc.id == id).cloned() {
                    app.export_document_pdf(&dc);
                }
            }
        }
        Some(FormAction::AttachPhotos) => app.attach_files(true),
        Some(FormAction::AttachDocs) => app.attach_files(false),
        Some(FormAction::OpenAttachment(i)) => {
            if let Some(att) = app.attachments.get(i).cloned() {
                app.open_attachment(&att);
            }
        }
        Some(FormAction::DeleteAttachment(i)) => {
            if let Some(att) = app.attachments.get(i).cloned() {
                app.request_delete_attachment(&att);
            }
        }
        None => {}
    }
}

// ---------------------------------------------------------------------------
// Вспомогательные элементы
// ---------------------------------------------------------------------------

/// Неактивное на вид, но контрастное поле только для чтения (авто-дата и т. п.).
/// По высоте совпадает с кнопкой календаря и выпадающим списком, чтобы стоять с ними на одной линии.
fn readonly_box(ui: &mut Ui, p: &Palette, text: &str, color: Color32) {
    widgets::readonly_field(
        ui,
        text,
        font_regular(14.0),
        color,
        widgets::picker_height(),
        p.input,
        p.border,
        6,
    );
}

/// Дата с флажком «вручную»: без флажка значение рассчитывается автоматически.
fn date_with_manual_field(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    id_salt: &'static str,
    value: &mut String,
    manual: &mut bool,
    hint: &str,
    auto_hint: &str,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.label(RichText::new(label).font(font_medium(12.5)).color(p.muted));
            ui.label(RichText::new("*").font(font_semibold(13.0)).color(p.danger));
            ui.add_space(crate::theme::vs(5.0));
            ui.checkbox(
                manual,
                RichText::new("вручную").font(font_regular(12.0)).color(p.muted),
            )
            .on_hover_text("Отметьте, чтобы ввести дату самостоятельно, а не рассчитывать автоматически");
        });
        if *manual {
            widgets::date_input(ui, p, id_salt, value, hint);
        } else {
            let text = if value.trim().is_empty() {
                "—"
            } else {
                value.as_str()
            };
            let color = if value.trim().is_empty() { p.faint } else { p.text };
            readonly_box(ui, p, text, color);
        }
        ui.label(
            RichText::new(if *manual {
                "Ручной ввод даты"
            } else {
                auto_hint
            })
            .font(font_regular(11.5))
            .color(p.faint),
        );
    });
}

/// Поле даты с подписью сверху: ввод с клавиатуры или выбор в календаре.
fn date_field(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    required: bool,
    id_salt: &'static str,
    value: &mut String,
    hint: &str,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
        widgets::form_label(ui, p, label, required);
        widgets::date_input(ui, p, id_salt, value, hint);
    });
}

fn card_title_row(ui: &mut Ui, p: &Palette, title: &str, badge: Option<(&str, Color32, Color32)>) {
    ui.horizontal(|ui| {
        widgets::section_heading(ui, p, title);
        if let Some((text, fg, bg)) = badge {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::badge(ui, text, fg, bg);
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn client_card(
    ui: &mut Ui,
    p: &Palette,
    client: Option<&Client>,
    client_docs: usize,
    clients: &[Client],
    docs: &[DocumentWithClient],
    panel: &mut DocClientPanel,
    action: &mut Option<FormAction>,
) {
    widgets::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(168.0);
        ui.vertical(|ui| {
            let docs_badge = format!("Документов: {client_docs}");
            card_title_row(
                ui,
                p,
                "Клиент",
                if client.is_some() {
                    Some((docs_badge.as_str(), p.muted, p.card_alt))
                } else {
                    None
                },
            );
            ui.add_space(crate::theme::vs(12.0));
            if let Some(c) = client {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    widgets::avatar(ui, p, &c.full_name, 21.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(
                            egui::Label::new(
                                RichText::new(&c.full_name)
                                    .font(font_semibold(14.5))
                                    .color(p.text),
                            )
                            .wrap(),
                        );
                        ui.label(
                            RichText::new(if c.phone.trim().is_empty() {
                                "Телефон не указан"
                            } else {
                                c.phone.trim()
                            })
                            .font(font_medium(12.5))
                            .color(p.muted),
                        );
                    });
                });
                ui.add_space(crate::theme::vs(8.0));
                let address = if c.address.trim().is_empty() {
                    "Адрес не указан".to_string()
                } else {
                    c.address.trim().to_string()
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(address)
                            .font(font_regular(12.5))
                            .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(crate::theme::vs(10.0));
            } else {
                Frame::NONE
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(crate::theme::pad(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Клиент не выбран")
                                .font(font_medium(13.0))
                                .color(p.text),
                        );
                        ui.add_space(crate::theme::vs(2.0));
                        ui.add(
                            egui::Label::new(
                                RichText::new(if clients.is_empty() {
                                    "В базе ещё нет клиентов. Добавьте первого клиента — это займёт полминуты."
                                } else {
                                    "Выберите клиента из списка ниже или добавьте нового. Его данные попадут в квитанцию."
                                })
                                .font(font_regular(12.5))
                                .color(p.muted),
                            )
                            .wrap(),
                        );
                    });
                ui.add_space(crate::theme::vs(10.0));
            }

            // Кнопки выбора: встроенный список клиентов и встроенная форма нового клиента.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                let pick_label = if client.is_some() {
                    "Сменить клиента"
                } else {
                    "Выбрать клиента"
                };
                let pick_kind = if client.is_some() {
                    BtnKind::Tint
                } else {
                    BtnKind::Primary
                };
                if ui.add(Btn::new(pick_label, pick_kind, p).small()).clicked() {
                    panel.list_open = !panel.list_open;
                    if panel.list_open {
                        panel.new_open = false;
                        panel.error = None;
                        panel.edit_open = false;
                        panel.edit_error = None;
                    }
                }
                // Редактирование данных выбранного клиента прямо в карточке документа.
                if let Some(c) = client {
                    let edit_label = if panel.edit_open {
                        "Скрыть редактирование"
                    } else {
                        "Редактировать"
                    };
                    let edit_resp = ui
                        .add(Btn::new(edit_label, BtnKind::Secondary, p).small())
                        .on_hover_text("Изменить ФИО, телефон или адрес выбранного клиента");
                    if edit_resp.clicked() {
                        panel.edit_open = !panel.edit_open;
                        if panel.edit_open {
                            panel.edit_form = ClientFormState::from_client(c);
                            panel.edit_error = None;
                            panel.list_open = false;
                            panel.new_open = false;
                            panel.error = None;
                        } else {
                            panel.edit_error = None;
                        }
                    }
                }
                let new_label = if panel.new_open {
                    "Скрыть нового клиента"
                } else {
                    "+ Новый клиент"
                };
                if ui.add(Btn::new(new_label, BtnKind::Tint, p).small()).clicked() {
                    panel.new_open = !panel.new_open;
                    if panel.new_open {
                        panel.list_open = false;
                        panel.error = None;
                        panel.edit_open = false;
                        panel.edit_error = None;
                    }
                }
            });

            // Встроенный поиск и список клиентов.
            if panel.list_open {
                ui.add_space(crate::theme::vs(8.0));
                Frame::NONE
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(crate::theme::pad(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        widgets::search_input(
                            ui,
                            p,
                            "doc_client_inline_search",
                            &mut panel.search,
                            "Поиск по ФИО, телефону или адресу…",
                            ui.available_width(),
                        );
                        ui.add_space(crate::theme::vs(6.0));
                        let query = panel.search.trim().to_lowercase();
                        let filtered: Vec<&Client> = clients
                            .iter()
                            .filter(|c| {
                                query.is_empty()
                                    || c.full_name.to_lowercase().contains(&query)
                                    || c.phone.to_lowercase().contains(&query)
                                    || c.address.to_lowercase().contains(&query)
                            })
                            .collect();
                        if filtered.is_empty() {
                            ui.add(
                                Label::new(
                                    RichText::new(if clients.is_empty() {
                                        "В базе ещё нет клиентов — нажмите «+ Новый клиент»."
                                    } else {
                                        "Клиенты не найдены. Измените запрос или добавьте нового."
                                    })
                                    .font(font_regular(12.5))
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                        } else {
                            let full_w = ui.available_width();
                            let row_w = (full_w - 12.0).max(100.0);
                            ScrollArea::vertical()
                                .id_salt("doc_client_inline_scroll")
                                .max_height(212.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.set_width(row_w);
                                    for c in filtered {
                                        let count =
                                            docs.iter().filter(|d| d.doc.client_id == c.id).count();
                                        let selected = client.map(|x| x.id) == Some(c.id);
                                        let resp =
                                            widgets::client_row(ui, p, c, count, selected, row_w);
                                        if resp.clicked() && !selected {
                                            *action = Some(FormAction::SelectClient(c.id));
                                        }
                                    }
                                });
                        }
                    });
            }

            // Встроенная форма нового клиента.
            if panel.new_open {
                ui.add_space(crate::theme::vs(8.0));
                Frame::NONE
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(crate::theme::pad(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Новый клиент")
                                .font(font_semibold(13.5))
                                .color(p.text),
                        );
                        ui.add_space(crate::theme::vs(8.0));
                        widgets::field_text(
                            ui,
                            p,
                            "ФИО",
                            true,
                            "doc_new_client_fio",
                            &mut panel.new_form.full_name,
                            "Иванов Иван Иванович",
                        );
                        ui.add_space(crate::theme::vs(8.0));
                        widgets::field_phone(
                            ui,
                            p,
                            "Телефон",
                            true,
                            "doc_new_client_phone",
                            &mut panel.new_form.phone,
                            "+7 (900) 123-45-67",
                        );
                        ui.add_space(crate::theme::vs(8.0));
                        widgets::field_text(
                            ui,
                            p,
                            "Адрес",
                            false,
                            "doc_new_client_address",
                            &mut panel.new_form.address,
                            "Город, улица, дом, квартира",
                        );
                        if let Some(err) = &panel.error {
                            ui.add_space(crate::theme::vs(6.0));
                            ui.add(
                                Label::new(
                                    RichText::new(err)
                                        .font(font_regular(12.5))
                                        .color(p.danger),
                                )
                                .wrap(),
                            );
                        }
                        ui.add_space(crate::theme::vs(10.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui
                                .add(Btn::new("Добавить и выбрать", BtnKind::Primary, p).small())
                                .clicked()
                            {
                                *action = Some(FormAction::CreateClientInline);
                            }
                            if ui.add(Btn::new("Отмена", BtnKind::Ghost, p).small()).clicked() {
                                panel.new_open = false;
                                panel.error = None;
                            }
                        });
                    });
            }

            // Встроенная форма редактирования выбранного клиента.
            if panel.edit_open && client.is_some() {
                ui.add_space(crate::theme::vs(8.0));
                Frame::NONE
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, mix(p.border, p.accent, 0.35)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(crate::theme::pad(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Редактирование клиента")
                                .font(font_semibold(13.5))
                                .color(p.text),
                        );
                        ui.add_space(crate::theme::vs(8.0));
                        widgets::field_text(
                            ui,
                            p,
                            "ФИО",
                            true,
                            "doc_edit_client_fio",
                            &mut panel.edit_form.full_name,
                            "Иванов Иван Иванович",
                        );
                        ui.add_space(crate::theme::vs(8.0));
                        widgets::field_phone(
                            ui,
                            p,
                            "Телефон",
                            true,
                            "doc_edit_client_phone",
                            &mut panel.edit_form.phone,
                            "+7 (900) 123-45-67",
                        );
                        ui.add_space(crate::theme::vs(8.0));
                        widgets::field_text(
                            ui,
                            p,
                            "Адрес",
                            false,
                            "doc_edit_client_address",
                            &mut panel.edit_form.address,
                            "Город, улица, дом, квартира",
                        );
                        if let Some(err) = &panel.edit_error {
                            ui.add_space(crate::theme::vs(6.0));
                            ui.add(
                                Label::new(
                                    RichText::new(err)
                                        .font(font_regular(12.5))
                                        .color(p.danger),
                                )
                                .wrap(),
                            );
                        }
                        ui.add_space(crate::theme::vs(10.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui
                                .add(Btn::new("Сохранить клиента", BtnKind::Primary, p).small())
                                .clicked()
                            {
                                *action = Some(FormAction::SaveClientInline);
                            }
                            if ui.add(Btn::new("Отмена", BtnKind::Ghost, p).small()).clicked() {
                                panel.edit_open = false;
                                panel.edit_error = None;
                            }
                        });
                    });
            }
        });
    });
}

fn document_card(ui: &mut Ui, p: &Palette, form: &mut DocFormState, diagnostics_days: i64) {
    widgets::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(168.0);
        widgets::section_heading(ui, p, "Документ");
        ui.add_space(crate::theme::vs(12.0));
        ui.columns(2, |cols| {
            widgets::field_text(
                &mut cols[0],
                p,
                "Номер документа",
                true,
                "doc_number",
                &mut form.number,
                "2026-0001",
            );
            date_field(
                &mut cols[1],
                p,
                "Дата приёма",
                true,
                "doc_accepted",
                &mut form.accepted_at,
                "ДД.ММ.ГГГГ",
            );
        });
        ui.add_space(crate::theme::vs(10.0));
        ui.columns(2, |cols| {
            cols[0].set_width(cols[0].available_width());
            cols[1].set_width(cols[1].available_width());
            date_with_manual_field(
                &mut cols[0],
                p,
                "Дата диагностики",
                "doc_diagnostics",
                &mut form.diagnostics_text,
                &mut form.diagnostics_manual,
                "ДД.ММ.ГГГГ",
                &format!("рассчитывается: приём + {diagnostics_days} дн."),
            );
            cols[1].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                widgets::form_label(ui, p, "Статус", false);
                let options: Vec<widgets::SelectOption<DocStatus>> = DocStatus::ALL
                    .iter()
                    .map(|s| {
                        let (fg, _) = p.status_colors(*s);
                        widgets::SelectOption {
                            value: *s,
                            label: s.label().to_string(),
                            color: fg,
                        }
                    })
                    .collect();
                if let Some(new_status) =
                    widgets::select(ui, p, "doc_status_select", form.status, &options)
                {
                    if new_status != form.status {
                        let was_ready = form.status == DocStatus::Ready;
                        form.status = new_status;
                        // Информирование относится к текущей готовности к выдаче:
                        // при уходе из «Готов к выдаче» или при возврате в него — сброс.
                        if was_ready || new_status == DocStatus::Ready {
                            form.client_informed = false;
                            form.informed_text.clear();
                        }
                        // При переводе в статус «Выдан» дата выдачи подставляется автоматически
                        // (сегодня, но не раньше даты приёма), если она ещё не указана.
                        if new_status == DocStatus::Issued && form.issued_text.trim().is_empty() {
                            let today = Local::now().date_naive();
                            let issued = match parse_ru_date(&form.accepted_at) {
                                Some(accepted) if today < accepted => accepted,
                                _ => today,
                            };
                            form.issued_text = format_date_short(issued);
                        }
                    }
                }
                ui.label(
                    RichText::new("выберите статус из списка")
                        .font(font_regular(11.5))
                        .color(p.faint),
                );
            });
        });

        // Информирование клиента о готовности — только для статуса «Готов к выдаче».
        if form.status == DocStatus::Ready {
            ui.add_space(crate::theme::vs(12.0));
            informing_panel(ui, p, form);
        }

        ui.add_space(crate::theme::vs(8.0));
        let sep = system_date_separator();
        ui.add(
            Label::new(
                RichText::new(format!(
                    "Дата диагностики рассчитывается автоматически: дата приёма + срок диагностики из «Настроек». Отметьте «вручную», чтобы указать свою дату. Даты — в формате ДД{sep}ММ{sep}ГГГГ; год можно ввести двумя цифрами (26 — это 2026), в календаре есть шаблоны быстрого ввода."
                ))
                .font(font_regular(12.0))
                .color(p.faint),
            )
            .wrap(),
        );
    });
}

/// Блок «Информирование клиента о готовности» (показывается при статусе «Готов к выдаче»).
fn informing_panel(ui: &mut Ui, p: &Palette, form: &mut DocFormState) {
    let informed = form.client_informed && parse_ru_date(&form.informed_text).is_some();
    let (fill, border, accent) = if informed {
        (
            p.success_soft,
            mix(p.success_soft, p.success, 0.45),
            p.success,
        )
    } else {
        (
            p.warning_soft,
            mix(p.warning_soft, p.warning, 0.45),
            p.warning,
        )
    };
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(crate::theme::pad_xy(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    RichText::new("Информирование клиента о готовности")
                        .font(font_semibold(13.5))
                        .color(accent),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (badge_text, bfg, bbg) = if informed {
                        (
                            "Клиент проинформирован",
                            p.success,
                            mix(fill, p.success, 0.18),
                        )
                    } else {
                        (
                            "Клиент не проинформирован",
                            p.warning,
                            mix(fill, p.warning, 0.18),
                        )
                    };
                    widgets::badge(ui, badge_text, bfg, bbg);
                });
            });
            ui.add_space(crate::theme::vs(8.0));
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    widgets::form_label(ui, p, "Дата информирования", false);
                    let resp = widgets::date_input(
                        ui,
                        p,
                        "doc_client_informed_at",
                        &mut form.informed_text,
                        "ДД.ММ.ГГГГ",
                    );
                    if resp.changed() {
                        // Ввод даты вручную означает, что клиент проинформирован;
                        // очистка даты снимает признак информирования.
                        if parse_ru_date(&form.informed_text).is_some() {
                            form.client_informed = true;
                        } else if form.informed_text.trim().is_empty() {
                            form.client_informed = false;
                        }
                    }
                    ui.label(
                        RichText::new(if form.client_informed {
                            "дату можно изменить — признак информирования сохранится"
                        } else {
                            "нажмите кнопку справа — дата заполнится сегодняшним числом"
                        })
                        .font(font_regular(11.5))
                        .color(p.faint),
                    );
                });
                cols[1].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    widgets::form_label(ui, p, "Действие", false);
                    if form.client_informed {
                        if ui
                            .add(Btn::new("Отмена информирования", BtnKind::Danger, p).small())
                            .on_hover_text("Сбросить признак и дату информирования клиента")
                            .clicked()
                        {
                            form.client_informed = false;
                            form.informed_text.clear();
                        }
                    } else if ui
                        .add(Btn::new("Клиент проинформирован", BtnKind::Primary, p).small())
                        .on_hover_text(
                            "Отметить, что клиент уведомлён о готовности; дата заполнится сегодняшним числом",
                        )
                        .clicked()
                    {
                        form.client_informed = true;
                        if parse_ru_date(&form.informed_text).is_none() {
                            form.informed_text = iso_to_dots(&today_iso());
                        }
                    }
                    ui.label(
                        RichText::new(if form.client_informed {
                            "клиент уведомлён о готовности изделия; документ не попадёт в панель уведомлений"
                        } else {
                            "документ будет показан в панели уведомлений: «клиент не проинформирован о готовности»"
                        })
                        .font(font_regular(11.5))
                        .color(p.faint),
                    );
                });
            });
        });
}

fn warranty_card(ui: &mut Ui, p: &Palette, form: &mut DocFormState) {
    widgets::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::section_heading(ui, p, "Гарантия");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if form.is_warranty {
                    widgets::badge(ui, "Гарантийный ремонт", p.accent, p.accent_soft);
                } else {
                    widgets::badge(ui, "Платный ремонт", p.muted, p.card_alt);
                }
            });
        });
        ui.add_space(crate::theme::vs(8.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(
                RichText::new("Приём по гарантии")
                    .font(font_medium(13.5))
                    .color(p.text),
            );
            let switched = widgets::switch(ui, p, &mut form.is_warranty).changed();
            if switched && form.is_warranty {
                form.cost_text = "0".to_string();
                if form.warranty_months_text.trim().is_empty() {
                    form.warranty_months_text = DEFAULT_WARRANTY_MONTHS.to_string();
                }
            }
            ui.label(
                RichText::new(if form.is_warranty {
                    "Товар принят по гарантии: ремонт для клиента бесплатный, оплачиваются только дополнительные услуги."
                } else {
                    "Обычный платный ремонт. Включите переключатель, если товар принимается по гарантии."
                })
                .font(font_regular(12.5))
                .color(p.muted),
            );
        });

        if form.is_warranty {
            ui.add_space(crate::theme::vs(12.0));
            ui.columns(3, |cols| {
                cols[0].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    date_field(
                        ui,
                        p,
                        "Дата продажи",
                        true,
                        "doc_sale_date",
                        &mut form.sale_date,
                        "ДД.ММ.ГГГГ",
                    );
                    ui.label(
                        RichText::new("по чеку или гарантийному талону")
                            .font(font_regular(11.5))
                            .color(p.faint),
                    );
                });
                cols[1].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    widgets::form_label(ui, p, "Срок гарантии, мес.", true);
                    widgets::text_input(
                        ui,
                        p,
                        "doc_warranty_months",
                        &mut form.warranty_months_text,
                        "12",
                    );
                    ui.label(
                        RichText::new(format!("целое число от 1 до {MAX_WARRANTY_MONTHS}"))
                            .font(font_regular(11.5))
                            .color(p.faint),
                    );
                });
                date_with_manual_field(
                    &mut cols[2],
                    p,
                    "Дата окончания гарантии",
                    "doc_warranty_end",
                    &mut form.warranty_end_text,
                    &mut form.warranty_end_manual,
                    "ДД.ММ.ГГГГ",
                    "рассчитывается: продажа + срок гарантии",
                );
            });

            // Справка: действует ли гарантия на дату приёма.
            if let Some((text, valid)) = warranty_validity_note(form) {
                ui.add_space(crate::theme::vs(8.0));
                Frame::NONE
                    .fill(if valid { p.success_soft } else { p.warning_soft })
                    .stroke(Stroke::new(
                        1.0_f32,
                        mix(
                            if valid { p.success_soft } else { p.warning_soft },
                            if valid { p.success } else { p.warning },
                            0.4,
                        ),
                    ))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(crate::theme::pad_xy(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(text)
                                .font(font_medium(12.5))
                                .color(if valid { p.success } else { p.warning }),
                        );
                    });
            }
            ui.add_space(crate::theme::vs(6.0));
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "Максимальный срок гарантийного ремонта — {WARRANTY_REPAIR_MAX_DAYS} дней с даты приёма. Приложение предупредит, когда срок будет подходить к концу, и покажет превышение."
                    ))
                    .font(font_regular(12.0))
                    .color(p.faint),
                )
                .wrap(),
            );
        }
    });
}

/// Проверяет, действует ли гарантия на дату приёма (для подсказки в карточке гарантии).
fn warranty_validity_note(form: &DocFormState) -> Option<(String, bool)> {
    let accepted = parse_ru_date(&form.accepted_at)?;
    let sale = parse_ru_date(&form.sale_date)?;
    let end = if form.warranty_end_manual {
        parse_ru_date(&form.warranty_end_text)?
    } else {
        let months: i64 = form.warranty_months_text.trim().parse().ok()?;
        if !(1..=MAX_WARRANTY_MONTHS).contains(&months) {
            return None;
        }
        sale.checked_add_months(chrono::Months::new(months as u32))?
    };
    if end < sale {
        return None;
    }
    let days_left = (end - accepted).num_days();
    if days_left < 0 {
        Some((
            format!(
                "На дату приёма срок гарантии истёк: гарантия закончилась {}. Проверьте дату продажи и срок гарантии.",
                end.format("%d.%m.%Y")
            ),
            false,
        ))
    } else {
        Some((
            format!(
                "Гарантия действует на дату приёма: срок заканчивается {}, в запасе {} дн.",
                end.format("%d.%m.%Y"),
                days_left
            ),
            true,
        ))
    }
}

/// Строка-подсказка ранее использованного экспедитора.
fn courier_suggestion_row(ui: &mut Ui, p: &Palette, name: &str) -> egui::Response {
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let painter = ui.painter();
        if hovered {
            painter.rect_filled(rect, CornerRadius::same(6), p.accent_soft);
        }
        painter.text(
            egui::pos2(rect.left() + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            font_medium(12.5),
            if hovered { p.accent } else { p.text },
        );
    }
    response
}

fn pickup_card(
    ui: &mut Ui,
    p: &Palette,
    form: &mut DocFormState,
    client_address: Option<&str>,
    known_couriers: &[String],
) {
    widgets::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::section_heading(ui, p, "Доставка");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if form.pickup_required {
                    widgets::badge(ui, "Заявка на доставку", p.accent, p.accent_soft);
                } else {
                    widgets::badge(ui, "Без доставки", p.muted, p.card_alt);
                }
            });
        });
        ui.add_space(crate::theme::vs(8.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(
                RichText::new("Заявка на доставку с адреса клиента")
                    .font(font_medium(13.5))
                    .color(p.text),
            );
            let prev_status = form.status;
            let switched = widgets::switch(ui, p, &mut form.pickup_required).changed();
            if switched {
                if form.pickup_required {
                    // Товар нужно забрать у клиента — заявка оформлена:
                    // при включении доставки статус всегда становится «Оформлена заявка».
                    if prev_status == DocStatus::Ready {
                        form.client_informed = false;
                        form.informed_text.clear();
                    }
                    form.status = DocStatus::PickupRequested;
                    if form.pickup_address.trim().is_empty() {
                        if let Some(addr) = client_address {
                            form.pickup_address = addr.trim().to_string();
                        }
                    }
                    if form.pickup_date.trim().is_empty() {
                        form.pickup_date = iso_to_dots(&today_iso());
                    }
                } else if form.status == DocStatus::PickupRequested {
                    // Заявка снята — возвращаем обычный статус «Принят».
                    form.status = DocStatus::Accepted;
                }
            }
            ui.label(
                RichText::new(if form.pickup_required {
                    "Экспедитор заберёт технику по адресу клиента и доставит её в сервисный центр."
                } else {
                    "Включите, если технику нужно забрать с адреса клиента и доставить в ремонт."
                })
                .font(font_regular(12.5))
                .color(p.muted),
            );
        });

        if form.pickup_required {
            ui.add_space(crate::theme::vs(12.0));
            ui.columns(3, |cols| {
                cols[0].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    ui.horizontal(|ui| {
                        widgets::form_label(ui, p, "Адрес забора", true);
                        if let Some(addr) = client_address {
                            let addr = addr.trim();
                            if !addr.is_empty() && addr != form.pickup_address.trim() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(Btn::new("адрес клиента", BtnKind::Ghost, p).compact())
                                        .on_hover_text("Подставить адрес клиента из карточки")
                                        .clicked()
                                    {
                                        form.pickup_address = addr.to_string();
                                    }
                                });
                            }
                        }
                    });
                    widgets::text_input(
                        ui,
                        p,
                        "doc_pickup_address",
                        &mut form.pickup_address,
                        "Город, улица, дом, квартира",
                    );
                    ui.label(
                        RichText::new("откуда забрать технику")
                            .font(font_regular(11.5))
                            .color(p.faint),
                    );
                });
                cols[1].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    date_field(
                        ui,
                        p,
                        "Дата забора",
                        true,
                        "doc_pickup_date",
                        &mut form.pickup_date,
                        "ДД.ММ.ГГГГ",
                    );
                    ui.label(
                        RichText::new("желаемая дата приезда экспедитора")
                            .font(font_regular(11.5))
                            .color(p.faint),
                    );
                });
                cols[2].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    widgets::form_label(ui, p, "Время забора", false);
                    widgets::text_input(
                        ui,
                        p,
                        "doc_pickup_time",
                        &mut form.pickup_time,
                        "например, 10:00–14:00",
                    );
                    ui.label(
                        RichText::new("интервал или точное время")
                            .font(font_regular(11.5))
                            .color(p.faint),
                    );
                });
            });
            ui.add_space(crate::theme::vs(10.0));
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                    widgets::form_label(ui, p, "Экспедитор", false);
                    let resp = widgets::text_input(
                        ui,
                        p,
                        "doc_courier",
                        &mut form.courier,
                        "ФИО экспедитора, который забирает технику",
                    );
                    // Подсказки из ранее использованных экспедиторов.
                    // Список остаётся видимым, пока поле в фокусе или пока зажата кнопка мыши
                    // (клик по подсказке перехватывает фокус у текстового поля).
                    let sug_id = ui.make_persistent_id("doc_courier_suggest");
                    let was_active = ui
                        .memory(|m| m.data.get_temp::<bool>(sug_id).unwrap_or(false));
                    let pointer_down = ui.input(|i| i.pointer.primary_down());
                    let focused = resp.has_focus();
                    let show_suggestions = focused || was_active;
                    // Важно: focused вычислен до захвата блокировки памяти (memory_mut).
                    ui.memory_mut(|m| m.data.insert_temp(sug_id, focused || pointer_down));
                    let query = form.courier.trim().to_lowercase();
                    let mut chosen: Option<String> = None;
                    if show_suggestions && !known_couriers.is_empty() {
                        let matches: Vec<&String> = known_couriers
                            .iter()
                            .filter(|n| {
                                let nl = n.to_lowercase();
                                nl != query && (query.is_empty() || nl.contains(&query))
                            })
                            .take(4)
                            .collect();
                        if !matches.is_empty() {
                            Frame::NONE
                                .fill(p.card)
                                .stroke(Stroke::new(1.0_f32, p.border_strong))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(crate::theme::pad(4))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for name in matches {
                                        if courier_suggestion_row(ui, p, name).clicked() {
                                            chosen = Some(name.clone());
                                        }
                                    }
                                });
                        }
                    }
                    if let Some(name) = chosen {
                        form.courier = name;
                    }
                    ui.label(
                        RichText::new(if known_couriers.is_empty() {
                            "ФИО экспедитора, который забирает технику"
                        } else {
                            "начните вводить — появятся ранее использованные экспедиторы"
                        })
                        .font(font_regular(11.5))
                        .color(p.faint),
                    );
                });
                widgets::field_text(
                    &mut cols[1],
                    p,
                    "Поручение экспедитору",
                    false,
                    "doc_pickup_note",
                    &mut form.pickup_note,
                    "Например: позвонить за 30 минут, забрать блок питания",
                );
            });
            ui.add_space(crate::theme::vs(10.0));
            ui.add(
                Label::new(
                    RichText::new(
                        "Расписка экспедитора печатается только для товара, который нужно забрать у клиента, — пока документ в статусе «Оформлена заявка». Она автоматически добавляется вторым листом к PDF квитанции о приёме (единая кнопка «Печать», «Сохранить и напечатать»). В остальных статусах печатается только квитанция о приёме.",
                    )
                    .font(font_regular(11.5))
                    .color(p.faint),
                )
                .wrap(),
            );
        }
    });
}

/// Текстовое поле таблицы с заданной шириной области ввода.
fn table_text_input(
    ui: &mut Ui,
    p: &Palette,
    id_salt: impl std::hash::Hash,
    value: &mut String,
    hint: &str,
    text_w: f32,
) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .id_salt(id_salt)
            .font(font_regular(13.5))
            .text_color(p.text)
            .background_color(p.input)
            .hint_text(RichText::new(hint).font(font_regular(13.5)).color(p.faint))
            .margin(crate::theme::pad_xy(10, 8))
            .desired_width(text_w.max(30.0)),
    )
}

fn cost_card(ui: &mut Ui, p: &Palette, form: &mut DocFormState) {
    let cost_parsed = if form.is_warranty {
        Some(0.0)
    } else {
        parse_money(&form.cost_text)
    };
    // Итог доп. услуг считается по строкам таблицы.
    let mut extra_total = 0.0_f64;
    let mut extra_invalid = false;
    for item in &form.extra_items {
        match parse_money(&item.amount_text) {
            Some(v) => extra_total += v,
            None => extra_invalid = true,
        }
    }
    let extra_total = (extra_total * 100.0).round() / 100.0;
    let prepay_parsed = parse_money(&form.prepay_text);
    let balance = match (cost_parsed, prepay_parsed) {
        (Some(c), Some(pr)) if !extra_invalid && pr <= c + extra_total + 0.001 => {
            Some(format_money((c + extra_total - pr).max(0.0)))
        }
        _ => None,
    };

    widgets::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::section_heading(ui, p, "Стоимость и оплата");
            if form.is_warranty {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::badge(ui, "По гарантии · ремонт 0 ₽", p.success, p.success_soft);
                });
            }
        });
        ui.add_space(crate::theme::vs(10.0));
        ui.columns(3, |cols| {
            cols[0].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                widgets::form_label(ui, p, "Стоимость ремонта, ₽", false);
                if form.is_warranty {
                    // Та же высота и отступы текста, что у поля ввода «Предоплата».
                    let h = widgets::input_height(ui);
                    widgets::readonly_field(
                        ui,
                        "0 ₽ — по гарантии",
                        font_regular(14.0),
                        p.accent,
                        h,
                        p.input,
                        p.border,
                        6,
                    );
                } else {
                    widgets::text_input(ui, p, "doc_cost", &mut form.cost_text, "0");
                }
                ui.label(
                    RichText::new(if form.is_warranty {
                        "ремонт по гарантии бесплатный"
                    } else {
                        "предварительная стоимость работ"
                    })
                    .font(font_regular(11.5))
                    .color(p.faint),
                );
            });
            widgets::field_text(
                &mut cols[1],
                p,
                "Предоплата, ₽",
                false,
                "doc_prepay",
                &mut form.prepay_text,
                "0",
            );
            cols[2].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                widgets::form_label(ui, p, "К оплате при выдаче", false);
                let text = balance.clone().unwrap_or_else(|| "—".to_string());
                let color = if balance.is_some() { p.accent } else { p.faint };
                // Итог рисуется ровно той же высоты и с теми же отступами, что поля ввода
                // слева, поэтому все три колонки стоят на одной линии и одного размера.
                let h = widgets::input_height(ui);
                widgets::readonly_field(
                    ui,
                    &text,
                    font_semibold(14.0),
                    color,
                    h,
                    p.accent_soft,
                    mix(p.accent_soft, p.accent, 0.35),
                    8,
                );
            });
        });

        // -------------------------------------------------------------------
        // Таблица дополнительных услуг: услуга — стоимость.
        // -------------------------------------------------------------------
        ui.add_space(crate::theme::vs(14.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new("Дополнительные услуги")
                    .font(font_semibold(13.5))
                    .color(p.text),
            );
            widgets::badge(
                ui,
                &format!("{}", form.extra_items.len()),
                p.muted,
                p.card_alt,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(Btn::new("+ Добавить услугу", BtnKind::Tint, p).small())
                    .clicked()
                {
                    form.extra_items.push(ExtraItemDraft::default());
                }
            });
        });
        ui.add_space(crate::theme::vs(6.0));

        let total_w = ui.available_width();
        let gap = 8.0_f32;
        let num_w = 26.0_f32;
        let amt_w = 132.0_f32;
        let del_w = 34.0_f32;
        let name_w = (total_w - num_w - amt_w - del_w - gap * 3.0).max(120.0);
        let name_text_w = name_w - 20.0;
        let amt_text_w = amt_w - 20.0;

        if form.extra_items.is_empty() {
            Frame::NONE
                .fill(p.card_alt)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(crate::theme::pad_xy(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Дополнительные услуги не добавлены. Нажмите «+ Добавить услугу», чтобы расписать услугу и её стоимость — строки таблицы попадут в квитанцию и акт выдачи.",
                            )
                            .font(font_regular(12.5))
                            .color(p.muted),
                        )
                        .wrap(),
                    );
                });
        } else {
            // Шапка таблицы.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let head = |ui: &mut Ui, text: &str, w: f32, right: bool| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(w, 16.0),
                        if right {
                            Layout::right_to_left(Align::Center)
                        } else {
                            Layout::left_to_right(Align::Center)
                        },
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(text)
                                        .font(font_medium(11.0))
                                        .color(p.muted),
                                )
                                .selectable(false),
                            );
                        },
                    );
                };
                head(ui, "№", num_w, false);
                head(ui, "НАИМЕНОВАНИЕ УСЛУГИ", name_w, false);
                head(ui, "СТОИМОСТЬ, ₽", amt_w, true);
                ui.allocate_exact_size(Vec2::new(del_w, 16.0), Sense::hover());
            });
            ui.add_space(crate::theme::vs(4.0));

            let mut remove: Option<usize> = None;
            for (idx, item) in form.extra_items.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let (num_rect, _) =
                        ui.allocate_exact_size(Vec2::new(num_w, 34.0), Sense::hover());
                    ui.painter().text(
                        egui::pos2(num_rect.left() + 4.0, num_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        format!("{}.", idx + 1),
                        font_medium(13.0),
                        p.muted,
                    );
                    table_text_input(
                        ui,
                        p,
                        ("doc_extra_name", idx),
                        &mut item.name,
                        "Например: чистка, настройка, доставка",
                        name_text_w,
                    );
                    table_text_input(
                        ui,
                        p,
                        ("doc_extra_amount", idx),
                        &mut item.amount_text,
                        "0",
                        amt_text_w,
                    );
                    let del = ui
                        .add(Btn::new("×", BtnKind::Danger, p).compact().min_width(del_w))
                        .on_hover_text("Удалить услугу из таблицы");
                    if del.clicked() {
                        remove = Some(idx);
                    }
                });
            }
            if let Some(i) = remove {
                form.extra_items.remove(i);
            }
            ui.add_space(crate::theme::vs(2.0));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (total_text, total_color) = if extra_invalid {
                        ("Проверьте стоимость услуг".to_string(), p.danger)
                    } else {
                        (format!("Итого доп. услуг: {}", format_money(extra_total)), p.text)
                    };
                    ui.label(
                        RichText::new(total_text)
                            .font(font_semibold(13.5))
                            .color(total_color),
                    );
                });
            });
        }

        ui.add_space(crate::theme::vs(8.0));
        let hint = if form.is_warranty {
            "Приём по гарантии: стоимость ремонта — 0 ₽, в таблице дополнительных услуг укажите оплату услуг, не входящих в гарантию (доставка, чистка, настройка и т. п.). «К оплате при выдаче» = доп. услуги − предоплата."
        } else {
            "Суммы можно вводить с пробелами и копейками: 4 500 или 4500,50. «К оплате при выдаче» = стоимость ремонта + итог доп. услуг − предоплата."
        };
        ui.add(
            Label::new(RichText::new(hint).font(font_regular(12.0)).color(p.faint)).wrap(),
        );
    });
}

/// Карточка «Выдача из ремонта»: дата выдачи и продление гарантии (для гарантийного ремонта).
fn issue_card(ui: &mut Ui, p: &Palette, form: &mut DocFormState) {
    widgets::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::section_heading(ui, p, "Выдача из ремонта");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if form.status == DocStatus::Issued {
                    widgets::badge(ui, "Изделие выдано", p.success, p.success_soft);
                } else {
                    widgets::badge(ui, "Ещё не выдано", p.muted, p.card_alt);
                }
            });
        });
        ui.add_space(crate::theme::vs(10.0));
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                date_field(
                    ui,
                    p,
                    "Дата выдачи из ремонта",
                    false,
                    "doc_issued_date",
                    &mut form.issued_text,
                    "ДД.ММ.ГГГГ",
                );
                ui.label(
                    RichText::new(
                        "Заполняется вручную или автоматически при переводе документа в статус «Выдан» (сегодняшняя дата).",
                    )
                    .font(font_regular(11.5))
                    .color(p.faint),
                );
            });
            cols[1].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = crate::theme::vs(6.0);
                widgets::form_label(ui, p, "Печать документа о выдаче", false);
                ui.add(
                    Label::new(
                        RichText::new(
                            "При статусе «Выдан» единая кнопка «Печать» в журнале документов, а также «Сохранить и напечатать» и «Экспорт PDF» в карточке формируют акт выдачи из ремонта — отдельный PDF (A4): изделие, стоимость и доп. услуги, подписи сторон, а для гарантийного ремонта — срок продления гарантии.",
                        )
                        .font(font_regular(11.5))
                        .color(p.muted),
                    )
                    .wrap(),
                );
            });
        });

        // Продление гарантии на время ремонта (только для гарантийного ремонта).
        if form.is_warranty {
            if let Some((text, issued_known)) = warranty_extension_note(form) {
                ui.add_space(crate::theme::vs(10.0));
                Frame::NONE
                    .fill(p.success_soft)
                    .stroke(Stroke::new(1.0_f32, mix(p.success_soft, p.success, 0.4)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(crate::theme::pad_xy(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            Label::new(
                                RichText::new(text)
                                    .font(font_medium(12.5))
                                    .color(p.success),
                            )
                            .wrap(),
                        );
                    });
                if !issued_known {
                    ui.add_space(crate::theme::vs(4.0));
                    ui.label(
                        RichText::new("Дата выдачи не указана — расчёт показан на сегодняшнюю дату.")
                            .font(font_regular(11.5))
                            .color(p.faint),
                    );
                }
            }
        }
    });
}

/// Текст о продлении гарантии на время ремонта для карточки «Выдача из ремонта».
/// Возвращает (текст, указана ли дата выдачи).
fn warranty_extension_note(form: &DocFormState) -> Option<(String, bool)> {
    let accepted = parse_ru_date(&form.accepted_at)?;
    let today = Local::now().date_naive();
    let issued = parse_ru_date(&form.issued_text);
    let issued_known = issued.is_some();
    let end_date = match issued {
        Some(d) if d >= accepted => d,
        Some(_) => accepted,
        None => today.max(accepted),
    };
    // Первоначальная дата окончания гарантии: вручную или продажа + срок.
    let original_end = if form.warranty_end_manual {
        parse_ru_date(&form.warranty_end_text)
    } else {
        let sale = parse_ru_date(&form.sale_date)?;
        let months: i64 = form.warranty_months_text.trim().parse().ok()?;
        if !(1..=MAX_WARRANTY_MONTHS).contains(&months) {
            return None;
        }
        sale.checked_add_months(chrono::Months::new(months as u32))
    };
    let orig_iso = original_end.map(|d| d.format("%Y-%m-%d").to_string());
    // warranty_extension ожидает дату приёма в ISO (ГГГГ-ММ-ДД), а в форме она в ДД.ММ.ГГГГ.
    let accepted_iso = accepted.format("%Y-%m-%d").to_string();
    let ext = warranty_extension(orig_iso.as_deref(), &accepted_iso, end_date)?;
    let period = if end_date == accepted {
        format!("{}", format_date_short(accepted))
    } else {
        format!(
            "с {} по {}",
            format_date_short(accepted),
            format_date_short(end_date)
        )
    };
    let text = if issued_known {
        match (ext.original_end, ext.extended_end) {
            (Some(orig), Some(new_end)) => format!(
                "Гарантия продлевается на время ремонта: изделие в ремонте {} дн. ({period}). Срок гарантии продлён на {} дн. — до {} (ранее {}).",
                ext.repair_days,
                ext.repair_days,
                format_date_short(new_end),
                format_date_short(orig)
            ),
            _ => format!(
                "Гарантия продлевается на время ремонта: изделие в ремонте {} дн. ({period}) — срок гарантии увеличен на {} дн.",
                ext.repair_days, ext.repair_days
            ),
        }
    } else {
        match (ext.original_end, ext.extended_end) {
            (Some(orig), Some(new_end)) => format!(
                "Если изделие выдать сегодня ({}), ремонт составит {} дн. ({period}). Гарантия будет продлена на {} дн. — до {} (ранее {}).",
                format_date_short(end_date),
                ext.repair_days,
                ext.repair_days,
                format_date_short(new_end),
                format_date_short(orig)
            ),
            _ => format!(
                "Если изделие выдать сегодня ({}), ремонт составит {} дн. ({period}). Гарантия будет продлена на {} дн.",
                format_date_short(end_date),
                ext.repair_days,
                ext.repair_days
            ),
        }
    };
    Some((text, issued_known))
}

fn attachments_card(
    ui: &mut Ui,
    p: &Palette,
    has_doc: bool,
    attachments: &[Attachment],
    action: &mut Option<FormAction>,
) {
    widgets::card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::section_heading(ui, p, "Вложения");
            ui.add_space(crate::theme::vs(2.0));
            widgets::badge(
                ui,
                &format!("Файлов: {}", attachments.len()),
                p.muted,
                p.card_alt,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let docs_btn = ui.add_enabled(
                    has_doc,
                    Btn::new("Добавить документ", BtnKind::Secondary, p).small(),
                );
                if docs_btn.clicked() {
                    *action = Some(FormAction::AttachDocs);
                }
                if !has_doc {
                    docs_btn.on_disabled_hover_text("Сохраните документ, чтобы прикреплять файлы");
                }
                let photo_btn = ui.add_enabled(
                    has_doc,
                    Btn::new("Добавить фото", BtnKind::Tint, p).small(),
                );
                if photo_btn.clicked() {
                    *action = Some(FormAction::AttachPhotos);
                }
                if !has_doc {
                    photo_btn.on_disabled_hover_text("Сохраните документ, чтобы прикреплять файлы");
                }
            });
        });
        ui.add_space(crate::theme::vs(4.0));

        if !has_doc {
            ui.add(
                Label::new(
                    RichText::new(
                        "Сохраните документ — после этого к нему можно будет прикрепить фотографии изделия и дефектов, товарный чек, гарантийный талон и другие документы. Файлы хранятся локально вместе с базой данных.",
                    )
                    .font(font_regular(12.5))
                    .color(p.muted),
                )
                .wrap(),
            );
        } else if attachments.is_empty() {
            ui.add(
                Label::new(
                    RichText::new(
                        "Файлы не прикреплены. Добавьте фотографии изделия и дефектов, товарный чек, гарантийный талон или другие документы — они сохранятся вместе с документом.",
                    )
                    .font(font_regular(12.5))
                    .color(p.muted),
                )
                .wrap(),
            );
        } else {
            ui.add_space(crate::theme::vs(4.0));
            for (idx, att) in attachments.iter().enumerate() {
                Frame::NONE
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(crate::theme::pad_xy(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (fg, bg) = match att.kind {
                                AttachmentKind::Photo => (p.accent, p.accent_soft),
                                AttachmentKind::Document => (p.muted, p.card),
                            };
                            widgets::badge(ui, att.kind.label(), fg, bg);
                            let buttons_w = 172.0;
                            let text_w = (ui.available_width() - buttons_w - 8.0).max(120.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(text_w, 10.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_width(text_w);
                                    ui.add(
                                        Label::new(
                                            RichText::new(&att.original_name)
                                                .font(font_medium(13.0))
                                                .color(p.text),
                                        )
                                        .truncate(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} · {} · добавлен {}",
                                            att.kind.label(),
                                            format_file_size(att.size),
                                            att.added_at
                                        ))
                                        .font(font_regular(11.5))
                                        .color(p.muted),
                                    );
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if ui
                                    .add(Btn::new("Удалить", BtnKind::Danger, p).compact())
                                    .clicked()
                                {
                                    *action = Some(FormAction::DeleteAttachment(idx));
                                }
                                if ui
                                    .add(Btn::new("Открыть", BtnKind::Tint, p).compact())
                                    .clicked()
                                {
                                    *action = Some(FormAction::OpenAttachment(idx));
                                }
                            });
                        });
                    });
                ui.add_space(crate::theme::vs(6.0));
            }
            ui.add_space(crate::theme::vs(2.0));
            ui.label(
                RichText::new(
                    "Файлы копируются в папку вложений рядом с базой данных. Кнопка «Открыть» запускает файл программой по умолчанию.",
                )
                .font(font_regular(11.5))
                .color(p.faint),
            );
        }
    });
}
