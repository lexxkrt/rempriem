use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local};
use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, Context, CornerRadius, CursorIcon, Frame, Id,
    Label, Layout, Order, RichText, Sense, Shadow, SidePanel, Stroke, StrokeKind,
    Ui, Vec2,
};

use crate::db::Database;
use crate::models::*;
use crate::pages;
use crate::receipt;
use crate::receipt_pdf;
use crate::theme::{self, font_medium, font_regular, font_semibold, mix, Palette};
use crate::updater::{self, UpdateMsg, UpdateStatus};
use crate::widgets::{self, Btn, BtnKind};

// ---------------------------------------------------------------------------
// Пути и системные операции
// ---------------------------------------------------------------------------

pub fn app_data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("REMPRIEM_DATA_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("RemPriem");
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("RemPriem");
        }
    }
    PathBuf::from("rempriem-data")
}

/// Сколько автоматических резервных копий хранить (после каждого сохранения документа).
pub const AUTO_BACKUP_KEEP: usize = 7;

/// Папка автоматических резервных копий (рядом с базой данных).
pub fn auto_backup_dir() -> PathBuf {
    app_data_dir().join("backups")
}

pub fn documents_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            let docs = PathBuf::from(profile).join("Documents");
            if docs.exists() {
                return docs;
            }
        }
    }
    app_data_dir().join("Documents")
}

#[cfg(windows)]
pub fn shell_open_path(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |s: &std::ffi::OsStr| -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    };
    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file = wide(path.as_os_str());
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (result as isize) > 32 {
        Ok(())
    } else {
        Err(format!(
            "Не удалось открыть «{}» (код {}).",
            path.display(),
            result as isize
        ))
    }
}

#[cfg(not(windows))]
pub fn shell_open_path(path: &Path) -> Result<(), String> {
    let status = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(path).status()
    } else {
        std::process::Command::new("xdg-open").arg(path).status()
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        _ => Err(format!("Не удалось открыть «{}».", path.display())),
    }
}

fn safe_file_stem(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "document".to_string()
    } else {
        trimmed
    }
}

/// Записывает PDF квитанции в папку выгрузок приложения и возвращает путь к файлу.
pub fn write_temp_receipt(
    doc: &DocumentWithClient,
    template: &PrintTemplate,
) -> Result<PathBuf, String> {
    let dir = app_data_dir().join("exports");
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку для печати: {e}"))?;
    let name = format!(
        "Квитанция-{}-{}.pdf",
        doc.doc.id.max(0),
        safe_file_stem(&doc.doc.number)
    );
    let path = dir.join(name);
    receipt_pdf::write_receipt_pdf(&path, doc, template)
        .map_err(|e| format!("Не удалось подготовить PDF квитанции: {e}"))?;
    Ok(path)
}

/// Записывает PDF акта выдачи из ремонта в папку выгрузок приложения.
pub fn write_temp_issue_form(
    doc: &DocumentWithClient,
    template: &PrintTemplate,
) -> Result<PathBuf, String> {
    let dir = app_data_dir().join("exports");
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку для печати: {e}"))?;
    let name = format!(
        "Выдача-{}-{}.pdf",
        doc.doc.id.max(0),
        safe_file_stem(&doc.doc.number)
    );
    let path = dir.join(name);
    receipt_pdf::write_issue_pdf(&path, doc, template)
        .map_err(|e| format!("Не удалось подготовить акт выдачи: {e}"))?;
    Ok(path)
}

// ---------------------------------------------------------------------------
// Вспомогательные структуры состояния
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Documents,
    DocumentEdit,
    Clients,
    Template,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
}

impl ToastKind {
    fn duration(self) -> Duration {
        match self {
            Self::Success => Duration::from_millis(4200),
            Self::Info => Duration::from_millis(5200),
            Self::Error => Duration::from_millis(7500),
        }
    }
}

pub struct Toast {
    pub kind: ToastKind,
    pub message: String,
    pub created: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct ClientFormState {
    pub id: Option<i64>,
    pub full_name: String,
    pub phone: String,
    pub address: String,
    pub error: Option<String>,
}

impl ClientFormState {
    pub fn from_client(c: &Client) -> Self {
        Self {
            id: Some(c.id),
            full_name: c.full_name.clone(),
            // Телефон показываем в едином формате +7 (XXX) XXX-XX-XX.
            phone: normalize_phone(&c.phone).unwrap_or_else(|| c.phone.clone()),
            address: c.address.clone(),
            error: None,
        }
    }

    pub fn to_input(&self) -> ClientInput {
        ClientInput {
            full_name: self.full_name.trim().to_string(),
            phone: normalize_phone(&self.phone)
                .unwrap_or_else(|| self.phone.trim().to_string()),
            address: self.address.trim().to_string(),
        }
    }
}

/// Строка таблицы дополнительных услуг в форме документа.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtraItemDraft {
    pub name: String,
    pub amount_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DocSnapshot {
    pub number: String,
    pub accepted_at: String,
    pub client_id: Option<i64>,
    pub item_name: String,
    pub serial_number: String,
    pub completeness: String,
    pub defect: String,
    pub condition_note: String,
    pub cost_text: String,
    pub extra_items: Vec<ExtraItemDraft>,
    pub prepay_text: String,
    pub is_warranty: bool,
    pub sale_date: String,
    pub warranty_months_text: String,
    pub warranty_end_text: String,
    pub warranty_end_manual: bool,
    pub diagnostics_text: String,
    pub diagnostics_manual: bool,
    pub issued_text: String,
    pub client_informed: bool,
    /// Дата информирования клиента о готовности (ДД.ММ.ГГГГ).
    pub informed_text: String,
    pub pickup_required: bool,
    pub pickup_address: String,
    pub pickup_date: String,
    pub pickup_time: String,
    pub courier: String,
    pub pickup_note: String,
    pub status: DocStatus,
    pub notes: String,
}

#[derive(Clone, Debug)]
pub struct DocFormState {
    pub id: Option<i64>,
    pub number: String,
    pub accepted_at: String,
    pub client_id: Option<i64>,
    pub item_name: String,
    pub serial_number: String,
    pub completeness: String,
    pub defect: String,
    pub condition_note: String,
    pub cost_text: String,
    /// Таблица дополнительных услуг: наименование и стоимость (текстом).
    pub extra_items: Vec<ExtraItemDraft>,
    pub prepay_text: String,
    pub is_warranty: bool,
    pub sale_date: String,
    pub warranty_months_text: String,
    pub warranty_end_text: String,
    pub warranty_end_manual: bool,
    pub diagnostics_text: String,
    pub diagnostics_manual: bool,
    pub issued_text: String,
    pub client_informed: bool,
    /// Дата информирования клиента о готовности (ДД.ММ.ГГГГ).
    pub informed_text: String,
    pub pickup_required: bool,
    pub pickup_address: String,
    pub pickup_date: String,
    pub pickup_time: String,
    pub courier: String,
    pub pickup_note: String,
    pub status: DocStatus,
    pub notes: String,
    pub error: Option<String>,
    pub initial: DocSnapshot,
}

impl DocFormState {
    pub fn new_blank(
        number: String,
        accepted_at: String,
        diagnostics_days: i64,
        last_courier: &str,
    ) -> Self {
        let diag = auto_diagnostics_dots(&accepted_at, diagnostics_days);
        let mut form = Self {
            id: None,
            number,
            accepted_at,
            client_id: None,
            item_name: String::new(),
            serial_number: String::new(),
            completeness: String::new(),
            defect: String::new(),
            condition_note: String::new(),
            cost_text: String::new(),
            extra_items: Vec::new(),
            prepay_text: String::new(),
            is_warranty: false,
            sale_date: String::new(),
            warranty_months_text: DEFAULT_WARRANTY_MONTHS.to_string(),
            warranty_end_text: String::new(),
            warranty_end_manual: false,
            diagnostics_text: diag,
            diagnostics_manual: false,
            issued_text: String::new(),
            client_informed: false,
            informed_text: String::new(),
            pickup_required: false,
            pickup_address: String::new(),
            pickup_date: String::new(),
            pickup_time: String::new(),
            // В новом документе подставляется последний использованный экспедитор.
            courier: last_courier.to_string(),
            pickup_note: String::new(),
            status: DocStatus::Accepted,
            notes: String::new(),
            error: None,
            initial: DocSnapshot {
                number: String::new(),
                accepted_at: String::new(),
                client_id: None,
                item_name: String::new(),
                serial_number: String::new(),
                completeness: String::new(),
                defect: String::new(),
                condition_note: String::new(),
                cost_text: String::new(),
                extra_items: Vec::new(),
                prepay_text: String::new(),
                is_warranty: false,
                sale_date: String::new(),
                warranty_months_text: String::new(),
                warranty_end_text: String::new(),
                warranty_end_manual: false,
                diagnostics_text: String::new(),
                diagnostics_manual: false,
                issued_text: String::new(),
                client_informed: false,
                informed_text: String::new(),
                pickup_required: false,
                pickup_address: String::new(),
                pickup_date: String::new(),
                pickup_time: String::new(),
                courier: String::new(),
                pickup_note: String::new(),
                status: DocStatus::Accepted,
                notes: String::new(),
            },
        };
        form.initial = form.snapshot();
        form
    }

    pub fn from_doc(d: &Document, diagnostics_days: i64) -> Self {
        let accepted_dots = iso_to_dots(&d.accepted_at);
        let sale_dots = d.sale_date.as_deref().map(iso_to_dots).unwrap_or_default();
        let months_text = d.warranty_months.to_string();
        // Для автоматических дат сразу показываем расчёт по текущим настройкам,
        // чтобы открытие документа не считалось несохранённым изменением.
        let warranty_end_text = if d.is_warranty && !d.warranty_end_manual {
            auto_warranty_end_dots(&sale_dots, &months_text)
        } else {
            d.warranty_end_date.as_deref().map(iso_to_dots).unwrap_or_default()
        };
        let diagnostics_text = if d.diagnostics_manual {
            d.diagnostics_date.as_deref().map(iso_to_dots).unwrap_or_default()
        } else {
            auto_diagnostics_dots(&accepted_dots, diagnostics_days)
        };
        // Старые документы с общей суммой доп. услуг показываем одной строкой таблицы.
        let extra_items: Vec<ExtraItemDraft> = d
            .printable_extra_items()
            .into_iter()
            .map(|it| ExtraItemDraft {
                name: it.name,
                amount_text: format_plain_money(it.amount),
            })
            .collect();
        let mut form = Self {
            id: Some(d.id),
            number: d.number.clone(),
            accepted_at: accepted_dots,
            client_id: Some(d.client_id),
            item_name: d.item_name.clone(),
            serial_number: d.serial_number.clone(),
            completeness: d.completeness.clone(),
            defect: d.defect.clone(),
            condition_note: d.condition_note.clone(),
            cost_text: format_plain_money(d.estimated_cost),
            extra_items,
            prepay_text: format_plain_money(d.prepayment),
            is_warranty: d.is_warranty,
            sale_date: sale_dots,
            warranty_months_text: months_text,
            warranty_end_text,
            warranty_end_manual: d.warranty_end_manual,
            diagnostics_text,
            diagnostics_manual: d.diagnostics_manual,
            issued_text: d.issued_at.as_deref().map(iso_to_dots).unwrap_or_default(),
            client_informed: d.client_informed,
            informed_text: d
                .client_informed_at
                .as_deref()
                .map(iso_to_dots)
                .unwrap_or_default(),
            pickup_required: d.pickup_required,
            pickup_address: d.pickup_address.clone(),
            pickup_date: d.pickup_date.as_deref().map(iso_to_dots).unwrap_or_default(),
            pickup_time: d.pickup_time.clone(),
            courier: d.courier.clone(),
            pickup_note: d.pickup_note.clone(),
            status: d.status,
            notes: d.notes.clone(),
            error: None,
            initial: DocSnapshot {
                number: String::new(),
                accepted_at: String::new(),
                client_id: None,
                item_name: String::new(),
                serial_number: String::new(),
                completeness: String::new(),
                defect: String::new(),
                condition_note: String::new(),
                cost_text: String::new(),
                extra_items: Vec::new(),
                prepay_text: String::new(),
                is_warranty: false,
                sale_date: String::new(),
                warranty_months_text: String::new(),
                warranty_end_text: String::new(),
                warranty_end_manual: false,
                diagnostics_text: String::new(),
                diagnostics_manual: false,
                issued_text: String::new(),
                client_informed: false,
                informed_text: String::new(),
                pickup_required: false,
                pickup_address: String::new(),
                pickup_date: String::new(),
                pickup_time: String::new(),
                courier: String::new(),
                pickup_note: String::new(),
                status: DocStatus::Accepted,
                notes: String::new(),
            },
        };
        form.initial = form.snapshot();
        form
    }

    pub fn snapshot(&self) -> DocSnapshot {
        DocSnapshot {
            number: self.number.clone(),
            accepted_at: self.accepted_at.clone(),
            client_id: self.client_id,
            item_name: self.item_name.clone(),
            serial_number: self.serial_number.clone(),
            completeness: self.completeness.clone(),
            defect: self.defect.clone(),
            condition_note: self.condition_note.clone(),
            cost_text: self.cost_text.clone(),
            extra_items: self.extra_items.clone(),
            prepay_text: self.prepay_text.clone(),
            is_warranty: self.is_warranty,
            sale_date: self.sale_date.clone(),
            warranty_months_text: self.warranty_months_text.clone(),
            warranty_end_text: self.warranty_end_text.clone(),
            warranty_end_manual: self.warranty_end_manual,
            diagnostics_text: self.diagnostics_text.clone(),
            diagnostics_manual: self.diagnostics_manual,
            issued_text: self.issued_text.clone(),
            client_informed: self.client_informed,
            informed_text: self.informed_text.clone(),
            pickup_required: self.pickup_required,
            pickup_address: self.pickup_address.clone(),
            pickup_date: self.pickup_date.clone(),
            pickup_time: self.pickup_time.clone(),
            courier: self.courier.clone(),
            pickup_note: self.pickup_note.clone(),
            status: self.status,
            notes: self.notes.clone(),
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.snapshot() != self.initial
    }
}

impl PartialEq for DocFormState {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.number == other.number
            && self.accepted_at == other.accepted_at
            && self.client_id == other.client_id
            && self.item_name == other.item_name
            && self.serial_number == other.serial_number
            && self.completeness == other.completeness
            && self.defect == other.defect
            && self.condition_note == other.condition_note
            && self.cost_text == other.cost_text
            && self.extra_items == other.extra_items
            && self.prepay_text == other.prepay_text
            && self.is_warranty == other.is_warranty
            && self.sale_date == other.sale_date
            && self.warranty_months_text == other.warranty_months_text
            && self.warranty_end_text == other.warranty_end_text
            && self.warranty_end_manual == other.warranty_end_manual
            && self.diagnostics_text == other.diagnostics_text
            && self.diagnostics_manual == other.diagnostics_manual
            && self.issued_text == other.issued_text
            && self.client_informed == other.client_informed
            && self.informed_text == other.informed_text
            && self.pickup_required == other.pickup_required
            && self.pickup_address == other.pickup_address
            && self.pickup_date == other.pickup_date
            && self.pickup_time == other.pickup_time
            && self.courier == other.courier
            && self.pickup_note == other.pickup_note
            && self.status == other.status
            && self.notes == other.notes
    }
}

impl Eq for DocFormState {}


/// Встроенная в карточку документа панель выбора и создания клиента.
#[derive(Clone, Debug, Default)]
pub struct DocClientPanel {
    pub list_open: bool,
    pub search: String,
    pub new_open: bool,
    pub new_form: ClientFormState,
    pub error: Option<String>,
    /// Редактирование выбранного клиента прямо в карточке документа.
    pub edit_open: bool,
    pub edit_form: ClientFormState,
    pub edit_error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    DeleteClient { id: i64, name: String },
    DeleteDocument { id: i64, number: String },
    DeleteAttachment { id: i64, name: String },
    DiscardDoc { target: Page },
    DiscardTemplate { target: Page },
    ResetTemplate,
    SwitchClient { id: Option<i64> },
}

#[derive(Clone, Debug)]
pub struct ConfirmState {
    pub action: ConfirmAction,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub cancel_label: String,
    pub danger: bool,
}

impl ConfirmState {
    pub fn delete_client(id: i64, name: &str) -> Self {
        Self {
            action: ConfirmAction::DeleteClient { id, name: name.to_string() },
            title: "Удалить клиента?".to_string(),
            message: format!(
                "Клиент «{name}» будет удалён из базы. Это действие нельзя отменить."
            ),
            confirm_label: "Удалить".to_string(),
            cancel_label: "Отмена".to_string(),
            danger: true,
        }
    }

    pub fn delete_document(id: i64, number: &str) -> Self {
        Self {
            action: ConfirmAction::DeleteDocument { id, number: number.to_string() },
            title: format!("Удалить документ № {number}?"),
            message: "Документ приёма и все прикреплённые к нему файлы будут удалены без возможности восстановления.".to_string(),
            confirm_label: "Удалить документ".to_string(),
            cancel_label: "Отмена".to_string(),
            danger: true,
        }
    }

    pub fn delete_attachment(id: i64, name: &str) -> Self {
        Self {
            action: ConfirmAction::DeleteAttachment { id, name: name.to_string() },
            title: "Удалить вложение?".to_string(),
            message: format!("Файл «{name}» будет удалён из документа и с диска. Это действие нельзя отменить."),
            confirm_label: "Удалить файл".to_string(),
            cancel_label: "Отмена".to_string(),
            danger: true,
        }
    }

    pub fn discard_doc(target: Page) -> Self {
        Self {
            action: ConfirmAction::DiscardDoc { target },
            title: "Выйти без сохранения?".to_string(),
            message: "В документе есть несохранённые изменения. Если выйти сейчас, они будут потеряны.".to_string(),
            confirm_label: "Выйти без сохранения".to_string(),
            cancel_label: "Остаться".to_string(),
            danger: true,
        }
    }

    pub fn discard_template(target: Page) -> Self {
        Self {
            action: ConfirmAction::DiscardTemplate { target },
            title: "Выйти без сохранения?".to_string(),
            message: "Изменения печатной формы не сохранены. Если выйти сейчас, они будут потеряны.".to_string(),
            confirm_label: "Выйти без сохранения".to_string(),
            cancel_label: "Остаться".to_string(),
            danger: true,
        }
    }

    pub fn discard_client(id: Option<i64>, title: &str) -> Self {
        Self {
            action: ConfirmAction::SwitchClient { id },
            title: title.to_string(),
            message: "Несохранённые изменения карточки клиента будут потеряны.".to_string(),
            confirm_label: "Не сохранять".to_string(),
            cancel_label: "Остаться".to_string(),
            danger: true,
        }
    }

    pub fn reset_template() -> Self {
        Self {
            action: ConfirmAction::ResetTemplate,
            title: "Вернуть стандартную форму?".to_string(),
            message: "Текст и оформление печатной формы будут заменены стандартными. Сохранённый шаблон изменится только после нажатия «Сохранить шаблон».".to_string(),
            confirm_label: "Вернуть стандартную".to_string(),
            cancel_label: "Отмена".to_string(),
            danger: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Приложение
// ---------------------------------------------------------------------------

pub struct App {
    pub db: Database,
    pub db_path: PathBuf,
    pub palette: Palette,
    pub page: Page,

    pub clients: Vec<Client>,
    pub docs: Vec<DocumentWithClient>,
    /// Ранее использованные экспедиторы (сначала — последний использованный).
    pub known_couriers: Vec<String>,

    pub template: PrintTemplate,
    pub template_draft: PrintTemplate,
    pub template_preview_doc: Option<i64>,

    pub doc_search: String,
    pub doc_status_filter: Option<DocStatus>,

    pub client_search: String,
    pub client_form: ClientFormState,

    pub doc_form: Option<DocFormState>,
    /// Встроенный выбор/создание клиента в карточке документа.
    pub doc_client_panel: DocClientPanel,
    /// Вложения документа, открытого в карточке.
    pub attachments: Vec<Attachment>,
    /// Количество вложений по документам (для списка).
    pub attachment_counts: std::collections::HashMap<i64, usize>,
    pub confirm: Option<ConfirmState>,

    /// Срок диагностики, дней (настраивается в «Настройках»).
    pub diagnostics_days: i64,
    /// День ремонта, с которого предупреждать о приближении 45-дневного срока.
    pub warranty_warning_days: i64,

    pub toasts: Vec<Toast>,
    pub last_backup: Option<PathBuf>,
    pub last_auto_backup: Option<PathBuf>,
    /// Подпись скрытой панели предупреждений (если пользователь её закрыл).
    pub alerts_dismissed_sig: Option<String>,

    /// Компактный режим интерфейса (включается в «Настройках»).
    pub compact: bool,

    /// Состояние автоматического обновления из GitHub Releases.
    pub update_status: UpdateStatus,
    update_tx: Sender<UpdateMsg>,
    update_rx: Receiver<UpdateMsg>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, db: Database, db_path: PathBuf) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        let theme_mode = db.load_theme();
        // Плотность интерфейса (компактный режим) должна быть известна до применения темы.
        let compact = db.load_compact();
        theme::set_compact(compact);
        let palette = theme::apply_theme(ctx, theme_mode);
        let template = db.load_template();
        let diagnostics_days = db.load_diagnostics_days();
        let warranty_warning_days = db.load_warranty_warning_days();
        let (update_tx, update_rx) = mpsc::channel();

        let mut app = Self {
            db,
            db_path,
            palette,
            page: Page::Documents,
            clients: Vec::new(),
            docs: Vec::new(),
            known_couriers: Vec::new(),
            template: template.clone(),
            template_draft: template,
            template_preview_doc: None,
            doc_search: String::new(),
            doc_status_filter: None,
            client_search: String::new(),
            client_form: ClientFormState::default(),
            doc_form: None,
            doc_client_panel: DocClientPanel::default(),
            attachments: Vec::new(),
            attachment_counts: std::collections::HashMap::new(),
            confirm: None,
            diagnostics_days,
            warranty_warning_days,
            toasts: Vec::new(),
            last_backup: None,
            last_auto_backup: None,
            // При каждом запуске приложения панель предупреждений снова открыта.
            alerts_dismissed_sig: None,
            compact,
            update_status: UpdateStatus::Idle,
            update_tx,
            update_rx,
        };
        app.reload_all();
        if let Some(first) = app.clients.first() {
            app.client_form = ClientFormState::from_client(first);
        }
        if let Some(first_doc) = app.docs.first() {
            app.template_preview_doc = Some(first_doc.doc.id);
        }
        // Автоматическая проверка обновлений при запуске (в фоновом потоке).
        app.check_updates(ctx);
        app
    }

    // -----------------------------------------------------------------------
    // Автоматическое обновление из GitHub Releases
    // -----------------------------------------------------------------------

    /// Запускает фоновую проверку последнего релиза на GitHub.
    pub fn check_updates(&mut self, ctx: &Context) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        let tx = self.update_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = updater::fetch_latest_release();
            let _ = tx.send(UpdateMsg::Checked(res));
            ctx.request_repaint();
        });
    }

    /// Скачивает установщик доступного обновления в фоновом потоке.
    pub fn start_update_download(&mut self, ctx: &Context) {
        let UpdateStatus::Available(info) = self.update_status.clone() else {
            return;
        };
        let version = info.version.clone();
        self.update_status = UpdateStatus::Downloading {
            version,
            downloaded: 0,
            total: info.asset_size.unwrap_or(0),
        };
        let tx = self.update_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = updater::download_update(&info, &tx, &ctx);
            let _ = tx.send(UpdateMsg::Downloaded(res));
            ctx.request_repaint();
        });
    }

    /// Запускает скачанный установщик обновления и закрывает приложение.
    pub fn install_downloaded_update(&mut self, ctx: &Context) {
        let UpdateStatus::Downloaded { version, path } = self.update_status.clone() else {
            return;
        };
        match shell_open_path(&path) {
            Ok(()) => {
                self.push_toast(
                    ToastKind::Info,
                    format!("Запущен установщик обновления {version}. Следуйте шагам мастера установки."),
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(err) => {
                self.update_status = UpdateStatus::Error(format!(
                    "{err} Файл обновления сохранён: {}",
                    path.display()
                ));
            }
        }
    }

    /// Открывает ссылку в браузере (например, страницу релиза на GitHub).
    pub fn open_url(&mut self, url: &str) {
        if let Err(err) = shell_open_path(Path::new(url)) {
            self.push_toast(ToastKind::Error, err);
        }
    }

    /// Обрабатывает сообщения фоновых задач обновления (вызывается каждый кадр).
    fn poll_updates(&mut self, ctx: &Context) {
        while let Ok(msg) = self.update_rx.try_recv() {
            match msg {
                UpdateMsg::Checked(Ok(info)) => {
                    if updater::is_newer(&info.version, updater::CURRENT_VERSION) {
                        self.update_status = UpdateStatus::Available(info);
                    } else {
                        self.update_status = UpdateStatus::UpToDate(info.version);
                    }
                }
                UpdateMsg::Checked(Err(err)) => {
                    self.update_status = UpdateStatus::Error(err);
                }
                UpdateMsg::DownloadProgress { downloaded, total } => {
                    if let UpdateStatus::Downloading { version, .. } = &self.update_status {
                        self.update_status = UpdateStatus::Downloading {
                            version: version.clone(),
                            downloaded,
                            total,
                        };
                    }
                }
                UpdateMsg::Downloaded(Ok(path)) => {
                    let version = match &self.update_status {
                        UpdateStatus::Downloading { version, .. } => version.clone(),
                        UpdateStatus::Available(info) => info.version.clone(),
                        _ => String::new(),
                    };
                    self.update_status = UpdateStatus::Downloaded { version, path };
                }
                UpdateMsg::Downloaded(Err(err)) => {
                    self.update_status = UpdateStatus::Error(err);
                }
            }
        }
        // Пока идёт проверка или загрузка, периодически перерисовываем окно.
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    // -----------------------------------------------------------------------
    // Уведомления
    // -----------------------------------------------------------------------

    pub fn push_toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        let message = message.into();
        // Не дублируем одинаковые уведомления, обновляем время показа.
        if let Some(existing) = self.toasts.iter_mut().find(|t| t.kind == kind && t.message == message) {
            existing.created = Instant::now();
            return;
        }
        self.toasts.push(Toast {
            kind,
            message,
            created: Instant::now(),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    // -----------------------------------------------------------------------
    // Загрузка данных
    // -----------------------------------------------------------------------

    pub fn reload_clients(&mut self) {
        match self.db.list_clients() {
            Ok(clients) => self.clients = clients,
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    pub fn reload_docs(&mut self) {
        match self.db.list_documents() {
            Ok(docs) => self.docs = docs,
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
        self.attachment_counts = self.db.attachment_counts();
        self.known_couriers = self.db.list_couriers();
        if let Some(id) = self.template_preview_doc {
            if !self.docs.iter().any(|d| d.doc.id == id) {
                self.template_preview_doc = self.docs.first().map(|d| d.doc.id);
            }
        } else {
            self.template_preview_doc = self.docs.first().map(|d| d.doc.id);
        }
    }

    pub fn reload_all(&mut self) {
        self.reload_clients();
        self.reload_docs();
    }

    pub fn docs_count_for_client(&self, client_id: i64) -> usize {
        self.docs.iter().filter(|d| d.doc.client_id == client_id).count()
    }

    pub fn client_by_id(&self, id: i64) -> Option<&Client> {
        self.clients.iter().find(|c| c.id == id)
    }

    pub fn select_first_client(&mut self) {
        match self.clients.first() {
            Some(c) => self.client_form = ClientFormState::from_client(c),
            None => self.client_form = ClientFormState::default(),
        }
    }

    // -----------------------------------------------------------------------
    // Тема
    // -----------------------------------------------------------------------

    pub fn set_theme(&mut self, ctx: &Context, mode: ThemeMode) {
        if self.palette.mode() == mode {
            return;
        }
        self.palette = theme::apply_theme(ctx, mode);
        if let Err(err) = self.db.save_theme(mode) {
            self.push_toast(ToastKind::Error, err);
        }
        ctx.request_repaint();
    }

    /// Включает или выключает компактный режим: пересчитывает стиль, шрифты и
    /// отступы, сохраняет выбор в базе. Применяется сразу, без перезапуска.
    pub fn set_compact(&mut self, ctx: &Context, on: bool) {
        if self.compact == on {
            return;
        }
        self.compact = on;
        theme::set_compact(on);
        self.palette = theme::apply_theme(ctx, self.palette.mode());
        if let Err(err) = self.db.save_compact(on) {
            self.push_toast(ToastKind::Error, err);
        }
        self.push_toast(
            ToastKind::Info,
            if on {
                "Компактный режим включён: отступы и шрифты уменьшены".to_string()
            } else {
                "Компактный режим выключен: обычный вид".to_string()
            },
        );
        ctx.request_repaint();
    }

    // -----------------------------------------------------------------------
    // Навигация и документы
    // -----------------------------------------------------------------------

    pub fn request_nav(&mut self, target: Page) {
        let effective_current = if self.page == Page::DocumentEdit { Page::DocumentEdit } else { self.page };
        if target == effective_current {
            return;
        }
        if self.page == Page::DocumentEdit {
            let dirty = self.doc_form.as_ref().map(|f| f.is_dirty()).unwrap_or(false);
            if dirty {
                self.confirm = Some(ConfirmState::discard_doc(target));
                return;
            }
            self.doc_form = None;
        }
        if self.page == Page::Template && self.template_draft != self.template {
            self.confirm = Some(ConfirmState::discard_template(target));
            return;
        }
        self.apply_nav(target);
    }

    pub fn apply_nav(&mut self, target: Page) {
        if target != Page::DocumentEdit {
            self.doc_form = None;
            self.attachments.clear();
            self.doc_client_panel = DocClientPanel::default();
        }
        if self.page == Page::Template && target != Page::Template {
            self.template_draft = self.template.clone();
        }
        if target != Page::DocumentEdit {
            self.page = target;
        }
    }

    pub fn open_new_document(&mut self) {
        let year = Local::now().year();
        let number = self.db.next_document_number(year);
        let today = today_iso();
        let last_courier = self.known_couriers.first().cloned().unwrap_or_default();
        self.doc_form = Some(DocFormState::new_blank(
            number,
            iso_to_dots(&today),
            self.diagnostics_days,
            &last_courier,
        ));
        self.attachments.clear();
        // В новом документе клиент ещё не выбран — сразу показываем встроенный список.
        self.doc_client_panel = DocClientPanel {
            list_open: true,
            ..Default::default()
        };
        self.page = Page::DocumentEdit;
        self.confirm = None;
    }

    pub fn open_document(&mut self, id: i64) {
        if let Some(dc) = self.docs.iter().find(|d| d.doc.id == id).cloned() {
            self.doc_form = Some(DocFormState::from_doc(&dc.doc, self.diagnostics_days));
            self.attachments = self.db.list_attachments(id).unwrap_or_default();
            self.doc_client_panel = DocClientPanel::default();
            self.page = Page::DocumentEdit;
            self.confirm = None;
        } else {
            self.push_toast(ToastKind::Error, "Документ не найден — возможно, он уже удалён.");
            self.reload_docs();
        }
    }

    pub fn request_back_from_form(&mut self) {
        if self.page != Page::DocumentEdit {
            return;
        }
        let dirty = self.doc_form.as_ref().map(|f| f.is_dirty()).unwrap_or(false);
        if dirty {
            self.confirm = Some(ConfirmState::discard_doc(Page::Documents));
        } else {
            self.doc_form = None;
            self.page = Page::Documents;
        }
    }

    fn validate_doc_form(
        form: &DocFormState,
        clients: &[Client],
        diagnostics_days: i64,
    ) -> Result<DocumentInput, String> {
        let number = form.number.trim().to_string();
        if number.is_empty() {
            return Err("Укажите номер документа.".to_string());
        }
        let accepted = parse_ru_date(&form.accepted_at).ok_or_else(|| {
            "Укажите корректную дату приёма в формате ДД.ММ.ГГГГ (например, 28.12.2026).".to_string()
        })?;
        let client_id = form
            .client_id
            .ok_or_else(|| "Выберите клиента из списка или добавьте нового.".to_string())?;
        if !clients.iter().any(|c| c.id == client_id) {
            return Err("Выбранный клиент не найден. Выберите клиента ещё раз.".to_string());
        }
        let item_name = form.item_name.trim().to_string();
        if item_name.is_empty() {
            return Err("Укажите наименование изделия, принятого в ремонт.".to_string());
        }

        // Дата диагностики: автоматически (дата приёма + срок из настроек) или вручную.
        let diagnostics = if form.diagnostics_manual {
            let d = parse_ru_date(&form.diagnostics_text).ok_or_else(|| {
                "Укажите корректную дату диагностики в формате ДД.ММ.ГГГГ.".to_string()
            })?;
            if d < accepted {
                return Err("Дата диагностики не может быть раньше даты приёма.".to_string());
            }
            d
        } else {
            accepted + chrono::Duration::days(diagnostics_days.clamp(1, MAX_DIAGNOSTICS_DAYS))
        };

        // Гарантия: дата продажи, срок в месяцах и дата окончания (авто или вручную).
        let is_warranty = form.is_warranty;
        let mut sale_iso: Option<String> = None;
        let mut warranty_months = DEFAULT_WARRANTY_MONTHS;
        let mut warranty_end_iso: Option<String> = None;
        let mut warranty_end_manual = false;
        if is_warranty {
            let sale = parse_ru_date(&form.sale_date).ok_or_else(|| {
                "Укажите дату продажи в формате ДД.ММ.ГГГГ — она нужна для расчёта гарантии.".to_string()
            })?;
            if sale > accepted {
                return Err("Дата продажи не может быть позже даты приёма.".to_string());
            }
            let months: i64 = form
                .warranty_months_text
                .trim()
                .parse()
                .map_err(|_| "Укажите срок гарантии целым числом месяцев (например, 12).".to_string())?;
            if !(1..=MAX_WARRANTY_MONTHS).contains(&months) {
                return Err(format!(
                    "Срок гарантии должен быть от 1 до {MAX_WARRANTY_MONTHS} месяцев."
                ));
            }
            warranty_months = months;
            let end = if form.warranty_end_manual {
                parse_ru_date(&form.warranty_end_text).ok_or_else(|| {
                    "Укажите корректную дату окончания гарантии в формате ДД.ММ.ГГГГ.".to_string()
                })?
            } else {
                sale
                    .checked_add_months(chrono::Months::new(months as u32))
                    .ok_or_else(|| "Не удалось рассчитать дату окончания гарантии.".to_string())?
            };
            if end < sale {
                return Err("Дата окончания гарантии не может быть раньше даты продажи.".to_string());
            }
            sale_iso = Some(sale.format("%Y-%m-%d").to_string());
            warranty_end_iso = Some(end.format("%Y-%m-%d").to_string());
            warranty_end_manual = form.warranty_end_manual;
        }

        // Стоимость: по гарантии ремонт бесплатный, платными могут быть только доп. услуги.
        let cost = if is_warranty {
            0.0
        } else {
            parse_money(&form.cost_text).ok_or_else(|| {
                "Некорректная стоимость ремонта. Введите неотрицательное число, например 4500 или 4500,50."
                    .to_string()
            })?
        };
        // Дополнительные услуги: таблица «услуга — стоимость».
        let mut extra_items: Vec<ExtraItem> = Vec::new();
        for (idx, item) in form.extra_items.iter().enumerate() {
            let name = item.name.trim();
            let amount_text = item.amount_text.trim();
            if name.is_empty() && amount_text.is_empty() {
                continue;
            }
            if name.is_empty() {
                return Err(format!(
                    "Укажите название дополнительной услуги № {}.",
                    idx + 1
                ));
            }
            if amount_text.is_empty() {
                return Err(format!(
                    "Укажите стоимость дополнительной услуги «{name}»."
                ));
            }
            let amount = parse_money(amount_text).ok_or_else(|| {
                format!(
                    "Некорректная стоимость дополнительной услуги «{name}». Введите неотрицательное число."
                )
            })?;
            extra_items.push(ExtraItem {
                name: name.to_string(),
                amount,
            });
        }
        let extra = extra_items_total(&extra_items);
        let prepay = parse_money(&form.prepay_text).ok_or_else(|| {
            "Некорректная сумма предоплаты. Введите неотрицательное число или оставьте поле пустым."
                .to_string()
        })?;
        if prepay > cost + extra + 0.001 {
            return Err(
                "Предоплата не может превышать итоговую стоимость (стоимость ремонта и дополнительные услуги)."
                    .to_string(),
            );
        }

        // Заявка на доставку техники в ремонт с адреса клиента.
        let pickup_required = form.pickup_required;
        let mut pickup_address = String::new();
        let mut pickup_date_iso: Option<String> = None;
        let mut pickup_time = String::new();
        let mut courier = String::new();
        let mut pickup_note = String::new();
        if pickup_required {
            pickup_address = form.pickup_address.trim().to_string();
            if pickup_address.is_empty() {
                return Err("Укажите адрес, откуда забрать технику (адрес забора).".to_string());
            }
            let pd = parse_ru_date(&form.pickup_date).ok_or_else(|| {
                "Укажите корректную дату забора техники в формате ДД.ММ.ГГГГ.".to_string()
            })?;
            pickup_date_iso = Some(pd.format("%Y-%m-%d").to_string());
            pickup_time = form.pickup_time.trim().to_string();
            courier = form.courier.trim().to_string();
            pickup_note = form.pickup_note.trim().to_string();
        }

        // Дата выдачи из ремонта (необязательная; на её срок продлевается гарантия).
        let issued_at = if form.issued_text.trim().is_empty() {
            None
        } else {
            let issued = parse_ru_date(&form.issued_text).ok_or_else(|| {
                "Укажите корректную дату выдачи в формате ДД.ММ.ГГГГ или оставьте поле пустым."
                    .to_string()
            })?;
            if issued < accepted {
                return Err("Дата выдачи не может быть раньше даты приёма.".to_string());
            }
            Some(issued.format("%Y-%m-%d").to_string())
        };

        // Информирование клиента о готовности изделия к выдаче.
        let informed_date = if form.informed_text.trim().is_empty() {
            None
        } else {
            let d = parse_ru_date(&form.informed_text).ok_or_else(|| {
                "Укажите корректную дату информирования клиента в формате ДД.ММ.ГГГГ или оставьте поле пустым."
                    .to_string()
            })?;
            Some(d.format("%Y-%m-%d").to_string())
        };
        let client_informed_at = if form.status == DocStatus::Ready {
            match informed_date {
                Some(d) => Some(d),
                // Нажата кнопка «Клиент проинформирован» без указания даты — ставим сегодняшнюю.
                None if form.client_informed => Some(crate::models::today_iso()),
                None => None,
            }
        } else {
            None
        };
        let client_informed = client_informed_at.is_some();

        Ok(DocumentInput {
            number,
            accepted_at: accepted.format("%Y-%m-%d").to_string(),
            client_id,
            item_name,
            serial_number: form.serial_number.trim().to_string(),
            completeness: form.completeness.trim().to_string(),
            defect: form.defect.trim().to_string(),
            condition_note: form.condition_note.trim().to_string(),
            estimated_cost: cost,
            extra_services: extra,
            extra_items,
            prepayment: prepay,
            is_warranty,
            sale_date: sale_iso,
            warranty_months,
            warranty_end_date: warranty_end_iso,
            warranty_end_manual,
            diagnostics_date: Some(diagnostics.format("%Y-%m-%d").to_string()),
            diagnostics_manual: form.diagnostics_manual,
            issued_at,
            client_informed,
            client_informed_at,
            pickup_required,
            pickup_address,
            pickup_date: pickup_date_iso,
            pickup_time,
            courier,
            pickup_note,
            status: form.status,
            notes: form.notes.trim().to_string(),
        })
    }

    pub fn save_document(&mut self, print_after: bool) {
        let Some(form) = self.doc_form.clone() else {
            return;
        };
        let input = match Self::validate_doc_form(&form, &self.clients, self.diagnostics_days) {
            Ok(input) => input,
            Err(msg) => {
                if let Some(f) = self.doc_form.as_mut() {
                    f.error = Some(msg.clone());
                }
                self.push_toast(ToastKind::Error, msg);
                return;
            }
        };
        let save_result: Result<i64, String> = match form.id {
            Some(id) => self.db.update_document(id, &input).map(|_| id),
            None => self.db.insert_document(&input),
        };
        match save_result {
            Ok(doc_id) => {
                self.reload_all();
                // Автоматическая резервная копия после каждого сохранения документа.
                self.run_auto_backup();
                self.push_toast(
                    ToastKind::Success,
                    format!("Документ № {} сохранён", input.number),
                );
                self.doc_form = None;
                self.attachments.clear();
                self.doc_client_panel = DocClientPanel::default();
                self.page = Page::Documents;
                if print_after {
                    self.print_document(doc_id);
                }
            }
            Err(msg) => {
                if let Some(f) = self.doc_form.as_mut() {
                    f.error = Some(msg.clone());
                }
                self.push_toast(ToastKind::Error, msg);
            }
        }
    }

    pub fn request_delete_current_document(&mut self) {
        if let Some(form) = self.doc_form.as_ref() {
            if let Some(id) = form.id {
                self.confirm = Some(ConfirmState::delete_document(id, form.number.trim()));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Печать и экспорт
    // -----------------------------------------------------------------------

    /// Формирует PDF квитанции о приёме и сразу открывает его в программе просмотра PDF.
    /// Для статуса «Оформлена заявка» в PDF добавляется второй лист — расписка экспедитора.
    pub fn open_print_pdf(&mut self, doc: &DocumentWithClient, template: &PrintTemplate) {
        match write_temp_receipt(doc, template) {
            Ok(path) => {
                if let Err(err) = shell_open_path(&path) {
                    self.push_toast(
                        ToastKind::Error,
                        format!("{err} PDF сохранён: {}", path.display()),
                    );
                } else {
                    let what = if receipt_pdf::receipt_has_courier_page(doc) {
                        format!(
                            "Квитанция № {} с распиской экспедитора открыта в PDF. Нажмите «Печать» (Ctrl+P) в программе просмотра.",
                            doc.doc.number
                        )
                    } else {
                        format!(
                            "Квитанция № {} открыта в PDF. Нажмите «Печать» (Ctrl+P) в программе просмотра.",
                            doc.doc.number
                        )
                    };
                    self.push_toast(ToastKind::Info, what);
                }
            }
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    /// Единая печать документа по его статусу: для выданного товара — акт выдачи
    /// из ремонта, для остальных статусов — квитанция о приёме (с распиской
    /// экспедитора только при статусе «Оформлена заявка»).
    pub fn print_document(&mut self, id: i64) {
        if let Some(dc) = self.docs.iter().find(|d| d.doc.id == id).cloned() {
            let template = self.template.clone();
            if dc.doc.status == DocStatus::Issued {
                self.print_issue_form(&dc, &template);
            } else {
                self.open_print_pdf(&dc, &template);
            }
        } else {
            self.push_toast(ToastKind::Error, "Документ не найден.");
        }
    }

    /// Формирует PDF акта выдачи из ремонта и открывает его для печати.
    pub fn print_issue_form(&mut self, doc: &DocumentWithClient, template: &PrintTemplate) {
        match write_temp_issue_form(doc, template) {
            Ok(path) => {
                if let Err(err) = shell_open_path(&path) {
                    self.push_toast(
                        ToastKind::Error,
                        format!("{err} PDF сохранён: {}", path.display()),
                    );
                } else {
                    self.push_toast(
                        ToastKind::Info,
                        format!(
                            "Акт выдачи по документу № {} открыт в PDF. Нажмите «Печать» (Ctrl+P) в программе просмотра.",
                            doc.doc.number
                        ),
                    );
                }
            }
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    /// Сохраняет в выбранный файл PDF документа по его статусу: акт выдачи
    /// из ремонта для выданного товара, иначе — квитанцию о приёме.
    pub fn export_document_pdf(&mut self, doc: &DocumentWithClient) {
        let is_issue = doc.doc.status == DocStatus::Issued;
        let file_name = if is_issue {
            format!("Акт_выдачи_{}.pdf", safe_file_stem(&doc.doc.number))
        } else {
            format!("Квитанция_{}.pdf", safe_file_stem(&doc.doc.number))
        };
        let dir = documents_dir();
        let picked = rfd::FileDialog::new()
            .add_filter("PDF-документ", &["pdf"])
            .set_file_name(&file_name)
            .set_directory(&dir)
            .save_file();
        let Some(mut path) = picked else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("pdf");
        }
        let result = if is_issue {
            receipt_pdf::write_issue_pdf(&path, doc, &self.template)
        } else {
            receipt_pdf::write_receipt_pdf(&path, doc, &self.template)
        };
        match result {
            Ok(()) => self.push_toast(
                ToastKind::Success,
                if is_issue {
                    format!("Акт выдачи сохранён в PDF: {}", path.display())
                } else {
                    format!("Квитанция сохранена в PDF: {}", path.display())
                },
            ),
            Err(err) => self.push_toast(
                ToastKind::Error,
                format!("Не удалось сохранить PDF: {err}"),
            ),
        }
    }

    pub fn preview_doc(&self) -> DocumentWithClient {
        if let Some(id) = self.template_preview_doc {
            if let Some(dc) = self.docs.iter().find(|d| d.doc.id == id) {
                return dc.clone();
            }
        }
        if let Some(dc) = self.docs.first() {
            return dc.clone();
        }
        let year = Local::now().year();
        wait_for_preview_number(self, year)
    }

    // -----------------------------------------------------------------------
    // Печатная форма
    // -----------------------------------------------------------------------

    pub fn save_template(&mut self) {
        let clean = self.template_draft.clone().sanitized();
        match self.db.save_template(&clean) {
            Ok(()) => {
                self.template = clean.clone();
                self.template_draft = clean;
                self.push_toast(ToastKind::Success, "Печатная форма сохранена");
            }
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    // -----------------------------------------------------------------------
    // Демо-данные, резервная копия, настройки
    // -----------------------------------------------------------------------

    /// Скрыть панель предупреждений о сроках до изменения состава/сроков предупреждений
    /// или до перезапуска приложения (скрытие не сохраняется в базе).
    pub fn dismiss_alerts(&mut self, signature: &str) {
        self.alerts_dismissed_sig = Some(signature.to_string());
    }

    /// Снова показать скрытую панель предупреждений.
    pub fn reveal_alerts(&mut self) {
        self.alerts_dismissed_sig = None;
    }

    pub fn seed_demo(&mut self) {
        match self.db.seed_demo() {
            Ok(()) => {
                self.reload_all();
                self.select_first_client();
                self.doc_status_filter = None;
                self.doc_search.clear();
                self.push_toast(
                    ToastKind::Success,
                    "Демо-данные загружены: 4 клиента и 7 документов приёма",
                );
            }
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    pub fn make_backup(&mut self) {
        let dir = documents_dir().join("РемПриём").join("Резервные копии");
        match self.db.backup_to(&dir) {
            Ok(path) => {
                self.last_backup = Some(path.clone());
                self.push_toast(
                    ToastKind::Success,
                    format!("Резервная копия создана: {}", path.display()),
                );
            }
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    fn run_auto_backup(&mut self) {
        let dir = auto_backup_dir();
        match self.db.auto_backup(&dir, AUTO_BACKUP_KEEP) {
            Ok(path) => self.last_auto_backup = Some(path),
            Err(err) => self.push_toast(
                ToastKind::Error,
                format!("Документ сохранён, но автоматическая резервная копия не создана: {err}"),
            ),
        }
    }

    /// Выбор клиента из встроенного списка в карточке документа.
    pub fn doc_select_client_inline(&mut self, id: i64) {
        if let Some(f) = self.doc_form.as_mut() {
            f.client_id = Some(id);
            f.error = None;
        }
        self.doc_client_panel = DocClientPanel::default();
    }

    /// Создание нового клиента прямо в карточке документа и его выбор.
    pub fn doc_create_client_inline(&mut self) {
        let input = self.doc_client_panel.new_form.to_input();
        let phone_error = if input.phone.is_empty() {
            Some("Укажите телефон клиента — он нужен для связи и печатается в квитанции.".to_string())
        } else {
            validate_phone(&input.phone).err()
        };
        let err = if input.full_name.chars().count() < 2 {
            Some("Укажите ФИО клиента (минимум 2 символа).".to_string())
        } else {
            phone_error
        };
        if let Some(err) = err {
            self.doc_client_panel.error = Some(err);
            return;
        }
        // Нормализованный телефон ( +7 (XXX) XXX-XX-XX ) сохраняется в карточке клиента.
        let input = ClientInput {
            phone: normalize_phone(&input.phone).unwrap_or(input.phone),
            ..input
        };
        match self.db.insert_client(&input) {
            Ok(new_id) => {
                self.reload_clients();
                if let Some(f) = self.doc_form.as_mut() {
                    f.client_id = Some(new_id);
                    f.error = None;
                }
                self.doc_client_panel = DocClientPanel::default();
                self.push_toast(
                    ToastKind::Success,
                    format!("Клиент «{}» добавлен и выбран", input.full_name),
                );
            }
            Err(err) => {
                self.doc_client_panel.error = Some(err);
            }
        }
    }

    /// Сохранение изменений выбранного клиента прямо в карточке документа.
    pub fn doc_update_client_inline(&mut self) {
        let form = self.doc_client_panel.edit_form.clone();
        let Some(id) = form.id else {
            self.doc_client_panel.edit_open = false;
            return;
        };
        let input = form.to_input();
        let phone_error = if input.phone.is_empty() {
            Some(
                "Укажите телефон клиента — он нужен для связи и печатается в квитанции."
                    .to_string(),
            )
        } else {
            validate_phone(&input.phone).err()
        };
        let err = if input.full_name.chars().count() < 2 {
            Some("Укажите ФИО клиента (минимум 2 символа).".to_string())
        } else {
            phone_error
        };
        if let Some(err) = err {
            self.doc_client_panel.edit_error = Some(err);
            return;
        }
        // Телефон сохраняется в нормализованном виде +7 (XXX) XXX-XX-XX.
        let input = ClientInput {
            phone: normalize_phone(&input.phone).unwrap_or(input.phone),
            ..input
        };
        match self.db.update_client(id, &input) {
            Ok(()) => {
                self.reload_clients();
                self.doc_client_panel.edit_open = false;
                self.doc_client_panel.edit_error = None;
                self.doc_client_panel.edit_form = ClientFormState::default();
                self.push_toast(
                    ToastKind::Success,
                    format!("Данные клиента «{}» сохранены", input.full_name),
                );
            }
            Err(err) => {
                self.doc_client_panel.edit_error = Some(err);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Сроки (настройки) и вложения
    // -----------------------------------------------------------------------

    pub fn set_diagnostics_days(&mut self, days: i64) {
        match self.db.save_diagnostics_days(days) {
            Ok(v) => {
                if self.diagnostics_days != v {
                    self.diagnostics_days = v;
                    self.push_toast(
                        ToastKind::Success,
                        format!("Срок диагностики: {v} дн. с даты приёма"),
                    );
                }
            }
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    pub fn set_warranty_warning_days(&mut self, days: i64) {
        match self.db.save_warranty_warning_days(days) {
            Ok(v) => {
                if self.warranty_warning_days != v {
                    self.warranty_warning_days = v;
                    self.push_toast(
                        ToastKind::Success,
                        format!("Предупреждение о сроке гарантийного ремонта: с {v}-го дня"),
                    );
                }
            }
            Err(err) => self.push_toast(ToastKind::Error, err),
        }
    }

    fn refresh_attachments(&mut self) {
        self.attachments = match self.doc_form.as_ref().and_then(|f| f.id) {
            Some(id) => self.db.list_attachments(id).unwrap_or_default(),
            None => Vec::new(),
        };
        self.attachment_counts = self.db.attachment_counts();
    }

    /// Открывает диалог выбора файлов и прикрепляет их к сохранённому документу.
    pub fn attach_files(&mut self, photos_only: bool) {
        let Some(doc_id) = self.doc_form.as_ref().and_then(|f| f.id) else {
            self.push_toast(
                ToastKind::Info,
                "Сначала сохраните документ — после этого к нему можно прикреплять файлы.",
            );
            return;
        };
        let dialog = if photos_only {
            rfd::FileDialog::new()
                .set_title("Выберите фотографии")
                .add_filter(
                    "Изображения",
                    &[
                        "jpg", "jpeg", "png", "bmp", "gif", "webp", "tif", "tiff", "heic", "heif",
                    ],
                )
        } else {
            rfd::FileDialog::new()
                .set_title("Выберите документы")
                .add_filter("Все файлы", &["*"])
        };
        let Some(paths) = dialog.pick_files() else {
            return;
        };
        let mut added = 0usize;
        let mut first_error: Option<String> = None;
        for path in paths {
            match self.db.add_attachment(doc_id, &path) {
                Ok(_) => added += 1,
                Err(err) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }
        self.refresh_attachments();
        if added > 0 {
            self.push_toast(
                ToastKind::Success,
                format!("Прикреплено файлов: {added}"),
            );
        }
        if let Some(err) = first_error {
            self.push_toast(ToastKind::Error, err);
        }
    }

    pub fn request_delete_attachment(&mut self, att: &Attachment) {
        self.confirm = Some(ConfirmState::delete_attachment(att.id, &att.original_name));
    }

    pub fn open_attachment(&mut self, att: &Attachment) {
        let path = self.db.attachment_path(att);
        if !path.exists() {
            self.push_toast(
                ToastKind::Error,
                format!("Файл вложения не найден: {}", path.display()),
            );
            return;
        }
        if let Err(err) = shell_open_path(&path) {
            self.push_toast(ToastKind::Error, err);
        }
    }

    // -----------------------------------------------------------------------
    // Подтверждения
    // -----------------------------------------------------------------------

    pub fn apply_confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::DeleteClient { id, name } => match self.db.delete_client(id) {
                Ok(()) => {
                    self.reload_all();
                    if self.client_form.id == Some(id) {
                        self.select_first_client();
                    }
                    self.push_toast(ToastKind::Success, format!("Клиент «{name}» удалён"));
                }
                Err(err) => {
                    self.client_form.error = Some(err.clone());
                    self.push_toast(ToastKind::Error, err);
                }
            },
            ConfirmAction::DeleteDocument { id, number } => match self.db.delete_document(id) {
                Ok(()) => {
                    self.reload_docs();
                    if self.page == Page::DocumentEdit
                        && self.doc_form.as_ref().and_then(|f| f.id) == Some(id)
                    {
                        self.doc_form = None;
                        self.attachments.clear();
                        self.page = Page::Documents;
                    }
                    self.push_toast(ToastKind::Success, format!("Документ № {number} удалён"));
                }
                Err(err) => self.push_toast(ToastKind::Error, err),
            },
            ConfirmAction::DeleteAttachment { id, name } => match self.db.delete_attachment(id) {
                Ok(()) => {
                    self.refresh_attachments();
                    self.push_toast(
                        ToastKind::Success,
                        format!("Вложение «{name}» удалено"),
                    );
                }
                Err(err) => {
                    self.refresh_attachments();
                    self.push_toast(ToastKind::Error, err);
                }
            },
            ConfirmAction::DiscardDoc { target } => {
                self.doc_form = None;
                self.attachments.clear();
                self.apply_nav(target);
            }
            ConfirmAction::DiscardTemplate { target } => {
                self.template_draft = self.template.clone();
                self.apply_nav(target);
            }
            ConfirmAction::ResetTemplate => {
                self.template_draft = PrintTemplate::default();
                self.push_toast(
                    ToastKind::Info,
                    "Восстановлены стандартные настройки формы. Нажмите «Сохранить шаблон», чтобы применить их.",
                );
            }
            ConfirmAction::SwitchClient { id } => {
                let next = match id.and_then(|id| self.client_by_id(id)) {
                    Some(c) => ClientFormState::from_client(c),
                    None => ClientFormState::default(),
                };
                self.client_form = next;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Отрисовка: сайдбар
    // -----------------------------------------------------------------------

    fn sidebar(&mut self, ctx: &Context, p: Palette) {
        let mut nav_click: Option<Page> = None;

        SidePanel::left("main_sidebar")
            .exact_width(theme::dp(236.0, 204.0))
            .resizable(false)
            .show_separator_line(true)
            .frame(
                Frame::NONE
                    .fill(p.sidebar)
                    .inner_margin(theme::pad_lrtb(16, 16, 18, 16)),
            )
            .show(ctx, |ui| {
                // Логотип и название.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::dp(11.0, 8.0);
                    widgets::brand_mark(ui, &p, theme::dp(40.0, 34.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(APP_NAME).font(font_semibold(18.5)).color(p.text));
                        ui.label(
                            RichText::new("сервисный учёт")
                                .font(font_regular(11.5))
                                .color(p.muted),
                        );
                    });
                });

                ui.add_space(crate::theme::vs(26.0));
                ui.label(
                    RichText::new("РАЗДЕЛЫ")
                        .font(font_medium(10.5))
                        .color(p.faint),
                );
                ui.add_space(crate::theme::vs(6.0));
                ui.spacing_mut().item_spacing.y = theme::dp(4.0, 2.5);

                let docs_active = matches!(self.page, Page::Documents | Page::DocumentEdit);
                if draw_nav_item(
                    ui,
                    &p,
                    "Документы",
                    NavIcon::Documents,
                    docs_active,
                    if self.docs.is_empty() { None } else { Some(self.docs.len()) },
                )
                .clicked()
                {
                    nav_click = Some(Page::Documents);
                }
                if draw_nav_item(
                    ui,
                    &p,
                    "Клиенты",
                    NavIcon::Clients,
                    self.page == Page::Clients,
                    if self.clients.is_empty() { None } else { Some(self.clients.len()) },
                )
                .clicked()
                {
                    nav_click = Some(Page::Clients);
                }

                // Нижняя часть сайдбара: настройки, состояние базы и версия.
                // Переключатель темы находится на странице «Настройки».
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let short_version = updater::CURRENT_VERSION
                        .split('.')
                        .take(2)
                        .collect::<Vec<_>>()
                        .join(".");
                    ui.label(
                        RichText::new(format!("РемПриём {short_version} · SQLite"))
                            .font(font_regular(11.0))
                            .color(p.faint),
                    );
                    ui.add_space(crate::theme::vs(8.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 4.0, p.success);
                        ui.label(
                            RichText::new("Локальная база подключена")
                                .font(font_regular(11.5))
                                .color(p.muted),
                        );
                    });
                    ui.add_space(crate::theme::vs(10.0));
                    widgets::hsep(ui, &p);
                    ui.add_space(crate::theme::vs(10.0));
                    // Редактор печатной формы открывается из «Настроек»,
                    // поэтому раздел подсвечивается и на странице шаблона.
                    if draw_nav_item(
                        ui,
                        &p,
                        "Настройки",
                        NavIcon::Settings,
                        matches!(self.page, Page::Settings | Page::Template),
                        None,
                    )
                    .clicked()
                    {
                        nav_click = Some(Page::Settings);
                    }

                    // Доступное обновление — кнопка над «Настройками».
                    let update_label = match &self.update_status {
                        UpdateStatus::Available(info) => Some(format!("Обновление {}", info.version)),
                        UpdateStatus::Downloading { version, .. } => {
                            Some(format!("Загрузка обновления {version}…"))
                        }
                        UpdateStatus::Downloaded { version, .. } => {
                            Some(format!("Установить обновление {version}"))
                        }
                        _ => None,
                    };
                    if let Some(text) = update_label {
                        let w = ui.available_width();
                        ui.add_space(crate::theme::vs(10.0));
                        if ui
                            .add(Btn::new(&text, BtnKind::Tint, &p).small().min_width(w))
                            .on_hover_text("Открыть «Настройки» → «О программе»")
                            .clicked()
                        {
                            nav_click = Some(Page::Settings);
                        }
                    }
                });
            });

        if let Some(target) = nav_click {
            self.request_nav(target);
        }
    }

    // -----------------------------------------------------------------------
    // Отрисовка: модальные окна
    // -----------------------------------------------------------------------

    fn modal_frame(p: &Palette) -> Frame {
        Frame::NONE
            .fill(p.card)
            .stroke(Stroke::new(1.0_f32, p.border_strong))
            .corner_radius(CornerRadius::same(16))
            .shadow(p.shadow)
            .inner_margin(crate::theme::pad(22))
    }

    fn modal_backdrop(&self, ctx: &Context, p: &Palette, id: &'static str) -> bool {
        let screen = ctx.screen_rect();
        let mut clicked = false;
        egui::Area::new(Id::new(id))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(rect, 0.0, p.overlay);
                if response.clicked() {
                    clicked = true;
                }
            });
        clicked
    }

    fn show_confirm(&mut self, ctx: &Context) {
        let Some(confirm) = self.confirm.clone() else {
            return;
        };
        let p = self.palette;
        let mut confirmed = false;
        let mut cancelled = false;

        if self.modal_backdrop(ctx, &p, "confirm_backdrop") {
            cancelled = true;
        }

        egui::Window::new("confirm_modal_window")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(Self::modal_frame(&p))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    let (fg, bg) = if confirm.danger {
                        (p.danger, p.danger_soft)
                    } else {
                        (p.accent, p.accent_soft)
                    };
                    ui.painter().circle_filled(icon_rect.center(), 17.0, bg);
                    ui.painter().text(
                        icon_rect.center() - Vec2::new(0.0, 0.5),
                        Align2::CENTER_CENTER,
                        if confirm.danger { "!" } else { "?" },
                        theme::font_bold(18.0),
                        fg,
                    );
                    ui.label(
                        RichText::new(&confirm.title)
                            .font(font_semibold(18.5))
                            .color(p.text),
                    );
                });
                ui.add_space(crate::theme::vs(10.0));
                ui.add(
                    Label::new(
                        RichText::new(&confirm.message)
                            .font(font_regular(13.5))
                            .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(crate::theme::vs(16.0));
                // Явная высота строки кнопок: иначе right_to_left в вертикальном
                // окне растягивает модалку на всё доступное место.
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), theme::dp(38.0, 32.0)),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let kind = if confirm.danger {
                            BtnKind::DangerSolid
                        } else {
                            BtnKind::Primary
                        };
                        if ui.add(Btn::new(&confirm.confirm_label, kind, &p)).clicked() {
                            confirmed = true;
                        }
                        if ui
                            .add(Btn::new(&confirm.cancel_label, BtnKind::Secondary, &p))
                            .clicked()
                        {
                            cancelled = true;
                        }
                    },
                );
            });

        if confirmed {
            self.confirm = None;
            self.apply_confirm(confirm.action);
        } else if cancelled {
            self.confirm = None;
        }
    }

    // -----------------------------------------------------------------------
    // Отрисовка: уведомления
    // -----------------------------------------------------------------------

    fn show_toasts(&mut self, ctx: &Context) {
        let p = self.palette;
        let now = Instant::now();
        self.toasts.retain(|t| now.duration_since(t.created) < t.kind.duration());
        if self.toasts.is_empty() {
            return;
        }
        let mut next_repaint: Option<Duration> = None;
        for t in &self.toasts {
            let left = t.kind.duration().saturating_sub(now.duration_since(t.created));
            next_repaint = Some(match next_repaint {
                Some(cur) => cur.min(left),
                None => left,
            });
        }
        if let Some(d) = next_repaint {
            ctx.request_repaint_after(d.max(Duration::from_millis(40)));
        }

        let mut dismiss: Option<usize> = None;
        egui::Area::new(Id::new("toasts_area"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, [-20.0, -18.0])
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for (index, toast) in self.toasts.iter().enumerate() {
                        let color = match toast.kind {
                            ToastKind::Success => p.success,
                            ToastKind::Error => p.danger,
                            ToastKind::Info => p.info,
                        };
                        let frame = Frame::NONE
                            .fill(p.card)
                            .stroke(Stroke::new(1.0_f32, mix(p.card, color, 0.45)))
                            .corner_radius(CornerRadius::same(12))
                            .shadow(Shadow {
                                offset: [0, 6],
                                blur: 22,
                                spread: 0,
                                color: Color32::from_black_alpha(if p.dark { 100 } else { 28 }),
                            })
                            .inner_margin(crate::theme::pad_xy(14, 11));
                        frame.show(ui, |ui| {
                            ui.set_max_width(430.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                let (bar, _) = ui.allocate_exact_size(Vec2::new(4.0, 20.0), Sense::hover());
                                ui.painter().rect_filled(bar, CornerRadius::same(2), color);
                                ui.add(
                                    Label::new(
                                        RichText::new(&toast.message)
                                            .font(font_regular(13.0))
                                            .color(p.text),
                                    )
                                    .wrap(),
                                );
                                if ui
                                    .add(Btn::new("×", BtnKind::Ghost, &p).compact().min_width(26.0))
                                    .clicked()
                                {
                                    dismiss = Some(index);
                                }
                            });
                        });
                    }
                });
            });

        if let Some(index) = dismiss {
            if index < self.toasts.len() {
                self.toasts.remove(index);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Отрисовка страниц
    // -----------------------------------------------------------------------

    fn show_page(&mut self, ui: &mut Ui) {
        match self.page {
            Page::Documents => pages::documents::show(self, ui),
            Page::DocumentEdit => pages::document_form::show(self, ui),
            Page::Clients => pages::clients::show(self, ui),
            Page::Template => pages::template::show(self, ui),
            Page::Settings => pages::settings::show(self, ui),
        }
    }
}

/// Отдельная функция, чтобы не держать заимствование `self` при вызове из `preview_doc`.
fn wait_for_preview_number(app: &App, year: i32) -> DocumentWithClient {
    let number = app.db.next_document_number(year);
    receipt::sample_preview_document(&number)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let p = self.palette;
        self.poll_updates(ctx);
        self.sidebar(ctx, p);

        CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg).inner_margin(theme::pad_lrtb(26, 26, 22, 20)))
            .show(ctx, |ui| {
                self.show_page(ui);
            });

        self.show_confirm(ctx);
        self.show_toasts(ctx);
    }
}

// ---------------------------------------------------------------------------
// Иконки навигации
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavIcon {
    Documents,
    Clients,
    Template,
    Settings,
}

fn draw_nav_item(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    icon: NavIcon,
    active: bool,
    badge: Option<usize>,
) -> egui::Response {
    let width = ui.available_width();
    let height = theme::dp(42.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    let bg = if active {
        p.accent_soft
    } else if hovered {
        p.card_alt
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(10), bg);
    }
    if active {
        let bar_h = (rect.height() - theme::dp(20.0, 14.0)).max(8.0);
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.center().y - bar_h * 0.5),
            Vec2::new(3.0, bar_h),
        );
        painter.rect_filled(bar, CornerRadius::same(2), p.accent);
    }
    let fg = if active {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.muted
    };
    let icon_center = egui::pos2(rect.left() + theme::dp(24.0, 20.0), rect.center().y);
    draw_nav_icon(painter, icon_center, icon, fg, bg);

    let font = if active {
        font_semibold(13.5)
    } else {
        font_medium(13.5)
    };
    // Текст выровнен по центру высоты пункта — на одной оси с иконкой.
    let text_pos = egui::pos2(rect.left() + theme::dp(44.0, 38.0), rect.center().y - 0.5);
    painter.text(text_pos, Align2::LEFT_CENTER, label, font, fg);

    if let Some(count) = badge {
        let pill_size = Vec2::new(theme::dp(32.0, 28.0), theme::dp(20.0, 18.0));
        let pill = egui::Rect::from_center_size(
            egui::pos2(rect.right() - theme::dp(22.0, 19.0), rect.center().y),
            pill_size,
        );
        painter.rect_filled(
            pill,
            CornerRadius::same((pill_size.y * 0.5).round() as u8),
            if active { p.card } else { p.card_alt },
        );
        painter.text(
            pill.center() - Vec2::new(0.0, 0.5),
            Align2::CENTER_CENTER,
            count.to_string(),
            theme::font_semibold(11.0),
            if active { p.accent } else { p.muted },
        );
    }
    response
}

pub fn draw_nav_icon(painter: &egui::Painter, center: egui::Pos2, icon: NavIcon, fg: Color32, bg: Color32) {
    let stroke = Stroke::new(1.6_f32, fg);
    match icon {
        NavIcon::Documents => {
            let r = egui::Rect::from_center_size(center, Vec2::new(13.0, 16.0));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            for (i, w) in [6.0_f32, 6.0, 4.0].iter().enumerate() {
                let y = center.y - 3.5 + i as f32 * 3.5;
                painter.line_segment(
                    [egui::pos2(center.x - 3.0, y), egui::pos2(center.x - 3.0 + w, y)],
                    Stroke::new(1.4_f32, fg),
                );
            }
        }
        NavIcon::Clients => {
            painter.circle_stroke(
                egui::pos2(center.x, center.y - 4.0),
                3.3,
                Stroke::new(1.6_f32, fg),
            );
            let pts = vec![
                egui::pos2(center.x - 6.5, center.y + 7.5),
                egui::pos2(center.x - 5.2, center.y + 3.5),
                egui::pos2(center.x - 2.5, center.y + 2.2),
                egui::pos2(center.x + 2.5, center.y + 2.2),
                egui::pos2(center.x + 5.2, center.y + 3.5),
                egui::pos2(center.x + 6.5, center.y + 7.5),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new(1.6_f32, fg)));
        }
        NavIcon::Template => {
            let r = egui::Rect::from_center_size(center, Vec2::new(15.0, 17.0));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(r.left() + 1.0, center.y - 2.5),
                    egui::pos2(r.right() - 1.0, center.y - 2.5),
                ],
                Stroke::new(1.5_f32, fg),
            );
            painter.line_segment(
                [
                    egui::pos2(center.x, center.y - 2.0),
                    egui::pos2(center.x, r.bottom() - 2.0),
                ],
                Stroke::new(1.5_f32, fg),
            );
        }
        NavIcon::Settings => {
            for (y_off, knob_x) in [(-5.0_f32, -2.5_f32), (0.0, 3.0), (5.0, -1.0)].iter() {
                let y = center.y + y_off;
                painter.line_segment(
                    [egui::pos2(center.x - 7.0, y), egui::pos2(center.x + 7.0, y)],
                    Stroke::new(1.5_f32, fg),
                );
                let knob = egui::pos2(center.x + knob_x, y);
                painter.circle_filled(knob, 2.6, bg);
                painter.circle_stroke(knob, 2.4, Stroke::new(1.5_f32, fg));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Иконка приложения
// ---------------------------------------------------------------------------

fn rounded_rect_contains(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    let cx = px.clamp(x + r, x + w - r);
    let cy = py.clamp(y + r, y + h - r);
    (px - cx).powi(2) + (py - cy).powi(2) <= r * r
}

const ICON_PATTERN: [&str; 8] = [
    "111110", "110011", "110011", "111110", "110000", "110000", "110000", "110000",
];

fn sample_icon(fx: f32, fy: f32) -> (u8, u8, u8, u8) {
    // 64x64, скруглённый квадрат с диагональным градиентом и буквой «Р».
    if !rounded_rect_contains(fx, fy, 0.0, 0.0, 64.0, 64.0, 15.0) {
        return (0, 0, 0, 0);
    }
    let t = ((fx + fy) / 128.0).clamp(0.0, 1.0);
    let top = (99.0_f32, 148.0, 255.0);
    let bottom = (48.0, 92.0, 226.0);
    let mut r = top.0 + (bottom.0 - top.0) * t;
    let mut g = top.1 + (bottom.1 - top.1) * t;
    let mut b = top.2 + (bottom.2 - top.2) * t;

    // Буква «Р» из пиксельной сетки 6×8.
    let cell = 5.0;
    let x0 = 17.0;
    let y0 = 12.0;
    let mut in_letter = false;
    if fx >= x0 && fx < x0 + 6.0 * cell && fy >= y0 && fy < y0 + 8.0 * cell {
        let col = ((fx - x0) / cell).floor() as usize;
        let row = ((fy - y0) / cell).floor() as usize;
        if row < 8 && col < 6 && ICON_PATTERN[row].as_bytes()[col] == b'1' {
            in_letter = true;
        }
    }
    if in_letter {
        r = r + (255.0 - r) * 0.96;
        g = g + (255.0 - g) * 0.96;
        b = b + (255.0 - b) * 0.96;
    }
    (r.round() as u8, g.round() as u8, b.round() as u8, 255)
}

pub fn make_window_icon() -> egui::IconData {
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let sub = 4;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut acc = [0u32; 4];
            for sy in 0..sub {
                for sx in 0..sub {
                    let fx = x as f32 + (sx as f32 + 0.5) / sub as f32;
                    let fy = y as f32 + (sy as f32 + 0.5) / sub as f32;
                    let (r, g, b, a) = sample_icon(fx, fy);
                    acc[0] += r as u32 * a as u32;
                    acc[1] += g as u32 * a as u32;
                    acc[2] += b as u32 * a as u32;
                    acc[3] += a as u32;
                }
            }
            let n = (sub * sub) as u32;
            let alpha = acc[3] / n;
            let (r, g, b) = if alpha > 0 {
                (
                    (acc[0] / acc[3]) as u8,
                    (acc[1] / acc[3]) as u8,
                    (acc[2] / acc[3]) as u8,
                )
            } else {
                (0, 0, 0)
            };
            let idx = (y * SIZE + x) * 4;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = alpha as u8;
        }
    }
    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
