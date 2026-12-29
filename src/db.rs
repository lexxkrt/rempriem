use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use rusqlite::{params, Connection, ErrorCode, OptionalExtension};

use crate::models::*;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS clients (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    full_name   TEXT NOT NULL,
    address     TEXT NOT NULL DEFAULT '',
    phone       TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS documents (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    number              TEXT NOT NULL UNIQUE,
    accepted_at         TEXT NOT NULL,
    client_id           INTEGER NOT NULL REFERENCES clients(id) ON DELETE RESTRICT,
    item_name           TEXT NOT NULL,
    serial_number       TEXT NOT NULL DEFAULT '',
    completeness        TEXT NOT NULL DEFAULT '',
    defect              TEXT NOT NULL DEFAULT '',
    condition_note      TEXT NOT NULL DEFAULT '',
    estimated_cost      REAL NOT NULL DEFAULT 0,
    extra_services      REAL NOT NULL DEFAULT 0,
    extra_items         TEXT NOT NULL DEFAULT '[]',
    prepayment          REAL NOT NULL DEFAULT 0,
    is_warranty         INTEGER NOT NULL DEFAULT 0,
    sale_date           TEXT,
    warranty_months     INTEGER NOT NULL DEFAULT 12,
    warranty_end_date   TEXT,
    warranty_end_manual INTEGER NOT NULL DEFAULT 0,
    diagnostics_date    TEXT,
    diagnostics_manual  INTEGER NOT NULL DEFAULT 0,
    issued_at           TEXT,
    client_informed     INTEGER NOT NULL DEFAULT 0,
    client_informed_at  TEXT,
    pickup_required     INTEGER NOT NULL DEFAULT 0,
    pickup_address      TEXT NOT NULL DEFAULT '',
    pickup_date         TEXT,
    pickup_time         TEXT NOT NULL DEFAULT '',
    courier             TEXT NOT NULL DEFAULT '',
    pickup_note         TEXT NOT NULL DEFAULT '',
    status              TEXT NOT NULL DEFAULT 'accepted',
    notes               TEXT NOT NULL DEFAULT '',
    created_at          TEXT NOT NULL,
    updated_at          TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_documents_client ON documents(client_id);
CREATE INDEX IF NOT EXISTS idx_documents_accepted ON documents(accepted_at);
CREATE INDEX IF NOT EXISTS idx_documents_status ON documents(status);

CREATE TABLE IF NOT EXISTS document_attachments (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    document_id   INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    original_name TEXT NOT NULL,
    stored_name   TEXT NOT NULL,
    kind          TEXT NOT NULL DEFAULT 'document',
    size          INTEGER NOT NULL DEFAULT 0,
    added_at      TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_attachments_document ON document_attachments(document_id);

CREATE TABLE IF NOT EXISTS settings (
    key     TEXT PRIMARY KEY,
    value   TEXT NOT NULL
);
"#;

pub const SETTING_THEME: &str = "theme";
/// Компактный режим интерфейса: "1" — включён, "0" (или нет записи) — обычный.
pub const SETTING_COMPACT: &str = "compact_mode";
pub const SETTING_TEMPLATE: &str = "print_template";
pub const SETTING_DIAGNOSTICS_DAYS: &str = "diagnostics_days";
pub const SETTING_WARRANTY_WARNING_DAYS: &str = "warranty_warning_days";

/// Максимальный размер одного вложения — 200 МБ.
const MAX_ATTACHMENT_BYTES: u64 = 200 * 1024 * 1024;

/// Создаёт недостающие таблицы и обновляет схему старых баз до актуальной.
fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(SCHEMA)
        .map_err(|e| db_err("Ошибка создания таблиц", e))?;
    migrate_documents(conn).map_err(|e| db_err("Ошибка обновления схемы данных", e))
}

fn migrate_documents(conn: &Connection) -> rusqlite::Result<()> {
    let cols: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(documents)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        rows.flatten().collect()
    };
    let has = |name: &str| cols.iter().any(|c| c == name);
    let alters: [(&str, &str); 18] = [
        (
            "extra_services",
            "ALTER TABLE documents ADD COLUMN extra_services REAL NOT NULL DEFAULT 0",
        ),
        (
            "extra_items",
            "ALTER TABLE documents ADD COLUMN extra_items TEXT NOT NULL DEFAULT '[]'",
        ),
        (
            "is_warranty",
            "ALTER TABLE documents ADD COLUMN is_warranty INTEGER NOT NULL DEFAULT 0",
        ),
        ("sale_date", "ALTER TABLE documents ADD COLUMN sale_date TEXT"),
        (
            "warranty_months",
            "ALTER TABLE documents ADD COLUMN warranty_months INTEGER NOT NULL DEFAULT 12",
        ),
        (
            "warranty_end_date",
            "ALTER TABLE documents ADD COLUMN warranty_end_date TEXT",
        ),
        (
            "warranty_end_manual",
            "ALTER TABLE documents ADD COLUMN warranty_end_manual INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "diagnostics_date",
            "ALTER TABLE documents ADD COLUMN diagnostics_date TEXT",
        ),
        (
            "diagnostics_manual",
            "ALTER TABLE documents ADD COLUMN diagnostics_manual INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "issued_at",
            "ALTER TABLE documents ADD COLUMN issued_at TEXT",
        ),
        (
            "client_informed",
            "ALTER TABLE documents ADD COLUMN client_informed INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "client_informed_at",
            "ALTER TABLE documents ADD COLUMN client_informed_at TEXT",
        ),
        (
            "pickup_required",
            "ALTER TABLE documents ADD COLUMN pickup_required INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "pickup_address",
            "ALTER TABLE documents ADD COLUMN pickup_address TEXT NOT NULL DEFAULT ''",
        ),
        (
            "pickup_date",
            "ALTER TABLE documents ADD COLUMN pickup_date TEXT",
        ),
        (
            "pickup_time",
            "ALTER TABLE documents ADD COLUMN pickup_time TEXT NOT NULL DEFAULT ''",
        ),
        (
            "courier",
            "ALTER TABLE documents ADD COLUMN courier TEXT NOT NULL DEFAULT ''",
        ),
        (
            "pickup_note",
            "ALTER TABLE documents ADD COLUMN pickup_note TEXT NOT NULL DEFAULT ''",
        ),
    ];
    for (name, sql) in alters {
        if !has(name) {
            conn.execute_batch(sql)?;
        }
    }
    // В старых базах вместо даты диагностики хранилась плановая дата готовности —
    // переносим её как дату диагностики, чтобы поле не осталось пустым.
    if !has("diagnostics_date") && has("due_date") {
        conn.execute_batch(
            "UPDATE documents SET diagnostics_date = due_date WHERE diagnostics_date IS NULL",
        )?;
    }
    // В версии 1.1.0 статусы «Диагностика» и «Ждём запчасти» удалены: документы
    // из них переводим в ближайшие оставшиеся статусы («Принят» и «В ремонте»).
    conn.execute_batch(
        "UPDATE documents SET status = 'accepted' WHERE status = 'diagnostics';
         UPDATE documents SET status = 'repair' WHERE status = 'waiting_parts';",
    )?;
    Ok(())
}

pub struct Database {
    conn: Connection,
    path: PathBuf,
}

fn db_err(context: &str, err: rusqlite::Error) -> String {
    format!("{context}: {err}")
}

fn is_constraint(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(e, _) if e.code == ErrorCode::ConstraintViolation
    )
}

fn now_string() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Оставляет в имени файла только безопасные символы (кириллица разрешена).
fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '(' | ')' | '+' | ',' | '[' | ']') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let result: String = trimmed.chars().take(120).collect();
    if result.is_empty() {
        "file".to_string()
    } else {
        result
    }
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать папку для базы данных: {e}"))?;
        }
        let conn = Connection::open(path)
            .map_err(|e| format!("Не удалось открыть базу данных {}: {e}", path.display()))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| db_err("Ошибка настройки базы данных", e))?;
        init_schema(&conn)?;
        Ok(Self {
            conn,
            path: path.to_path_buf(),
        })
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| db_err("Ошибка открытия БД", e))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| db_err("Ошибка настройки БД", e))?;
        init_schema(&conn)?;
        Ok(Self {
            conn,
            path: PathBuf::from(":memory:"),
        })
    }

    // -----------------------------------------------------------------------
    // Настройки
    // -----------------------------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| db_err("Не удалось сохранить настройку", e))?;
        Ok(())
    }

    pub fn load_theme(&self) -> ThemeMode {
        self.get_setting(SETTING_THEME)
            .map(|v| ThemeMode::from_str(&v))
            .unwrap_or_default()
    }

    pub fn save_theme(&self, theme: ThemeMode) -> Result<(), String> {
        self.set_setting(SETTING_THEME, theme.as_str())
    }

    /// Включён ли компактный режим (по умолчанию — обычный).
    pub fn load_compact(&self) -> bool {
        self.get_setting(SETTING_COMPACT)
            .map(|v| matches!(v.trim(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false)
    }

    pub fn save_compact(&self, on: bool) -> Result<(), String> {
        self.set_setting(SETTING_COMPACT, if on { "1" } else { "0" })
    }

    pub fn load_template(&self) -> PrintTemplate {
        self.get_setting(SETTING_TEMPLATE)
            .and_then(|raw| serde_json::from_str::<PrintTemplate>(&raw).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save_template(&self, template: &PrintTemplate) -> Result<(), String> {
        let clean = template.clone().sanitized();
        let raw = serde_json::to_string(&clean)
            .map_err(|e| format!("Не удалось подготовить шаблон к сохранению: {e}"))?;
        self.set_setting(SETTING_TEMPLATE, &raw)
    }

    /// Срок диагностики в днях (дата приёма + N дней).
    pub fn load_diagnostics_days(&self) -> i64 {
        self.get_setting(SETTING_DIAGNOSTICS_DAYS)
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|v| v.clamp(1, MAX_DIAGNOSTICS_DAYS))
            .unwrap_or(DEFAULT_DIAGNOSTICS_DAYS)
    }

    pub fn save_diagnostics_days(&self, days: i64) -> Result<i64, String> {
        let value = days.clamp(1, MAX_DIAGNOSTICS_DAYS);
        self.set_setting(SETTING_DIAGNOSTICS_DAYS, &value.to_string())?;
        Ok(value)
    }

    /// День ремонта (с даты приёма), начиная с которого показывается предупреждение.
    pub fn load_warranty_warning_days(&self) -> i64 {
        self.get_setting(SETTING_WARRANTY_WARNING_DAYS)
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|v| v.clamp(1, WARRANTY_REPAIR_MAX_DAYS))
            .unwrap_or(DEFAULT_WARRANTY_WARNING_DAYS)
    }

    pub fn save_warranty_warning_days(&self, days: i64) -> Result<i64, String> {
        let value = days.clamp(1, WARRANTY_REPAIR_MAX_DAYS);
        self.set_setting(SETTING_WARRANTY_WARNING_DAYS, &value.to_string())?;
        Ok(value)
    }

    // -----------------------------------------------------------------------
    // Клиенты
    // -----------------------------------------------------------------------

    pub fn list_clients(&self) -> Result<Vec<Client>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, full_name, address, phone, created_at, updated_at
                 FROM clients",
            )
            .map_err(|e| db_err("Не удалось прочитать список клиентов", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Client {
                    id: row.get(0)?,
                    full_name: row.get(1)?,
                    address: row.get(2)?,
                    phone: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            })
            .map_err(|e| db_err("Не удалось прочитать список клиентов", e))?;
        let mut clients = Vec::new();
        for row in rows {
            clients.push(row.map_err(|e| db_err("Ошибка чтения клиента", e))?);
        }
        // Сортировка с учётом регистра кириллицы (SQLite NOCASE её не понимает).
        clients.sort_by(|a, b| {
            a.full_name
                .to_lowercase()
                .cmp(&b.full_name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(clients)
    }

    pub fn insert_client(&self, input: &ClientInput) -> Result<i64, String> {
        let mut clean = input.trimmed();
        // Телефон хранится в нормализованном виде: +7 (900) 123-45-67.
        if let Some(phone) = normalize_phone(&clean.phone) {
            clean.phone = phone;
        }
        let now = now_string();
        self.conn
            .execute(
                "INSERT INTO clients (full_name, address, phone, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![clean.full_name, clean.address, clean.phone, now],
            )
            .map_err(|e| db_err("Не удалось добавить клиента", e))?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_client(&self, id: i64, input: &ClientInput) -> Result<(), String> {
        let mut clean = input.trimmed();
        if let Some(phone) = normalize_phone(&clean.phone) {
            clean.phone = phone;
        }
        let changed = self
            .conn
            .execute(
                "UPDATE clients
                 SET full_name = ?1, address = ?2, phone = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![clean.full_name, clean.address, clean.phone, now_string(), id],
            )
            .map_err(|e| db_err("Не удалось сохранить клиента", e))?;
        if changed == 0 {
            return Err("Клиент не найден — возможно, запись уже удалена.".to_string());
        }
        Ok(())
    }

    pub fn count_documents_for_client(&self, client_id: i64) -> i64 {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM documents WHERE client_id = ?1",
                params![client_id],
                |row| row.get(0),
            )
            .unwrap_or(0)
    }

    pub fn delete_client(&self, id: i64) -> Result<(), String> {
        let count = self.count_documents_for_client(id);
        if count > 0 {
            return Err(format!(
                "Нельзя удалить клиента: за ним закреплено документов — {count}. Сначала удалите или переназначьте документы."
            ));
        }
        let changed = self
            .conn
            .execute("DELETE FROM clients WHERE id = ?1", params![id])
            .map_err(|e| db_err("Не удалось удалить клиента", e))?;
        if changed == 0 {
            return Err("Клиент не найден.".to_string());
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Документы
    // -----------------------------------------------------------------------

    pub fn next_document_number(&self, year: i32) -> String {
        let prefix = format!("{year}-");
        let mut max = 0u32;
        if let Ok(mut stmt) = self
            .conn
            .prepare("SELECT number FROM documents WHERE number LIKE ?1")
        {
            let pattern = format!("{prefix}%");
            if let Ok(rows) = stmt.query_map(params![pattern], |row| row.get::<_, String>(0)) {
                for number in rows.flatten() {
                    if let Some(rest) = number.strip_prefix(&prefix) {
                        if let Ok(value) = rest.parse::<u32>() {
                            max = max.max(value);
                        }
                    }
                }
            }
        }
        format!("{prefix}{:04}", max + 1)
    }

    pub fn list_documents(&self) -> Result<Vec<DocumentWithClient>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT d.id, d.number, d.accepted_at, d.client_id, d.item_name, d.serial_number,
                        d.completeness, d.defect, d.condition_note, d.estimated_cost, d.extra_services,
                        d.prepayment, d.is_warranty, d.sale_date, d.warranty_months, d.warranty_end_date,
                        d.warranty_end_manual, d.diagnostics_date, d.diagnostics_manual, d.status,
                        d.notes, d.created_at, d.updated_at,
                        d.pickup_required, d.pickup_address, d.pickup_date, d.pickup_time, d.courier,
                        d.pickup_note, d.extra_items, d.issued_at,
                        d.client_informed, d.client_informed_at,
                        c.id, c.full_name, c.address, c.phone, c.created_at, c.updated_at
                 FROM documents d
                 JOIN clients c ON c.id = d.client_id
                 ORDER BY d.accepted_at DESC, d.id DESC",
            )
            .map_err(|e| db_err("Не удалось прочитать список документов", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(DocumentWithClient {
                    doc: Document {
                        id: row.get(0)?,
                        number: row.get(1)?,
                        accepted_at: row.get(2)?,
                        client_id: row.get(3)?,
                        item_name: row.get(4)?,
                        serial_number: row.get(5)?,
                        completeness: row.get(6)?,
                        defect: row.get(7)?,
                        condition_note: row.get(8)?,
                        estimated_cost: row.get(9)?,
                        extra_services: row.get(10)?,
                        prepayment: row.get(11)?,
                        is_warranty: row.get::<_, i64>(12)? != 0,
                        sale_date: row.get(13)?,
                        warranty_months: row.get(14)?,
                        warranty_end_date: row.get(15)?,
                        warranty_end_manual: row.get::<_, i64>(16)? != 0,
                        diagnostics_date: row.get(17)?,
                        diagnostics_manual: row.get::<_, i64>(18)? != 0,
                        status: DocStatus::from_db(&row.get::<_, String>(19)?),
                        notes: row.get(20)?,
                        created_at: row.get(21)?,
                        updated_at: row.get(22)?,
                        pickup_required: row.get::<_, i64>(23)? != 0,
                        pickup_address: row.get(24)?,
                        pickup_date: row.get(25)?,
                        pickup_time: row.get(26)?,
                        courier: row.get(27)?,
                        pickup_note: row.get(28)?,
                        extra_items: serde_json::from_str::<Vec<ExtraItem>>(
                            &row.get::<_, String>(29)?,
                        )
                        .unwrap_or_default(),
                        issued_at: row.get(30)?,
                        client_informed: row.get::<_, i64>(31)? != 0,
                        client_informed_at: row.get(32)?,
                    },
                    client: Client {
                        id: row.get(33)?,
                        full_name: row.get(34)?,
                        address: row.get(35)?,
                        phone: row.get(36)?,
                        created_at: row.get(37)?,
                        updated_at: row.get(38)?,
                    },
                })
            })
            .map_err(|e| db_err("Не удалось прочитать список документов", e))?;
        let mut docs = Vec::new();
        for row in rows {
            docs.push(row.map_err(|e| db_err("Ошибка чтения документа", e))?);
        }
        Ok(docs)
    }

    /// Приводит документ к согласованному виду перед записью в базу.
    fn normalize_doc_input(input: &DocumentInput) -> DocumentInput {
        let mut out = input.clone();
        // Детализация доп. услуг: пустые строки отбрасываются, итог считается по таблице.
        out.extra_items = out
            .extra_items
            .iter()
            .filter(|i| !i.name.trim().is_empty() || i.amount.abs() > 0.0001)
            .map(|i| ExtraItem {
                name: i.name.trim().to_string(),
                amount: ((i.amount.max(0.0)) * 100.0).round() / 100.0,
            })
            .collect();
        if !out.extra_items.is_empty() {
            out.extra_services = extra_items_total(&out.extra_items);
        } else {
            out.extra_services = out.extra_services.max(0.0);
        }
        out.prepayment = out.prepayment.max(0.0);
        out.issued_at = out
            .issued_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        // Информирование клиента о готовности: дата и признак согласованы.
        out.client_informed_at = out
            .client_informed_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if out.client_informed && out.client_informed_at.is_none() {
            out.client_informed_at = Some(crate::models::today_iso());
        }
        out.client_informed = out.client_informed_at.is_some();
        if out.is_warranty {
            // По гарантии ремонт бесплатный: платными могут быть только доп. услуги.
            out.estimated_cost = 0.0;
            out.warranty_months = out.warranty_months.clamp(1, MAX_WARRANTY_MONTHS);
        } else {
            out.warranty_months = DEFAULT_WARRANTY_MONTHS;
            out.sale_date = None;
            out.warranty_end_date = None;
            out.warranty_end_manual = false;
        }
        if !out.pickup_required {
            out.pickup_address.clear();
            out.pickup_date = None;
            out.pickup_time.clear();
            out.courier.clear();
            out.pickup_note.clear();
        }
        out
    }

    fn insert_document_inner(&self, input: &DocumentInput) -> Result<i64, String> {
        let input = &Self::normalize_doc_input(input);
        let now = now_string();
        self.conn
            .execute(
                "INSERT INTO documents
                 (number, accepted_at, client_id, item_name, serial_number, completeness, defect,
                  condition_note, estimated_cost, extra_services, prepayment, is_warranty, sale_date,
                  warranty_months, warranty_end_date, warranty_end_manual, diagnostics_date,
                  diagnostics_manual, pickup_required, pickup_address, pickup_date, pickup_time,
                  courier, pickup_note, extra_items, issued_at, client_informed, client_informed_at,
                  status, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                         ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?31)",
                params![
                    input.number,
                    input.accepted_at,
                    input.client_id,
                    input.item_name,
                    input.serial_number,
                    input.completeness,
                    input.defect,
                    input.condition_note,
                    input.estimated_cost,
                    input.extra_services,
                    input.prepayment,
                    input.is_warranty as i64,
                    input.sale_date,
                    input.warranty_months,
                    input.warranty_end_date,
                    input.warranty_end_manual as i64,
                    input.diagnostics_date,
                    input.diagnostics_manual as i64,
                    input.pickup_required as i64,
                    input.pickup_address,
                    input.pickup_date,
                    input.pickup_time,
                    input.courier,
                    input.pickup_note,
                    serde_json::to_string(&input.extra_items).unwrap_or_else(|_| "[]".to_string()),
                    input.issued_at,
                    input.client_informed as i64,
                    input.client_informed_at,
                    input.status.as_str(),
                    input.notes,
                    now,
                ],
            )
            .map_err(|e| {
                if is_constraint(&e) {
                    format!(
                        "Документ с номером «{}» уже существует. Укажите другой номер.",
                        input.number
                    )
                } else {
                    db_err("Не удалось сохранить документ", e)
                }
            })?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn insert_document(&self, input: &DocumentInput) -> Result<i64, String> {
        self.insert_document_inner(input)
    }

    pub fn update_document(&self, id: i64, input: &DocumentInput) -> Result<(), String> {
        let input = &Self::normalize_doc_input(input);
        let changed = self
            .conn
            .execute(
                "UPDATE documents SET
                    number = ?1, accepted_at = ?2, client_id = ?3, item_name = ?4,
                    serial_number = ?5, completeness = ?6, defect = ?7, condition_note = ?8,
                    estimated_cost = ?9, extra_services = ?10, prepayment = ?11, is_warranty = ?12,
                    sale_date = ?13, warranty_months = ?14, warranty_end_date = ?15,
                    warranty_end_manual = ?16, diagnostics_date = ?17, diagnostics_manual = ?18,
                    status = ?19, notes = ?20, pickup_required = ?21, pickup_address = ?22,
                    pickup_date = ?23, pickup_time = ?24, courier = ?25, pickup_note = ?26,
                    extra_items = ?27, issued_at = ?28, client_informed = ?29,
                    client_informed_at = ?30, updated_at = ?31
                 WHERE id = ?32",
                params![
                    input.number,
                    input.accepted_at,
                    input.client_id,
                    input.item_name,
                    input.serial_number,
                    input.completeness,
                    input.defect,
                    input.condition_note,
                    input.estimated_cost,
                    input.extra_services,
                    input.prepayment,
                    input.is_warranty as i64,
                    input.sale_date,
                    input.warranty_months,
                    input.warranty_end_date,
                    input.warranty_end_manual as i64,
                    input.diagnostics_date,
                    input.diagnostics_manual as i64,
                    input.status.as_str(),
                    input.notes,
                    input.pickup_required as i64,
                    input.pickup_address,
                    input.pickup_date,
                    input.pickup_time,
                    input.courier,
                    input.pickup_note,
                    serde_json::to_string(&input.extra_items).unwrap_or_else(|_| "[]".to_string()),
                    input.issued_at,
                    input.client_informed as i64,
                    input.client_informed_at,
                    now_string(),
                    id,
                ],
            )
            .map_err(|e| {
                if is_constraint(&e) {
                    format!(
                        "Документ с номером «{}» уже существует. Укажите другой номер.",
                        input.number
                    )
                } else {
                    db_err("Не удалось сохранить документ", e)
                }
            })?;
        if changed == 0 {
            return Err("Документ не найден — возможно, запись уже удалена.".to_string());
        }
        Ok(())
    }

    pub fn delete_document(&self, id: i64) -> Result<(), String> {
        let changed = self
            .conn
            .execute("DELETE FROM documents WHERE id = ?1", params![id])
            .map_err(|e| db_err("Не удалось удалить документ", e))?;
        if changed == 0 {
            return Err("Документ не найден.".to_string());
        }
        // Вложения удаляются каскадно в базе, а файлы — здесь.
        let dir = self.attachments_root().join(id.to_string());
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Вложения документов (фото и файлы)
    // -----------------------------------------------------------------------

    /// Папка с файлами вложений: рядом с базой данных, в подпапке `attachments`.
    pub fn attachments_root(&self) -> PathBuf {
        match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join("attachments"),
            _ => PathBuf::from("attachments"),
        }
    }

    pub fn attachment_path(&self, att: &Attachment) -> PathBuf {
        self.attachments_root()
            .join(att.document_id.to_string())
            .join(&att.stored_name)
    }

    pub fn list_attachments(&self, document_id: i64) -> Result<Vec<Attachment>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, document_id, original_name, stored_name, kind, size, added_at
                 FROM document_attachments WHERE document_id = ?1 ORDER BY id",
            )
            .map_err(|e| db_err("Не удалось прочитать список вложений", e))?;
        let rows = stmt
            .query_map(params![document_id], |row| {
                Ok(Attachment {
                    id: row.get(0)?,
                    document_id: row.get(1)?,
                    original_name: row.get(2)?,
                    stored_name: row.get(3)?,
                    kind: AttachmentKind::from_db(&row.get::<_, String>(4)?),
                    size: row.get(5)?,
                    added_at: row.get(6)?,
                })
            })
            .map_err(|e| db_err("Не удалось прочитать список вложений", e))?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(|e| db_err("Ошибка чтения вложения", e))?);
        }
        Ok(items)
    }

    /// Количество вложений по всем документам (для списка документов).
    pub fn attachment_counts(&self) -> HashMap<i64, usize> {
        let mut map = HashMap::new();
        if let Ok(mut stmt) = self
            .conn
            .prepare("SELECT document_id, COUNT(*) FROM document_attachments GROUP BY document_id")
        {
            if let Ok(rows) = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))) {
                for (doc_id, count) in rows.flatten() {
                    map.insert(doc_id, count.max(0) as usize);
                }
            }
        }
        map
    }

    /// Ранее использованные экспедиторы: сначала последний использованный.
    pub fn list_couriers(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare(
            "SELECT courier, MAX(updated_at) AS last_used FROM documents
             WHERE trim(courier) <> '' GROUP BY courier
             ORDER BY last_used DESC, courier ASC LIMIT 30",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for name in rows.flatten() {
                    let name = name.trim().to_string();
                    if !name.is_empty() && !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
        }
        out
    }

    /// Копирует файл в папку вложений документа и записывает его в базу.
    pub fn add_attachment(&self, document_id: i64, source: &Path) -> Result<Attachment, String> {
        let meta = fs::metadata(source)
            .map_err(|e| format!("Не удалось прочитать файл «{}»: {e}", source.display()))?;
        if !meta.is_file() {
            return Err(format!("«{}» не является файлом.", source.display()));
        }
        if meta.len() == 0 {
            return Err(format!("Файл «{}» пуст — прикрепить его нельзя.", source.display()));
        }
        if meta.len() > MAX_ATTACHMENT_BYTES {
            return Err(format!(
                "Файл «{}» больше 200 МБ — такой файл прикрепить нельзя.",
                source.display()
            ));
        }
        let original_name = source
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or("file")
            .to_string();
        let dir = self.attachments_root().join(document_id.to_string());
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Не удалось создать папку для вложений: {e}"))?;

        let safe = sanitize_file_name(&original_name);
        let stamp = Local::now().timestamp_millis();
        let mut stored_name = format!("{stamp}-{safe}");
        let mut counter = 2;
        while dir.join(&stored_name).exists() {
            stored_name = format!("{stamp}-{counter}-{safe}");
            counter += 1;
        }
        let dest = dir.join(&stored_name);
        fs::copy(source, &dest).map_err(|e| {
            format!(
                "Не удалось скопировать файл «{}»: {e}",
                source.display()
            )
        })?;

        let kind = attachment_kind_for_path(source);
        let size = meta.len() as i64;
        let added_at = now_string();
        let insert = self.conn.execute(
            "INSERT INTO document_attachments
             (document_id, original_name, stored_name, kind, size, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![document_id, original_name, stored_name, kind.as_str(), size, added_at],
        );
        match insert {
            Ok(_) => Ok(Attachment {
                id: self.conn.last_insert_rowid(),
                document_id,
                original_name,
                stored_name,
                kind,
                size,
                added_at,
            }),
            Err(e) => {
                let _ = fs::remove_file(&dest);
                if is_constraint(&e) {
                    Err("Документ не найден — возможно, он уже удалён.".to_string())
                } else {
                    Err(db_err("Не удалось сохранить вложение", e))
                }
            }
        }
    }

    pub fn delete_attachment(&self, id: i64) -> Result<(), String> {
        let row: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT document_id, stored_name FROM document_attachments WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| db_err("Не удалось прочитать вложение", e))?;
        let Some((document_id, stored_name)) = row else {
            return Err("Вложение не найдено — возможно, оно уже удалено.".to_string());
        };
        self.conn
            .execute("DELETE FROM document_attachments WHERE id = ?1", params![id])
            .map_err(|e| db_err("Не удалось удалить вложение", e))?;
        let dir = self.attachments_root().join(document_id.to_string());
        let _ = fs::remove_file(dir.join(&stored_name));
        let _ = fs::remove_dir(&dir);
        Ok(())
    }

    #[cfg(test)]
    pub fn set_document_status(&self, id: i64, status: DocStatus) -> Result<(), String> {
        let changed = self
            .conn
            .execute(
                "UPDATE documents SET status = ?1, updated_at = ?2 WHERE id = ?3",
                params![status.as_str(), now_string(), id],
            )
            .map_err(|e| db_err("Не удалось изменить статус", e))?;
        if changed == 0 {
            return Err("Документ не найден.".to_string());
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Резервная копия и демо-данные
    // -----------------------------------------------------------------------

    fn backup_with_prefix(&self, dir: &Path, prefix: &str, stamp: &str) -> Result<PathBuf, String> {
        fs::create_dir_all(dir)
            .map_err(|e| format!("Не удалось создать папку для резервной копии: {e}"))?;
        let mut target = dir.join(format!("{prefix}-{stamp}.db"));
        let mut counter = 2;
        while target.exists() {
            target = dir.join(format!("{prefix}-{stamp}-{counter}.db"));
            counter += 1;
        }
        let target_str = target
            .to_str()
            .ok_or_else(|| "Некорректный путь для резервной копии.".to_string())?;
        if self.path == Path::new(":memory:") {
            return Err("Резервное копирование недоступно для тестовой базы в памяти.".to_string());
        }
        self.conn
            .execute("VACUUM INTO ?1", params![target_str])
            .map_err(|e| db_err("Не удалось создать резервную копию", e))?;
        Ok(target)
    }

    /// Создаёт согласованную копию базы через VACUUM INTO (работает и в WAL-режиме).
    pub fn backup_to(&self, dir: &Path) -> Result<PathBuf, String> {
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        self.backup_with_prefix(dir, "rempriem-backup", &stamp)
    }

    /// Автоматическая резервная копия после сохранения документа.
    /// В папке `dir` хранятся только последние `keep` автоматических копий
    /// (ручные копии с другим префиксом не затрагиваются).
    pub fn auto_backup(&self, dir: &Path, keep: usize) -> Result<PathBuf, String> {
        // Наносекунды в имени дают хронологический порядок при сортировке по имени.
        let stamp = Local::now().format("%Y%m%d-%H%M%S-%9f").to_string();
        let target = self.backup_with_prefix(dir, "rempriem-auto", &stamp)?;
        let keep = keep.max(1);
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .map_err(|e| format!("Не удалось прочитать папку резервных копий: {e}"))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("rempriem-auto-") && n.ends_with(".db"))
                        .unwrap_or(false)
            })
            .collect();
        files.sort();
        if files.len() > keep {
            let remove_count = files.len() - keep;
            for old in files.into_iter().take(remove_count) {
                if old != target {
                    let _ = fs::remove_file(old);
                }
            }
        }
        Ok(target)
    }

    /// Заполняет пустую базу правдоподобными демонстрационными данными.
    pub fn seed_demo(&self) -> Result<(), String> {
        let clients_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM clients", [], |r| r.get(0))
            .unwrap_or(0);
        let docs_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM documents", [], |r| r.get(0))
            .unwrap_or(0);
        if clients_count > 0 || docs_count > 0 {
            return Err("Демо-данные можно загрузить только в пустую базу.".to_string());
        }

        let c1 = self.insert_client(&ClientInput {
            full_name: "Иванова Мария Сергеевна".into(),
            address: "г. Москва, ул. Ленина, д. 12, кв. 45".into(),
            phone: "+7 (916) 245-18-32".into(),
        })?;
        let c2 = self.insert_client(&ClientInput {
            full_name: "Петров Алексей Владимирович".into(),
            address: "г. Москва, пр-т Мира, д. 78, кв. 9".into(),
            phone: "+7 (903) 771-04-56".into(),
        })?;
        let c3 = self.insert_client(&ClientInput {
            full_name: "Соколова Елена Дмитриевна".into(),
            address: "г. Химки, ул. Победы, д. 4, кв. 101".into(),
            phone: "+7 (925) 310-62-77".into(),
        })?;
        let c4 = self.insert_client(&ClientInput {
            full_name: "Морозов Дмитрий Андреевич".into(),
            address: "г. Москва, ул. Арбат, д. 24, кв. 3".into(),
            phone: "+7 (999) 815-44-20".into(),
        })?;

        let today = today_iso();
        let year: i32 = Local::now()
            .format("%Y")
            .to_string()
            .parse()
            .unwrap_or(2026);

        struct DemoDoc {
            client_id: i64,
            item: &'static str,
            serial: &'static str,
            completeness: &'static str,
            defect: &'static str,
            condition: &'static str,
            accepted_offset: i64,
            cost: f64,
            extra: f64,
            /// Название дополнительной услуги (если extra > 0).
            extra_name: &'static str,
            prepay: f64,
            is_warranty: bool,
            /// Дата продажи относительно сегодняшнего дня (для гарантийных).
            sale_offset: i64,
            warranty_months: i64,
            status: DocStatus,
            notes: &'static str,
            pickup: bool,
        }

        let demo_docs = [
            DemoDoc {
                client_id: c2,
                item: "Ноутбук ASUS VivoBook 15 X513EA",
                serial: "M1N0CV03L123456",
                completeness: "Ноутбук, блок питания 65 Вт, документация",
                defect: "Не включается, индикатор зарядки не горит",
                condition: "Потёртости на крышке, трещина на углу корпуса",
                accepted_offset: -1,
                cost: 4500.0,
                extra: 0.0,
                extra_name: "",
                prepay: 1500.0,
                is_warranty: false,
                sale_offset: 0,
                warranty_months: 12,
                status: DocStatus::PickupRequested,
                notes: "Клиент просит согласовать стоимость по телефону до начала ремонта.",
                pickup: true,
            },
            DemoDoc {
                client_id: c1,
                item: "Смартфон Samsung Galaxy S22",
                serial: "R5CT30ABCDE",
                completeness: "Смартфон, чехол",
                defect: "Не работает разъём зарядки, быстро разряжается",
                condition: "Царапины на экране, скол на рамке",
                accepted_offset: -3,
                cost: 0.0,
                extra: 500.0,
                extra_name: "Настройка и перенос данных",
                prepay: 0.0,
                is_warranty: true,
                sale_offset: -300,
                warranty_months: 12,
                status: DocStatus::Ready,
                notes: "Гарантийный случай. Дополнительная услуга — настройка и перенос данных (оплачивается отдельно).",
                pickup: false,
            },
            DemoDoc {
                client_id: c3,
                item: "Кофемашина De'Longhi Magnifica S ECAM 22.110",
                serial: "1234567890",
                completeness: "Кофемашина, жёсткий фильтр, инструкция",
                defect: "Протекает вода под поддоном, не набирает воду",
                condition: "Следы эксплуатации, накипь",
                accepted_offset: -48,
                cost: 0.0,
                extra: 0.0,
                extra_name: "",
                prepay: 0.0,
                is_warranty: true,
                sale_offset: -150,
                warranty_months: 12,
                status: DocStatus::Repair,
                notes: "Заказан клапан подачи воды, поставка ожидается в течение недели.",
                pickup: false,
            },
            DemoDoc {
                client_id: c4,
                item: "Телевизор LG 55UP75006LF",
                serial: "101MAXXXXX",
                completeness: "Телевизор, пульт Magic Remote, подставка, блок питания",
                defect: "Нет изображения, звук есть",
                condition: "Царапины на подставке",
                accepted_offset: -12,
                cost: 5200.0,
                extra: 800.0,
                extra_name: "Настенная установка и настройка каналов",
                prepay: 2000.0,
                is_warranty: false,
                sale_offset: 0,
                warranty_months: 12,
                status: DocStatus::Issued,
                notes: "",
                pickup: false,
            },
            DemoDoc {
                client_id: c2,
                item: "Пылесос Dyson V11 Absolute",
                serial: "123-RU-AB12345",
                completeness: "Пылесос, аккумулятор, зарядное устройство, насадки (3 шт.)",
                defect: "Не держит заряд, мигает индикатор фильтра",
                condition: "Потёртости на корпусе",
                accepted_offset: -42,
                cost: 0.0,
                extra: 0.0,
                extra_name: "",
                prepay: 0.0,
                is_warranty: true,
                sale_offset: -200,
                warranty_months: 24,
                status: DocStatus::Repair,
                notes: "Ожидается заключение авторизованного сервисного центра.",
                pickup: false,
            },
            // Документы во всех остальных статусах, чтобы в демо-данных были представлены все этапы.
            DemoDoc {
                client_id: c1,
                item: "Робот-пылесос Xiaomi Robot Vacuum S12",
                serial: "XMR123456",
                completeness: "Робот-пылесос, станция зарядки, щётки (2 шт.)",
                defect: "Не возвращается на базу, теряет связь с приложением",
                condition: "Потёртости на корпусе",
                accepted_offset: 0,
                cost: 2200.0,
                extra: 0.0,
                extra_name: "",
                prepay: 0.0,
                is_warranty: false,
                sale_offset: 0,
                warranty_months: 12,
                status: DocStatus::Accepted,
                notes: "Принят сегодня, клиент ожидает звонка после диагностики.",
                pickup: false,
            },
            DemoDoc {
                client_id: c2,
                item: "Электросамокат Kugoo S3",
                serial: "KGS3-77812",
                completeness: "Электросамокат, зарядное устройство",
                defect: "Не держит скорость, скрип в переднем колесе",
                condition: "Потёртости на деке",
                accepted_offset: -9,
                cost: 1900.0,
                extra: 0.0,
                extra_name: "",
                prepay: 0.0,
                is_warranty: false,
                sale_offset: 0,
                warranty_months: 12,
                status: DocStatus::Canceled,
                notes: "Клиент отказался от ремонта после диагностики, изделие возвращено.",
                pickup: false,
            },
        ];

        for demo in demo_docs {
            let accepted = add_days_iso(&today, demo.accepted_offset);
            let diagnostics = add_days_iso(&accepted, DEFAULT_DIAGNOSTICS_DAYS);
            let sale = add_days_iso(&today, demo.sale_offset);
            let warranty_end = add_months_iso(&sale, demo.warranty_months);
            let year_of_doc = accepted
                .get(0..4)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(year);
            let number = self.next_document_number(year_of_doc);
            let pickup_address = if demo.client_id == c2 {
                "г. Москва, пр-т Мира, д. 78, кв. 9"
            } else {
                "г. Москва, ул. Ленина, д. 12, кв. 45"
            };
            self.insert_document_inner(&DocumentInput {
                number,
                accepted_at: accepted,
                client_id: demo.client_id,
                item_name: demo.item.to_string(),
                serial_number: demo.serial.to_string(),
                completeness: demo.completeness.to_string(),
                defect: demo.defect.to_string(),
                condition_note: demo.condition.to_string(),
                estimated_cost: demo.cost,
                extra_services: demo.extra,
                extra_items: if demo.extra > 0.0 && !demo.extra_name.is_empty() {
                    vec![ExtraItem {
                        name: demo.extra_name.to_string(),
                        amount: demo.extra,
                    }]
                } else {
                    Vec::new()
                },
                prepayment: demo.prepay,
                is_warranty: demo.is_warranty,
                sale_date: if demo.is_warranty { Some(sale) } else { None },
                warranty_months: demo.warranty_months,
                warranty_end_date: if demo.is_warranty { warranty_end } else { None },
                warranty_end_manual: false,
                diagnostics_date: Some(diagnostics),
                diagnostics_manual: false,
                issued_at: if demo.status == DocStatus::Issued {
                    Some(add_days_iso(&today, -1))
                } else {
                    None
                },
                // Демо-документ «Готов к выдаче» — клиент ещё не проинформирован,
                // поэтому он виден в панели уведомлений.
                client_informed: false,
                client_informed_at: None,
                pickup_required: demo.pickup,
                pickup_address: if demo.pickup {
                    pickup_address.to_string()
                } else {
                    String::new()
                },
                pickup_date: if demo.pickup { Some(today.clone()) } else { None },
                pickup_time: if demo.pickup {
                    "10:00–14:00".to_string()
                } else {
                    String::new()
                },
                courier: if demo.pickup {
                    "Сидоров Виктор Петрович".to_string()
                } else {
                    String::new()
                },
                pickup_note: if demo.pickup {
                    "Позвонить за 30 минут до приезда. Забрать блок питания и документацию."
                        .to_string()
                } else {
                    String::new()
                },
                status: demo.status,
                notes: demo.notes.to_string(),
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_client() -> ClientInput {
        ClientInput {
            full_name: "  Иванов Иван Иванович  ".into(),
            address: "г. Москва, ул. Тестовая, д. 1".into(),
            phone: "+7 900 123-45-67".into(),
        }
    }

    fn sample_doc(client_id: i64, number: &str) -> DocumentInput {
        DocumentInput {
            number: number.into(),
            accepted_at: "2026-12-28".into(),
            client_id,
            item_name: "Ноутбук".into(),
            serial_number: "SN-1".into(),
            completeness: "Блок питания".into(),
            defect: "Не включается".into(),
            condition_note: "Царапины".into(),
            estimated_cost: 5000.0,
            extra_services: 0.0,
            extra_items: vec![],
            prepayment: 1000.0,
            is_warranty: false,
            sale_date: None,
            warranty_months: 12,
            warranty_end_date: None,
            warranty_end_manual: false,
            diagnostics_date: Some("2027-01-04".into()),
            diagnostics_manual: false,
            issued_at: None,
            client_informed: false,
            client_informed_at: None,
            pickup_required: false,
            pickup_address: String::new(),
            pickup_date: None,
            pickup_time: String::new(),
            courier: String::new(),
            pickup_note: String::new(),
            status: DocStatus::Accepted,
            notes: String::new(),
        }
    }

    #[test]
    fn client_crud_and_restrict_delete() {
        let db = Database::open_in_memory().unwrap();
        let id = db.insert_client(&sample_client()).unwrap();
        let clients = db.list_clients().unwrap();
        assert_eq!(clients.len(), 1);
        assert_eq!(clients[0].full_name, "Иванов Иван Иванович");
        // Телефон при сохранении нормализуется к виду +7 (XXX) XXX-XX-XX.
        assert_eq!(clients[0].phone, "+7 (900) 123-45-67");

        let mut upd = sample_client();
        upd.phone = "8 900 000-00-00".into();
        db.update_client(id, &upd).unwrap();
        assert_eq!(db.list_clients().unwrap()[0].phone, "+7 (900) 000-00-00");

        let doc_id = db.insert_document(&sample_doc(id, "2026-0001")).unwrap();
        assert!(db.delete_client(id).is_err());

        db.delete_document(doc_id).unwrap();
        db.delete_client(id).unwrap();
        assert!(db.list_clients().unwrap().is_empty());
    }

    #[test]
    fn document_numbering_and_uniqueness() {
        let db = Database::open_in_memory().unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        assert_eq!(db.next_document_number(2026), "2026-0001");
        db.insert_document(&sample_doc(client, "2026-0001")).unwrap();
        assert_eq!(db.next_document_number(2026), "2026-0002");
        assert_eq!(db.next_document_number(2027), "2027-0001");
        let err = db
            .insert_document(&sample_doc(client, "2026-0001"))
            .unwrap_err();
        assert!(err.contains("уже существует"));
    }

    #[test]
    fn document_update_status_and_join() {
        let db = Database::open_in_memory().unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        let id = db.insert_document(&sample_doc(client, "2026-0001")).unwrap();
        let mut docs = db.list_documents().unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].client.full_name, "Иванов Иван Иванович");
        assert_eq!(docs[0].doc.balance(), 4000.0);

        db.set_document_status(id, DocStatus::Ready).unwrap();
        docs = db.list_documents().unwrap();
        assert_eq!(docs[0].doc.status, DocStatus::Ready);

        let mut edit = sample_doc(client, "2026-0001");
        edit.item_name = "Планшет".into();
        edit.estimated_cost = 7000.0;
        edit.prepayment = 2500.0;
        db.update_document(id, &edit).unwrap();
        docs = db.list_documents().unwrap();
        assert_eq!(docs[0].doc.item_name, "Планшет");
        assert_eq!(docs[0].doc.balance(), 4500.0);
    }

    #[test]
    fn theme_and_template_persist() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.load_theme(), ThemeMode::Dark);
        db.save_theme(ThemeMode::Light).unwrap();
        assert_eq!(db.load_theme(), ThemeMode::Light);
        // Компактный режим по умолчанию выключен и сохраняется в базе.
        assert!(!db.load_compact());
        db.save_compact(true).unwrap();
        assert!(db.load_compact());
        db.save_compact(false).unwrap();
        assert!(!db.load_compact());

        let mut tpl = PrintTemplate::default();
        tpl.org_name = "ООО «Мастер»".into();
        tpl.accent_hex = "#0f766e".into();
        tpl.font_size = 99;
        db.save_template(&tpl).unwrap();
        let loaded = db.load_template();
        assert_eq!(loaded.org_name, "ООО «Мастер»");
        assert_eq!(loaded.accent_hex, "#0F766E");
        assert_eq!(loaded.font_size, 15);
    }

    #[test]
    fn demo_seed_only_once() {
        let db = Database::open_in_memory().unwrap();
        db.seed_demo().unwrap();
        assert_eq!(db.list_clients().unwrap().len(), 4);
        let docs = db.list_documents().unwrap();
        assert_eq!(docs.len(), 7);
        assert!(db.seed_demo().is_err());
        // В демо-данных представлены все статусы документов.
        let statuses: std::collections::HashSet<DocStatus> =
            docs.iter().map(|d| d.doc.status).collect();
        assert_eq!(statuses.len(), DocStatus::ALL.len());
        for status in DocStatus::ALL {
            assert!(statuses.contains(&status), "нет документа со статусом {status:?}");
        }
        // В демо-данных есть гарантийные документы с доп. услугами и датой диагностики.
        let warranty = docs.iter().filter(|d| d.doc.is_warranty).count();
        assert_eq!(warranty, 3);
        assert!(docs.iter().all(|d| d.doc.diagnostics_date.is_some()));
        assert!(docs
            .iter()
            .filter(|d| d.doc.is_warranty)
            .all(|d| d.doc.estimated_cost == 0.0 && d.doc.warranty_end_date.is_some()));
        let advanced: Vec<_> = docs
            .iter()
            .filter(|d| d.doc.is_warranty && d.doc.extra_services > 0.0)
            .collect();
        assert_eq!(advanced.len(), 1);
        assert_eq!(advanced[0].doc.balance(), 500.0);
        // В демо-данных есть документ с заявкой на доставку с адреса клиента.
        let pickups: Vec<_> = docs.iter().filter(|d| d.doc.pickup_required).collect();
        assert_eq!(pickups.len(), 1);
        assert!(!pickups[0].doc.pickup_address.trim().is_empty());
        assert!(pickups[0].doc.pickup_date.is_some());
        assert!(!pickups[0].doc.courier.trim().is_empty());
        // Экспедитор из демо-документа доступен как ранее использованный.
        let couriers = db.list_couriers();
        assert_eq!(couriers.first().map(|s| s.as_str()), Some("Сидоров Виктор Петрович"));
        // Доп. услуги расписаны в таблице, у выданного документа заполнена дата выдачи.
        let with_items: Vec<_> = docs.iter().filter(|d| !d.doc.extra_items.is_empty()).collect();
        assert_eq!(with_items.len(), 2);
        let issued = docs.iter().find(|d| d.doc.status == DocStatus::Issued).unwrap();
        assert!(issued.doc.issued_at.is_some());
        assert_eq!(issued.doc.extra_items.len(), 1);
        assert_eq!(issued.doc.balance(), 4000.0);
        // Демо-документ «Готов к выдаче» — клиент не проинформирован (виден в уведомлениях).
        let ready = docs.iter().find(|d| d.doc.status == DocStatus::Ready).unwrap();
        assert!(ready_not_informed(&ready.doc));
        assert!(!ready.doc.client_informed);
        assert_eq!(ready.doc.client_informed_at, None);
    }

    #[test]
    fn extra_items_and_issued_at_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        let mut doc = sample_doc(client, "2026-0001");
        doc.extra_items = vec![
            ExtraItem { name: "Настройка".into(), amount: 500.0 },
            ExtraItem { name: "Доставка".into(), amount: 350.5 },
        ];
        // Итог доп. услуг пересчитывается по таблице.
        doc.extra_services = 1.0;
        doc.issued_at = Some("2026-12-30".into());
        let id = db.insert_document(&doc).unwrap();

        let docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert_eq!(d.extra_items.len(), 2);
        assert_eq!(d.extra_items[1].name, "Доставка");
        assert_eq!(d.extra_services, 850.5);
        assert_eq!(d.total_cost(), 5850.5);
        assert_eq!(d.balance(), 4850.5);
        assert_eq!(d.issued_at.as_deref(), Some("2026-12-30"));
        assert_eq!(d.printable_extra_items().len(), 2);

        // При обновлении без таблицы услуг она очищается, пустая дата выдачи — None.
        let mut upd = sample_doc(client, "2026-0001");
        upd.issued_at = Some("   ".into());
        db.update_document(id, &upd).unwrap();
        let docs = db.list_documents().unwrap();
        assert!(docs[0].doc.extra_items.is_empty());
        assert_eq!(docs[0].doc.issued_at, None);
    }

    #[test]
    fn client_informed_roundtrip_and_normalization() {
        let db = Database::open_in_memory().unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        let mut doc = sample_doc(client, "2026-0001");
        doc.status = DocStatus::Ready;
        // Признак без даты — дата заполняется сегодняшней.
        doc.client_informed = true;
        doc.client_informed_at = None;
        let id = db.insert_document(&doc).unwrap();
        let docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert!(d.client_informed);
        assert_eq!(d.client_informed_at, Some(today_iso()));
        assert!(!ready_not_informed(d));

        // Дата без признака — признак устанавливается.
        let mut upd = sample_doc(client, "2026-0001");
        upd.status = DocStatus::Ready;
        upd.client_informed = false;
        upd.client_informed_at = Some(" 2026-12-29 ".into());
        db.update_document(id, &upd).unwrap();
        let docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert!(d.client_informed);
        assert_eq!(d.client_informed_at.as_deref(), Some("2026-12-29"));
        assert!(!ready_not_informed(d));

        // Пустая дата и снятый признак — информирование не отмечено.
        let mut upd = sample_doc(client, "2026-0001");
        upd.status = DocStatus::Ready;
        upd.client_informed = false;
        upd.client_informed_at = Some("   ".into());
        db.update_document(id, &upd).unwrap();
        let docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert!(!d.client_informed);
        assert_eq!(d.client_informed_at, None);
        assert!(ready_not_informed(d));
    }

    #[test]
    fn pickup_request_roundtrip_and_normalization() {
        let db = Database::open_in_memory().unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        let mut doc = sample_doc(client, "2026-0001");
        doc.pickup_required = true;
        doc.pickup_address = "г. Москва, ул. Тестовая, д. 1".into();
        doc.pickup_date = Some("2026-12-29".into());
        doc.pickup_time = "10:00–14:00".into();
        doc.courier = "Сидоров Виктор Петрович".into();
        doc.pickup_note = "Позвонить за 30 минут".into();
        let id = db.insert_document(&doc).unwrap();

        let docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert!(d.pickup_required);
        assert_eq!(d.pickup_address, "г. Москва, ул. Тестовая, д. 1");
        assert_eq!(d.pickup_date.as_deref(), Some("2026-12-29"));
        assert_eq!(d.pickup_time, "10:00–14:00");
        assert_eq!(d.courier, "Сидоров Виктор Петрович");
        assert_eq!(d.pickup_note, "Позвонить за 30 минут");

        // При отключении заявки на доставку её поля очищаются.
        let mut off = sample_doc(client, "2026-0001");
        off.pickup_required = false;
        off.pickup_address = "остаток".into();
        db.update_document(id, &off).unwrap();
        let docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert!(!d.pickup_required);
        assert!(d.pickup_address.is_empty());
        assert_eq!(d.pickup_date, None);
        assert!(d.pickup_time.is_empty());
        assert!(d.courier.is_empty());
        assert!(d.pickup_note.is_empty());
    }

    #[test]
    fn warranty_document_roundtrip_and_normalization() {
        let db = Database::open_in_memory().unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        let mut doc = sample_doc(client, "2026-0001");
        doc.is_warranty = true;
        // Стоимость ремонта по гарантии принудительно обнуляется, доп. услуги сохраняются.
        doc.estimated_cost = 3000.0;
        doc.extra_services = 750.0;
        doc.prepayment = 250.0;
        doc.sale_date = Some("2025-12-01".into());
        doc.warranty_months = 24;
        doc.warranty_end_date = Some("2027-12-01".into());
        doc.warranty_end_manual = true;
        let id = db.insert_document(&doc).unwrap();

        let mut docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert!(d.is_warranty);
        assert_eq!(d.estimated_cost, 0.0);
        assert_eq!(d.extra_services, 750.0);
        assert_eq!(d.balance(), 500.0);
        assert_eq!(d.sale_date.as_deref(), Some("2025-12-01"));
        assert_eq!(d.warranty_months, 24);
        assert_eq!(d.warranty_end_date.as_deref(), Some("2027-12-01"));
        assert!(d.warranty_end_manual);
        assert_eq!(d.diagnostics_date.as_deref(), Some("2027-01-04"));
        assert!(!d.diagnostics_manual);

        // При переключении на платный ремонт гарантийные поля очищаются.
        let mut paid = sample_doc(client, "2026-0001");
        paid.diagnostics_manual = true;
        paid.diagnostics_date = Some("2027-01-09".into());
        db.update_document(id, &paid).unwrap();
        docs = db.list_documents().unwrap();
        let d = &docs[0].doc;
        assert!(!d.is_warranty);
        assert_eq!(d.sale_date, None);
        assert_eq!(d.warranty_end_date, None);
        assert!(!d.warranty_end_manual);
        assert_eq!(d.warranty_months, DEFAULT_WARRANTY_MONTHS);
        assert_eq!(d.diagnostics_date.as_deref(), Some("2027-01-09"));
        assert!(d.diagnostics_manual);
    }

    #[test]
    fn settings_diagnostics_and_warning_days() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.load_diagnostics_days(), DEFAULT_DIAGNOSTICS_DAYS);
        assert_eq!(db.load_warranty_warning_days(), DEFAULT_WARRANTY_WARNING_DAYS);
        assert_eq!(db.save_diagnostics_days(10).unwrap(), 10);
        assert_eq!(db.save_warranty_warning_days(35).unwrap(), 35);
        assert_eq!(db.load_diagnostics_days(), 10);
        assert_eq!(db.load_warranty_warning_days(), 35);
        // Значения ограничиваются разумными пределами.
        assert_eq!(db.save_diagnostics_days(0).unwrap(), 1);
        assert_eq!(db.save_diagnostics_days(999).unwrap(), MAX_DIAGNOSTICS_DAYS);
        assert_eq!(db.save_warranty_warning_days(0).unwrap(), 1);
        assert_eq!(db.save_warranty_warning_days(999).unwrap(), WARRANTY_REPAIR_MAX_DAYS);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rempriem-test-{tag}-{}-{}",
            std::process::id(),
            Local::now().timestamp_millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn legacy_database_is_migrated() {
        let dir = temp_dir("legacy");
        let db_path = dir.join("old.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE clients (id INTEGER PRIMARY KEY AUTOINCREMENT, full_name TEXT NOT NULL,
                    address TEXT NOT NULL DEFAULT '', phone TEXT NOT NULL DEFAULT '',
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE documents (id INTEGER PRIMARY KEY AUTOINCREMENT, number TEXT NOT NULL UNIQUE,
                    accepted_at TEXT NOT NULL, client_id INTEGER NOT NULL REFERENCES clients(id),
                    item_name TEXT NOT NULL, serial_number TEXT NOT NULL DEFAULT '',
                    completeness TEXT NOT NULL DEFAULT '', defect TEXT NOT NULL DEFAULT '',
                    condition_note TEXT NOT NULL DEFAULT '', estimated_cost REAL NOT NULL DEFAULT 0,
                    prepayment REAL NOT NULL DEFAULT 0, due_date TEXT,
                    status TEXT NOT NULL DEFAULT 'accepted', notes TEXT NOT NULL DEFAULT '',
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO clients (full_name, created_at, updated_at) VALUES ('Старый Клиент', '2026-01-01', '2026-01-01');
                 INSERT INTO documents (number, accepted_at, client_id, item_name, due_date, estimated_cost, prepayment, status, created_at, updated_at)
                 VALUES ('2025-0001', '2026-01-10', 1, 'Старый ноутбук', '2026-01-17', 3000, 500, 'repair', '2026-01-10', '2026-01-10');
                 INSERT INTO documents (number, accepted_at, client_id, item_name, status, created_at, updated_at)
                 VALUES ('2025-0002', '2026-01-08', 1, 'Старый телефон', 'diagnostics', '2026-01-08', '2026-01-08');
                 INSERT INTO documents (number, accepted_at, client_id, item_name, status, created_at, updated_at)
                 VALUES ('2025-0003', '2026-01-09', 1, 'Старый планшет', 'waiting_parts', '2026-01-09', '2026-01-09');",
            )
            .unwrap();
        }
        let db = Database::open(&db_path).unwrap();
        let docs = db.list_documents().unwrap();
        assert_eq!(docs.len(), 3);
        let d = &docs[0].doc;
        assert_eq!(d.number, "2025-0001");
        // Старая «плановая готовность» становится датой диагностики.
        assert_eq!(d.diagnostics_date.as_deref(), Some("2026-01-17"));
        assert!(!d.is_warranty);
        assert_eq!(d.extra_services, 0.0);
        assert_eq!(d.warranty_months, DEFAULT_WARRANTY_MONTHS);
        assert_eq!(d.estimated_cost, 3000.0);
        assert_eq!(d.balance(), 2500.0);
        assert!(!d.pickup_required);
        assert!(d.pickup_address.is_empty());
        assert_eq!(d.pickup_date, None);
        assert!(d.extra_items.is_empty());
        assert_eq!(d.issued_at, None);
        // Удалённые статусы из старых баз переводятся в ближайшие оставшиеся.
        let diag = docs.iter().find(|x| x.doc.number == "2025-0002").unwrap();
        assert_eq!(diag.doc.status, DocStatus::Accepted);
        let parts = docs.iter().find(|x| x.doc.number == "2025-0003").unwrap();
        assert_eq!(parts.doc.status, DocStatus::Repair);
        // Новые записи после миграции сохраняются без ошибок.
        let mut doc = sample_doc(1, "2026-0001");
        doc.is_warranty = true;
        doc.sale_date = Some("2025-06-01".into());
        doc.warranty_end_date = Some("2026-06-01".into());
        db.insert_document(&doc).unwrap();
        assert_eq!(db.list_documents().unwrap().len(), 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_backup_keeps_last_seven_copies() {
        let dir = temp_dir("autobackup");
        let data_dir = dir.join("data");
        fs::create_dir_all(&data_dir).unwrap();
        let db = Database::open(&data_dir.join("data.db")).unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        let backups = dir.join("backups");
        let mut last = None;
        for i in 0..9 {
            db.insert_document(&sample_doc(client, &format!("2026-{:04}", i + 1)))
                .unwrap();
            last = Some(db.auto_backup(&backups, 7).unwrap());
        }
        let auto_files = |dir: &Path| -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.starts_with("rempriem-auto-"))
                .collect();
            names.sort();
            names
        };
        let files = auto_files(&backups);
        assert_eq!(files.len(), 7);
        let last_path = last.unwrap();
        assert!(last_path.exists());
        // Последняя созданная копия — самая свежая и осталась в папке.
        assert_eq!(
            last_path.file_name().unwrap().to_string_lossy().to_string(),
            *files.last().unwrap()
        );
        // Ручная копия в той же папке не участвует в ротации автоматических.
        db.backup_to(&backups).unwrap();
        db.auto_backup(&backups, 7).unwrap();
        let all: Vec<String> = fs::read_dir(&backups)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(all.iter().filter(|n| n.starts_with("rempriem-auto-")).count(), 7);
        assert_eq!(all.iter().filter(|n| n.starts_with("rempriem-backup-")).count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn attachments_add_list_delete_and_cascade() {
        let dir = temp_dir("attach");
        let db = Database::open(&dir.join("data.db")).unwrap();
        let client = db.insert_client(&sample_client()).unwrap();
        let doc_id = db.insert_document(&sample_doc(client, "2026-0001")).unwrap();
        assert!(db.list_attachments(doc_id).unwrap().is_empty());

        let src_photo = dir.join("Фото дефекта.JPG");
        fs::write(&src_photo, vec![1u8, 2, 3, 4, 5]).unwrap();
        let src_doc = dir.join("Товарный чек.pdf");
        fs::write(&src_doc, b"%PDF-1.4 test").unwrap();

        let a1 = db.add_attachment(doc_id, &src_photo).unwrap();
        let a2 = db.add_attachment(doc_id, &src_doc).unwrap();
        assert_eq!(a1.kind, AttachmentKind::Photo);
        assert_eq!(a2.kind, AttachmentKind::Document);
        assert_eq!(a1.original_name, "Фото дефекта.JPG");
        assert_eq!(a1.size, 5);
        assert!(db.attachment_path(&a1).exists());
        assert!(db.attachment_path(&a1).starts_with(dir.join("attachments").join(doc_id.to_string())));

        let list = db.list_attachments(doc_id).unwrap();
        assert_eq!(list.len(), 2);
        let counts = db.attachment_counts();
        assert_eq!(counts.get(&doc_id), Some(&2));

        // Вложение для несуществующего документа не создаётся.
        assert!(db.add_attachment(9999, &src_doc).is_err());

        // Удаление вложения убирает запись и файл.
        let file_path = db.attachment_path(&a1);
        db.delete_attachment(a1.id).unwrap();
        assert!(!file_path.exists());
        assert_eq!(db.list_attachments(doc_id).unwrap().len(), 1);
        assert!(db.delete_attachment(a1.id).is_err());

        // Удаление документа каскадно удаляет вложения и их файлы.
        let file_path2 = db.attachment_path(&a2);
        db.delete_document(doc_id).unwrap();
        assert!(!file_path2.exists());
        assert!(!dir.join("attachments").join(doc_id.to_string()).exists());
        assert!(db.list_attachments(doc_id).unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
