use chrono::{Local, NaiveDate};

use crate::models::*;

/// Список доступных в шаблоне переменных (для подсказки в редакторе печатной формы).
pub const TEMPLATE_VARIABLES: &[(&str, &str)] = &[
    ("doc_number", "номер документа"),
    ("accepted_date", "дата приёма (прописью)"),
    ("accepted_date_short", "дата приёма (ДД.ММ.ГГГГ)"),
    ("diagnostics_date", "дата диагностики (ДД.ММ.ГГГГ)"),
    ("diagnostics_date_long", "дата диагностики (прописью)"),
    ("due_date", "дата диагностики (прежнее название)"),
    ("status", "текущий статус"),
    ("repair_type", "тип ремонта: Гарантийный или Платный"),
    ("is_warranty", "признак гарантии (да / нет)"),
    ("sale_date", "дата продажи (ДД.ММ.ГГГГ)"),
    ("warranty_months", "срок гарантии, мес."),
    ("warranty_end_date", "дата окончания гарантии (ДД.ММ.ГГГГ)"),
    ("client_fio", "ФИО клиента"),
    ("client_phone", "телефон клиента"),
    ("client_address", "адрес клиента"),
    ("item_name", "наименование изделия"),
    ("serial_number", "серийный номер"),
    ("completeness", "комплектация"),
    ("defect", "заявленная неисправность"),
    ("condition", "внешнее состояние"),
    ("pickup", "заявка на доставку с адреса клиента (да / нет)"),
    ("pickup_address", "адрес забора техники"),
    ("pickup_date", "дата забора техники (ДД.ММ.ГГГГ)"),
    ("pickup_time", "время забора техники"),
    ("pickup_when", "дата и время забора одной строкой"),
    ("courier", "ФИО экспедитора"),
    ("pickup_note", "поручение экспедитору"),
    ("estimated_cost", "стоимость ремонта (0 ₽ по гарантии)"),
    ("extra_services", "итоговая оплата дополнительных услуг"),
    ("extra_services_list", "дополнительные услуги списком (услуга — стоимость)"),
    ("prepayment", "предоплата"),
    ("balance", "остаток к оплате"),
    ("issued_date", "дата выдачи из ремонта (ДД.ММ.ГГГГ)"),
    ("warranty_extension", "продление гарантии за время ремонта"),
    ("notes", "примечания к документу"),
    ("org_name", "название организации"),
    ("org_requisites", "реквизиты организации"),
    ("org_contact", "контакты организации"),
    ("today", "сегодняшняя дата"),
];

fn dash_if_empty(value: &str) -> &str {
    if value.trim().is_empty() {
        "—"
    } else {
        value
    }
}

pub fn receipt_variables(doc: &DocumentWithClient, today: NaiveDate) -> Vec<(&'static str, String)> {
    let d = &doc.doc;
    let c = &doc.client;

    let diagnostics = d
        .diagnostics_date
        .as_deref()
        .filter(|s| !s.trim().is_empty());
    let diag_long = diagnostics
        .map(format_date_long)
        .unwrap_or_else(|| "не назначена".to_string());
    let diag_short = diagnostics
        .map(iso_to_dots)
        .unwrap_or_else(|| "—".to_string());

    let repair_type = if d.is_warranty { "Гарантийный" } else { "Платный" };
    let is_warranty = if d.is_warranty { "да" } else { "нет" };
    let sale_date = d
        .sale_date
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(iso_to_dots)
        .unwrap_or_else(|| "—".to_string());
    let warranty_end = d
        .warranty_end_date
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(iso_to_dots)
        .unwrap_or_else(|| "—".to_string());
    let repair_cost = if d.is_warranty { 0.0 } else { d.estimated_cost };
    let printable_extra = d.printable_extra_items();
    let extra_total = effective_extra_total(d.extra_services, &d.extra_items);
    let extra_list = if printable_extra.is_empty() {
        "—".to_string()
    } else {
        printable_extra
            .iter()
            .map(|i| format!("{} — {}", i.name, format_money(i.amount)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let balance = (repair_cost + extra_total - d.prepayment).max(0.0);
    let issue_date = d
        .issued_at
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
        .unwrap_or(today);
    let issued_date = format_date_short(issue_date);
    let warranty_extension_text = if d.is_warranty {
        warranty_extension(d.warranty_end_date.as_deref(), &d.accepted_at, issue_date)
            .map(|ext| match ext.extended_end {
                Some(e) => format!(
                    "{} дн., гарантия до {}",
                    ext.repair_days,
                    format_date_short(e)
                ),
                None => format!("{} дн.", ext.repair_days),
            })
            .unwrap_or_else(|| "—".to_string())
    } else {
        "—".to_string()
    };
    let pickup = if d.pickup_required { "да" } else { "нет" };
    let pickup_address = dash_if_empty(&d.pickup_address).to_string();
    let pickup_date = d
        .pickup_date
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(iso_to_dots)
        .unwrap_or_else(|| "—".to_string());
    let pickup_time = dash_if_empty(&d.pickup_time).to_string();
    let pickup_when = if pickup_date == "—" && pickup_time == "—" {
        "—".to_string()
    } else if pickup_time == "—" {
        pickup_date.clone()
    } else if pickup_date == "—" {
        pickup_time.clone()
    } else {
        format!("{pickup_date}, {pickup_time}")
    };
    let courier = dash_if_empty(&d.courier).to_string();
    let pickup_note = dash_if_empty(&d.pickup_note).to_string();

    vec![
        ("doc_number", d.number.clone()),
        ("accepted_date", format_date_long(&d.accepted_at)),
        ("accepted_date_short", iso_to_dots(&d.accepted_at)),
        ("diagnostics_date", diag_short.clone()),
        ("diagnostics_date_long", diag_long.clone()),
        // Прежние имена переменных оставлены для совместимости со старыми шаблонами.
        ("due_date", diag_long),
        ("due_date_short", diag_short),
        ("status", d.status.label().to_string()),
        ("repair_type", repair_type.to_string()),
        ("is_warranty", is_warranty.to_string()),
        ("sale_date", sale_date),
        ("warranty_months", format!("{} мес.", d.warranty_months)),
        ("warranty_end_date", warranty_end),
        ("client_fio", c.full_name.clone()),
        ("client_phone", dash_if_empty(&c.phone).to_string()),
        ("client_address", dash_if_empty(&c.address).to_string()),
        ("item_name", d.item_name.clone()),
        ("serial_number", dash_if_empty(&d.serial_number).to_string()),
        ("completeness", dash_if_empty(&d.completeness).to_string()),
        ("defect", dash_if_empty(&d.defect).to_string()),
        ("condition", dash_if_empty(&d.condition_note).to_string()),
        ("pickup", pickup.to_string()),
        ("pickup_address", pickup_address),
        ("pickup_date", pickup_date),
        ("pickup_time", pickup_time),
        ("pickup_when", pickup_when),
        ("courier", courier),
        ("pickup_note", pickup_note),
        ("estimated_cost", format_money(repair_cost)),
        ("extra_services", format_money(extra_total)),
        ("extra_services_list", extra_list),
        ("prepayment", format_money(d.prepayment)),
        ("balance", format_money(balance)),
        ("issued_date", issued_date),
        ("warranty_extension", warranty_extension_text),
        ("notes", dash_if_empty(&d.notes).to_string()),
        ("today", format_date_long(&today.format("%Y-%m-%d").to_string())),
        ("today_short", today.format("%d.%m.%Y").to_string()),
    ]
}

/// Подставляет переменные в обычный текст.
pub fn render_plain(text: &str, vars: &[(&'static str, String)]) -> String {
    let mut out = text.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("{{{{{key}}}}}"), value);
    }
    out
}

/// Демонстрационный документ для предпросмотра шаблона, когда база ещё пуста.
pub fn sample_preview_document(number: &str) -> DocumentWithClient {
    let today = Local::now().date_naive();
    let accepted = today.format("%Y-%m-%d").to_string();
    let pickup_day = accepted.clone();
    let diagnostics = (today + chrono::Duration::days(crate::models::DEFAULT_DIAGNOSTICS_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    let sale = (today - chrono::Duration::days(200)).format("%Y-%m-%d").to_string();
    let warranty_end = add_months_iso(&sale, 12);
    DocumentWithClient {
        doc: Document {
            id: 0,
            number: number.to_string(),
            accepted_at: accepted,
            client_id: 0,
            item_name: "Смартфон Samsung Galaxy A54 5G".to_string(),
            serial_number: "R58T1234ABC".to_string(),
            completeness: "Смартфон, кабель USB-C, скрепка для SIM".to_string(),
            defect: "Не заряжается, греется при подключении к сети".to_string(),
            condition_note: "Потёртости на рамке, царапины на защитном стекле".to_string(),
            estimated_cost: 0.0,
            extra_services: 500.0,
            extra_items: vec![ExtraItem {
                name: "Настройка и перенос данных".to_string(),
                amount: 500.0,
            }],
            prepayment: 0.0,
            is_warranty: true,
            issued_at: None,
            client_informed: false,
            client_informed_at: None,
            sale_date: Some(sale),
            warranty_months: 12,
            warranty_end_date: warranty_end,
            warranty_end_manual: false,
            diagnostics_date: Some(diagnostics),
            diagnostics_manual: false,
            pickup_required: true,
            pickup_address: "г. Москва, ул. Примерная, д. 10, кв. 25".to_string(),
            pickup_date: Some(pickup_day),
            pickup_time: "10:00–14:00".to_string(),
            courier: "Сидоров Виктор Петрович".to_string(),
            pickup_note: "Позвонить за 30 минут до приезда.".to_string(),
            status: DocStatus::Repair,
            notes: "Связаться с клиентом перед заменой дисплейного модуля. Дополнительная услуга — настройка и перенос данных.".to_string(),
            created_at: String::new(),
            updated_at: String::new(),
        },
        client: Client {
            id: 0,
            full_name: "Иванов Иван Иванович".to_string(),
            address: "г. Москва, ул. Примерная, д. 10, кв. 25".to_string(),
            phone: "+7 (900) 123-45-67".to_string(),
            created_at: String::new(),
            updated_at: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DocumentWithClient {
        DocumentWithClient {
            doc: Document {
                id: 1,
                number: "2026-0007".into(),
                accepted_at: "2026-12-28".into(),
                client_id: 1,
                item_name: "Ноутбук <Pro> & Co".into(),
                serial_number: "SN-001".into(),
                completeness: "Блок питания".into(),
                defect: "Не включается".into(),
                condition_note: "Царапины".into(),
                estimated_cost: 5000.0,
                extra_services: 0.0,
                extra_items: vec![],
                prepayment: 1500.0,
                is_warranty: false,
                issued_at: None,
                client_informed: false,
                client_informed_at: None,
                sale_date: None,
                warranty_months: 12,
                warranty_end_date: None,
                warranty_end_manual: false,
                diagnostics_date: Some("2027-01-04".into()),
                diagnostics_manual: false,
                pickup_required: false,
                pickup_address: String::new(),
                pickup_date: None,
                pickup_time: String::new(),
                courier: String::new(),
                pickup_note: String::new(),
                status: DocStatus::Repair,
                notes: "Позвонить клиенту".into(),
                created_at: String::new(),
                updated_at: String::new(),
            },
            client: Client {
                id: 1,
                full_name: "Иванов Иван Иванович".into(),
                address: "г. Москва, ул. Тестовая, д. 1".into(),
                phone: "+7 900 123-45-67".into(),
                created_at: String::new(),
                updated_at: String::new(),
            },
        }
    }

    #[test]
    fn variables_substitution_and_formatting() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let vars = receipt_variables(&sample(), today);
        let get = |key: &str| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(get("doc_number"), "2026-0007");
        assert_eq!(get("accepted_date_short"), "28.12.2026");
        assert_eq!(get("accepted_date"), "28 декабря 2026 г.");
        assert_eq!(get("diagnostics_date"), "04.01.2027");
        assert_eq!(get("due_date_short"), "04.01.2027");
        assert_eq!(get("diagnostics_date_long"), "4 января 2027 г.");
        assert_eq!(get("repair_type"), "Платный");
        assert_eq!(get("is_warranty"), "нет");
        assert_eq!(get("sale_date"), "—");
        assert_eq!(get("warranty_end_date"), "—");
        assert_eq!(get("pickup"), "нет");
        assert_eq!(get("pickup_address"), "—");
        assert_eq!(get("pickup_date"), "—");
        assert_eq!(get("courier"), "—");
        assert_eq!(get("estimated_cost"), "5\u{00A0}000\u{00A0}₽");
        assert_eq!(get("extra_services"), "0\u{00A0}₽");
        assert_eq!(get("prepayment"), "1\u{00A0}500\u{00A0}₽");
        assert_eq!(get("balance"), "3\u{00A0}500\u{00A0}₽");
        assert_eq!(get("status"), "В ремонте");

        let text = render_plain(
            "Клиент: {{client_fio}}. Документ {{doc_number}}, дата приёма: {{accepted_date}}",
            &vars,
        );
        assert_eq!(
            text,
            "Клиент: Иванов Иван Иванович. Документ 2026-0007, дата приёма: 28 декабря 2026 г."
        );
        assert!(!text.contains("{{"));
    }

    #[test]
    fn empty_fields_are_replaced_with_dash() {
        let mut dc = sample();
        dc.doc.serial_number = String::new();
        dc.doc.diagnostics_date = None;
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let vars = receipt_variables(&dc, today);
        let get = |key: &str| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(get("serial_number"), "—");
        assert_eq!(get("diagnostics_date_long"), "не назначена");
        assert_eq!(get("diagnostics_date"), "—");
        assert_eq!(get("due_date_short"), "—");
    }

    #[test]
    fn warranty_variables() {
        let mut dc = sample();
        dc.doc.is_warranty = true;
        dc.doc.estimated_cost = 0.0;
        dc.doc.extra_services = 750.5;
        dc.doc.prepayment = 250.0;
        dc.doc.sale_date = Some("2026-01-15".into());
        dc.doc.warranty_months = 12;
        dc.doc.warranty_end_date = Some("2027-01-15".into());
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let vars = receipt_variables(&dc, today);
        let get = |key: &str| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(get("repair_type"), "Гарантийный");
        assert_eq!(get("is_warranty"), "да");
        assert_eq!(get("sale_date"), "15.01.2026");
        assert_eq!(get("warranty_months"), "12 мес.");
        assert_eq!(get("warranty_end_date"), "15.01.2027");
        assert_eq!(get("estimated_cost"), "0\u{00A0}₽");
        assert_eq!(get("extra_services"), "750,50\u{00A0}₽");
        assert_eq!(get("prepayment"), "250\u{00A0}₽");
        assert_eq!(get("balance"), "500,50\u{00A0}₽");
        let text = render_plain(
            "{{repair_type}} ремонт · гарантия до {{warranty_end_date}} · к оплате {{balance}}",
            &vars,
        );
        assert_eq!(
            text,
            "Гарантийный ремонт · гарантия до 15.01.2027 · к оплате 500,50\u{00A0}₽"
        );
    }

    #[test]
    fn invalid_accent_falls_back() {
        let mut tpl = PrintTemplate::default();
        tpl.accent_hex = "not-a-color".into();
        let tpl = tpl.sanitized();
        assert_eq!(tpl.accent_hex, "#1D4ED8");
    }
}
