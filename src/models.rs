use std::path::Path;
use std::sync::OnceLock;

use chrono::{Datelike, Duration, Local, Months, NaiveDate};
use serde::{Deserialize, Serialize};

pub const APP_NAME: &str = "РемПриём";

/// Максимальный срок гарантийного ремонта по закону о защите прав потребителей.
pub const WARRANTY_REPAIR_MAX_DAYS: i64 = 45;
/// Срок диагностики по умолчанию (дней с даты приёма).
pub const DEFAULT_DIAGNOSTICS_DAYS: i64 = 7;
/// На какой день ремонта начинать предупреждать о приближении 45-дневного срока.
pub const DEFAULT_WARRANTY_WARNING_DAYS: i64 = 40;
/// Срок гарантии по умолчанию, месяцев.
pub const DEFAULT_WARRANTY_MONTHS: i64 = 12;
pub const MAX_WARRANTY_MONTHS: i64 = 120;
pub const MAX_DIAGNOSTICS_DAYS: i64 = 60;

// ---------------------------------------------------------------------------
// Темы
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Dark
    }
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            _ => Self::Dark,
        }
    }
}

// ---------------------------------------------------------------------------
// Клиенты
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Client {
    pub id: i64,
    pub full_name: String,
    pub address: String,
    pub phone: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientInput {
    pub full_name: String,
    pub address: String,
    pub phone: String,
}

impl ClientInput {
    pub fn trimmed(&self) -> Self {
        Self {
            full_name: self.full_name.trim().to_string(),
            address: self.address.trim().to_string(),
            phone: self.phone.trim().to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Статусы документов
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DocStatus {
    /// Оформлена заявка на доставку (забор) техники у клиента.
    PickupRequested,
    Accepted,
    Repair,
    Ready,
    Issued,
    Canceled,
}

impl Default for DocStatus {
    fn default() -> Self {
        Self::Accepted
    }
}

impl DocStatus {
    pub const ALL: [DocStatus; 6] = [
        Self::PickupRequested,
        Self::Accepted,
        Self::Repair,
        Self::Ready,
        Self::Issued,
        Self::Canceled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PickupRequested => "pickup_requested",
            Self::Accepted => "accepted",
            Self::Repair => "repair",
            Self::Ready => "ready",
            Self::Issued => "issued",
            Self::Canceled => "canceled",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "pickup_requested" => Self::PickupRequested,
            // Статусы прежних версий: «Диагностика» → «Принят», «Ждём запчасти» → «В ремонте»
            // (в базе они также переводятся миграцией при открытии).
            "diagnostics" => Self::Accepted,
            "repair" | "waiting_parts" => Self::Repair,
            "ready" => Self::Ready,
            "issued" => Self::Issued,
            "canceled" => Self::Canceled,
            _ => Self::Accepted,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PickupRequested => "Оформлена заявка",
            Self::Accepted => "Принят",
            Self::Repair => "В ремонте",
            Self::Ready => "Готов к выдаче",
            Self::Issued => "Выдан",
            Self::Canceled => "Отменён",
        }
    }
}

// ---------------------------------------------------------------------------
// Документы приёма
// ---------------------------------------------------------------------------

/// Дополнительная услуга (строка таблицы доп. услуг в документе и печатной форме).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtraItem {
    pub name: String,
    pub amount: f64,
}

impl Default for ExtraItem {
    fn default() -> Self {
        Self {
            name: String::new(),
            amount: 0.0,
        }
    }
}

/// Сумма дополнительных услуг по строкам таблицы.
pub fn extra_items_total(items: &[ExtraItem]) -> f64 {
    let sum: f64 = items.iter().map(|i| i.amount.max(0.0)).sum();
    (sum * 100.0).round() / 100.0
}

/// Итоговая сумма доп. услуг: по строкам таблицы, либо старое общее значение.
pub fn effective_extra_total(extra_services: f64, items: &[ExtraItem]) -> f64 {
    if items.is_empty() {
        extra_services.max(0.0)
    } else {
        extra_items_total(items)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub id: i64,
    pub number: String,
    pub accepted_at: String,
    pub client_id: i64,
    pub item_name: String,
    pub serial_number: String,
    pub completeness: String,
    pub defect: String,
    pub condition_note: String,
    /// Стоимость ремонта. Для гарантийного приёма всегда 0.
    pub estimated_cost: f64,
    /// Итоговая оплата дополнительных услуг (для гарантии — единственная платная часть).
    pub extra_services: f64,
    /// Детализация дополнительных услуг (таблица «услуга — стоимость»).
    pub extra_items: Vec<ExtraItem>,
    pub prepayment: f64,
    pub is_warranty: bool,
    pub sale_date: Option<String>,
    pub warranty_months: i64,
    pub warranty_end_date: Option<String>,
    pub warranty_end_manual: bool,
    /// Плановая дата диагностики (по умолчанию дата приёма + срок диагностики).
    pub diagnostics_date: Option<String>,
    pub diagnostics_manual: bool,
    /// Дата выдачи изделия из ремонта (задаётся вручную или при выдаче).
    pub issued_at: Option<String>,
    /// Клиент проинформирован о готовности изделия к выдаче.
    pub client_informed: bool,
    /// Дата информирования клиента о готовности (ISO, ГГГГ-ММ-ДД).
    pub client_informed_at: Option<String>,
    /// Заявка на доставку (забор) техники в ремонт с адреса клиента.
    pub pickup_required: bool,
    pub pickup_address: String,
    pub pickup_date: Option<String>,
    pub pickup_time: String,
    pub courier: String,
    pub pickup_note: String,
    pub status: DocStatus,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

impl Document {
    pub fn total_cost(&self) -> f64 {
        self.estimated_cost + effective_extra_total(self.extra_services, &self.extra_items)
    }

    pub fn balance(&self) -> f64 {
        (self.total_cost() - self.prepayment).max(0.0)
    }

    /// Строки доп. услуг для печати: таблица, либо одна строка из старого общего поля.
    pub fn printable_extra_items(&self) -> Vec<ExtraItem> {
        if !self.extra_items.is_empty() {
            self.extra_items
                .iter()
                .filter(|i| !i.name.trim().is_empty() || i.amount.abs() > 0.0001)
                .cloned()
                .collect()
        } else if self.extra_services > 0.0001 {
            vec![ExtraItem {
                name: "Дополнительные услуги".to_string(),
                amount: self.extra_services,
            }]
        } else {
            Vec::new()
        }
    }

    /// Контроль срока гарантийного ремонта. Возвращает предупреждение, если
    /// срок подходит к концу (порог `warn_days` дней с даты приёма) или превышен.
    pub fn warranty_alert(&self, today: NaiveDate, warn_days: i64) -> Option<WarrantyAlert> {
        warranty_alert_at(&self.accepted_at, self.is_warranty, self.status, today, warn_days)
    }
}

/// Проверка срока гарантийного ремонта по дате приёма (ISO) и статусу.
pub fn warranty_alert_at(
    accepted_at_iso: &str,
    is_warranty: bool,
    status: DocStatus,
    today: NaiveDate,
    warn_days: i64,
) -> Option<WarrantyAlert> {
    if !is_warranty || matches!(status, DocStatus::Issued | DocStatus::Canceled) {
        return None;
    }
    let accepted = NaiveDate::parse_from_str(accepted_at_iso.trim(), "%Y-%m-%d").ok()?;
    let elapsed = (today - accepted).num_days();
    if elapsed < 0 {
        return None;
    }
    if elapsed > WARRANTY_REPAIR_MAX_DAYS {
        return Some(WarrantyAlert {
            overdue: true,
            elapsed,
            days: elapsed - WARRANTY_REPAIR_MAX_DAYS,
        });
    }
    let threshold = warn_days.clamp(1, WARRANTY_REPAIR_MAX_DAYS);
    if elapsed >= threshold {
        Some(WarrantyAlert {
            overdue: false,
            elapsed,
            days: WARRANTY_REPAIR_MAX_DAYS - elapsed,
        })
    } else {
        None
    }
}

/// Предупреждение по сроку гарантийного ремонта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarrantyAlert {
    /// true — срок превышен; false — срок подходит к концу.
    pub overdue: bool,
    /// Сколько дней прошло с даты приёма.
    pub elapsed: i64,
    /// Для просроченного — на сколько дней превышен срок; иначе — сколько дней осталось.
    pub days: i64,
}

impl WarrantyAlert {
    /// Короткая формулировка для списков и плашек.
    pub fn short_text(&self) -> String {
        if self.overdue {
            format!("срок превышен на {} дн.", self.days)
        } else if self.days <= 0 {
            "срок истекает сегодня".to_string()
        } else {
            format!("осталось {} дн.", self.days)
        }
    }

    /// Полное пояснение для баннера в карточке документа.
    pub fn full_text(&self) -> String {
        if self.overdue {
            format!(
                "Срок гарантийного ремонта превышен на {} дн.: прошло {} дн. с даты приёма при максимальном сроке {} дн.",
                self.days, self.elapsed, WARRANTY_REPAIR_MAX_DAYS
            )
        } else if self.days <= 0 {
            format!(
                "Срок гарантийного ремонта истекает сегодня: прошло {} дн. из {}.",
                self.elapsed, WARRANTY_REPAIR_MAX_DAYS
            )
        } else {
            format!(
                "Срок гарантийного ремонта истекает через {} дн.: прошло {} дн. из {}.",
                self.days, self.elapsed, WARRANTY_REPAIR_MAX_DAYS
            )
        }
    }
}

/// Комплектация указана обобщённо («полная», «полный», «полностью» и т. п.) —
/// нужно расписать, что именно передано вместе с изделием.
pub fn completeness_needs_details(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    let first = lower
        .split(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    ',' | '.' | ';' | ':' | '(' | ')' | '!' | '-' | '—' | '/'
                )
        })
        .find(|s| !s.is_empty())
        .unwrap_or("");
    matches!(
        first,
        "полная" | "полный" | "полное" | "полные" | "полн" | "полностью"
    )
}

/// Цифры абонентского номера (до 10): только цифры, без начального 7/8
/// (код страны или междугородний префикс).
fn phone_subscriber_digits(input: &str) -> Vec<char> {
    let mut digits: Vec<char> = input.chars().filter(|c| c.is_ascii_digit()).collect();
    if matches!(digits.first(), Some('7') | Some('8')) {
        digits.remove(0);
    }
    digits.truncate(10);
    digits
}

/// Маска телефона для ввода: +7 (XXX) XXX-XX-XX.
/// Префикс +7 подставляется автоматически; начальные 7/8 отбрасываются.
pub fn mask_phone(input: &str) -> String {
    let digits = phone_subscriber_digits(input);
    if digits.is_empty() {
        return String::new();
    }
    let mut out = String::from("+7 (");
    for (i, ch) in digits.iter().enumerate() {
        if i == 3 {
            out.push_str(") ");
        }
        if i == 6 || i == 8 {
            out.push('-');
        }
        out.push(*ch);
    }
    if digits.len() == 3 {
        out.push(')');
    }
    out
}

/// Нормализует телефон к виду «+7 (900) 123-45-67».
/// Принимает 10 цифр, 11 цифр с начальной 7/8, любые разделители.
/// Возвращает None, если номер неполный или некорректный.
pub fn normalize_phone(input: &str) -> Option<String> {
    let raw: Vec<char> = input.chars().filter(|c| c.is_ascii_digit()).collect();
    let ten: Vec<char> = match raw.len() {
        10 => raw,
        11 if matches!(raw[0], '7' | '8') => raw[1..].to_vec(),
        _ => return None,
    };
    let s: String = ten.iter().collect();
    Some(format!(
        "+7 ({}) {}-{}-{}",
        &s[0..3],
        &s[3..6],
        &s[6..8],
        &s[8..10]
    ))
}

/// Проверяет и нормализует телефон; при ошибке возвращает текст для пользователя.
pub fn validate_phone(input: &str) -> Result<String, String> {
    normalize_phone(input)
        .ok_or_else(|| "Укажите корректный номер телефона в формате +7 (999) 123-45-67.".to_string())
}

/// Документ готов к выдаче, но клиент ещё не проинформирован о готовности
/// (не установлен признак или не указана дата информирования).
pub fn ready_not_informed(doc: &Document) -> bool {
    let has_date = doc
        .client_informed_at
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    doc.status == DocStatus::Ready && !(doc.client_informed && has_date)
}

/// Продление гарантии на время ремонта (с даты приёма до даты выдачи).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarrantyExtension {
    /// Сколько дней изделие находилось (находится) в ремонте.
    pub repair_days: i64,
    /// Первоначальная дата окончания гарантии.
    pub original_end: Option<NaiveDate>,
    /// Дата окончания гарантии с учётом продления на время ремонта.
    pub extended_end: Option<NaiveDate>,
}

/// Считает продление гарантии: срок гарантии продлевается на число дней ремонта
/// (с даты приёма `accepted_iso` до даты окончания ремонта `end_date`).
pub fn warranty_extension(
    warranty_end_iso: Option<&str>,
    accepted_iso: &str,
    end_date: NaiveDate,
) -> Option<WarrantyExtension> {
    let accepted = NaiveDate::parse_from_str(accepted_iso.trim(), "%Y-%m-%d").ok()?;
    let repair_days = (end_date - accepted).num_days().max(0);
    let original_end = warranty_end_iso
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
    let extended_end = original_end.map(|d| d + Duration::days(repair_days));
    Some(WarrantyExtension {
        repair_days,
        original_end,
        extended_end,
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocumentInput {
    pub number: String,
    pub accepted_at: String,
    pub client_id: i64,
    pub item_name: String,
    pub serial_number: String,
    pub completeness: String,
    pub defect: String,
    pub condition_note: String,
    pub estimated_cost: f64,
    pub extra_services: f64,
    pub extra_items: Vec<ExtraItem>,
    pub prepayment: f64,
    pub is_warranty: bool,
    pub sale_date: Option<String>,
    pub warranty_months: i64,
    pub warranty_end_date: Option<String>,
    pub warranty_end_manual: bool,
    pub diagnostics_date: Option<String>,
    pub diagnostics_manual: bool,
    pub issued_at: Option<String>,
    pub client_informed: bool,
    pub client_informed_at: Option<String>,
    pub pickup_required: bool,
    pub pickup_address: String,
    pub pickup_date: Option<String>,
    pub pickup_time: String,
    pub courier: String,
    pub pickup_note: String,
    pub status: DocStatus,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DocumentWithClient {
    pub doc: Document,
    pub client: Client,
}

// ---------------------------------------------------------------------------
// Вложения (фото и документы)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    Photo,
    Document,
}

impl AttachmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Document => "document",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "photo" => Self::Photo,
            _ => Self::Document,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Photo => "Фото",
            Self::Document => "Документ",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub id: i64,
    pub document_id: i64,
    pub original_name: String,
    pub stored_name: String,
    pub kind: AttachmentKind,
    pub size: i64,
    pub added_at: String,
}

const PHOTO_EXTENSIONS: [&str; 10] = [
    "jpg", "jpeg", "png", "bmp", "gif", "webp", "tif", "tiff", "heic", "heif",
];

/// Определяет тип вложения по расширению файла.
pub fn attachment_kind_for_path(path: &Path) -> AttachmentKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if PHOTO_EXTENSIONS.contains(&ext.as_str()) {
        AttachmentKind::Photo
    } else {
        AttachmentKind::Document
    }
}

/// «12,4 КБ» / «2,35 МБ» для списка вложений.
pub fn format_file_size(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} Б")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} КБ", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} МБ", bytes as f64 / (1024.0 * 1024.0))
    }
}

// ---------------------------------------------------------------------------
// Печатная форма
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintTemplate {
    pub org_name: String,
    pub org_requisites: String,
    pub org_contact: String,
    pub doc_title: String,
    pub intro_text: String,
    pub terms_text: String,
    pub footer_text: String,
    pub signature_client: String,
    pub signature_executor: String,
    pub accent_hex: String,
    pub font_size: u8,
}

impl Default for PrintTemplate {
    fn default() -> Self {
        Self {
            org_name: "Сервисный центр «РемМастер»".to_string(),
            org_requisites: "ИНН 7700000000 · КПП 770001001 · ОГРН 1027700000000".to_string(),
            org_contact: "г. Москва, ул. Примерная, д. 1 · +7 (900) 000-00-00".to_string(),
            doc_title: "Квитанция о приёме товара в ремонт".to_string(),
            intro_text: "Настоящая квитанция подтверждает приём указанного ниже изделия на диагностику и ремонт. Заказчик согласен с условиями приёма, изложенными в настоящем документе.".to_string(),
            terms_text: "1. Срок диагностики — до 7 дней с даты приёма.\n2. Срок ремонта согласовывается с Заказчиком после диагностики.\n3. Срок гарантийного ремонта — не более 45 дней с даты приёма.\n4. Исполнитель не несёт ответственности за сохранность данных в памяти устройства.\n5. Гарантия на выполненные работы — 90 дней с даты выдачи.\n6. Невостребованное изделие хранится 60 дней.\n7. Заказчик даёт согласие на обработку и передачу своих персональных данных Исполнителю и в сервисный центр для оформления, диагностики и выполнения ремонта.".to_string(),
            footer_text: "Спасибо за обращение! По всем вопросам обращайтесь по телефону, указанному в шапке документа.".to_string(),
            signature_client: "Товар сдал (Заказчик)".to_string(),
            signature_executor: "Товар принял (Исполнитель)".to_string(),
            accent_hex: "#1D4ED8".to_string(),
            font_size: 10,
        }
    }
}

impl PrintTemplate {
    /// Приводит шаблон в безопасный вид перед сохранением и печатью.
    pub fn sanitized(mut self) -> Self {
        self.font_size = self.font_size.clamp(8, 15);
        if parse_hex_color(&self.accent_hex).is_none() {
            self.accent_hex = Self::default().accent_hex;
        } else {
            let (r, g, b) = parse_hex_color(&self.accent_hex).unwrap_or((29, 78, 216));
            self.accent_hex = format!("#{r:02X}{g:02X}{b:02X}");
        }
        if self.doc_title.trim().is_empty() {
            self.doc_title = Self::default().doc_title;
        }
        if self.org_name.trim().is_empty() {
            self.org_name = Self::default().org_name;
        }
        self
    }

    pub fn accent_rgb(&self) -> [u8; 3] {
        let (r, g, b) = parse_hex_color(&self.accent_hex).unwrap_or((29, 78, 216));
        [r, g, b]
    }
}

pub fn parse_hex_color(input: &str) -> Option<(u8, u8, u8)> {
    let s = input.trim().trim_start_matches('#');
    let (r, g, b) = if s.len() == 6 {
        (
            u8::from_str_radix(&s[0..2], 16).ok()?,
            u8::from_str_radix(&s[2..4], 16).ok()?,
            u8::from_str_radix(&s[4..6], 16).ok()?,
        )
    } else if s.len() == 3 {
        let r = u8::from_str_radix(&s[0..1], 16).ok()?;
        let g = u8::from_str_radix(&s[1..2], 16).ok()?;
        let b = u8::from_str_radix(&s[2..3], 16).ok()?;
        (r * 17, g * 17, b * 17)
    } else {
        return None;
    };
    Some((r, g, b))
}

pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

// ---------------------------------------------------------------------------
// Даты и деньги
// ---------------------------------------------------------------------------

pub const MONTHS_GENITIVE: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

pub fn today_iso() -> String {
    Local::now().date_naive().format("%Y-%m-%d").to_string()
}

pub fn add_days_iso(iso: &str, days: i64) -> String {
    match NaiveDate::parse_from_str(iso, "%Y-%m-%d") {
        Ok(date) => (date + Duration::days(days)).format("%Y-%m-%d").to_string(),
        Err(_) => iso.to_string(),
    }
}

/// Прибавляет месяцы к дате ISO (ГГГГ-ММ-ДД). Если день месяца выходит за
/// пределы нового месяца, берётся последний день (31.01 + 1 мес. = 28/29.02).
pub fn add_months_iso(iso: &str, months: i64) -> Option<String> {
    if !(0..=MAX_WARRANTY_MONTHS).contains(&months) {
        return None;
    }
    let date = NaiveDate::parse_from_str(iso, "%Y-%m-%d").ok()?;
    date.checked_add_months(Months::new(months as u32))
        .map(|d| d.format("%Y-%m-%d").to_string())
}

/// Разделитель даты в коротком формате согласно региональным настройкам Windows
/// (например, «.» для ru-RU, «/» для en-US). По умолчанию — «.».
pub fn system_date_separator() -> char {
    static SEP: OnceLock<char> = OnceLock::new();
    *SEP.get_or_init(query_system_date_separator)
}

#[cfg(windows)]
fn query_system_date_separator() -> char {
    use windows_sys::Win32::Globalization::{GetLocaleInfoW, LOCALE_SDATE, LOCALE_USER_DEFAULT};
    let mut buf = [0u16; 8];
    let len = unsafe {
        GetLocaleInfoW(
            LOCALE_USER_DEFAULT,
            LOCALE_SDATE,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    if len > 1 {
        if let Some(ch) = char::from_u32(buf[0] as u32) {
            if matches!(ch, '.' | '/' | '-') {
                return ch;
            }
        }
    }
    '.'
}

#[cfg(not(windows))]
fn query_system_date_separator() -> char {
    '.'
}

/// Короткая дата с разделителем по системным настройкам: 28.12.2026 (или 28/12/2026).
pub fn format_date_short(date: NaiveDate) -> String {
    let sep = system_date_separator();
    format!(
        "{:02}{sep}{:02}{sep}{:04}",
        date.day(),
        date.month(),
        date.year()
    )
}

/// Маска ввода даты: оставляет до 8 цифр и расставляет разделители
/// (01012026 → 01.01.2026; неполный ввод — 010 → 01.0).
pub fn mask_date_digits(input: &str, sep: char) -> String {
    let digits: Vec<char> = input
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(8)
        .collect();
    let mut out = String::with_capacity(10);
    for (i, ch) in digits.iter().enumerate() {
        out.push(*ch);
        if (i == 1 || i == 3) && i + 1 < digits.len() {
            out.push(sep);
        }
    }
    out
}

/// Проверяет, что последовательность цифр даты (до 8) — допустимая дата
/// или корректное начало её ввода: день 01–31, месяц 01–12, существующий день месяца.
pub fn date_digits_prefix_ok(digits: &[char]) -> bool {
    if digits.len() > 8 || !digits.iter().all(|c| c.is_ascii_digit()) {
        return false;
    }
    if digits.is_empty() {
        return true;
    }
    let num = |i: usize| digits[i].to_digit(10).unwrap_or(0);
    if num(0) > 3 {
        return false;
    }
    if digits.len() >= 2 {
        let day = num(0) * 10 + num(1);
        if !(1..=31).contains(&day) {
            return false;
        }
    }
    if digits.len() >= 3 && num(2) > 1 {
        return false;
    }
    if digits.len() >= 4 {
        let month = num(2) * 10 + num(3);
        if !(1..=12).contains(&month) {
            return false;
        }
    }
    if digits.len() == 8 {
        let s: String = digits.iter().collect();
        let day: u32 = s[0..2].parse().unwrap_or(0);
        let month: u32 = s[2..4].parse().unwrap_or(0);
        let year: i32 = s[4..8].parse().unwrap_or(0);
        if NaiveDate::from_ymd_opt(year, month, day).is_none() {
            return false;
        }
    }
    true
}

/// Обрабатывает ввод в поле даты: оставляет цифры, отсекает невозможные даты
/// (32.13.2026, 31.02.2026 и т. п.) и расставляет разделители.
/// Если новые цифры делают дату невозможной, возвращается прежнее значение.
pub fn accept_date_input(old: &str, new: &str, sep: char) -> String {
    let old_digits: Vec<char> = old.chars().filter(|c| c.is_ascii_digit()).collect();
    let new_digits: Vec<char> = new
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(8)
        .collect();
    if new_digits.len() <= old_digits.len() {
        // Удаление или ввод разделителей — просто переформатируем.
        return mask_date_digits(new, sep);
    }
    if date_digits_prefix_ok(&new_digits) {
        mask_date_digits(new, sep)
    } else {
        mask_date_digits(old, sep)
    }
}

/// Нормализует введённую дату при завершении ввода: год из двух цифр
/// дополняется до четырёх (010126 → 01.01.2026; 26 → 2026, 99 → 1999).
pub fn normalize_date_input(input: &str, sep: char) -> String {
    let digits: Vec<char> = input.chars().filter(|c| c.is_ascii_digit()).collect();
    match digits.len() {
        6 => {
            let yy: i32 = digits[4..6].iter().collect::<String>().parse().unwrap_or(0);
            let yyyy = if yy < 70 { 2000 + yy } else { 1900 + yy };
            let mut full: Vec<char> = digits[..4].to_vec();
            full.extend(yyyy.to_string().chars());
            let full_str: String = full.iter().collect();
            mask_date_digits(&full_str, sep)
        }
        8 => {
            let full_str: String = digits.iter().collect();
            mask_date_digits(&full_str, sep)
        }
        _ => mask_date_digits(input, sep),
    }
}

/// Состояние поля даты при вводе.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateInputStatus {
    Empty,
    Incomplete,
    Valid(NaiveDate),
    Invalid,
}

/// Проверяет введённую дату: полная (8 цифр, или 6 цифр с годом из двух цифр)
/// и существующая в календаре — Valid; недописанная — Incomplete; мусор — Invalid.
pub fn date_input_status(input: &str) -> DateInputStatus {
    let s = input.trim();
    if s.is_empty() {
        return DateInputStatus::Empty;
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == '/' || c == '-')
    {
        return DateInputStatus::Invalid;
    }
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    match digits {
        0 => DateInputStatus::Empty,
        6 | 8 => match parse_ru_date(s) {
            Some(d) => DateInputStatus::Valid(d),
            None => DateInputStatus::Invalid,
        },
        _ => DateInputStatus::Incomplete,
    }
}

/// Шаблон быстрого ввода даты (кнопка в календаре).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuickDatePreset {
    pub label: &'static str,
    pub date: NaiveDate,
}

/// Набор шаблонов для быстрого ввода даты относительно сегодняшнего дня.
pub fn quick_date_presets(today: NaiveDate) -> Vec<QuickDatePreset> {
    let mut out = vec![
        QuickDatePreset {
            label: "Сегодня",
            date: today,
        },
        QuickDatePreset {
            label: "Завтра",
            date: today + Duration::days(1),
        },
    ];
    for (label, days) in [
        ("+3 дня", 3_i64),
        ("+7 дней", 7),
        ("+14 дней", 14),
        ("+30 дней", 30),
        ("+45 дней", 45),
    ] {
        out.push(QuickDatePreset {
            label,
            date: today + Duration::days(days),
        });
    }
    let next_month = if today.month() == 12 {
        NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1)
    };
    if let Some(nm) = next_month {
        out.push(QuickDatePreset {
            label: "1-е след. мес.",
            date: nm,
        });
    }
    out
}

/// Дата диагностики в коротком формате: дата приёма + срок в днях.
pub fn auto_diagnostics_dots(accepted_text: &str, days: i64) -> String {
    match parse_ru_date(accepted_text) {
        Some(d) => format_date_short(d + Duration::days(days.clamp(1, MAX_DIAGNOSTICS_DAYS))),
        None => String::new(),
    }
}

/// Дата окончания гарантии в формате ДД.ММ.ГГГГ: дата продажи + срок в месяцах.
pub fn auto_warranty_end_dots(sale_text: &str, months_text: &str) -> String {
    let Some(sale) = parse_ru_date(sale_text) else {
        return String::new();
    };
    let Ok(months) = months_text.trim().parse::<i64>() else {
        return String::new();
    };
    if !(1..=MAX_WARRANTY_MONTHS).contains(&months) {
        return String::new();
    }
    add_months_iso(&sale.format("%Y-%m-%d").to_string(), months)
        .map(|iso| iso_to_dots(&iso))
        .unwrap_or_default()
}

/// Понимает форматы ДД.ММ.ГГГГ, ДД.ММ.ГГ и ГГГГ-ММ-ДД с разделителями «.», «/», «-».
pub fn parse_ru_date(input: &str) -> Option<NaiveDate> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let normalized = s.replace(['/', '-'], ".");
    // Сначала формат с годом из двух цифр: иначе «%Y» разберёт «26» как 0026 год.
    for fmt in ["%d.%m.%y", "%d.%m.%Y", "%Y.%m.%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(&normalized, fmt) {
            return Some(date);
        }
    }
    None
}

pub fn iso_to_dots(iso: &str) -> String {
    NaiveDate::parse_from_str(iso, "%Y-%m-%d")
        .map(format_date_short)
        .unwrap_or_else(|_| iso.to_string())
}

pub fn format_date_long(iso: &str) -> String {
    match NaiveDate::parse_from_str(iso, "%Y-%m-%d") {
        Ok(date) => format!(
            "{} {} {} г.",
            date.format("%d").to_string().trim_start_matches('0'),
            MONTHS_GENITIVE[(date.format("%m").to_string().parse::<usize>().unwrap_or(1) - 1).min(11)],
            date.format("%Y")
        ),
        Err(_) => iso.to_string(),
    }
}

/// Разбирает сумму в рублях. Пустая строка — ноль. Допускает пробелы, «₽» и запятую.
pub fn parse_money(input: &str) -> Option<f64> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{00A0}' && *c != '\u{202F}' && *c != '₽')
        .collect();
    let normalized = cleaned.replace(',', ".");
    if normalized.is_empty() {
        return Some(0.0);
    }
    let value: f64 = normalized.parse().ok()?;
    if !value.is_finite() || value < 0.0 || value > 9_999_999_999.0 {
        return None;
    }
    Some((value * 100.0).round() / 100.0)
}

pub fn format_plain_money(value: f64) -> String {
    if (value - value.round()).abs() < 0.005 {
        format!("{:.0}", value.round())
    } else {
        let s = format!("{:.2}", value);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn group_thousands(digits: &str) -> String {
    let mut out = String::new();
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push('\u{00A0}');
        }
        out.push(ch);
    }
    out
}

/// «1 500 ₽» или «1 500,50 ₽».
pub fn format_money(value: f64) -> String {
    let negative = value < 0.0;
    let abs = value.abs();
    let rounded = (abs * 100.0).round() / 100.0;
    let int_part = rounded.trunc() as i64;
    let frac = ((rounded - int_part as f64) * 100.0).round() as i64;
    let grouped = group_thousands(&int_part.to_string());
    let sign = if negative { "−" } else { "" };
    if frac == 0 {
        format!("{sign}{grouped}\u{00A0}₽")
    } else {
        format!("{sign}{grouped},{frac:02}\u{00A0}₽")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_roundtrip() {
        assert_eq!(parse_money("1 500,50"), Some(1500.5));
        assert_eq!(parse_money("1500.5 руб"), None);
        assert_eq!(parse_money("1500.5"), Some(1500.5));
        assert_eq!(parse_money(""), Some(0.0));
        assert_eq!(parse_money("-5"), None);
        assert_eq!(format_money(1500.0), "1\u{00A0}500\u{00A0}₽");
        assert_eq!(format_money(1500.5), "1\u{00A0}500,50\u{00A0}₽");
    }

    #[test]
    fn dates_parse() {
        assert_eq!(parse_ru_date("28.12.2026").unwrap().to_string(), "2026-12-28");
        assert_eq!(parse_ru_date("2026-12-28").unwrap().to_string(), "2026-12-28");
        assert!(parse_ru_date("31.02.2026").is_none());
        assert_eq!(format_date_long("2026-12-28"), "28 декабря 2026 г.");
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex_color("#1d4ed8"), Some((29, 78, 216)));
        assert_eq!(parse_hex_color("fff"), Some((255, 255, 255)));
        assert_eq!(rgb_to_hex([29, 78, 216]), "#1D4ED8");
    }

    #[test]
    fn warranty_end_date_calculation() {
        assert_eq!(add_months_iso("2026-01-15", 12).as_deref(), Some("2027-01-15"));
        assert_eq!(add_months_iso("2026-01-31", 1).as_deref(), Some("2026-02-28"));
        assert_eq!(add_months_iso("2028-01-31", 1).as_deref(), Some("2028-02-29"));
        assert_eq!(add_months_iso("2026-12-28", 24).as_deref(), Some("2028-12-28"));
        assert_eq!(add_months_iso("not-a-date", 12), None);
        assert_eq!(add_months_iso("2026-01-15", 0), Some("2026-01-15".to_string()));
        assert_eq!(add_months_iso("2026-01-15", -1), None);
    }

    fn warranty_doc(accepted_at: &str, status: DocStatus) -> Document {
        Document {
            id: 1,
            number: "2026-0001".into(),
            accepted_at: accepted_at.into(),
            client_id: 1,
            item_name: "Смартфон".into(),
            serial_number: String::new(),
            completeness: String::new(),
            defect: String::new(),
            condition_note: String::new(),
            estimated_cost: 0.0,
            extra_services: 500.0,
            extra_items: vec![],
            prepayment: 100.0,
            issued_at: None,
            client_informed: false,
            client_informed_at: None,
            is_warranty: true,
            sale_date: Some("2026-01-01".into()),
            warranty_months: 12,
            warranty_end_date: Some("2027-01-01".into()),
            warranty_end_manual: false,
            diagnostics_date: None,
            diagnostics_manual: false,
            pickup_required: false,
            pickup_address: String::new(),
            pickup_date: None,
            pickup_time: String::new(),
            courier: String::new(),
            pickup_note: String::new(),
            status,
            notes: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn auto_dates_helpers() {
        assert_eq!(auto_diagnostics_dots("28.12.2026", 7), "04.01.2027");
        assert_eq!(auto_diagnostics_dots("28.12.2026", 10), "07.01.2027");
        assert_eq!(auto_diagnostics_dots("не дата", 7), "");
        assert_eq!(auto_warranty_end_dots("15.01.2026", "12"), "15.01.2027");
        assert_eq!(auto_warranty_end_dots("31.01.2026", "1"), "28.02.2026");
        assert_eq!(auto_warranty_end_dots("15.01.2026", "0"), "");
        assert_eq!(auto_warranty_end_dots("", "12"), "");
    }

    #[test]
    fn warranty_alert_thresholds() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let date_days_ago = |days: i64| add_days_iso("2026-12-28", -days);

        // Обычный платный документ не даёт предупреждений.
        let mut paid = warranty_doc(&date_days_ago(50), DocStatus::Repair);
        paid.is_warranty = false;
        assert!(paid.warranty_alert(today, 40).is_none());

        // До порога предупреждений нет.
        assert!(warranty_doc(&date_days_ago(39), DocStatus::Repair)
            .warranty_alert(today, 40)
            .is_none());

        // На 40-й день — приближение, осталось 5 дней.
        let a = warranty_doc(&date_days_ago(40), DocStatus::Repair)
            .warranty_alert(today, 40)
            .unwrap();
        assert!(!a.overdue);
        assert_eq!((a.elapsed, a.days), (40, 5));
        assert!(a.full_text().contains("через 5 дн."));

        // На 45-й день срок ещё не превышен, но осталось 0 дней.
        let a = warranty_doc(&date_days_ago(45), DocStatus::Ready)
            .warranty_alert(today, 40)
            .unwrap();
        assert!(!a.overdue);
        assert_eq!((a.elapsed, a.days), (45, 0));
        assert!(a.full_text().contains("истекает сегодня"));

        // С 46-го дня — превышение.
        let a = warranty_doc(&date_days_ago(46), DocStatus::Repair)
            .warranty_alert(today, 40)
            .unwrap();
        assert!(a.overdue);
        assert_eq!((a.elapsed, a.days), (46, 1));

        // Закрытые документы не контролируются.
        assert!(warranty_doc(&date_days_ago(60), DocStatus::Issued)
            .warranty_alert(today, 40)
            .is_none());
        assert!(warranty_doc(&date_days_ago(60), DocStatus::Canceled)
            .warranty_alert(today, 40)
            .is_none());

        // Настраиваемый порог: 35 дней.
        assert!(warranty_doc(&date_days_ago(36), DocStatus::Repair)
            .warranty_alert(today, 35)
            .is_some());
    }

    #[test]
    fn balance_includes_extra_services() {
        let doc = warranty_doc("2026-12-28", DocStatus::Accepted);
        assert_eq!(doc.total_cost(), 500.0);
        assert_eq!(doc.balance(), 400.0);
    }

    #[test]
    fn attachment_kind_by_extension() {
        assert_eq!(attachment_kind_for_path(Path::new("Фото.JPG")), AttachmentKind::Photo);
        assert_eq!(attachment_kind_for_path(Path::new("scan.png")), AttachmentKind::Photo);
        assert_eq!(attachment_kind_for_path(Path::new("чек.pdf")), AttachmentKind::Document);
        assert_eq!(attachment_kind_for_path(Path::new("без расширения")), AttachmentKind::Document);
    }

    #[test]
    fn date_mask_and_system_separator() {
        let sep = system_date_separator();
        assert!(matches!(sep, '.' | '/' | '-'));
        let full = format!("01{0}01{0}2026", sep);
        assert_eq!(mask_date_digits("01012026", sep), full);
        assert_eq!(mask_date_digits("01.01.2026", sep), full);
        assert_eq!(mask_date_digits("0101202699", sep), full);
        assert_eq!(mask_date_digits("010", sep), format!("01{0}0", sep));
        assert_eq!(mask_date_digits("01", sep), "01");
        assert_eq!(mask_date_digits("abc", sep), "");
        assert_eq!(parse_ru_date("28/12/2026"), NaiveDate::from_ymd_opt(2026, 12, 28));
        assert_eq!(parse_ru_date("28-12-2026"), NaiveDate::from_ymd_opt(2026, 12, 28));
        assert_eq!(parse_ru_date("2026-12-28"), NaiveDate::from_ymd_opt(2026, 12, 28));
        assert_eq!(iso_to_dots("2026-12-28"), format!("28{0}12{0}2026", sep));
        assert_eq!(
            auto_diagnostics_dots("28.12.2026", 7),
            format!("04{0}01{0}2027", sep)
        );
    }

    #[test]
    fn date_input_validation_and_short_year() {
        let sep = '.';
        // Невозможные даты отсекаются ещё при вводе.
        assert_eq!(accept_date_input("", "4", sep), "");
        assert_eq!(accept_date_input("", "01012026", sep), "01.01.2026");
        assert!(date_digits_prefix_ok(&"32012026".chars().collect::<Vec<_>>()) == false);
        assert!(date_digits_prefix_ok(&"31022026".chars().collect::<Vec<_>>()) == false);
        assert!(date_digits_prefix_ok(&"29022024".chars().collect::<Vec<_>>()) == true);
        assert!(date_digits_prefix_ok(&"01012026".chars().collect::<Vec<_>>()) == true);
        assert_eq!(accept_date_input("01.01.2026", "01.01.20262", sep), "01.01.2026");
        assert_eq!(accept_date_input("", "31022026", sep), "");
        // Год из двух цифр дополняется до четырёх.
        assert_eq!(normalize_date_input("01.01.26", sep), "01.01.2026");
        assert_eq!(normalize_date_input("311226", sep), "31.12.2026");
        assert_eq!(normalize_date_input("01.01.99", sep), "01.01.1999");
        assert_eq!(normalize_date_input("01.01.2026", sep), "01.01.2026");
        assert_eq!(normalize_date_input("01.0", sep), "01.0");
        // parse_ru_date понимает короткий год.
        assert_eq!(parse_ru_date("01.01.26"), NaiveDate::from_ymd_opt(2026, 1, 1));
        // Статусы поля даты.
        assert_eq!(date_input_status(""), DateInputStatus::Empty);
        assert_eq!(date_input_status("01.0"), DateInputStatus::Incomplete);
        assert_eq!(
            date_input_status("01.01.26"),
            DateInputStatus::Valid(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())
        );
        assert_eq!(
            date_input_status("01.01.2026"),
            DateInputStatus::Valid(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())
        );
        assert_eq!(date_input_status("31.02.2026"), DateInputStatus::Invalid);
        assert_eq!(date_input_status("привет"), DateInputStatus::Invalid);
    }

    #[test]
    fn quick_date_presets_cover_common_terms() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let presets = quick_date_presets(today);
        let find = |label: &str| presets.iter().find(|p| p.label == label).map(|p| p.date);
        assert_eq!(find("Сегодня"), Some(today));
        assert_eq!(find("Завтра"), NaiveDate::from_ymd_opt(2026, 12, 29));
        assert_eq!(find("+7 дней"), NaiveDate::from_ymd_opt(2027, 1, 4));
        assert_eq!(find("+45 дней"), NaiveDate::from_ymd_opt(2027, 2, 11));
        assert_eq!(find("1-е след. мес."), NaiveDate::from_ymd_opt(2027, 1, 1));
        let mid = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(
            quick_date_presets(mid)
                .iter()
                .find(|p| p.label == "1-е след. мес.")
                .map(|p| p.date),
            NaiveDate::from_ymd_opt(2027, 1, 1)
        );
    }

    #[test]
    fn completeness_generic_word_detection() {
        for text in [
            "полная",
            "Полная",
            "  полный ",
            "полн.",
            "Полная комплектация",
            "полная, с документами",
            "ПОЛНОСТЬЮ",
            "полное",
        ] {
            assert!(completeness_needs_details(text), "должно быть true: {text:?}");
        }
        for text in ["", "Неполная", "полноценная комплектация", "Телефон, кабель, чек", "половина"] {
            assert!(!completeness_needs_details(text), "должно быть false: {text:?}");
        }
    }

    #[test]
    fn phone_mask_normalization_and_validation() {
        // Маска ввода.
        assert_eq!(mask_phone(""), "");
        assert_eq!(mask_phone("8"), "");
        assert_eq!(mask_phone("9"), "+7 (9");
        assert_eq!(mask_phone("900"), "+7 (900)");
        assert_eq!(mask_phone("9001"), "+7 (900) 1");
        assert_eq!(mask_phone("900123"), "+7 (900) 123");
        assert_eq!(mask_phone("9001234"), "+7 (900) 123-4");
        assert_eq!(mask_phone("9001234567"), "+7 (900) 123-45-67");
        assert_eq!(mask_phone("8 900 123-45-67"), "+7 (900) 123-45-67");
        assert_eq!(mask_phone("+7 (900) 123-45-67"), "+7 (900) 123-45-67");
        assert_eq!(mask_phone("79001234567999"), "+7 (900) 123-45-67");
        // Нормализация.
        assert_eq!(
            normalize_phone("+7 (900) 123-45-67").as_deref(),
            Some("+7 (900) 123-45-67")
        );
        assert_eq!(
            normalize_phone("8 900 123 45 67").as_deref(),
            Some("+7 (900) 123-45-67")
        );
        assert_eq!(
            normalize_phone("9001234567").as_deref(),
            Some("+7 (900) 123-45-67")
        );
        assert_eq!(
            normalize_phone("+7 916 245-18-32").as_deref(),
            Some("+7 (916) 245-18-32")
        );
        assert_eq!(normalize_phone("12345"), None);
        assert_eq!(normalize_phone(""), None);
        assert_eq!(normalize_phone("+7 (900) 123-45"), None);
        assert_eq!(normalize_phone("+1 (900) 123-45-67"), None);
        // Валидация.
        let err = validate_phone("123").unwrap_err();
        assert!(err.contains("+7 (999) 123-45-67"));
        assert_eq!(
            validate_phone("8 (900) 123-45-67").unwrap(),
            "+7 (900) 123-45-67"
        );
    }

    #[test]
    fn ready_not_informed_detection() {
        let mut doc = warranty_doc("2026-12-28", DocStatus::Ready);
        // Готов к выдаче, признак и дата не установлены — нужно уведомление.
        assert!(ready_not_informed(&doc));
        // Установлен только признак без даты — всё ещё не проинформирован.
        doc.client_informed = true;
        assert!(ready_not_informed(&doc));
        // Дата без признака — тоже.
        doc.client_informed = false;
        doc.client_informed_at = Some("2026-12-29".into());
        assert!(ready_not_informed(&doc));
        // Признак и дата установлены — уведомление не нужно.
        doc.client_informed = true;
        assert!(!ready_not_informed(&doc));
        // Другие статусы не контролируются, даже если информирование не отмечено.
        for status in [
            DocStatus::PickupRequested,
            DocStatus::Accepted,
            DocStatus::Repair,
            DocStatus::Issued,
            DocStatus::Canceled,
        ] {
            let mut d = warranty_doc("2026-12-28", status);
            d.client_informed = false;
            d.client_informed_at = None;
            assert!(!ready_not_informed(&d), "статус {:?}", status);
        }
    }

    #[test]
    fn statuses_are_six_and_legacy_values_map_to_remaining() {
        assert_eq!(DocStatus::ALL.len(), 6);
        let labels: Vec<&str> = DocStatus::ALL.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            ["Оформлена заявка", "Принят", "В ремонте", "Готов к выдаче", "Выдан", "Отменён"]
        );
        for status in DocStatus::ALL {
            assert_eq!(DocStatus::from_db(status.as_str()), status);
        }
        // Значения удалённых статусов из старых баз не теряются и не сбрасываются в «Принят» без нужды.
        assert_eq!(DocStatus::from_db("diagnostics"), DocStatus::Accepted);
        assert_eq!(DocStatus::from_db("waiting_parts"), DocStatus::Repair);
    }

    #[test]
    fn default_terms_include_personal_data_consent() {
        let terms = PrintTemplate::default().terms_text;
        assert!(terms.contains("персональных данных"));
        assert!(terms.contains("согласие"));
        // Продление гарантии указывается только в акте выдачи, в условиях его нет.
        assert!(!terms.contains("продлевается"));
        assert!(!terms.contains("8."));
    }

    #[test]
    fn warranty_extension_adds_repair_days() {
        let end_date = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let ext = warranty_extension(Some("2027-01-15"), "2026-12-20", end_date).unwrap();
        assert_eq!(ext.repair_days, 10);
        assert_eq!(ext.original_end, NaiveDate::from_ymd_opt(2027, 1, 15));
        assert_eq!(ext.extended_end, NaiveDate::from_ymd_opt(2027, 1, 25));
        // Без даты окончания гарантии продление всё равно считается.
        let ext = warranty_extension(None, "2026-12-20", end_date).unwrap();
        assert_eq!(ext.repair_days, 10);
        assert_eq!(ext.extended_end, None);
        // Некорректная дата приёма — продление не рассчитывается.
        assert!(warranty_extension(Some("2027-01-15"), "not-a-date", end_date).is_none());
    }

    #[test]
    fn extra_items_total_and_printable() {
        let items = vec![
            ExtraItem { name: "Настройка".into(), amount: 500.0 },
            ExtraItem { name: "Доставка".into(), amount: 350.5 },
        ];
        assert_eq!(extra_items_total(&items), 850.5);
        assert_eq!(effective_extra_total(100.0, &items), 850.5);
        assert_eq!(effective_extra_total(100.0, &[]), 100.0);
        let mut doc = warranty_doc("2026-12-28", DocStatus::Repair);
        doc.extra_services = 120.0;
        assert_eq!(doc.printable_extra_items().len(), 1);
        assert_eq!(doc.total_cost(), 120.0);
        doc.extra_items = items;
        assert_eq!(doc.printable_extra_items().len(), 2);
        assert_eq!(doc.total_cost(), 850.5);
    }
}
