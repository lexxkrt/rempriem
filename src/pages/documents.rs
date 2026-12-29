use chrono::Local;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Label, Layout,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder, TableRow};

use crate::app::App;
use crate::models::{
    format_money, iso_to_dots, ready_not_informed, DocStatus, DocumentWithClient, WarrantyAlert,
    WARRANTY_REPAIR_MAX_DAYS,
};
use crate::pages::page_header;
use crate::theme::{font_medium, font_regular, font_semibold, mix, Palette};
use crate::widgets::{self, Btn, BtnKind};

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.palette;
    let today = Local::now().date_naive();

    let total = app.docs.len();
    let in_work = app
        .docs
        .iter()
        .filter(|d| {
            matches!(
                d.doc.status,
                DocStatus::PickupRequested | DocStatus::Accepted | DocStatus::Repair
            )
        })
        .count();
    let ready = app.docs.iter().filter(|d| d.doc.status == DocStatus::Ready).count();
    let issued = app.docs.iter().filter(|d| d.doc.status == DocStatus::Issued).count();

    // Гарантийные документы, у которых подходит к концу или превышен срок ремонта.
    let mut alerts: Vec<(&DocumentWithClient, WarrantyAlert)> = app
        .docs
        .iter()
        .filter_map(|dc| {
            dc.doc
                .warranty_alert(today, app.warranty_warning_days)
                .map(|a| (dc, a))
        })
        .collect();
    alerts.sort_by_key(|(_, a)| {
        (
            !a.overdue,
            if a.overdue { -a.days } else { a.days },
        )
    });
    let any_overdue = alerts.iter().any(|(_, a)| a.overdue);

    // Ремонты со статусом «Готов к выдаче», по которым клиент ещё не проинформирован
    // (не установлен признак или не указана дата информирования).
    let mut ready_uninformed: Vec<&DocumentWithClient> = app
        .docs
        .iter()
        .filter(|dc| ready_not_informed(&dc.doc))
        .collect();
    ready_uninformed.sort_by_key(|dc| dc.doc.id);

    let subtitle = if total == 0 {
        "Журнал квитанций и статусов ремонта".to_string()
    } else {
        format!("Всего: {total} · в работе: {in_work} · готовы к выдаче: {ready} · выдано: {issued}")
    };

    // Подпись состояния панели уведомлений: если состав/сроки уведомлений меняются
    // (в т. ч. отмечено информирование клиента), закрытая панель показывается снова.
    let mut sig_parts: Vec<String> = ready_uninformed
        .iter()
        .map(|dc| {
            format!(
                "ready:{}:{}:{}",
                dc.doc.id,
                dc.doc.status.as_str(),
                dc.doc.client_informed as i64
            )
        })
        .collect();
    sig_parts.extend(alerts.iter().map(|(dc, a)| {
        format!(
            "{}:{}:{}:{}",
            dc.doc.id,
            dc.doc.status.as_str(),
            if a.overdue { "over" } else { "soon" },
            a.elapsed
        )
    }));
    let alerts_sig: String = sig_parts.join("|");
    let notifications_count = ready_uninformed.len() + alerts.len();
    let alerts_dismissed = !alerts_sig.is_empty()
        && app.alerts_dismissed_sig.as_deref() == Some(alerts_sig.as_str());
    let show_alerts_panel = notifications_count > 0 && !alerts_dismissed;

    let mut action_new = false;
    let mut action_demo = false;
    let mut action_open: Option<i64> = None;
    let mut action_print: Option<i64> = None;
    let mut action_filter: Option<Option<DocStatus>> = None;
    let mut action_reset_filters = false;
    let mut action_dismiss_alerts = false;
    let mut action_show_alerts = false;

    page_header(ui, &p, "Документы приёма", &subtitle, |ui| {
        if ui.add(Btn::new("+ Новый документ", BtnKind::Primary, &p)).clicked() {
            action_new = true;
        }
        if notifications_count > 0 && alerts_dismissed {
            let label = format!("Уведомления: {notifications_count}");
            let kind = if any_overdue {
                BtnKind::Danger
            } else {
                BtnKind::Tint
            };
            if ui
                .add(Btn::new(&label, kind, &p))
                .on_hover_text("Показать скрытую панель уведомлений")
                .clicked()
            {
                action_show_alerts = true;
            }
        }
    });

    ui.add_space(crate::theme::vs(14.0));

    // -----------------------------------------------------------------------
    // Панель уведомлений (закрываемая): ремонты «Готов к выдаче» без
    // информирования клиента и контроль сроков гарантийного ремонта
    // -----------------------------------------------------------------------
    if show_alerts_panel {
        let any_warranty = !alerts.is_empty();
        let any_soon = alerts.iter().any(|(_, a)| !a.overdue);
        let (fill, border, accent) = if any_overdue {
            (p.danger_soft, mix(p.danger_soft, p.danger, 0.45), p.danger)
        } else if any_warranty || any_soon {
            (p.warning_soft, mix(p.warning_soft, p.warning, 0.45), p.warning)
        } else {
            (p.accent_soft, mix(p.accent_soft, p.accent, 0.45), p.accent)
        };
        Frame::NONE
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(crate::theme::pad(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let icon_size = crate::theme::dp(22.0, 18.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(icon_size), Sense::hover());
                    ui.painter().circle_filled(rect.center(), icon_size * 0.5, accent);
                    ui.painter().text(
                        rect.center() - Vec2::new(0.0, 0.75),
                        Align2::CENTER_CENTER,
                        "!",
                        crate::theme::font_bold(14.0),
                        Color32::WHITE,
                    );
                    ui.label(
                        RichText::new("Уведомления")
                            .font(font_semibold(13.5))
                            .color(accent),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if panel_close_button(ui, &p, accent)
                            .on_hover_text("Скрыть уведомления до изменения ситуации")
                            .clicked()
                        {
                            action_dismiss_alerts = true;
                        }
                        ui.add_space(crate::theme::vs(4.0));
                        if any_warranty {
                            ui.label(
                                RichText::new(format!(
                                    "Максимальный срок — {} дн., предупреждение с {}-го дня ремонта",
                                    WARRANTY_REPAIR_MAX_DAYS, app.warranty_warning_days
                                ))
                                .font(font_regular(11.5))
                                .color(p.muted),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "Клиент не проинформирован о готовности изделия к выдаче",
                                )
                                .font(font_regular(11.5))
                                .color(p.muted),
                            );
                        }
                    });
                });
                ui.add_space(crate::theme::vs(6.0));

                // 1. Ремонты со статусом «Готов к выдаче», клиент ещё не проинформирован.
                for dc in &ready_uninformed {
                    let bbg = mix(fill, p.success, 0.18);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        widgets::badge(ui, "Готов к выдаче", p.success, bbg);
                        let right_w = 250.0;
                        let text_w = (ui.available_width() - right_w).max(140.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(text_w, 10.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_width(text_w);
                                ui.add(
                                    Label::new(
                                        RichText::new(format!(
                                            "№ {} · {} — клиент не проинформирован о готовности",
                                            dc.doc.number, dc.client.full_name
                                        ))
                                        .font(font_medium(12.5))
                                        .color(p.text),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui
                                .add(Btn::new("Открыть", BtnKind::Tint, &p).compact())
                                .clicked()
                            {
                                action_open = Some(dc.doc.id);
                            }
                            ui.label(
                                RichText::new("информирование не отмечено")
                                    .font(font_regular(11.5))
                                    .color(p.muted),
                            );
                        });
                    });
                    ui.add_space(crate::theme::vs(2.0));
                }

                // 2. Контроль срока гарантийного ремонта.
                for (dc, alert) in &alerts {
                    let (badge_text, bfg, bbg) = if alert.overdue {
                        ("Просрочен", p.danger, mix(fill, p.danger, 0.20))
                    } else {
                        ("Скоро срок", p.warning, mix(fill, p.warning, 0.20))
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        widgets::badge(ui, badge_text, bfg, bbg);
                        let right_w = 214.0;
                        let text_w = (ui.available_width() - right_w).max(140.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(text_w, 10.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_width(text_w);
                                ui.add(
                                    Label::new(
                                        RichText::new(format!(
                                            "№ {} · {} — {}",
                                            dc.doc.number,
                                            dc.client.full_name,
                                            alert.short_text()
                                        ))
                                        .font(font_medium(12.5))
                                        .color(p.text),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui
                                .add(Btn::new("Открыть", BtnKind::Tint, &p).compact())
                                .clicked()
                            {
                                action_open = Some(dc.doc.id);
                            }
                            ui.label(
                                RichText::new(format!(
                                    "прошло {} из {} дн.",
                                    alert.elapsed, WARRANTY_REPAIR_MAX_DAYS
                                ))
                                .font(font_regular(11.5))
                                .color(p.muted),
                            );
                        });
                    });
                    ui.add_space(crate::theme::vs(2.0));
                }
            });
        ui.add_space(crate::theme::vs(12.0));
    }

    // -----------------------------------------------------------------------
    // Поиск и фильтры
    // -----------------------------------------------------------------------
    ui.horizontal(|ui| {
        widgets::search_input(
            ui,
            &p,
            "documents_search",
            &mut app.doc_search,
            "Поиск по номеру, клиенту, изделию, серийному номеру…",
            380.0,
        );
        if !app.doc_search.is_empty() {
            if ui.add(Btn::new("Очистить", BtnKind::Ghost, &p).small()).clicked() {
                app.doc_search.clear();
            }
        }
    });

    ui.add_space(crate::theme::vs(8.0));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(
            crate::theme::dp(8.0, 6.0),
            crate::theme::dp(6.0, 5.0),
        );
        if widgets::chip(ui, &p, "Все", total, app.doc_status_filter.is_none()).clicked() {
            action_filter = Some(None);
        }
        for status in DocStatus::ALL {
            let count = app.docs.iter().filter(|d| d.doc.status == status).count();
            if widgets::chip(ui, &p, status.label(), count, app.doc_status_filter == Some(status)).clicked() {
                action_filter = Some(Some(status));
            }
        }
    });

    ui.add_space(crate::theme::vs(12.0));

    // -----------------------------------------------------------------------
    // Содержимое: таблица или пустые состояния
    // -----------------------------------------------------------------------
    if app.docs.is_empty() {
        let height = (ui.available_height() - 4.0).max(300.0);
        Frame::NONE
            .fill(p.card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(crate::theme::pad(20))
            .show(ui, |ui| {
                ui.set_min_height(height - 42.0);
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(crate::theme::vs(52.0));
                    empty_documents_art(ui, &p);
                    ui.add_space(crate::theme::vs(16.0));
                    ui.label(
                        RichText::new("Пока нет документов приёма")
                            .font(font_semibold(19.0))
                            .color(p.text),
                    );
                    ui.add_space(crate::theme::vs(4.0));
                    ui.label(
                        RichText::new("Создайте первый документ — выберите клиента, опишите изделие и распечатайте квитанцию.")
                            .font(font_regular(13.5))
                            .color(p.muted),
                    );
                    ui.add_space(crate::theme::vs(18.0));
                    ui.horizontal(|ui| {
                        let buttons_w = 370.0;
                        ui.add_space(((ui.available_width() - buttons_w) * 0.5).max(0.0));
                        if ui.add(Btn::new("+ Создать документ", BtnKind::Primary, &p)).clicked() {
                            action_new = true;
                        }
                        if ui.add(Btn::new("Загрузить демо-данные", BtnKind::Secondary, &p)).clicked() {
                            action_demo = true;
                        }
                    });
                });
            });
    } else {
        let query = app.doc_search.trim().to_lowercase();
        let filtered: Vec<&DocumentWithClient> = app
            .docs
            .iter()
            .filter(|dc| {
                let status_ok = match app.doc_status_filter {
                    None => true,
                    Some(s) => dc.doc.status == s,
                };
                if !status_ok {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let haystack = format!(
                    "{} {} {} {} {} {} {} {} {} {}",
                    dc.doc.number,
                    dc.client.full_name,
                    dc.client.phone,
                    dc.client.address,
                    dc.doc.item_name,
                    dc.doc.serial_number,
                    dc.doc.defect,
                    dc.doc.notes,
                    dc.doc.pickup_address,
                    dc.doc.courier
                )
                .to_lowercase();
                haystack.contains(&query)
            })
            .collect();

        if filtered.is_empty() {
            Frame::NONE
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(crate::theme::pad(20))
                .show(ui, |ui| {
                    ui.set_min_height(230.0);
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.add_space(crate::theme::vs(44.0));
                        ui.label(
                            RichText::new("Ничего не найдено")
                                .font(font_semibold(17.0))
                                .color(p.text),
                        );
                        ui.add_space(crate::theme::vs(4.0));
                        ui.label(
                            RichText::new("Попробуйте изменить поисковый запрос или сбросить фильтр по статусу.")
                                .font(font_regular(13.0))
                                .color(p.muted),
                        );
                        ui.add_space(crate::theme::vs(14.0));
                        if ui.add(Btn::new("Сбросить поиск и фильтры", BtnKind::Secondary, &p)).clicked() {
                            action_reset_filters = true;
                        }
                    });
                });
        } else {
            Frame::NONE
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(crate::theme::pad_lrtb(16, 16, 8, 8))
                .show(ui, |ui| {
                    // Высота области прокрутки строк = оставшаяся высота внутри рамки
                    // минус шапка таблицы (40) и небольшой зазор. Шапка рисуется отдельно
                    // над областью прокрутки, поэтому раньше таблица выходила за край окна
                    // и нижняя строка не была видна.
                    let header_h = crate::theme::dp(40.0, 32.0);
                    let table_height = (ui.available_height() - header_h - crate::theme::dp(6.0, 4.0)).max(120.0);
                    // Ширины колонок подстраиваются под ширину окна: на узком окне
                    // таблица целиком помещается по горизонтали, колонки не обрезаются.
                    let table_w = ui.available_width().max(200.0);
                    let (col_num, col_date, col_client, col_status, col_pay, col_actions) =
                        if table_w < 780.0 {
                            (84.0, 72.0, 100.0, 128.0, 74.0, 140.0)
                        } else if table_w < 1000.0 {
                            (90.0, 78.0, 120.0, 134.0, 82.0, 146.0)
                        } else {
                            (104.0, 86.0, 150.0, 140.0, 92.0, 150.0)
                        };
                    // В узком окне тексты в колонке «Номер» короче, чтобы не обрезались.
                    let compact_cols = table_w < 1000.0;
                    let builder = TableBuilder::new(ui).id_salt("documents_table");
                    // Колонки не resizable, поэтому каждый кадр пересчитываем их ширины
                    // от текущей ширины окна: иначе egui_extras помнит максимальную
                    // ширину колонки «Изделие» от прежнего, более широкого окна и таблица
                    // перестаёт помещаться по горизонтали.
                    builder.reset();
                    let table = builder
                        .striped(false)
                        .resizable(false)
                        .sense(Sense::click())
                        .cell_layout(Layout::left_to_right(Align::Center))
                        .column(Column::exact(col_num))
                        .column(Column::exact(col_date))
                        .column(Column::exact(col_client))
                        .column(Column::remainder().at_least(100.0).clip(true))
                        .column(Column::exact(col_status))
                        .column(Column::exact(col_pay))
                        .column(Column::exact(col_actions))
                        .min_scrolled_height(table_height)
                        .max_scroll_height(table_height)
                        .auto_shrink([false, false]);

                    let table = table.header(header_h, |mut header| {
                        let head = |ui: &mut Ui, text: &str| {
                            ui.add(
                                Label::new(
                                    RichText::new(text)
                                        .font(font_medium(11.0))
                                        .color(p.muted),
                                )
                                .selectable(false),
                            );
                        };
                        header.col(|ui| head(ui, "НОМЕР"));
                        header.col(|ui| head(ui, "ДАТА"));
                        header.col(|ui| head(ui, "КЛИЕНТ"));
                        header.col(|ui| head(ui, "ИЗДЕЛИЕ"));
                        header.col(|ui| head(ui, "СТАТУС"));
                        header.col(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                head(ui, "К ОПЛАТЕ");
                            });
                        });
                        header.col(|ui| head(ui, "ДЕЙСТВИЯ"));
                    });

                    table.body(|body| {
                        body.rows(crate::theme::dp(60.0, 46.0), filtered.len(), |mut row: TableRow<'_, '_>| {
                            let dc = filtered[row.index()];
                            let id = dc.doc.id;

                            let alert = dc.doc.warranty_alert(today, app.warranty_warning_days);
                            row.col(|ui| {
                                cell_two_lines(ui, |ui| {
                                    ui.add(
                                        Label::new(
                                            RichText::new(&dc.doc.number)
                                                .font(font_semibold(13.0))
                                                .color(p.text),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    if dc.doc.is_warranty {
                                        let elapsed = chrono::NaiveDate::parse_from_str(
                                            dc.doc.accepted_at.trim(),
                                            "%Y-%m-%d",
                                        )
                                        .ok()
                                        .map(|d| (today - d).num_days());
                                        let (text, color) = match alert {
                                            Some(a) if a.overdue => (
                                                if compact_cols {
                                                    // В узкой колонке — только цифры; просрочка видна по цвету.
                                                    format!(
                                                        "{}/{} дн.",
                                                        a.elapsed, WARRANTY_REPAIR_MAX_DAYS
                                                    )
                                                } else {
                                                    format!(
                                                        "Гарантия {}/{} · просрочен",
                                                        a.elapsed, WARRANTY_REPAIR_MAX_DAYS
                                                    )
                                                },
                                                p.danger,
                                            ),
                                            Some(a) => (
                                                if compact_cols {
                                                    format!(
                                                        "{}/{} дн.",
                                                        a.elapsed, WARRANTY_REPAIR_MAX_DAYS
                                                    )
                                                } else {
                                                    format!(
                                                        "Гарантия {}/{} дн.",
                                                        a.elapsed, WARRANTY_REPAIR_MAX_DAYS
                                                    )
                                                },
                                                p.warning,
                                            ),
                                            None => (
                                                match elapsed {
                                                    Some(n) if compact_cols => {
                                                        format!("{} дн. гарантии", n.max(0))
                                                    }
                                                    Some(n) => format!(
                                                        "Гарантия · {} дн.",
                                                        n.max(0)
                                                    ),
                                                    None => "Гарантийный".to_string(),
                                                },
                                                p.accent,
                                            ),
                                        };
                                        ui.add(
                                            Label::new(
                                                RichText::new(text)
                                                    .font(font_medium(11.0))
                                                    .color(color),
                                            )
                                            .truncate()
                                            .selectable(false),
                                        );
                                    } else {
                                        ui.add(
                                            Label::new(
                                                RichText::new("Платный")
                                                    .font(font_regular(11.0))
                                                    .color(p.faint),
                                            )
                                            .selectable(false),
                                        );
                                    }
                                });
                            });
                            row.col(|ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(iso_to_dots(&dc.doc.accepted_at))
                                            .font(font_regular(12.5))
                                            .color(p.muted),
                                    )
                                    .selectable(false),
                                );
                            });
                            row.col(|ui| {
                                cell_two_lines(ui, |ui| {
                                    ui.add(
                                        Label::new(
                                            RichText::new(&dc.client.full_name)
                                                .font(font_semibold(13.0))
                                                .color(p.text),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    if !dc.client.phone.trim().is_empty() {
                                        ui.add(
                                            Label::new(
                                                RichText::new(dc.client.phone.trim())
                                                    .font(font_regular(11.5))
                                                    .color(p.muted),
                                            )
                                            .truncate()
                                            .selectable(false),
                                        );
                                    }
                                });
                            });
                            row.col(|ui| {
                                cell_two_lines(ui, |ui| {
                                    ui.add(
                                        Label::new(
                                            RichText::new(&dc.doc.item_name)
                                                .font(font_medium(13.0))
                                                .color(p.text),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    let mut parts: Vec<String> = Vec::new();
                                    if !dc.doc.serial_number.trim().is_empty() {
                                        parts.push(format!("S/N {}", dc.doc.serial_number.trim()));
                                    }
                                    if let Some(cnt) = app.attachment_counts.get(&id) {
                                        if *cnt > 0 {
                                            parts.push(format!("вложений: {cnt}"));
                                        }
                                    }
                                    if dc.doc.pickup_required {
                                        parts.push("доставка".to_string());
                                    }
                                    let second_line = if parts.is_empty() {
                                        dc.doc.status.label().to_string()
                                    } else {
                                        parts.join(" · ")
                                    };
                                    ui.add(
                                        Label::new(
                                            RichText::new(second_line)
                                                .font(font_regular(11.5))
                                                .color(p.muted),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                });
                            });
                            row.col(|ui| {
                                widgets::status_badge(ui, &p, dc.doc.status);
                            });
                            row.col(|ui| {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let balance = dc.doc.balance();
                                    ui.add(
                                        Label::new(
                                            RichText::new(format_money(balance))
                                                .font(font_semibold(12.5))
                                                .color(if balance > 0.0 { p.text } else { p.muted }),
                                        )
                                        .selectable(false),
                                    );
                                });
                            });
                            row.col(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if ui
                                    .add(Btn::new("Открыть", BtnKind::Tint, &p).compact())
                                    .clicked()
                                {
                                    action_open = Some(id);
                                }
                                // Одна кнопка печати: печатается документ, соответствующий статусу.
                                let print_hint = match dc.doc.status {
                                    DocStatus::Issued => "Печать акта выдачи из ремонта (PDF)",
                                    DocStatus::PickupRequested => {
                                        "Печать квитанции о приёме с распиской экспедитора (PDF, два листа)"
                                    }
                                    _ => "Печать квитанции о приёме (PDF)",
                                };
                                if ui
                                    .add(Btn::new("Печать", BtnKind::Secondary, &p).compact())
                                    .on_hover_text(print_hint)
                                    .clicked()
                                {
                                    action_print = Some(id);
                                }
                            });

                            // Клик по строке открывает документ, но клик по кнопкам
                            // «Открыть»/«Печать» не должен дублироваться открытием карточки:
                            // иначе после «Печать» приложение переключалось бы на форму.
                            let resp = row.response();
                            if resp.clicked() && action_open != Some(id) && action_print != Some(id) {
                                action_open = Some(id);
                            }
                            resp.on_hover_cursor(CursorIcon::PointingHand);
                        });
                    });
                });
        }
    }

    // -----------------------------------------------------------------------
    // Применение действий после отрисовки
    // -----------------------------------------------------------------------
    if let Some(filter) = action_filter {
        app.doc_status_filter = filter;
    }
    if action_reset_filters {
        app.doc_search.clear();
        app.doc_status_filter = None;
    }
    if action_dismiss_alerts {
        app.dismiss_alerts(&alerts_sig);
    }
    if action_show_alerts {
        app.reveal_alerts();
    }
    if action_new {
        app.open_new_document();
    }
    if action_demo {
        app.seed_demo();
    }
    if let Some(id) = action_print {
        app.print_document(id);
    }
    if let Some(id) = action_open {
        app.open_document(id);
    }
}

/// Двухстрочное содержимое ячейки таблицы, выровненное по центру по вертикали.
fn cell_two_lines(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let w = ui.available_width().max(40.0);
    ui.allocate_ui_with_layout(
        Vec2::new(w, crate::theme::dp(40.0, 30.0)),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = crate::theme::dp(2.0, 1.0);
            add(ui);
        },
    );
}

/// Кнопка «×» для закрытия панели предупреждений.
fn panel_close_button(ui: &mut Ui, p: &Palette, accent: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let painter = ui.painter();
        if hovered {
            painter.circle_filled(
                rect.center(),
                12.0,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 46),
            );
        }
        let c = rect.center();
        let s = 4.5_f32;
        let stroke = Stroke::new(1.7_f32, if hovered { p.text } else { accent });
        painter.line_segment([c + Vec2::new(-s, -s), c + Vec2::new(s, s)], stroke);
        painter.line_segment([c + Vec2::new(-s, s), c + Vec2::new(s, -s)], stroke);
    }
    response
}

fn empty_documents_art(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(96.0, 88.0), Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    painter.circle_filled(center, 42.0, p.accent_soft);
    let sheet = egui::Rect::from_center_size(center - Vec2::new(0.0, 2.0), Vec2::new(34.0, 42.0));
    painter.rect(
        sheet,
        CornerRadius::same(6),
        p.card,
        Stroke::new(1.8_f32, p.accent),
        StrokeKind::Inside,
    );
    for (i, w) in [18.0_f32, 18.0, 11.0].iter().enumerate() {
        let y = sheet.top() + 12.0 + i as f32 * 7.0;
        painter.line_segment(
            [egui::pos2(sheet.left() + 8.0, y), egui::pos2(sheet.left() + 8.0 + w, y)],
            Stroke::new(2.0_f32, mix(p.accent, p.card, 0.35)),
        );
    }
    let plus_center = egui::pos2(sheet.right() - 1.0, sheet.bottom() - 2.0);
    painter.circle_filled(plus_center, 11.0, p.accent);
    let c = plus_center;
    painter.line_segment([egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x + 4.5, c.y)], Stroke::new(2.0_f32, p.on_accent));
    painter.line_segment([egui::pos2(c.x, c.y - 4.5), egui::pos2(c.x, c.y + 4.5)], Stroke::new(2.0_f32, p.on_accent));
}
