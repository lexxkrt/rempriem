use std::fs;
use std::time::Duration;

use eframe::egui::{
    self, pos2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Label, Layout,
    Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::app::{
    auto_backup_dir, documents_dir, draw_nav_icon, shell_open_path, App, NavIcon, Page, ToastKind,
    AUTO_BACKUP_KEEP,
};
use crate::models::{
    ThemeMode, DEFAULT_DIAGNOSTICS_DAYS, DEFAULT_WARRANTY_WARNING_DAYS, MAX_DIAGNOSTICS_DAYS,
    WARRANTY_REPAIR_MAX_DAYS,
};
use crate::pages::page_header;
use crate::theme::{font_bold, font_medium, font_regular, font_semibold, mix, Palette};
use crate::updater::{self, UpdateStatus};
use crate::widgets::{self, Btn, BtnKind};

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.palette;
    let ctx = ui.ctx().clone();
    let mut theme_action: Option<ThemeMode> = None;
    let mut compact_action: Option<bool> = None;
    let mut open_db_folder = false;
    let mut open_backup_folder = false;
    let mut open_auto_folder = false;
    let mut backup_clicked = false;
    let mut demo_clicked = false;
    let mut diag_value = app.diagnostics_days;
    let mut warn_value = app.warranty_warning_days;
    let mut diag_action: Option<i64> = None;
    let mut warn_action: Option<i64> = None;
    let mut open_template = false;
    let mut update_check = false;
    let mut update_download = false;
    let mut update_install = false;
    let mut update_open: Option<String> = None;
    let update_status = app.update_status.clone();
    let releases_url = updater::releases_page_url();

    page_header(
        ui,
        &p,
        "Настройки",
        "Оформление, сроки, локальные данные и сведения о программе",
        |_ui| {},
    );
    ui.add_space(crate::theme::vs(16.0));

    let db_path_text = app.db_path.display().to_string();
    let db_size = fs::metadata(&app.db_path)
        .map(|m| format_size(m.len()))
        .unwrap_or_else(|_| "—".to_string());
    let db_empty = app.clients.is_empty() && app.docs.is_empty();
    let clients_count = app.clients.len();
    let docs_count = app.docs.len();
    let backup_note = app.last_backup.clone();
    let auto_backup_note = app.last_auto_backup.clone();
    let backups_dir = documents_dir().join("РемПриём").join("Резервные копии");
    let auto_dir = auto_backup_dir();

    ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Отступ справа под всплывающую полосу прокрутки.
            ui.set_width((ui.available_width() - 18.0).max(300.0));

            let gap = 16.0;
            let total_w = ui.available_width();
            let left_w = ((total_w - gap) * 0.5).max(320.0);
            let right_w = (total_w - gap - left_w).max(320.0);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // -----------------------------------------------------------
                // Левая колонка: оформление и о программе
                // -----------------------------------------------------------
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 10.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(left_w);

                        // Тема оформления.
                        widgets::card_frame(&p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            widgets::section_heading(ui, &p, "Оформление");
                            ui.add_space(crate::theme::vs(2.0));
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Выберите тему интерфейса и плотность. Изменения применяются сразу и запоминаются для следующих запусков.",
                                    )
                                    .font(font_regular(12.5))
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(crate::theme::vs(14.0));
                            ui.columns(2, |cols| {
                                let dark_active = app.palette.dark;
                                if theme_tile(&mut cols[0], &p, ThemeMode::Dark, dark_active)
                                    .clicked()
                                {
                                    theme_action = Some(ThemeMode::Dark);
                                }
                                if theme_tile(&mut cols[1], &p, ThemeMode::Light, !dark_active)
                                    .clicked()
                                {
                                    theme_action = Some(ThemeMode::Light);
                                }
                            });
                            ui.add_space(crate::theme::vs(12.0));
                            // Компактный режим: плотная вёрстка — меньше отступов и полей.
                            Frame::NONE
                                .fill(if app.compact { p.accent_soft } else { p.card_alt })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if app.compact {
                                        mix(p.accent_soft, p.accent, 0.5)
                                    } else {
                                        p.border
                                    },
                                ))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(crate::theme::pad_xy(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        let mut on = app.compact;
                                        if widgets::switch(ui, &p, &mut on)
                                            .on_hover_text("Включить или выключить компактный режим")
                                            .changed()
                                        {
                                            compact_action = Some(on);
                                        }
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.label(
                                                RichText::new("Компактный режим")
                                                    .font(font_semibold(14.0))
                                                    .color(p.text),
                                            );
                                            ui.add(
                                                Label::new(
                                                    RichText::new(
                                                        "Меньше отступов, компактнее поля, кнопки и строки таблиц — на экране помещается больше документов и данных карточки. Шрифты чуть меньше, читаемость сохраняется.",
                                                    )
                                                    .font(font_regular(12.0))
                                                    .color(p.muted),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    });
                                });
                            ui.add_space(crate::theme::vs(10.0));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 4.0, p.success);
                                ui.label(
                                    RichText::new(format!(
                                        "Активна: {} тема{}",
                                        if app.palette.dark { "тёмная" } else { "светлая" },
                                        if app.compact { " · компактный режим" } else { "" }
                                    ))
                                    .font(font_medium(12.5))
                                    .color(p.muted),
                                );
                            });
                        });

                        ui.add_space(crate::theme::vs(16.0));

                        // Печатная форма (редактор шаблона открывается отсюда).
                        widgets::card_frame(&p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(11),
                                    p.accent_soft,
                                );
                                draw_nav_icon(
                                    ui.painter(),
                                    rect.center(),
                                    NavIcon::Template,
                                    p.accent,
                                    Color32::TRANSPARENT,
                                );
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        RichText::new("Печатная форма")
                                            .font(font_semibold(16.0))
                                            .color(p.text),
                                    );
                                    ui.add(
                                        Label::new(
                                            RichText::new(
                                                "Организация, заголовок и тексты, условия, подписи сторон, цвет акцента и размер шрифта. Справа — живой предпросмотр на листе A4.",
                                            )
                                            .font(font_regular(12.5))
                                            .color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                            ui.add_space(crate::theme::vs(12.0));
                            if ui
                                .add(Btn::new(
                                    "Изменить печатную форму",
                                    BtnKind::Primary,
                                    &p,
                                ))
                                .on_hover_text(
                                    "Открыть редактор шаблона квитанции и расписки экспедитора",
                                )
                                .clicked()
                            {
                                open_template = true;
                            }
                            ui.add_space(crate::theme::vs(6.0));
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Изменения применяются к квитанции и расписке экспедитора после нажатия «Сохранить шаблон».",
                                    )
                                    .font(font_regular(11.5))
                                    .color(p.faint),
                                )
                                .wrap(),
                            );
                        });

                        ui.add_space(crate::theme::vs(16.0));

                        // Сроки диагностики и гарантийного ремонта.
                        widgets::card_frame(&p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            widgets::section_heading(ui, &p, "Сроки и гарантия");
                            ui.add_space(crate::theme::vs(2.0));
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Сроки применяются к автоматическим датам в карточке документа и к предупреждениям о сроке гарантийного ремонта. Изменения сохраняются сразу.",
                                    )
                                    .font(font_regular(12.5))
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(crate::theme::vs(14.0));

                            setting_row(
                                ui,
                                &p,
                                "Срок диагностики",
                                &format!(
                                    "Дата диагностики рассчитывается как дата приёма + этот срок. По умолчанию — {} дн. Допустимо от 1 до {} дн.",
                                    DEFAULT_DIAGNOSTICS_DAYS, MAX_DIAGNOSTICS_DAYS
                                ),
                                |ui| {
                                    if stepper(ui, &p, "set_diag_days", &mut diag_value, 1, MAX_DIAGNOSTICS_DAYS, "дн.") {
                                        diag_action = Some(diag_value);
                                    }
                                },
                            );

                            ui.add_space(crate::theme::vs(10.0));
                            widgets::hsep(ui, &p);
                            ui.add_space(crate::theme::vs(12.0));

                            setting_row(
                                ui,
                                &p,
                                "Предупреждение о сроке гарантийного ремонта",
                                &format!(
                                    "Максимальный срок гарантийного ремонта — {} дней с даты приёма. Укажите, на какой день ремонта начинать предупреждать: по умолчанию {} — за {} дн. до окончания срока; при превышении показывается отдельное предупреждение.",
                                    WARRANTY_REPAIR_MAX_DAYS,
                                    DEFAULT_WARRANTY_WARNING_DAYS,
                                    WARRANTY_REPAIR_MAX_DAYS - DEFAULT_WARRANTY_WARNING_DAYS
                                ),
                                |ui| {
                                    if stepper(ui, &p, "set_warn_days", &mut warn_value, 1, WARRANTY_REPAIR_MAX_DAYS, "дн.") {
                                        warn_action = Some(warn_value);
                                    }
                                },
                            );

                            ui.add_space(crate::theme::vs(10.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                widgets::badge(
                                    ui,
                                    &format!("Диагностика: приём + {diag_value} дн."),
                                    p.accent,
                                    p.accent_soft,
                                );
                                widgets::badge(
                                    ui,
                                    &format!(
                                        "Гарантийный ремонт: до {WARRANTY_REPAIR_MAX_DAYS} дн., предупреждение с {warn_value}-го дня"
                                    ),
                                    p.muted,
                                    p.card_alt,
                                );
                            });
                        });

                        ui.add_space(crate::theme::vs(16.0));

                        // О программе.
                        widgets::card_frame(&p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                widgets::brand_mark(ui, &p, 44.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(
                                        RichText::new("РемПриём")
                                            .font(font_bold(19.0))
                                            .color(p.text),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "Версия {} · учёт приёма товаров в ремонт",
                                            updater::CURRENT_VERSION
                                        ))
                                        .font(font_regular(12.0))
                                        .color(p.muted),
                                    );
                                    ui.label(
                                        RichText::new("Разработчик: Северный Ветер · © 2026")
                                            .font(font_medium(12.0))
                                            .color(p.accent),
                                    );
                                });
                            });
                            ui.add_space(crate::theme::vs(12.0));
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Десктопное приложение для торговых точек и сервисных центров: приём товаров на ремонт (в том числе по гарантии), заявки на доставку с адреса клиента, картотека клиентов, журнал документов, вложения и печатные квитанции в PDF.",
                                    )
                                    .font(font_regular(13.0))
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(crate::theme::vs(12.0));
                            widgets::hsep(ui, &p);
                            ui.add_space(crate::theme::vs(12.0));
                            update_section(
                                ui,
                                &p,
                                &update_status,
                                &releases_url,
                                &mut update_check,
                                &mut update_download,
                                &mut update_install,
                                &mut update_open,
                            );
                            ui.add_space(crate::theme::vs(12.0));
                            widgets::hsep(ui, &p);
                            ui.add_space(crate::theme::vs(12.0));
                            for line in [
                                "Локальная база SQLite — данные и вложения не покидают компьютер",
                                "Гарантийный ремонт: дата продажи, срок и окончание гарантии, оплата доп. услуг",
                                "Контроль сроков: диагностика и 45-дневный срок гарантийного ремонта",
                                "Фото и документы прикрепляются к карточке приёма",
                                "Заявка на доставку с адреса клиента и расписка экспедитора в PDF",
                                "Квитанции в PDF: точная вёрстка A4, файл сразу открывается для печати",
                                "Редактируемый шаблон печатной формы с переменными",
                                "Тёмная и светлая темы оформления",
                            ] {
                                feature_row(ui, &p, line);
                            }
                        });
                    },
                );

                // -----------------------------------------------------------
                // Правая колонка: данные
                // -----------------------------------------------------------
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 10.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(right_w);

                        widgets::card_frame(&p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            widgets::section_heading(ui, &p, "Данные и резервные копии");
                            ui.add_space(crate::theme::vs(2.0));
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Все сведения хранятся локально в файле базы данных SQLite. Интернет для работы не требуется.",
                                    )
                                    .font(font_regular(12.5))
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(crate::theme::vs(12.0));

                            // Путь к базе.
                            Frame::NONE
                                .fill(p.card_alt)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(crate::theme::pad(12))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("ФАЙЛ БАЗЫ ДАННЫХ")
                                                .font(font_medium(10.5))
                                                .color(p.faint),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                widgets::badge(ui, &db_size, p.muted, p.card);
                                            },
                                        );
                                    });
                                    ui.add_space(crate::theme::vs(5.0));
                                    ui.add(
                                        Label::new(
                                            RichText::new(&db_path_text)
                                                .font(font_medium(12.5))
                                                .color(p.text),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(crate::theme::vs(8.0));
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        ui.label(
                                            RichText::new("Клиентов:")
                                                .font(font_regular(12.0))
                                                .color(p.muted),
                                        );
                                        widgets::badge(ui, &clients_count.to_string(), p.accent, p.accent_soft);
                                        ui.label(
                                            RichText::new("Документов:")
                                                .font(font_regular(12.0))
                                                .color(p.muted),
                                        );
                                        widgets::badge(ui, &docs_count.to_string(), p.accent, p.accent_soft);
                                    });
                                });

                            ui.add_space(crate::theme::vs(12.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                if ui
                                    .add(Btn::new(
                                        "Открыть папку с базой",
                                        BtnKind::Secondary,
                                        &p,
                                    ))
                                    .clicked()
                                {
                                    open_db_folder = true;
                                }
                                if ui
                                    .add(Btn::new(
                                        "Создать резервную копию",
                                        BtnKind::Primary,
                                        &p,
                                    ))
                                    .clicked()
                                {
                                    backup_clicked = true;
                                }
                            });
                            ui.add_space(crate::theme::vs(8.0));
                            ui.add(
                                Label::new(
                                    RichText::new(format!(
                                        "Резервная копия — это полный снимок базы данных. Файлы сохраняются в папку «{}».",
                                        backups_dir.display()
                                    ))
                                    .font(font_regular(12.0))
                                    .color(p.faint),
                                )
                                .wrap(),
                            );
                            if let Some(path) = backup_note {
                                ui.add_space(crate::theme::vs(8.0));
                                Frame::NONE
                                    .fill(p.success_soft)
                                    .stroke(Stroke::new(1.0_f32, mix(p.success_soft, p.success, 0.4)))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(crate::theme::pad_xy(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new("Последняя копия создана:")
                                                .font(font_medium(11.5))
                                                .color(p.success),
                                        );
                                        ui.add(
                                            Label::new(
                                                RichText::new(path.display().to_string())
                                                    .font(font_regular(12.0))
                                                    .color(p.text),
                                            )
                                            .wrap(),
                                        );
                                    });
                            }
                            ui.add_space(crate::theme::vs(8.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                if ui
                                    .add(Btn::new(
                                        "Открыть папку с резервными копиями",
                                        BtnKind::Ghost,
                                        &p,
                                    ).small())
                                    .clicked()
                                {
                                    open_backup_folder = true;
                                }
                                if ui
                                    .add(Btn::new(
                                        "Открыть папку с автокопиями",
                                        BtnKind::Ghost,
                                        &p,
                                    ).small())
                                    .clicked()
                                {
                                    open_auto_folder = true;
                                }
                            });

                            ui.add_space(crate::theme::vs(10.0));
                            // Автоматические резервные копии после каждого сохранения документа.
                            Frame::NONE
                                .fill(p.card_alt)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(crate::theme::pad(12))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("АВТОМАТИЧЕСКИЕ КОПИИ")
                                                .font(font_medium(10.5))
                                                .color(p.faint),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            widgets::badge(
                                                ui,
                                                &format!("Хранится до {} копий", AUTO_BACKUP_KEEP),
                                                p.muted,
                                                p.card,
                                            );
                                        });
                                    });
                                    ui.add_space(crate::theme::vs(5.0));
                                    ui.add(
                                        Label::new(
                                            RichText::new(format!(
                                                "Создаются автоматически после каждого сохранения документа. Хранятся последние {} копий, более старые удаляются. Папка: {}",
                                                AUTO_BACKUP_KEEP,
                                                auto_dir.display()
                                            ))
                                            .font(font_regular(12.0))
                                            .color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                    if let Some(path) = &auto_backup_note {
                                        ui.add_space(crate::theme::vs(5.0));
                                        ui.add(
                                            Label::new(
                                                RichText::new(format!(
                                                    "Последняя автоматическая копия: {}",
                                                    path.display()
                                                ))
                                                .font(font_regular(11.5))
                                                .color(p.faint),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });

                            ui.add_space(crate::theme::vs(14.0));
                            widgets::hsep(ui, &p);
                            ui.add_space(crate::theme::vs(14.0));

                            // Демо-данные.
                            ui.horizontal(|ui| {
                                widgets::section_heading(ui, &p, "Демонстрационные данные");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if db_empty {
                                        widgets::badge(ui, "База пуста", p.success, p.success_soft);
                                    } else {
                                        widgets::badge(ui, "База заполнена", p.muted, p.card_alt);
                                    }
                                });
                            });
                            ui.add_space(crate::theme::vs(4.0));
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Загрузите пример заполнения — 4 клиента и 7 документов приёма: платные и гарантийные, во всех статусах (от оформленной заявки до выдачи и отмены), с доп. услугами, доставкой и приближающимися сроками гарантийного ремонта. Это помогает быстро оценить работу программы и печать квитанций.",
                                    )
                                    .font(font_regular(12.5))
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(crate::theme::vs(10.0));
                            let demo_resp = ui.add_enabled(
                                db_empty,
                                Btn::new("Загрузить демо-данные", BtnKind::Tint, &p),
                            );
                            if demo_resp.clicked() {
                                demo_clicked = true;
                            }
                            if !db_empty {
                                demo_resp.on_disabled_hover_text(
                                    "Демо-данные можно загрузить только в пустую базу. Сейчас в ней уже есть записи.",
                                );
                            }
                        });
                    },
                );
            });
            ui.add_space(crate::theme::vs(10.0));
        });

    // Действия после отрисовки.
    if let Some(mode) = theme_action {
        app.set_theme(&ctx, mode);
    }
    if let Some(on) = compact_action {
        app.set_compact(&ctx, on);
    }
    if let Some(v) = diag_action {
        app.set_diagnostics_days(v);
    }
    if let Some(v) = warn_action {
        app.set_warranty_warning_days(v);
    }
    if open_template {
        app.apply_nav(Page::Template);
    }
    if open_db_folder {
        match app.db_path.parent() {
            Some(dir) => {
                if let Err(err) = shell_open_path(dir) {
                    app.push_toast(ToastKind::Error, err);
                }
            }
            None => app.push_toast(
                ToastKind::Error,
                "Не удалось определить папку с базой данных.",
            ),
        }
    }
    if backup_clicked {
        app.make_backup();
    }
    if open_auto_folder {
        let dir = auto_backup_dir();
        if let Err(err) = fs::create_dir_all(&dir) {
            app.push_toast(
                ToastKind::Error,
                format!("Не удалось создать папку автоматических копий: {err}"),
            );
        } else if let Err(err) = shell_open_path(&dir) {
            app.push_toast(ToastKind::Error, err);
        }
    }
    if open_backup_folder {
        let dir = documents_dir().join("РемПриём").join("Резервные копии");
        if let Err(err) = fs::create_dir_all(&dir) {
            app.push_toast(
                ToastKind::Error,
                format!("Не удалось создать папку резервных копий: {err}"),
            );
        } else if let Err(err) = shell_open_path(&dir) {
            app.push_toast(ToastKind::Error, err);
        }
    }
    if demo_clicked {
        app.seed_demo();
    }
    if update_check {
        app.check_updates(&ctx);
    }
    if update_download {
        app.start_update_download(&ctx);
    }
    if update_install {
        app.install_downloaded_update(&ctx);
    }
    if let Some(url) = update_open {
        app.open_url(&url);
    }
}

/// Блок «Обновления» в карточке «О программе»: проверка GitHub Releases,
/// загрузка установщика и запуск установки новой версии.
#[allow(clippy::too_many_arguments)]
fn update_section(
    ui: &mut Ui,
    p: &Palette,
    status: &UpdateStatus,
    releases_url: &str,
    check: &mut bool,
    download: &mut bool,
    install: &mut bool,
    open_url: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        widgets::section_heading(ui, p, "Обновления");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            widgets::badge(
                ui,
                &format!("Версия {}", updater::CURRENT_VERSION),
                p.muted,
                p.card_alt,
            );
        });
    });
    ui.add_space(crate::theme::vs(4.0));
    match status {
        UpdateStatus::Idle => {
            ui.add(
                Label::new(
                    RichText::new("Проверка обновлений ещё не выполнялась.")
                        .font(font_regular(12.5))
                        .color(p.muted),
                )
                .wrap(),
            );
        }
        UpdateStatus::Checking => {
            ui.add(
                Label::new(
                    RichText::new("Проверка обновлений на GitHub…")
                        .font(font_regular(12.5))
                        .color(p.muted),
                )
                .wrap(),
            );
        }
        UpdateStatus::UpToDate(ver) => {
            ui.label(
                RichText::new(format!("Установлена последняя версия — {ver}."))
                    .font(font_medium(12.5))
                    .color(p.success),
            );
            ui.add_space(crate::theme::vs(2.0));
            ui.add(
                Label::new(
                    RichText::new("Новых релизов на GitHub пока нет.")
                        .font(font_regular(12.0))
                        .color(p.muted),
                )
                .wrap(),
            );
        }
        UpdateStatus::Available(info) => {
            let date = updater::release_date(&info.published_at);
            let mut line = format!("Доступна новая версия {}!", info.version);
            if !date.is_empty() {
                line.push_str(&format!(" Опубликована {date}."));
            }
            ui.add(
                Label::new(RichText::new(line).font(font_semibold(13.0)).color(p.accent)).wrap(),
            );
            if !info.notes.trim().is_empty() {
                ui.add_space(crate::theme::vs(4.0));
                let notes = shorten_notes(&info.notes, 900);
                Frame::NONE
                    .fill(p.card_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(crate::theme::pad(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Что нового:")
                                .font(font_medium(12.0))
                                .color(p.text),
                        );
                        ui.add_space(crate::theme::vs(2.0));
                        ui.add(
                            Label::new(
                                RichText::new(notes)
                                    .font(font_regular(12.0))
                                    .color(p.muted),
                            )
                            .wrap(),
                        );
                    });
            }
            ui.add_space(crate::theme::vs(8.0));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                if ui
                    .add(Btn::new("Скачать и установить", BtnKind::Primary, p).small())
                    .clicked()
                {
                    *download = true;
                }
                if ui
                    .add(Btn::new("Открыть страницу релиза", BtnKind::Secondary, p).small())
                    .on_hover_text("Откроется в браузере")
                    .clicked()
                {
                    *open_url = Some(if info.html_url.is_empty() {
                        releases_url.to_string()
                    } else {
                        info.html_url.clone()
                    });
                }
            });
            if info.asset_url.is_none() {
                ui.add_space(crate::theme::vs(4.0));
                ui.add(
                    Label::new(
                        RichText::new(
                            "В релизе не найден файл установщика — скачайте его со страницы релиза вручную.",
                        )
                        .font(font_regular(11.5))
                        .color(p.warning),
                    )
                    .wrap(),
                );
            }
        }
        UpdateStatus::Downloading {
            version,
            downloaded,
            total,
        } => {
            let frac = if *total > 0 {
                (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let text = if *total > 0 {
                format!(
                    "Загрузка обновления {version}… {} из {} ({}%)",
                    updater::format_size(*downloaded),
                    updater::format_size(*total),
                    (frac * 100.0).round() as u32
                )
            } else {
                format!("Загрузка обновления {version}… {}", updater::format_size(*downloaded))
            };
            ui.add(
                Label::new(RichText::new(text).font(font_medium(12.5)).color(p.text)).wrap(),
            );
            ui.add_space(crate::theme::vs(6.0));
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 10.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, CornerRadius::same(5), p.card_alt);
            if frac > 0.0 {
                let fill = egui::Rect::from_min_size(
                    rect.min,
                    Vec2::new((rect.width() * frac).max(8.0), rect.height()),
                );
                painter.rect_filled(fill, CornerRadius::same(5), p.accent);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        UpdateStatus::Downloaded { version, path } => {
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "Обновление {version} загружено и готово к установке."
                    ))
                    .font(font_semibold(13.0))
                    .color(p.success),
                )
                .wrap(),
            );
            ui.add_space(crate::theme::vs(3.0));
            ui.add(
                Label::new(
                    RichText::new(
                        "Нажмите «Установить обновление» — запустится установщик, программа закроется. Следуйте шагам мастера; после установки новая версия запустится сама. Ваши данные сохранятся.",
                    )
                    .font(font_regular(12.0))
                    .color(p.muted),
                )
                .wrap(),
            );
            ui.add_space(crate::theme::vs(2.0));
            ui.add(
                Label::new(
                    RichText::new(format!("Файл: {}", path.display()))
                        .font(font_regular(11.0))
                        .color(p.faint),
                )
                .wrap(),
            );
            ui.add_space(crate::theme::vs(8.0));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                if ui
                    .add(Btn::new("Установить обновление", BtnKind::Primary, p).small())
                    .clicked()
                {
                    *install = true;
                }
                if ui
                    .add(Btn::new("Открыть страницу релиза", BtnKind::Ghost, p).small())
                    .clicked()
                {
                    *open_url = Some(releases_url.to_string());
                }
            });
        }
        UpdateStatus::Error(err) => {
            ui.add(
                Label::new(
                    RichText::new(format!("Не удалось проверить обновления: {err}"))
                        .font(font_regular(12.5))
                        .color(p.danger),
                )
                .wrap(),
            );
            ui.add_space(crate::theme::vs(2.0));
            ui.add(
                Label::new(
                    RichText::new(
                        "Проверьте подключение к интернету или скачайте новую версию со страницы релизов вручную.",
                    )
                    .font(font_regular(12.0))
                    .color(p.muted),
                )
                .wrap(),
            );
        }
    }
    ui.add_space(crate::theme::vs(8.0));
    let busy = matches!(
        status,
        UpdateStatus::Checking
            | UpdateStatus::Downloading { .. }
            | UpdateStatus::Downloaded { .. }
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
        if ui
            .add_enabled(
                !busy,
                Btn::new("Проверить обновления", BtnKind::Secondary, p).small(),
            )
            .clicked()
        {
            *check = true;
        }
        if ui
            .add(Btn::new("Релизы на GitHub", BtnKind::Ghost, p).small())
            .on_hover_text(releases_url)
            .clicked()
        {
            *open_url = Some(releases_url.to_string());
        }
    });
    ui.add_space(crate::theme::vs(4.0));
    ui.add(
        Label::new(
            RichText::new(format!(
                "Программа сама проверяет выход новых версий при каждом запуске (GitHub: {}).",
                updater::GITHUB_REPO
            ))
            .font(font_regular(11.5))
            .color(p.faint),
        )
        .wrap(),
    );
}

/// Обрезает длинный текст релиза до `max_chars` символов.
fn shorten_notes(text: &str, max_chars: usize) -> String {
    let cleaned = text.replace("\r\n", "\n");
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut s: String = trimmed.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

/// Строка настройки: слева заголовок с пояснением, справа — элемент управления.
fn setting_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut Ui),
) {
    let control_w = 176.0;
    ui.horizontal(|ui| {
        let text_w = (ui.available_width() - control_w - 10.0).max(160.0);
        ui.allocate_ui_with_layout(
            Vec2::new(text_w, 10.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(text_w);
                ui.label(
                    RichText::new(title)
                        .font(font_medium(13.5))
                        .color(p.text),
                );
                ui.add_space(crate::theme::vs(2.0));
                ui.add(
                    Label::new(
                        RichText::new(description)
                            .font(font_regular(11.5))
                            .color(p.muted),
                    )
                    .wrap(),
                );
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(control_w, 40.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    control(ui);
                },
            );
        });
    });
}

/// Числовой степпер «− значение +». Возвращает true, если значение изменилось.
fn stepper(
    ui: &mut Ui,
    p: &Palette,
    id: &'static str,
    value: &mut i64,
    min: i64,
    max: i64,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.push_id(id, |ui| {
        Frame::NONE
            .fill(p.input)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(crate::theme::pad_xy(4, 4))
            .show(ui, |ui| {
                // Явно задаём порядок слева направо: родитель может быть right_to_left.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let dec = ui.add_enabled(
                        *value > min,
                        Btn::new("−", BtnKind::Ghost, p).compact().min_width(28.0),
                    );
                    if dec.clicked() {
                        *value = (*value - 1).clamp(min, max);
                        changed = true;
                    }
                    ui.allocate_ui_with_layout(
                        Vec2::new(66.0, 27.0),
                        Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(format!("{value} {suffix}"))
                                        .font(font_semibold(13.5))
                                        .color(p.text),
                                )
                                .selectable(false),
                            );
                        },
                    );
                    let inc = ui.add_enabled(
                        *value < max,
                        Btn::new("+", BtnKind::Ghost, p).compact().min_width(28.0),
                    );
                    if inc.clicked() {
                        *value = (*value + 1).clamp(min, max);
                        changed = true;
                    }
                });
            });
    });
    changed
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} Б")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} КБ", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} МБ", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn feature_row(ui: &mut Ui, p: &Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        let (dot, _) = ui.allocate_exact_size(Vec2::new(16.0, 18.0), Sense::hover());
        let c = dot.center();
        let pts = vec![
            pos2(c.x - 5.0, c.y + 0.5),
            pos2(c.x - 1.5, c.y + 4.0),
            pos2(c.x + 5.5, c.y - 3.5),
        ];
        ui.painter()
            .add(egui::Shape::line(pts, Stroke::new(1.8_f32, p.success)));
        ui.add(
            Label::new(
                RichText::new(text)
                    .font(font_regular(13.0))
                    .color(p.text),
            )
            .wrap(),
        );
    });
    ui.add_space(crate::theme::vs(5.0));
}

/// Плитка выбора темы с миниатюрой интерфейса.
fn theme_tile(ui: &mut Ui, p: &Palette, mode: ThemeMode, active: bool) -> Response {
    let mp = Palette::for_mode(mode);
    let is_dark = matches!(mode, ThemeMode::Dark);
    let width = ui.available_width();
    let height = 150.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = resp.hovered();
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if active {
            p.accent_soft
        } else if hovered {
            p.card_alt
        } else {
            p.card
        };
        let stroke_col = if active {
            p.accent
        } else if hovered {
            p.border_strong
        } else {
            p.border
        };
        painter.rect(
            rect,
            CornerRadius::same(12),
            fill,
            Stroke::new(if active { 1.6_f32 } else { 1.0_f32 }, stroke_col),
            StrokeKind::Inside,
        );

        // Миниатюра окна приложения в выбранной теме.
        let pad = 12.0;
        let prev = egui::Rect::from_min_size(
            pos2(rect.left() + pad, rect.top() + pad),
            Vec2::new((width - pad * 2.0).max(60.0), 76.0),
        );
        painter.rect(
            prev,
            CornerRadius::same(8),
            mp.bg,
            Stroke::new(1.0_f32, mp.border_strong),
            StrokeKind::Inside,
        );
        // Боковая панель.
        let side_w = 34.0_f32.min(prev.width() * 0.24);
        painter.rect_filled(
            egui::Rect::from_min_size(prev.min, Vec2::new(side_w, prev.height())),
            CornerRadius {
                nw: 8,
                ne: 0,
                sw: 8,
                se: 0,
            },
            mp.sidebar,
        );
        let sx = prev.left() + 9.0;
        painter.rect_filled(
            egui::Rect::from_min_size(pos2(sx, prev.top() + 11.0), Vec2::new(14.0, 14.0)),
            CornerRadius::same(4),
            mp.accent,
        );
        for i in 0..3 {
            let y = prev.top() + 37.0 + i as f32 * 9.0;
            let w = if i == 0 { 18.0 } else { 13.0 };
            let col = if i == 0 { mp.accent } else { mp.muted };
            painter.rect_filled(
                egui::Rect::from_min_size(pos2(sx, y), Vec2::new(w, 4.0)),
                CornerRadius::same(2),
                col,
            );
        }
        // Контент: заголовок, карточки, строка таблицы.
        let cx = prev.left() + side_w + 8.0;
        let cw = (prev.right() - cx - 9.0).max(30.0);
        painter.rect_filled(
            egui::Rect::from_min_size(pos2(cx, prev.top() + 10.0), Vec2::new(cw * 0.42, 7.0)),
            CornerRadius::same(3),
            mp.text,
        );
        let stat_gap = 5.0;
        let sw = (cw - stat_gap * 2.0) / 3.0;
        for i in 0..3 {
            let r = egui::Rect::from_min_size(
                pos2(cx + i as f32 * (sw + stat_gap), prev.top() + 24.0),
                Vec2::new(sw, 18.0),
            );
            painter.rect(
                r,
                CornerRadius::same(4),
                mp.card,
                Stroke::new(1.0_f32, mp.border),
                StrokeKind::Inside,
            );
            painter.rect_filled(
                egui::Rect::from_min_size(
                    pos2(r.left() + 5.0, r.top() + 6.0),
                    Vec2::new((sw * 0.45).max(4.0), 5.0),
                ),
                CornerRadius::same(2),
                if i == 0 { mp.accent } else { mp.muted },
            );
        }
        let tr = egui::Rect::from_min_size(
            pos2(cx, prev.top() + 48.0),
            Vec2::new(cw, 20.0),
        );
        painter.rect(
            tr,
            CornerRadius::same(4),
            mp.card,
            Stroke::new(1.0_f32, mp.border),
            StrokeKind::Inside,
        );
        painter.rect_filled(
            egui::Rect::from_min_size(
                pos2(tr.left() + 6.0, tr.top() + 7.0),
                Vec2::new(cw * 0.26, 5.0),
            ),
            CornerRadius::same(2),
            mp.accent,
        );
        painter.rect_filled(
            egui::Rect::from_min_size(
                pos2(tr.left() + 6.0 + cw * 0.34, tr.top() + 7.0),
                Vec2::new(cw * 0.3, 5.0),
            ),
            CornerRadius::same(2),
            mp.muted,
        );

        // Подписи.
        let title = if is_dark { "Тёмная тема" } else { "Светлая тема" };
        let desc = if is_dark {
            "Мягкий контраст для работы вечером"
        } else {
            "Классический вид для светлого офиса"
        };
        painter.text(
            pos2(rect.left() + pad + 1.0, rect.top() + pad + 86.0),
            Align2::LEFT_TOP,
            title,
            font_semibold(14.0),
            p.text,
        );
        painter.text(
            pos2(rect.left() + pad + 1.0, rect.top() + pad + 108.0),
            Align2::LEFT_TOP,
            desc,
            font_regular(11.2),
            p.muted,
        );

        // Радиокнопка.
        let rc = pos2(rect.right() - pad - 11.0, rect.top() + pad + 86.0 + 9.0);
        painter.circle_stroke(
            rc,
            8.0,
            Stroke::new(1.6_f32, if active { p.accent } else { p.border_strong }),
        );
        if active {
            painter.circle_filled(rc, 4.5, p.accent);
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if is_dark {
            "Переключить на тёмную тему"
        } else {
            "Переключить на светлую тему"
        })
}
