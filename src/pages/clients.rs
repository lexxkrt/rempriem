use eframe::egui::{
    self, Align, CornerRadius, Frame, Label, Layout, RichText, ScrollArea, Stroke, Ui, Vec2,
};

use crate::app::{App, ClientFormState, ConfirmState, ToastKind};
use crate::models::{iso_to_dots, normalize_phone, validate_phone, Client, DocumentWithClient};
use crate::pages::{error_banner, page_header};
use crate::theme::{font_medium, font_regular, font_semibold, Palette};
use crate::widgets::{self, Btn, BtnKind};

enum ClientAction {
    Select(i64),
    NewClient,
    Save,
    Delete,
    Reset,
    OpenDoc(i64),
}

fn is_form_dirty(form: &ClientFormState, clients: &[Client]) -> bool {
    match form
        .id
        .and_then(|id| clients.iter().find(|c| c.id == id))
    {
        Some(c) => {
            let phone_changed = match (normalize_phone(&form.phone), normalize_phone(&c.phone)) {
                (Some(a), Some(b)) => a != b,
                _ => form.phone.trim() != c.phone.trim(),
            };
            form.full_name.trim() != c.full_name.trim()
                || phone_changed
                || form.address.trim() != c.address.trim()
        }
        None => {
            !form.full_name.trim().is_empty()
                || !form.phone.trim().is_empty()
                || !form.address.trim().is_empty()
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.palette;
    let mut form = app.client_form.clone();
    let mut action: Option<ClientAction> = None;

    // Если выбранный клиент исчез из базы — переключаемся на нового.
    if let Some(id) = form.id {
        if !app.clients.iter().any(|c| c.id == id) {
            form = ClientFormState::default();
        }
    }

    page_header(
        ui,
        &p,
        "Клиенты",
        "Картотека заказчиков: контакты и история обращений",
        |ui| {
            if ui
                .add(Btn::new("+ Новый клиент", BtnKind::Primary, &p))
                .clicked()
            {
                action = Some(ClientAction::NewClient);
            }
        },
    );

    ui.add_space(crate::theme::vs(16.0));

    let avail_h = ui.available_height();
    let inner_h = (avail_h - 34.0).max(320.0);
    let dirty = is_form_dirty(&form, &app.clients);

    let total_w = ui.available_width();
    let left_w = (total_w * 0.38).clamp(320.0, 430.0);
    let gap = crate::theme::dp(16.0, 12.0);
    let right_w = (total_w - left_w - gap).max(320.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // -------------------------------------------------------------------
        // Левая колонка: поиск и список клиентов
        // -------------------------------------------------------------------
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, avail_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(left_w);
                Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(crate::theme::pad(16))
                    .show(ui, |ui| {
                        ui.set_min_height(inner_h);
                        ui.set_width(ui.available_width());

                        widgets::search_input(
                            ui,
                            &p,
                            "clients_search",
                            &mut app.client_search,
                            "Поиск по ФИО, телефону или адресу…",
                            ui.available_width(),
                        );
                        ui.add_space(crate::theme::vs(10.0));

                        let query = app.client_search.trim().to_lowercase();
                        let filtered: Vec<&Client> = app
                            .clients
                            .iter()
                            .filter(|c| {
                                query.is_empty()
                                    || c.full_name.to_lowercase().contains(&query)
                                    || c.phone.to_lowercase().contains(&query)
                                    || c.address.to_lowercase().contains(&query)
                            })
                            .collect();

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("СПИСОК КЛИЕНТОВ")
                                    .font(font_medium(10.5))
                                    .color(p.faint),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if query.is_empty() {
                                    widgets::count_badge(ui, &p, app.clients.len());
                                } else {
                                    widgets::badge(
                                        ui,
                                        &format!("Найдено: {}", filtered.len()),
                                        p.muted,
                                        p.card_alt,
                                    );
                                }
                            });
                        });
                        ui.add_space(crate::theme::vs(6.0));

                        // Оставляем справа место под всплывающую полосу прокрутки.
                        let row_w = (ui.available_width() - 12.0).max(120.0);
                        let list_h = (ui.available_height() - 4.0).max(120.0);
                        if app.clients.is_empty() {
                            empty_list_state(
                                ui,
                                &p,
                                "В базе пока нет клиентов",
                                "Добавьте первого клиента, чтобы оформлять документы приёма.",
                                Some("+ Добавить клиента"),
                                &mut action,
                            );
                        } else if filtered.is_empty() {
                            empty_list_state(
                                ui,
                                &p,
                                "Клиенты не найдены",
                                "Попробуйте изменить поисковый запрос или очистите его.",
                                None,
                                &mut action,
                            );
                        } else {
                            ScrollArea::vertical()
                                .id_salt("clients_list_scroll")
                                .max_height(list_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = crate::theme::dp(4.0, 3.0);
                                    ui.set_width(row_w);
                                    for c in filtered {
                                        let count = app.docs_count_for_client(c.id);
                                        let selected = form.id == Some(c.id);
                                        let resp =
                                            widgets::client_row(ui, &p, c, count, selected, row_w);
                                        if resp.clicked() && !selected {
                                            action = Some(ClientAction::Select(c.id));
                                        }
                                    }
                                });
                        }
                    });
            },
        );

        // -------------------------------------------------------------------
        // Правая колонка: карточка клиента
        // -------------------------------------------------------------------
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, avail_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(right_w);
                Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(crate::theme::pad(16))
                    .show(ui, |ui| {
                        ui.set_min_height(inner_h);
                        ui.set_width(ui.available_width());

                        let existing: Option<Client> = form
                            .id
                            .and_then(|id| app.clients.iter().find(|c| c.id == id))
                            .cloned();
                        let docs_count = form
                            .id
                            .map(|id| app.docs_count_for_client(id))
                            .unwrap_or(0);
                        let client_docs: Vec<DocumentWithClient> = form
                            .id
                            .map(|id| {
                                app.docs
                                    .iter()
                                    .filter(|d| d.doc.client_id == id)
                                    .cloned()
                                    .collect()
                            })
                            .unwrap_or_default();

                        ScrollArea::vertical()
                            .id_salt("client_editor_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // Отступ справа под всплывающую полосу прокрутки.
                                ui.set_width((ui.available_width() - 14.0).max(160.0));
                                ui.add_space(crate::theme::vs(2.0));

                                // Заголовок карточки.
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        let title = if existing.is_some() {
                                            "Карточка клиента"
                                        } else {
                                            "Новый клиент"
                                        };
                                        ui.label(
                                            RichText::new(title)
                                                .font(font_semibold(19.0))
                                                .color(p.text),
                                        );
                                        let subtitle = if existing.is_some() {
                                            "Изменения сохраняются в локальной базе SQLite".to_string()
                                        } else {
                                            "Заполните контактные данные — они попадут в квитанцию"
                                                .to_string()
                                        };
                                        ui.label(
                                            RichText::new(subtitle)
                                                .font(font_regular(12.5))
                                                .color(p.muted),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if existing.is_some() {
                                            widgets::badge(
                                                ui,
                                                &format!("Документов: {docs_count}"),
                                                p.accent,
                                                p.accent_soft,
                                            );
                                        }
                                        if dirty {
                                            widgets::badge(
                                                ui,
                                                "Есть несохранённые изменения",
                                                p.warning,
                                                p.warning_soft,
                                            );
                                        }
                                    });
                                });

                                ui.add_space(crate::theme::vs(14.0));

                                if let Some(err) = form.error.clone() {
                                    error_banner(ui, &p, &err);
                                    ui.add_space(crate::theme::vs(12.0));
                                }

                                // Поля формы.
                                ui.columns(2, |cols| {
                                    cols[0].set_width(cols[0].available_width());
                                    cols[1].set_width(cols[1].available_width());
                                    widgets::field_text(
                                        &mut cols[0],
                                        &p,
                                        "ФИО",
                                        true,
                                        "client_full_name",
                                        &mut form.full_name,
                                        "Например: Иванов Иван Иванович",
                                    );
                                    widgets::field_phone(
                                        &mut cols[1],
                                        &p,
                                        "Телефон",
                                        true,
                                        "client_phone",
                                        &mut form.phone,
                                        "+7 (900) 123-45-67",
                                    );
                                });
                                ui.add_space(crate::theme::vs(12.0));
                                widgets::field_area(
                                    ui,
                                    &p,
                                    "Адрес",
                                    false,
                                    "client_address",
                                    &mut form.address,
                                    "Город, улица, дом, квартира",
                                    2,
                                );
                                ui.add_space(crate::theme::vs(6.0));
                                ui.label(
                                    RichText::new(
                                        "ФИО, телефон и адрес подставляются в квитанцию как поля заказчика. Телефон обязателен для связи.",
                                    )
                                    .font(font_regular(12.0))
                                    .color(p.faint),
                                );

                                // История документов клиента.
                                if existing.is_some() && !client_docs.is_empty() {
                                    ui.add_space(crate::theme::vs(18.0));
                                    widgets::hsep(ui, &p);
                                    ui.add_space(crate::theme::vs(14.0));
                                    ui.horizontal(|ui| {
                                        widgets::section_heading(ui, &p, "Документы клиента");
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                widgets::count_badge(ui, &p, client_docs.len());
                                            },
                                        );
                                    });
                                    ui.add_space(crate::theme::vs(8.0));
                                    for dc in client_docs.iter().take(4) {
                                        client_doc_row(ui, &p, dc, dirty, &mut action);
                                        ui.add_space(crate::theme::vs(6.0));
                                    }
                                    if client_docs.len() > 4 {
                                        ui.label(
                                            RichText::new(format!(
                                                "И ещё {} — полный список доступен в разделе «Документы».",
                                                client_docs.len() - 4
                                            ))
                                            .font(font_regular(12.0))
                                            .color(p.faint),
                                        );
                                    }
                                }

                                // Кнопки действий.
                                ui.add_space(crate::theme::vs(20.0));
                                widgets::hsep(ui, &p);
                                ui.add_space(crate::theme::vs(14.0));
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if existing.is_some() {
                                        let can_delete = docs_count == 0;
                                        let resp = ui.add_enabled(
                                            can_delete,
                                            Btn::new("Удалить", BtnKind::Danger, &p),
                                        );
                                        if resp.clicked() {
                                            action = Some(ClientAction::Delete);
                                        }
                                        if !can_delete {
                                            resp.on_disabled_hover_text(
                                                "Нельзя удалить клиента, за которым закреплены документы приёма. Сначала удалите или переназначьте их.",
                                            );
                                        } else {
                                            resp.on_hover_text("Удалить клиента из базы");
                                        }
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let save_label = if existing.is_some() {
                                            "Сохранить изменения"
                                        } else {
                                            "Добавить клиента"
                                        };
                                        let save_enabled = dirty || form.id.is_none();
                                        if ui
                                            .add_enabled(
                                                save_enabled,
                                                Btn::new(save_label, BtnKind::Primary, &p)
                                                    .min_width(130.0),
                                            )
                                            .clicked()
                                        {
                                            action = Some(ClientAction::Save);
                                        }
                                        if dirty
                                            && ui
                                                .add(Btn::new("Сбросить", BtnKind::Secondary, &p))
                                                .clicked()
                                        {
                                            action = Some(ClientAction::Reset);
                                        }
                                    });
                                });
                                ui.add_space(crate::theme::vs(6.0));
                            });
                    });
            },
        );
    });

    // Применяем выбранное действие.
    match action {
        None => {}
        Some(ClientAction::NewClient) => {
            if dirty {
                app.confirm = Some(ConfirmState::discard_client(None, "Начать нового клиента?"));
            } else {
                form = ClientFormState::default();
            }
        }
        Some(ClientAction::Select(id)) => {
            if form.id == Some(id) {
                // уже выбран
            } else if dirty {
                app.confirm = Some(ConfirmState::discard_client(
                    Some(id),
                    "Перейти к другому клиенту?",
                ));
            } else if let Some(c) = app.clients.iter().find(|c| c.id == id) {
                form = ClientFormState::from_client(c);
            }
        }
        Some(ClientAction::Reset) => {
            form = match form
                .id
                .and_then(|id| app.clients.iter().find(|c| c.id == id))
            {
                Some(c) => ClientFormState::from_client(c),
                None => ClientFormState::default(),
            };
        }
        Some(ClientAction::Save) => {
            let input = form.to_input();
            if input.full_name.is_empty() {
                form.error = Some("Укажите ФИО клиента.".to_string());
                app.push_toast(ToastKind::Error, "Укажите ФИО клиента.");
            } else if input.full_name.chars().count() < 2 {
                form.error = Some("ФИО слишком короткое — укажите фамилию и имя полностью.".to_string());
                app.push_toast(ToastKind::Error, "ФИО слишком короткое.");
            } else if input.phone.is_empty() {
                form.error = Some(
                    "Укажите телефон клиента — он нужен для связи и печатается в квитанции."
                        .to_string(),
                );
                app.push_toast(ToastKind::Error, "Укажите телефон клиента.");
            } else if let Err(phone_err) = validate_phone(&form.phone) {
                form.error = Some(phone_err.clone());
                app.push_toast(ToastKind::Error, phone_err);
            } else {
                // Телефон сохраняется в нормализованном виде +7 (XXX) XXX-XX-XX.
                let input = crate::models::ClientInput {
                    phone: normalize_phone(&input.phone).unwrap_or(input.phone),
                    ..input
                };
                let result: Result<i64, String> = match form.id {
                    Some(id) => app.db.update_client(id, &input).map(|_| id),
                    None => app.db.insert_client(&input),
                };
                match result {
                    Ok(id) => {
                        app.reload_all();
                        if let Some(c) = app.clients.iter().find(|c| c.id == id) {
                            form = ClientFormState::from_client(c);
                            app.push_toast(
                                ToastKind::Success,
                                format!("Данные клиента «{}» сохранены", c.full_name),
                            );
                        } else {
                            form = ClientFormState::default();
                        }
                    }
                    Err(err) => {
                        form.error = Some(err.clone());
                        app.push_toast(ToastKind::Error, err);
                    }
                }
            }
        }
        Some(ClientAction::Delete) => {
            if let Some(c) = existing_snapshot(app, form.id) {
                app.confirm = Some(ConfirmState::delete_client(c.id, &c.full_name));
            }
        }
        Some(ClientAction::OpenDoc(id)) => {
            if dirty {
                app.push_toast(
                    ToastKind::Info,
                    "Сохраните или сбросьте изменения карточки клиента, чтобы открыть документ.",
                );
            } else {
                app.client_form = form.clone();
                app.open_document(id);
                return;
            }
        }
    }

    app.client_form = form;
}

fn existing_snapshot(app: &App, id: Option<i64>) -> Option<Client> {
    id.and_then(|id| app.clients.iter().find(|c| c.id == id))
        .cloned()
}

fn empty_list_state(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    button: Option<&str>,
    action: &mut Option<ClientAction>,
) {
    ui.add_space(crate::theme::vs(36.0));
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(72.0, 72.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.circle_filled(rect.center(), 34.0, p.accent_soft);
        painter.circle_stroke(
            egui::pos2(rect.center().x, rect.center().y - 7.0),
            8.0,
            Stroke::new(2.0_f32, p.accent),
        );
        let pts = vec![
            egui::pos2(rect.center().x - 14.0, rect.center().y + 15.0),
            egui::pos2(rect.center().x - 10.0, rect.center().y + 6.0),
            egui::pos2(rect.center().x - 4.0, rect.center().y + 3.0),
            egui::pos2(rect.center().x + 4.0, rect.center().y + 3.0),
            egui::pos2(rect.center().x + 10.0, rect.center().y + 6.0),
            egui::pos2(rect.center().x + 14.0, rect.center().y + 15.0),
        ];
        painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, p.accent)));
        ui.add_space(crate::theme::vs(12.0));
        ui.label(
            RichText::new(title)
                .font(font_semibold(15.0))
                .color(p.text),
        );
        ui.add_space(crate::theme::vs(3.0));
        ui.add(
            Label::new(
                RichText::new(subtitle)
                    .font(font_regular(12.5))
                    .color(p.muted),
            )
            .wrap(),
        );
        if let Some(label) = button {
            ui.add_space(crate::theme::vs(12.0));
            if ui.add(Btn::new(label, BtnKind::Tint, p).small()).clicked() {
                *action = Some(ClientAction::NewClient);
            }
        }
    });
}

fn client_doc_row(
    ui: &mut Ui,
    p: &Palette,
    dc: &DocumentWithClient,
    dirty: bool,
    action: &mut Option<ClientAction>,
) {
    Frame::NONE
        .fill(p.card_alt)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(crate::theme::pad_xy(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new(format!(
                            "№ {} · {}",
                            dc.doc.number,
                            iso_to_dots(&dc.doc.accepted_at)
                        ))
                        .font(font_semibold(12.5))
                        .color(p.text),
                    );
                    ui.add(
                        Label::new(
                            RichText::new(&dc.doc.item_name)
                                .font(font_regular(12.0))
                                .color(p.muted),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let resp = ui.add_enabled(
                        !dirty,
                        Btn::new("Открыть", BtnKind::Secondary, p).compact(),
                    );
                    if resp.clicked() {
                        *action = Some(ClientAction::OpenDoc(dc.doc.id));
                    }
                    if dirty {
                        resp.on_disabled_hover_text(
                            "Сохраните изменения карточки, чтобы открыть документ",
                        );
                    }
                    widgets::status_badge(ui, p, dc.doc.status);
                });
            });
        });
}
