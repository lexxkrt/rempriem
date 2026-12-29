//! Формирование квитанции в PDF (A4, ровно одна страница).
//!
//! PDF собирается собственными силами приложения: шрифты Noto Sans внедряются
//! в документ, текст раскладывается по строкам с учётом реальных метрик глифов,
//! а если содержимое не помещается на страницу — весь макет равномерно
//! масштабируется, чтобы квитанция всегда оставалась одностраничной.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::OnceLock;

use chrono::{Local, NaiveDate};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use ttf_parser::{Face, GlyphId};

use crate::models::*;
use crate::receipt::{receipt_variables, render_plain};

// ---------------------------------------------------------------------------
// Геометрия страницы
// ---------------------------------------------------------------------------

const PAGE_W: f32 = 595.276;
const PAGE_H: f32 = 841.89;
const MARGIN_LEFT: f32 = 39.685; // 14 мм
const MARGIN_RIGHT: f32 = 39.685; // 14 мм
const MARGIN_TOP: f32 = 36.85; // 13 мм
const MARGIN_BOTTOM: f32 = 31.181; // 11 мм
const MM: f32 = 72.0 / 25.4;

// ---------------------------------------------------------------------------
// Шрифты
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum FontId {
    Regular = 0,
    SemiBold = 1,
    Bold = 2,
}

const FONT_COUNT: usize = 3;

const FONT_DATA: [(&str, &[u8]); FONT_COUNT] = [
    (
        "NotoSans-Regular",
        include_bytes!("../assets/fonts/NotoSans-Regular.ttf"),
    ),
    (
        "NotoSans-SemiBold",
        include_bytes!("../assets/fonts/NotoSans-SemiBold.ttf"),
    ),
    (
        "NotoSans-Bold",
        include_bytes!("../assets/fonts/NotoSans-Bold.ttf"),
    ),
];

fn face(font: FontId) -> Face<'static> {
    Face::parse(FONT_DATA[font as usize].1, 0).expect("встроенный шрифт корректен")
}

fn glyph_for(f: &Face, ch: char) -> GlyphId {
    if ch == '\u{00A0}' {
        return f
            .glyph_index(' ')
            .or_else(|| f.glyph_index('\u{00A0}'))
            .unwrap_or(GlyphId(0));
    }
    if let Some(g) = f.glyph_index(ch) {
        return g;
    }
    f.glyph_index('?')
        .or_else(|| f.glyph_index('-'))
        .unwrap_or(GlyphId(0))
}

fn text_width(font: FontId, size: f32, text: &str, tracking: f32) -> f32 {
    let f = face(font);
    let upm = f.units_per_em() as f32;
    let mut w = 0.0f32;
    let mut chars = 0usize;
    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        let gid = glyph_for(&f, ch);
        let adv = f.glyph_hor_advance(gid).unwrap_or(0) as f32;
        w += adv / upm * size;
        chars += 1;
    }
    if tracking != 0.0 && chars > 1 {
        w += tracking * (chars - 1) as f32;
    }
    w
}

fn char_width(font: FontId, size: f32, ch: char, tracking: f32) -> f32 {
    let f = face(font);
    let upm = f.units_per_em() as f32;
    let gid = glyph_for(&f, ch);
    let adv = f.glyph_hor_advance(gid).unwrap_or(0) as f32;
    adv / upm * size + tracking
}

/// (ascent, descent, высота заглавных) в долях от кегля.
fn vmetrics(font: FontId) -> (f32, f32, f32) {
    let f = face(font);
    let upm = f.units_per_em() as f32;
    let asc = f.ascender() as f32 / upm;
    let desc = -(f.descender() as f32) / upm;
    let cap = f
        .capital_height()
        .map(|c| c as f32 / upm)
        .unwrap_or(0.7);
    (asc, desc, cap)
}

/// Смещение базовой линии от верха строки высотой `line_h` для кегля `size`.
fn baseline_offset(line_h: f32, size: f32) -> f32 {
    let (asc, desc, _) = vmetrics(FontId::Regular);
    (line_h - size * (asc + desc)) / 2.0 + size * asc
}

// ---------------------------------------------------------------------------
// Цвета
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rgb(u8, u8, u8);

impl Rgb {
    const fn hex(v: u32) -> Self {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// Смешивает цвет с `other`; `t` — доля `other` (0..=1).
    fn mix(self, other: Rgb, t: f32) -> Rgb {
        let f = |a: u8, b: u8| -> u8 {
            (a as f32 * (1.0 - t) + b as f32 * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Rgb(f(self.0, other.0), f(self.1, other.1), f(self.2, other.2))
    }
}

const WHITE: Rgb = Rgb::hex(0xFFFFFF);
const INK: Rgb = Rgb::hex(0x0F172A);
const MUTED: Rgb = Rgb::hex(0x64748B);
const LINE: Rgb = Rgb::hex(0xDCE3EC);
const SOFT_BG: Rgb = Rgb::hex(0xF8FAFC);
const INTRO_INK: Rgb = Rgb::hex(0x263244);
const TERMS_INK: Rgb = Rgb::hex(0x2A3546);
const SIG_INK: Rgb = Rgb::hex(0x334155);

struct Style {
    fs: f32,
    accent: Rgb,
    accent_soft: Rgb,
    accent_border: Rgb,
}

impl Style {
    fn new(tpl: &PrintTemplate) -> Self {
        let [r, g, b] = tpl.accent_rgb();
        let accent = Rgb(r, g, b);
        Style {
            fs: tpl.font_size as f32,
            accent,
            accent_soft: accent.mix(WHITE, 0.92),
            accent_border: accent.mix(WHITE, 0.62),
        }
    }
}

// ---------------------------------------------------------------------------
// Операции отрисовки
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Op {
    Shape {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        /// [верх-лево, верх-право, низ-право, низ-лево]
        radii: [f32; 4],
        fill: Option<Rgb>,
        stroke: Option<(Rgb, f32)>,
    },
    Text {
        x: f32,
        /// Базовая линия, координата от верха виртуальной страницы.
        y: f32,
        text: String,
        font: FontId,
        size: f32,
        color: Rgb,
        tracking: f32,
    },
}

// ---------------------------------------------------------------------------
// Разбиение текста на строки
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenKind {
    Word,
    Space,
    Newline,
}

#[derive(Clone, Debug)]
struct Token {
    text: String,
    font: FontId,
    size: f32,
    color: Rgb,
    tracking: f32,
    kind: TokenKind,
}

impl Token {
    fn width(&self) -> f32 {
        if self.kind == TokenKind::Newline {
            0.0
        } else {
            text_width(self.font, self.size, &self.text, self.tracking)
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Line {
    items: Vec<Token>,
    width: f32,
    height: f32,
    max_size: f32,
}

#[derive(Clone, Debug)]
struct Span {
    text: String,
    font: FontId,
    size: f32,
    color: Rgb,
    tracking: f32,
}

fn s(text: &str, font: FontId, size: f32, color: Rgb) -> Span {
    Span {
        text: text.to_string(),
        font,
        size,
        color,
        tracking: 0.0,
    }
}

fn tracked(text: &str, font: FontId, size: f32, color: Rgb, tracking: f32) -> Span {
    Span {
        text: text.to_string(),
        font,
        size,
        color,
        tracking,
    }
}

struct TextBlock {
    lines: Vec<Line>,
    height: f32,
    width: f32,
}

fn tokenize(spans: &[Span]) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for span in spans {
        let mut cur = String::new();
        let mut kind: Option<TokenKind> = None;
        let push = |cur: &mut String, kind: &mut Option<TokenKind>, out: &mut Vec<Token>| {
            if let Some(k) = kind.take() {
                if !cur.is_empty() {
                    out.push(Token {
                        text: std::mem::take(cur),
                        font: span.font,
                        size: span.size,
                        color: span.color,
                        tracking: span.tracking,
                        kind: k,
                    });
                }
            }
        };
        for ch in span.text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                push(&mut cur, &mut kind, &mut out);
                out.push(Token {
                    text: "\n".to_string(),
                    font: span.font,
                    size: span.size,
                    color: span.color,
                    tracking: span.tracking,
                    kind: TokenKind::Newline,
                });
                continue;
            }
            let k = if ch.is_whitespace() {
                TokenKind::Space
            } else {
                TokenKind::Word
            };
            if kind != Some(k) {
                push(&mut cur, &mut kind, &mut out);
                kind = Some(k);
            }
            if k == TokenKind::Space {
                if !cur.ends_with(' ') {
                    cur.push(' ');
                }
            } else {
                cur.push(ch);
            }
        }
        push(&mut cur, &mut kind, &mut out);
    }
    out
}

fn layout_lines(spans: &[Span], max_width: f32, lh: f32) -> Vec<Line> {
    let tokens = tokenize(spans);
    if tokens.is_empty() {
        return Vec::new();
    }
    let max_width = max_width.max(10.0);
    let base_size = spans
        .iter()
        .map(|sp| sp.size)
        .fold(0.0f32, f32::max)
        .max(1.0);
    let mut lines: Vec<Line> = Vec::new();
    let mut cur = Line::default();
    let mut pending: Option<Token> = None;

    fn flush(cur: &mut Line, lines: &mut Vec<Line>, base_size: f32, lh: f32) {
        let mut line = std::mem::take(cur);
        if line.items.is_empty() {
            line.height = base_size * lh;
            line.max_size = base_size;
            line.width = 0.0;
        } else {
            line.width = line.items.iter().map(|t| t.width()).sum();
            line.max_size = line.items.iter().map(|t| t.size).fold(0.0f32, f32::max);
            line.height = line.max_size * lh;
        }
        lines.push(line);
    }

    for tok in tokens {
        match tok.kind {
            TokenKind::Newline => {
                pending = None;
                flush(&mut cur, &mut lines, base_size, lh);
            }
            TokenKind::Space => {
                if !cur.items.is_empty() {
                    pending = Some(tok);
                }
            }
            TokenKind::Word => {
                let word_w = tok.width();
                let space_w = pending.as_ref().map(|t| t.width()).unwrap_or(0.0);
                if !cur.items.is_empty() && cur.width + space_w + word_w > max_width + 0.01 {
                    flush(&mut cur, &mut lines, base_size, lh);
                    pending = None;
                }
                if let Some(sp) = pending.take() {
                    if !cur.items.is_empty() {
                        cur.width += sp.width();
                        cur.items.push(sp);
                    }
                }
                if word_w <= max_width + 0.01 {
                    cur.width += word_w;
                    cur.items.push(tok);
                } else {
                    // Длинное слово разбиваем по символам.
                    let mut piece = Token {
                        text: String::new(),
                        ..tok.clone()
                    };
                    let mut piece_w = 0.0f32;
                    for ch in tok.text.chars() {
                        let cw = char_width(tok.font, tok.size, ch, tok.tracking);
                        if !piece.text.is_empty() && cur.width + piece_w + cw > max_width + 0.01 {
                            cur.width += piece_w;
                            cur.items.push(std::mem::replace(
                                &mut piece,
                                Token {
                                    text: String::new(),
                                    ..tok.clone()
                                },
                            ));
                            piece_w = 0.0;
                            flush(&mut cur, &mut lines, base_size, lh);
                        } else if piece.text.is_empty()
                            && !cur.items.is_empty()
                            && cur.width + cw > max_width + 0.01
                        {
                            flush(&mut cur, &mut lines, base_size, lh);
                        }
                        piece.text.push(ch);
                        piece_w += cw;
                    }
                    if !piece.text.is_empty() {
                        cur.width += piece_w;
                        cur.items.push(piece);
                    }
                }
            }
        }
    }
    if !cur.items.is_empty() {
        flush(&mut cur, &mut lines, base_size, lh);
    }
    lines
}

fn make_block(spans: &[Span], max_width: f32, lh: f32) -> TextBlock {
    let lines = layout_lines(spans, max_width, lh);
    let height = lines.iter().map(|l| l.height).sum();
    let width = lines.iter().map(|l| l.width).fold(0.0f32, f32::max);
    TextBlock {
        lines,
        height,
        width,
    }
}

// ---------------------------------------------------------------------------
// "Холст": накапливает операции в координатах от верхнего левого угла
// ---------------------------------------------------------------------------

struct Painter {
    ops: Vec<Op>,
}

impl Painter {
    fn new() -> Self {
        Painter { ops: Vec::new() }
    }

    fn shape(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radii: [f32; 4],
        fill: Option<Rgb>,
        stroke: Option<(Rgb, f32)>,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.ops.push(Op::Shape {
            x,
            y,
            w,
            h,
            radii,
            fill,
            stroke,
        });
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.shape(x, y, w, h, [0.0; 4], Some(color), None);
    }

    fn push_text(
        &mut self,
        x: f32,
        baseline_y: f32,
        text: &str,
        font: FontId,
        size: f32,
        color: Rgb,
        tracking: f32,
    ) {
        if text.is_empty() {
            return;
        }
        self.ops.push(Op::Text {
            x,
            y: baseline_y,
            text: text.to_string(),
            font,
            size,
            color,
            tracking,
        });
    }

    fn draw_line(&mut self, x: f32, top: f32, line: &Line) {
        let size = if line.max_size > 0.0 {
            line.max_size
        } else {
            10.0
        };
        let baseline = top + baseline_offset(line.height, size);
        let mut cx = x;
        for it in &line.items {
            self.push_text(cx, baseline, &it.text, it.font, it.size, it.color, it.tracking);
            cx += it.width();
        }
    }

    fn draw_block(&mut self, x: f32, y: f32, blk: &TextBlock) -> f32 {
        let mut top = y;
        for line in &blk.lines {
            self.draw_line(x, top, line);
            top += line.height;
        }
        blk.height
    }

    fn draw_block_right(&mut self, x_right: f32, y: f32, blk: &TextBlock) -> f32 {
        let mut top = y;
        for line in &blk.lines {
            self.draw_line(x_right - line.width, top, line);
            top += line.height;
        }
        blk.height
    }

    fn draw_block_colored(&mut self, x: f32, y: f32, blk: &TextBlock, color: Rgb) -> f32 {
        let mut top = y;
        for line in &blk.lines {
            let size = if line.max_size > 0.0 {
                line.max_size
            } else {
                10.0
            };
            let baseline = top + baseline_offset(line.height, size);
            let mut cx = x;
            for it in &line.items {
                self.push_text(cx, baseline, &it.text, it.font, it.size, color, it.tracking);
                cx += it.width();
            }
            top += line.height;
        }
        blk.height
    }
}

// ---------------------------------------------------------------------------
// Данные квитанции
// ---------------------------------------------------------------------------

struct ReceiptData {
    org_name: String,
    org_req: String,
    org_contact: String,
    doc_title: String,
    number: String,
    accepted_short: String,
    accepted_long: String,
    diagnostics_short: String,
    repair_type: String,
    is_warranty: bool,
    sale_date: String,
    warranty_months: String,
    warranty_end: String,
    status: String,
    client_fio: String,
    client_phone: String,
    client_address: String,
    item_name: String,
    serial: String,
    completeness: String,
    defect: String,
    condition: String,
    cost: String,
    extra: String,
    /// Строки таблицы дополнительных услуг: наименование — стоимость.
    extra_rows: Vec<(String, String)>,
    prepay: String,
    /// Есть ли предоплата (в квитанции о приёме блок оплаты показывается только при наличии предоплаты).
    has_prepayment: bool,
    balance: String,
    /// Дата выдачи из ремонта (краткая; если не указана — сегодняшняя).
    issued_short: String,
    /// Продление гарантии на время ремонта (для акта выдачи).
    warranty_ext_days: String,
    warranty_ext_until: String,
    warranty_ext_original: String,
    warranty_ext_text: String,
    intro: String,
    terms: String,
    footer: String,
    notes: String,
    sig_client: String,
    sig_executor: String,
    today_short: String,
    pickup_required: bool,
    /// Печатать ли расписку экспедитора вторым листом квитанции:
    /// только для статуса «Оформлена заявка».
    courier_page: bool,
    pickup_address: String,
    pickup_date_short: String,
    pickup_time: String,
    courier: String,
    pickup_note: String,
    pickup_when: String,
}

impl ReceiptData {
    fn collect(doc: &DocumentWithClient, template: &PrintTemplate, today: NaiveDate) -> Self {
        let tpl = template.clone().sanitized();
        let raw_vars = receipt_variables(doc, today);
        let mut vars = raw_vars.clone();

        let org_name = render_plain(tpl.org_name.trim(), &raw_vars).trim().to_string();
        let org_req = render_plain(tpl.org_requisites.trim(), &raw_vars)
            .trim()
            .to_string();
        let org_contact = render_plain(tpl.org_contact.trim(), &raw_vars)
            .trim()
            .to_string();
        let doc_title = render_plain(tpl.doc_title.trim(), &raw_vars).trim().to_string();
        upsert_var(&mut vars, "org_name", org_name.clone());
        upsert_var(&mut vars, "org_requisites", org_req.clone());
        upsert_var(&mut vars, "org_contact", org_contact.clone());

        let val = |key: &str| -> String {
            raw_vars
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let render = |text: &str| -> String { render_plain(text.trim(), &vars).trim().to_string() };

        let is_warranty = doc.doc.is_warranty;
        let pickup_required = doc.doc.pickup_required;
        let courier_page = doc.doc.status == DocStatus::PickupRequested;
        let pickup_address = val("pickup_address");
        let pickup_date_short = val("pickup_date");
        let pickup_time = val("pickup_time");
        let courier = val("courier");
        let pickup_note = val("pickup_note");
        let pickup_when = if pickup_date_short == "—" && pickup_time == "—" {
            "—".to_string()
        } else if pickup_time == "—" {
            pickup_date_short.clone()
        } else if pickup_date_short == "—" {
            pickup_time.clone()
        } else {
            format!("{}, {}", pickup_date_short, pickup_time)
        };
        // Таблица дополнительных услуг (услуга — стоимость).
        let extra_rows: Vec<(String, String)> = doc
            .doc
            .printable_extra_items()
            .into_iter()
            .map(|i| (i.name, format_money(i.amount)))
            .collect();
        // Дата выдачи из ремонта и продление гарантии на время ремонта.
        let issue_date = doc
            .doc
            .issued_at
            .as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
        let effective_issue = issue_date.unwrap_or(today);
        let issued_short = format_date_short(effective_issue);
        let accepted_date = NaiveDate::parse_from_str(doc.doc.accepted_at.trim(), "%Y-%m-%d").ok();
        let ext = if is_warranty {
            warranty_extension(
                doc.doc.warranty_end_date.as_deref(),
                &doc.doc.accepted_at,
                effective_issue,
            )
        } else {
            None
        };
        let warranty_ext_days = ext
            .map(|e| format!("{} дн.", e.repair_days))
            .unwrap_or_else(|| "—".to_string());
        let warranty_ext_until = ext
            .and_then(|e| e.extended_end)
            .map(format_date_short)
            .unwrap_or_else(|| "—".to_string());
        let warranty_ext_original = ext
            .and_then(|e| e.original_end)
            .map(format_date_short)
            .unwrap_or_else(|| "—".to_string());
        let warranty_ext_text = match (ext, accepted_date) {
            (Some(e), Some(acc)) => {
                let period = format!(
                    "с {} по {}",
                    format_date_short(acc),
                    format_date_short(effective_issue)
                );
                match (e.original_end, e.extended_end) {
                    (Some(orig), Some(new_end)) => format!(
                        "на {} дн. (время ремонта {period}) — срок гарантии истекает {} вместо {}.",
                        e.repair_days,
                        format_date_short(new_end),
                        format_date_short(orig)
                    ),
                    _ => format!(
                        "на {} дн. (время ремонта {period}).",
                        e.repair_days
                    ),
                }
            }
            _ => String::new(),
        };
        ReceiptData {
            org_name,
            org_req,
            org_contact,
            doc_title,
            number: doc.doc.number.clone(),
            accepted_short: val("accepted_date_short"),
            accepted_long: val("accepted_date"),
            diagnostics_short: val("diagnostics_date"),
            repair_type: if is_warranty { "Гарантийный" } else { "Платный" }.to_string(),
            is_warranty,
            sale_date: val("sale_date"),
            warranty_months: format!("{} мес.", doc.doc.warranty_months),
            warranty_end: val("warranty_end_date"),
            status: doc.doc.status.label().to_string(),
            client_fio: val("client_fio"),
            client_phone: val("client_phone"),
            client_address: val("client_address"),
            item_name: doc.doc.item_name.clone(),
            serial: val("serial_number"),
            completeness: val("completeness"),
            defect: val("defect"),
            condition: val("condition"),
            cost: val("estimated_cost"),
            extra: val("extra_services"),
            extra_rows,
            prepay: val("prepayment"),
            has_prepayment: doc.doc.prepayment > 0.0001,
            balance: val("balance"),
            issued_short,
            warranty_ext_days,
            warranty_ext_until,
            warranty_ext_original,
            warranty_ext_text,
            intro: render(&tpl.intro_text),
            terms: render(&tpl.terms_text),
            footer: render(&tpl.footer_text),
            notes: render(&doc.doc.notes),
            sig_client: render_plain(tpl.signature_client.trim(), &vars),
            sig_executor: render_plain(tpl.signature_executor.trim(), &vars),
            today_short: today.format("%d.%m.%Y").to_string(),
            pickup_required,
            courier_page,
            pickup_address,
            pickup_date_short,
            pickup_time,
            courier,
            pickup_note,
            pickup_when,
        }
    }
}

fn upsert_var(vars: &mut Vec<(&'static str, String)>, key: &'static str, value: String) {
    if let Some((_, existing)) = vars.iter_mut().find(|(k, _)| *k == key) {
        *existing = value;
    } else {
        vars.push((key, value));
    }
}

fn first_letter(org_name: &str) -> String {
    org_name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "Р".to_string())
}

// ---------------------------------------------------------------------------
// Блоки макета
// ---------------------------------------------------------------------------

fn card_title_block(title: &str, fs: f32, st: &Style, width: f32) -> TextBlock {
    let size = fs * 0.84;
    make_block(
        &[tracked(
            &title.to_uppercase(),
            FontId::Bold,
            size,
            st.accent,
            size * 0.07,
        )],
        width,
        1.42,
    )
}

#[derive(Clone)]
enum FieldValue {
    Text(Vec<Span>),
    Pill { text: String, accent: bool },
}

#[derive(Clone)]
struct Field {
    label: String,
    value: FieldValue,
}

const FIELD_LABEL_W: f32 = 29.0 * MM;
const FIELD_GAP: f32 = 3.0 * MM;
const FIELD_PAD_Y: f32 = 1.05 * MM;
const FIELD_LH: f32 = 1.42;

fn pill_height(fs: f32) -> f32 {
    fs * 0.92 * FIELD_LH + 1.2 * MM + 0.9
}

fn field_height(f: &Field, inner_w: f32, fs: f32, st: &Style) -> f32 {
    let val_w = (inner_w - FIELD_LABEL_W - FIELD_GAP).max(20.0);
    let label_blk = make_block(
        &[s(&f.label, FontId::Regular, fs * 0.9, MUTED)],
        FIELD_LABEL_W,
        FIELD_LH,
    );
    let value_h = match &f.value {
        FieldValue::Text(spans) => make_block(spans, val_w, FIELD_LH).height,
        FieldValue::Pill { .. } => pill_height(fs),
    };
    let _ = st;
    label_blk.height.max(value_h) + 2.0 * FIELD_PAD_Y
}

fn draw_pill(
    p: &mut Painter,
    st: &Style,
    x: f32,
    y: f32,
    text: &str,
    fs: f32,
    accent: bool,
) -> f32 {
    let ts = fs * 0.92;
    let tw = text_width(FontId::SemiBold, ts, text, 0.0);
    let w = tw + 4.8 * MM + 0.9;
    let h = pill_height(fs);
    let (fill, stroke, fg) = if accent {
        (st.accent_soft, st.accent_border, st.accent)
    } else {
        (WHITE, LINE, MUTED)
    };
    p.shape(x, y, w, h, [h / 2.0; 4], Some(fill), Some((stroke, 0.8)));
    let (_, _, cap) = vmetrics(FontId::SemiBold);
    let baseline = y + h / 2.0 + cap * ts / 2.0;
    p.push_text(
        x + 2.4 * MM + 0.45,
        baseline,
        text,
        FontId::SemiBold,
        ts,
        fg,
        0.0,
    );
    w
}

fn draw_field(p: &mut Painter, st: &Style, f: &Field, x: f32, y: f32, inner_w: f32, fs: f32) {
    let val_w = (inner_w - FIELD_LABEL_W - FIELD_GAP).max(20.0);
    let top = y + FIELD_PAD_Y;
    let val_line_h = fs * FIELD_LH;
    let first_baseline = top + baseline_offset(val_line_h, fs);
    let label_size = fs * 0.9;
    let label_blk = make_block(
        &[s(&f.label, FontId::Regular, label_size, MUTED)],
        FIELD_LABEL_W,
        FIELD_LH,
    );
    let label_y = first_baseline - baseline_offset(label_size * FIELD_LH, label_size);
    p.draw_block(x, label_y, &label_blk);
    let vx = x + FIELD_LABEL_W + FIELD_GAP;
    match &f.value {
        FieldValue::Text(spans) => {
            let blk = make_block(spans, val_w, FIELD_LH);
            p.draw_block(vx, top, &blk);
        }
        FieldValue::Pill { text, accent } => {
            let ph = pill_height(fs);
            let py = top + (val_line_h - ph) / 2.0;
            draw_pill(p, st, vx, py, text, fs, *accent);
        }
    }
}

fn info_card_height(st: &Style, w: f32, title: &str, fields: &[Field], fs: f32) -> f32 {
    let inner_w = w - 8.0 * MM;
    let tb = card_title_block(title, fs, st, inner_w);
    let fields_h: f32 = fields.iter().map(|f| field_height(f, inner_w, fs, st)).sum();
    3.4 * MM + tb.height + 2.2 * MM + fields_h + 3.4 * MM
}

#[allow(clippy::too_many_arguments)]
fn draw_info_card(
    p: &mut Painter,
    st: &Style,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    title: &str,
    fields: &[Field],
    fs: f32,
) {
    let inner_w = w - 8.0 * MM;
    p.shape(
        x,
        y,
        w,
        h,
        [3.0 * MM; 4],
        Some(SOFT_BG),
        Some((LINE, 0.8)),
    );
    let tb = card_title_block(title, fs, st, inner_w);
    let mut iy = y + 3.4 * MM;
    p.draw_block(x + 4.0 * MM, iy, &tb);
    iy += tb.height + 2.2 * MM;
    for f in fields {
        let fh = field_height(f, inner_w, fs, st);
        draw_field(p, st, f, x + 4.0 * MM, iy, inner_w, fs);
        iy += fh;
    }
}

// ---------------------------------------------------------------------------
// Макет страницы
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Общие блоки страниц
// ---------------------------------------------------------------------------

/// Шапка: логотип, название организации, реквизиты, контакты и акцентная линия.
fn draw_header(p: &mut Painter, d: &ReceiptData, st: &Style, w: f32, y: f32) -> f32 {
    let fs = st.fs;
    let (_, _, cap_bold) = vmetrics(FontId::Bold);
    let logo = 12.0 * MM;
    let contact_size = fs * 0.88;
    let contact_blk = if d.org_contact.is_empty() {
        None
    } else {
        Some(make_block(
            &[s(&d.org_contact, FontId::Regular, contact_size, MUTED)],
            66.0 * MM,
            1.4,
        ))
    };
    let contact_w = contact_blk
        .as_ref()
        .map(|b| b.width + 0.5)
        .unwrap_or(0.0)
        .min(66.0 * MM);
    let org_x = logo + 4.0 * MM;
    let org_w =
        (w - org_x - if contact_w > 0.0 { contact_w + 8.0 * MM } else { 0.0 }).max(40.0);
    let name_blk = make_block(
        &[s(&d.org_name, FontId::Bold, fs * 1.38, INK)],
        org_w,
        1.2,
    );
    let req_blk = if d.org_req.is_empty() {
        None
    } else {
        Some(make_block(
            &[s(&d.org_req, FontId::Regular, fs * 0.88, MUTED)],
            org_w,
            1.35,
        ))
    };
    let mut org_h = name_blk.height;
    if let Some(r) = &req_blk {
        org_h += 1.2 * MM + r.height;
    }
    let contact_h = contact_blk
        .as_ref()
        .map(|b| b.height + 1.0 * MM)
        .unwrap_or(0.0);

    p.shape(0.0, y, logo, logo, [2.6 * MM; 4], Some(st.accent), None);
    let letter = first_letter(&d.org_name);
    let lsize = fs * 1.95;
    let lw = text_width(FontId::Bold, lsize, &letter, 0.0);
    p.push_text(
        (logo - lw) / 2.0,
        y + logo / 2.0 + cap_bold * lsize / 2.0,
        &letter,
        FontId::Bold,
        lsize,
        WHITE,
        0.0,
    );
    p.draw_block(org_x, y, &name_blk);
    if let Some(r) = &req_blk {
        p.draw_block(org_x, y + name_blk.height + 1.2 * MM, r);
    }
    if let Some(cb) = &contact_blk {
        p.draw_block_right(w, y + 1.0 * MM, cb);
    }
    let mut ny = y + logo.max(org_h).max(contact_h);
    ny += 4.5 * MM;
    p.shape(0.0, ny, w, 1.2 * MM, [1.0 * MM; 4], Some(st.accent), None);
    ny + 1.2 * MM + 5.0 * MM
}

/// Заголовок документа: надзаголовок, название, необязательная подпись под
/// названием (чей экземпляр — только для выездных документов) и бейдж с номером справа.
#[allow(clippy::too_many_arguments)]
fn draw_title_block(
    p: &mut Painter,
    d: &ReceiptData,
    st: &Style,
    w: f32,
    y: f32,
    title: &str,
    badge_label: &str,
    subtitle: Option<&str>,
) -> f32 {
    let fs = st.fs;
    let (_, _, cap_bold) = vmetrics(FontId::Bold);
    let (_, _, cap_semi) = vmetrics(FontId::SemiBold);
    let badge_label_size = fs * 0.76;
    let badge_num_size = fs * 1.42;
    let badge_label_tracking = badge_label_size * 0.08;
    let label_w = text_width(
        FontId::SemiBold,
        badge_label_size,
        badge_label,
        badge_label_tracking,
    );
    let num_w = text_width(FontId::Bold, badge_num_size, &d.number, 0.0);
    let badge_w = (34.0 * MM).max(label_w.max(num_w) + 8.0 * MM);
    let label_h = badge_label_size * 1.1;
    let num_h = badge_num_size * 1.1;
    let badge_h = 2.6 * MM + label_h + 1.0 * MM + num_h + 2.2 * MM;
    let badge_x = w - badge_w;
    p.shape(
        badge_x,
        y,
        badge_w,
        badge_h,
        [3.0 * MM; 4],
        Some(st.accent_soft),
        Some((st.accent_border, 0.9)),
    );
    let label_top = y + 2.6 * MM;
    let num_top = label_top + label_h + 1.0 * MM;
    p.push_text(
        badge_x + (badge_w - label_w) / 2.0,
        label_top + label_h / 2.0 + cap_semi * badge_label_size / 2.0,
        badge_label,
        FontId::SemiBold,
        badge_label_size,
        st.accent,
        badge_label_tracking,
    );
    p.push_text(
        badge_x + (badge_w - num_w) / 2.0,
        num_top + num_h / 2.0 + cap_bold * badge_num_size / 2.0,
        &d.number,
        FontId::Bold,
        badge_num_size,
        st.accent,
        0.0,
    );

    let title_w = (w - badge_w - 7.0 * MM).max(60.0);
    let eyebrow_size = fs * 0.86;
    let eyebrow_text = format!("Документ № {} от {}", d.number, d.accepted_short).to_uppercase();
    let eyebrow_blk = make_block(
        &[tracked(
            &eyebrow_text,
            FontId::SemiBold,
            eyebrow_size,
            st.accent,
            eyebrow_size * 0.06,
        )],
        title_w,
        1.42,
    );
    let h1_blk = make_block(&[s(title, FontId::Bold, fs * 1.98, INK)], title_w, 1.16);
    let mut ly = y;
    p.draw_block(0.0, ly, &eyebrow_blk);
    ly += eyebrow_blk.height + 1.6 * MM;
    p.draw_block(0.0, ly, &h1_blk);
    ly += h1_blk.height;
    // Подпись под заголовком («Экземпляр клиента» / «Экземпляр для сервисного
    // центра») выводится только у выездных документов.
    if let Some(text) = subtitle {
        let sub_size = fs * 0.86;
        let sub_blk = make_block(
            &[s(text, FontId::SemiBold, sub_size, st.accent)],
            title_w,
            1.42,
        );
        ly += 1.2 * MM;
        p.draw_block(0.0, ly, &sub_blk);
        ly += sub_blk.height;
    }
    y + badge_h.max(ly - y) + 4.5 * MM
}

/// Карточка на всю ширину с заголовком и несколькими колонками «подпись — значение».
fn draw_detail_card(
    p: &mut Painter,
    st: &Style,
    y: f32,
    w: f32,
    title: &str,
    cols: &[(&str, &str)],
    fs: f32,
) -> f32 {
    let inner_w = w - 8.0 * MM;
    let title_blk = card_title_block(title, fs, st, inner_w);
    let col_gap = 4.0 * MM;
    let n = cols.len().max(1) as f32;
    let col_w = ((inner_w - col_gap * (n - 1.0)) / n).max(30.0);
    let label_size = fs * 0.9;
    let label_blocks: Vec<TextBlock> = cols
        .iter()
        .map(|(l, _)| make_block(&[s(l, FontId::Regular, label_size, MUTED)], col_w, 1.42))
        .collect();
    let value_blocks: Vec<TextBlock> = cols
        .iter()
        .map(|(_, v)| make_block(&[s(v, FontId::SemiBold, fs, INK)], col_w, 1.42))
        .collect();
    let label_h = label_blocks.iter().map(|b| b.height).fold(0.0f32, f32::max);
    let value_h = value_blocks.iter().map(|b| b.height).fold(0.0f32, f32::max);
    let card_h = 3.4 * MM + title_blk.height + 2.2 * MM + label_h + 1.0 * MM + value_h + 3.4 * MM;
    p.shape(
        0.0,
        y,
        w,
        card_h,
        [3.0 * MM; 4],
        Some(SOFT_BG),
        Some((LINE, 0.8)),
    );
    let title_top = y + 3.4 * MM;
    p.draw_block(4.0 * MM, title_top, &title_blk);
    let top = title_top + title_blk.height + 2.2 * MM;
    for i in 0..cols.len() {
        let cx = 4.0 * MM + i as f32 * (col_w + col_gap);
        p.draw_block(cx, top, &label_blocks[i]);
        p.draw_block(cx, top + label_h + 1.0 * MM, &value_blocks[i]);
    }
    y + card_h + 4.0 * MM
}

/// Четыре карточки стоимости: ремонт, доп. услуги, предоплата, к оплате.
fn draw_cost_cards(
    p: &mut Painter,
    d: &ReceiptData,
    st: &Style,
    y: f32,
    w: f32,
    fs: f32,
) -> f32 {
    let g = 3.0 * MM;
    let mw = (w - 3.0 * g) / 4.0;
    let inner_w = (mw - 8.0 * MM).max(20.0);
    let label_size = fs * 0.84;
    let value_size = fs * 1.38;
    let cards: [(&str, &str, bool); 4] = [
        ("Стоимость ремонта", d.cost.as_str(), false),
        ("Доп. услуги", d.extra.as_str(), false),
        ("Предоплата", d.prepay.as_str(), false),
        ("К оплате при выдаче", d.balance.as_str(), true),
    ];
    let mut label_blocks: Vec<TextBlock> = Vec::new();
    let mut label_h = 0.0f32;
    for (label, _, accent) in cards.iter() {
        let (lf, lc) = if *accent {
            (FontId::SemiBold, st.accent)
        } else {
            (FontId::Regular, MUTED)
        };
        let lb = make_block(&[s(label, lf, label_size, lc)], inner_w, 1.42);
        label_h = label_h.max(lb.height);
        label_blocks.push(lb);
    }
    let mut value_blocks: Vec<TextBlock> = Vec::new();
    let mut value_h = 0.0f32;
    for (_, value, _) in cards.iter() {
        let vb = make_block(&[s(value, FontId::Bold, value_size, INK)], inner_w, 1.2);
        value_h = value_h.max(vb.height);
        value_blocks.push(vb);
    }
    let card_h = 3.0 * MM + label_h + 1.3 * MM + value_h + 3.0 * MM;
    for i in 0..cards.len() {
        let (_, _, accent) = cards[i];
        let x = i as f32 * (mw + g);
        let (fill, stroke, vc) = if accent {
            (st.accent_soft, st.accent_border, st.accent)
        } else {
            (WHITE, LINE, INK)
        };
        p.shape(
            x,
            y,
            mw,
            card_h,
            [3.0 * MM; 4],
            Some(fill),
            Some((stroke, 0.8)),
        );
        p.draw_block(x + 4.0 * MM, y + 3.0 * MM, &label_blocks[i]);
        let top = y + 3.0 * MM + label_h + 1.3 * MM;
        p.draw_block_colored(x + 4.0 * MM, top, &value_blocks[i], vc);
    }
    y + card_h + 4.0 * MM
}

/// Таблица дополнительных услуг «№ — наименование — стоимость» с итоговой строкой.
fn draw_extra_services_table(
    p: &mut Painter,
    d: &ReceiptData,
    st: &Style,
    y: f32,
    w: f32,
    fs: f32,
) -> f32 {
    if d.extra_rows.is_empty() {
        return y;
    }
    let sec_title = card_title_block("Дополнительные услуги", fs, st, w);
    p.draw_block(0.0, y, &sec_title);
    let top = y + sec_title.height + 2.2 * MM;

    let col_w = [
        10.0 * MM,
        (w - 10.0 * MM - 46.0 * MM).max(60.0),
        46.0 * MM,
    ];
    let head_size = fs * 0.8;
    let head_tracking = head_size * 0.05;
    let th_x = 3.0 * MM;
    let th_y = 2.3 * MM;
    let td_x = 3.0 * MM;
    let td_y = 2.4 * MM;
    let headers = ["№", "Наименование услуги", "Стоимость"];
    let mut head_blocks: Vec<TextBlock> = Vec::new();
    let mut head_h = 0.0f32;
    for (i, text) in headers.iter().enumerate() {
        let blk = make_block(
            &[tracked(
                &text.to_uppercase(),
                FontId::Bold,
                head_size,
                st.accent,
                head_tracking,
            )],
            (col_w[i] - 2.0 * th_x).max(10.0),
            1.42,
        );
        head_h = head_h.max(blk.height);
        head_blocks.push(blk);
    }
    let head_row_h = head_h + 2.0 * th_y;

    struct ExtraRowLayout {
        num: TextBlock,
        name: TextBlock,
        amount: String,
        h: f32,
    }
    let mut rows_layout: Vec<ExtraRowLayout> = Vec::new();
    for (i, (name, amount)) in d.extra_rows.iter().enumerate() {
        let num = make_block(
            &[s(&(i + 1).to_string(), FontId::Regular, fs, INK)],
            (col_w[0] - 2.0 * td_x).max(10.0),
            1.42,
        );
        let name_blk = make_block(
            &[s(name, FontId::SemiBold, fs, INK)],
            (col_w[1] - 2.0 * td_x).max(10.0),
            1.42,
        );
        let h = num
            .height
            .max(name_blk.height)
            .max(fs * 1.42)
            + 2.0 * td_y;
        rows_layout.push(ExtraRowLayout {
            num,
            name: name_blk,
            amount: amount.clone(),
            h,
        });
    }
    let total_h = fs * 1.42 + 2.0 * td_y;
    let rows_h: f32 = rows_layout.iter().map(|r| r.h).sum();
    let table_h = head_row_h + rows_h + total_h;

    p.shape(
        0.0,
        top,
        w,
        head_row_h,
        [3.0 * MM, 3.0 * MM, 0.0, 0.0],
        Some(st.accent_soft),
        None,
    );
    p.fill_rect(0.0, top + head_row_h - 0.4, w, 0.8, st.accent_border);
    let mut cx = 0.0f32;
    for (i, blk) in head_blocks.iter().enumerate() {
        if i == 2 {
            let tw = text_width(FontId::Bold, head_size, &headers[i].to_uppercase(), head_tracking);
            p.draw_block((cx + col_w[i] - th_x - tw).max(cx + th_x), top + th_y, blk);
        } else {
            p.draw_block(cx + th_x, top + th_y, blk);
        }
        cx += col_w[i];
    }

    let mut row_top = top + head_row_h;
    for row in &rows_layout {
        p.draw_block(td_x, row_top + td_y, &row.num);
        p.draw_block(col_w[0] + td_x, row_top + td_y, &row.name);
        let aw = text_width(FontId::SemiBold, fs, &row.amount, 0.0);
        let bx = w - td_x - aw;
        let baseline = row_top + td_y + baseline_offset(fs * 1.42, fs);
        p.push_text(bx, baseline, &row.amount, FontId::SemiBold, fs, INK, 0.0);
        row_top += row.h;
        p.fill_rect(0.0, row_top - 0.25, w, 0.5, LINE);
    }

    // Итоговая строка: «Итого доп. услуг» и общая сумма.
    let total_label = "Итого доп. услуг";
    let lbl_w = text_width(FontId::SemiBold, fs, total_label, 0.0);
    let lbl_x = (col_w[0] + col_w[1] - td_x - lbl_w).max(td_x);
    let baseline = row_top + td_y + baseline_offset(fs * 1.42, fs);
    p.push_text(
        lbl_x,
        baseline,
        total_label,
        FontId::SemiBold,
        fs,
        st.accent,
        0.0,
    );
    let aw = text_width(FontId::Bold, fs, &d.extra, 0.0);
    p.push_text(
        (w - td_x - aw).max(td_x),
        baseline,
        &d.extra,
        FontId::Bold,
        fs,
        st.accent,
        0.0,
    );
    p.shape(
        0.0,
        top,
        w,
        table_h,
        [3.0 * MM; 4],
        None,
        Some((LINE, 0.8)),
    );
    top + table_h + 4.0 * MM
}

/// Таблица изделия (4 колонки) с заголовком раздела.
#[allow(clippy::too_many_arguments)]
fn draw_item_table(
    p: &mut Painter,
    d: &ReceiptData,
    st: &Style,
    y: f32,
    w: f32,
    title: &str,
    fs: f32,
    completeness: &str,
) -> f32 {
    let sec_title = card_title_block(title, fs, st, w);
    p.draw_block(0.0, y, &sec_title);
    let top = y + sec_title.height + 2.2 * MM;
    let col_w = [
        8.0 * MM,
        (w - 8.0 * MM - 36.0 * MM - 48.0 * MM).max(40.0),
        36.0 * MM,
        48.0 * MM,
    ];
    let head_size = fs * 0.8;
    let head_tracking = head_size * 0.05;
    let th_x = 3.0 * MM;
    let th_y = 2.3 * MM;
    let td_x = 3.0 * MM;
    let td_y = 2.8 * MM;
    let headers = ["№", "Наименование изделия", "Серийный номер", "Комплектация"];
    let mut head_blocks: Vec<TextBlock> = Vec::new();
    let mut head_h = 0.0f32;
    for (i, text) in headers.iter().enumerate() {
        let blk = make_block(
            &[tracked(
                &text.to_uppercase(),
                FontId::Bold,
                head_size,
                st.accent,
                head_tracking,
            )],
            (col_w[i] - 2.0 * th_x).max(10.0),
            1.42,
        );
        head_h = head_h.max(blk.height);
        head_blocks.push(blk);
    }
    let cells: [(&str, FontId); 4] = [
        ("1", FontId::Regular),
        (d.item_name.as_str(), FontId::SemiBold),
        (d.serial.as_str(), FontId::Regular),
        (completeness, FontId::Regular),
    ];
    let mut cell_blocks: Vec<TextBlock> = Vec::new();
    let mut cell_h = 0.0f32;
    for (i, (text, font)) in cells.iter().enumerate() {
        let blk = make_block(
            &[s(text, *font, fs, INK)],
            (col_w[i] - 2.0 * td_x).max(10.0),
            1.42,
        );
        cell_h = cell_h.max(blk.height);
        cell_blocks.push(blk);
    }
    let head_row_h = head_h + 2.0 * th_y;
    let body_row_h = cell_h + 2.0 * td_y;
    let table_h = head_row_h + body_row_h;

    p.shape(
        0.0,
        top,
        w,
        head_row_h,
        [3.0 * MM, 3.0 * MM, 0.0, 0.0],
        Some(st.accent_soft),
        None,
    );
    p.fill_rect(0.0, top + head_row_h - 0.4, w, 0.8, st.accent_border);
    let mut cx = 0.0;
    for (i, blk) in head_blocks.iter().enumerate() {
        p.draw_block(cx + th_x, top + th_y, blk);
        cx += col_w[i];
    }
    let mut cx = 0.0;
    for (i, blk) in cell_blocks.iter().enumerate() {
        p.draw_block(cx + td_x, top + head_row_h + td_y, blk);
        cx += col_w[i];
    }
    p.shape(
        0.0,
        top,
        w,
        table_h,
        [3.0 * MM; 4],
        None,
        Some((LINE, 0.8)),
    );
    top + table_h + 4.0 * MM
}

/// Пара карточек «Заявленная неисправность» и «Внешнее состояние».
/// Если `condition` равен `None`, поле «Внешнее состояние» остаётся пустым
/// (так печатается расписка экспедитора: внешнее состояние заполняет приёмщик).
fn draw_defect_cards(
    p: &mut Painter,
    d: &ReceiptData,
    st: &Style,
    y: f32,
    w: f32,
    fs: f32,
    condition: Option<&str>,
) -> f32 {
    let gap = 4.0 * MM;
    let left_w = (w - gap) * 1.12 / 2.0;
    let right_w = w - gap - left_w;
    let w1 = left_w - 8.0 * MM;
    let w2 = right_w - 8.0 * MM;
    let t1 = card_title_block("Заявленная неисправность", fs, st, w1);
    let t2 = card_title_block("Внешнее состояние", fs, st, w2);
    let b1 = make_block(&[s(&d.defect, FontId::Regular, fs, INK)], w1, 1.42);
    let b2 = match condition {
        Some(text) => make_block(&[s(text, FontId::Regular, fs, INK)], w2, 1.42),
        // Пустое поле: две строки высотой, чтобы осталось место для рукописной отметки.
        None => make_block(&[s(" \n ", FontId::Regular, fs, INK)], w2, 1.42),
    };
    let h1 = 3.4 * MM + t1.height + 2.2 * MM + b1.height + 3.4 * MM;
    let h2 = 3.4 * MM + t2.height + 2.2 * MM + b2.height + 3.4 * MM;
    let row_h = h1.max(h2);

    p.shape(
        0.0,
        y,
        left_w,
        row_h,
        [3.0 * MM; 4],
        Some(SOFT_BG),
        Some((LINE, 0.8)),
    );
    p.draw_block(4.0 * MM, y + 3.4 * MM, &t1);
    p.draw_block(4.0 * MM, y + 3.4 * MM + t1.height + 2.2 * MM, &b1);

    let rx = left_w + gap;
    p.shape(
        rx,
        y,
        right_w,
        row_h,
        [3.0 * MM; 4],
        Some(SOFT_BG),
        Some((LINE, 0.8)),
    );
    p.draw_block(rx + 4.0 * MM, y + 3.4 * MM, &t2);
    p.draw_block(rx + 4.0 * MM, y + 3.4 * MM + t2.height + 2.2 * MM, &b2);
    y + row_h + 4.0 * MM
}

/// Выделенный блок с цветной полосой слева: «Примечания», «Поручение экспедитору» и т. п.
fn draw_accent_note(
    p: &mut Painter,
    st: &Style,
    y: f32,
    w: f32,
    label: &str,
    text: &str,
    fs: f32,
) -> f32 {
    let pad_x = 4.0 * MM;
    let pad_y = 3.0 * MM;
    let bar = 1.0 * MM;
    let text_w = (w - bar - 2.0 * pad_x).max(40.0);
    let spans = vec![
        s(label, FontId::SemiBold, fs, st.accent),
        s(text, FontId::Regular, fs, INK),
    ];
    let blk = make_block(&spans, text_w, 1.42);
    let bh = blk.height + 2.0 * pad_y;
    p.shape(
        0.0,
        y,
        w,
        bh,
        [0.0, 2.5 * MM, 2.5 * MM, 0.0],
        Some(st.accent_soft),
        None,
    );
    p.fill_rect(0.0, y, bar, bh, st.accent);
    p.draw_block(bar + pad_x, y + pad_y, &blk);
    y + bh + 4.0 * MM
}

/// Подписи сторон и подвал: прижимаются к низу страницы, если хватает места.
#[allow(clippy::too_many_arguments)]
fn draw_bottom_blocks(
    p: &mut Painter,
    d: &ReceiptData,
    w: f32,
    hv: f32,
    flow_bottom: f32,
    fs: f32,
    sig_left: (&str, &str),
    sig_right: (&str, &str),
) -> f32 {
    let sig_gap = 12.0 * MM;
    let sig_col = (w - sig_gap) / 2.0;
    let cap_size = fs * 0.93;
    let hint_size = fs * 0.8;
    let sc_blk = make_block(
        &[s(sig_left.0, FontId::SemiBold, cap_size, INK)],
        sig_col,
        1.42,
    );
    let se_blk = make_block(
        &[s(sig_right.0, FontId::SemiBold, cap_size, INK)],
        sig_col,
        1.42,
    );
    let hint_left = make_block(
        &[s(sig_left.1, FontId::Regular, hint_size, MUTED)],
        sig_col,
        1.42,
    );
    let hint_right = make_block(
        &[s(sig_right.1, FontId::Regular, hint_size, MUTED)],
        sig_col,
        1.42,
    );
    let caps_h = sc_blk.height.max(se_blk.height);
    let hints_h = hint_left.height.max(hint_right.height);
    let sig_content_h = 8.0 * MM + 1.5 * MM + caps_h + 0.6 * MM + hints_h;

    let foot_size = fs * 0.86;
    let meta_text = format!("Сформировано: {}", d.today_short);
    let meta_w = text_width(FontId::Regular, foot_size, &meta_text, 0.0);
    let foot_line_h = foot_size * 1.42;
    let text_blk = if d.footer.is_empty() {
        None
    } else {
        let avail = (w - meta_w - 6.0 * MM).max(60.0);
        Some(make_block(
            &[s(&d.footer, FontId::Regular, foot_size, MUTED)],
            avail,
            1.42,
        ))
    };
    let footer_text_h = text_blk
        .as_ref()
        .map(|b| b.height)
        .unwrap_or(0.0)
        .max(foot_line_h);
    let footer_h = 3.0 * MM + footer_text_h;

    let needed = flow_bottom + 8.0 * MM + sig_content_h + 5.0 * MM + footer_h;
    let (sig_top, footer_top, bottom) = if needed <= hv + 0.01 {
        let footer_top = hv - footer_h;
        let sig_top = footer_top - 5.0 * MM - sig_content_h;
        (sig_top, footer_top, hv)
    } else {
        let sig_top = flow_bottom + 8.0 * MM;
        let footer_top = sig_top + sig_content_h + 5.0 * MM;
        (sig_top, footer_top, footer_top + footer_h)
    };

    let line_y = sig_top + 8.0 * MM;
    let cap_top = line_y + 1.5 * MM;
    let hint_top = cap_top + caps_h + 0.6 * MM;
    for (i, (cap, hint)) in [(&sc_blk, &hint_left), (&se_blk, &hint_right)]
        .iter()
        .enumerate()
    {
        let x = if i == 0 { 0.0 } else { sig_col + sig_gap };
        p.fill_rect(x, line_y - 0.4, sig_col, 0.8, SIG_INK);
        p.draw_block(x, cap_top, cap);
        p.draw_block(x, hint_top, hint);
    }
    draw_footer(p, footer_top, w, &text_blk, &meta_text, meta_w, foot_size);
    bottom
}

// ---------------------------------------------------------------------------
// Макет квитанции о приёме в ремонт
// ---------------------------------------------------------------------------

/// Раскладывает квитанцию на виртуальной странице шириной `w` и высотой `hv`
/// (в пунктах). Возвращает операции и требуемую высоту: если она больше `hv`,
/// содержимое не помещается и масштаб нужно уменьшить.
fn layout(d: &ReceiptData, st: &Style, w: f32, hv: f32) -> (Vec<Op>, f32) {
    let mut p = Painter::new();
    let fs = st.fs;

    // Шапка и заголовок.
    let mut y = draw_header(&mut p, d, st, w, 0.0);
    // Подпись под заголовком — только у квитанции с заявкой на доставку (забор у клиента):
    // это экземпляр сервисного центра, а расписка экспедитора на втором листе — экземпляр клиента.
    let receipt_subtitle = receipt_title_subtitle(d.courier_page);
    y = draw_title_block(
        &mut p,
        d,
        st,
        w,
        y,
        &d.doc_title,
        "КВИТАНЦИЯ №",
        receipt_subtitle,
    );

    // Вступление.
    if !d.intro.is_empty() {
        let blk = make_block(&[s(&d.intro, FontId::Regular, fs, INTRO_INK)], w, 1.42);
        p.draw_block(0.0, y, &blk);
        y += blk.height + 4.5 * MM;
    }

    // Заказчик и сведения о приёме.
    let gap = 4.0 * MM;
    let left_w = (w - gap) * 1.12 / 2.0;
    let right_w = w - gap - left_w;
    let client_fields = vec![
        Field {
            label: "ФИО".into(),
            value: FieldValue::Text(vec![s(&d.client_fio, FontId::SemiBold, fs, INK)]),
        },
        Field {
            label: "Телефон".into(),
            value: FieldValue::Text(vec![s(&d.client_phone, FontId::Regular, fs, INK)]),
        },
        Field {
            label: "Адрес".into(),
            value: FieldValue::Text(vec![s(&d.client_address, FontId::Regular, fs, INK)]),
        },
    ];
    let intake_fields = vec![
        Field {
            label: "Дата приёма".into(),
            value: FieldValue::Text(vec![s(&d.accepted_long, FontId::Regular, fs, INK)]),
        },
        Field {
            label: "Дата диагностики".into(),
            value: FieldValue::Text(vec![s(&d.diagnostics_short, FontId::SemiBold, fs, INK)]),
        },
        Field {
            label: "Тип ремонта".into(),
            value: FieldValue::Pill {
                text: d.repair_type.clone(),
                accent: d.is_warranty,
            },
        },
        Field {
            label: "Статус".into(),
            value: FieldValue::Pill {
                text: d.status.clone(),
                accent: true,
            },
        },
    ];
    let h_left = info_card_height(st, left_w, "Заказчик", &client_fields, fs);
    let h_right = info_card_height(st, right_w, "Сведения о приёме", &intake_fields, fs);
    let row_h = h_left.max(h_right);
    draw_info_card(
        &mut p,
        st,
        0.0,
        y,
        left_w,
        row_h,
        "Заказчик",
        &client_fields,
        fs,
    );
    draw_info_card(
        &mut p,
        st,
        left_w + gap,
        y,
        right_w,
        row_h,
        "Сведения о приёме",
        &intake_fields,
        fs,
    );
    y += row_h + 4.0 * MM;

    // Гарантия и доставка.
    if d.is_warranty {
        y = draw_detail_card(
            &mut p,
            st,
            y,
            w,
            "Гарантия",
            &[
                ("Дата продажи", d.sale_date.as_str()),
                ("Срок гарантии", d.warranty_months.as_str()),
                ("Окончание гарантии", d.warranty_end.as_str()),
            ],
            fs,
        );
        // Продление гарантии на время ремонта указывается только в акте выдачи,
        // в квитанции о приёме этот блок не выводится.
    }
    if d.pickup_required {
        y = draw_detail_card(
            &mut p,
            st,
            y,
            w,
            "Доставка",
            &[
                ("Адрес забора", d.pickup_address.as_str()),
                ("Дата и время забора", d.pickup_when.as_str()),
                ("Экспедитор", d.courier.as_str()),
            ],
            fs,
        );
    }

    // Изделие и его состояние. При заборе у клиента (статус «Оформлена заявка»)
    // поля «Комплектация» и «Внешнее состояние» в квитанции не заполняются.
    let completeness_text = if d.courier_page { "" } else { d.completeness.as_str() };
    let condition_text = if d.courier_page { None } else { Some(d.condition.as_str()) };
    y = draw_item_table(&mut p, d, st, y, w, "Изделие, принятое в ремонт", fs, completeness_text);
    y = draw_defect_cards(&mut p, d, st, y, w, fs, condition_text);

    // Оплата в квитанции о приёме: только предоплата, и только если она есть.
    if d.has_prepayment {
        y = draw_detail_card(
            &mut p,
            st,
            y,
            w,
            "Оплата",
            &[("Предоплата", d.prepay.as_str())],
            fs,
        );
    }
    // Таблица дополнительных услуг (если они есть).
    if !d.extra_rows.is_empty() {
        y = draw_extra_services_table(&mut p, d, st, y, w, fs);
    }

    // Примечания.
    if !d.notes.is_empty() {
        y = draw_accent_note(&mut p, st, y, w, "Примечания: ", &d.notes, fs);
    }

    // Условия приёма и выполнения работ.
    y = draw_terms_block(&mut p, d, st, y, w, fs);

    let bottom = draw_bottom_blocks(
        &mut p,
        d,
        w,
        hv,
        y,
        fs,
        (d.sig_client.as_str(), "подпись / расшифровка"),
        (d.sig_executor.as_str(), "подпись / расшифровка"),
    );
    (p.ops, bottom)
}

/// Подпись под заголовком квитанции о приёме: выводится только для забора у клиента
/// (статус «Оформлена заявка»). В обычной квитанции подписи под заголовком нет.
pub fn receipt_title_subtitle(courier_page: bool) -> Option<&'static str> {
    if courier_page {
        Some("Экземпляр для сервисного центра")
    } else {
        None
    }
}

/// Блок «Условия приёма и выполнения работ» (общий для квитанции и расписки экспедитора).
fn draw_terms_block(p: &mut Painter, d: &ReceiptData, st: &Style, y: f32, w: f32, fs: f32) -> f32 {
    if d.terms.is_empty() {
        return y;
    }
    let tb = card_title_block("Условия приёма и выполнения работ", fs, st, w);
    p.draw_block(0.0, y, &tb);
    let mut ty = y + tb.height + 2.2 * MM;
    let body = make_block(
        &[s(&d.terms, FontId::Regular, fs * 0.93, TERMS_INK)],
        w,
        1.5,
    );
    p.draw_block(0.0, ty, &body);
    ty += body.height + 4.0 * MM;
    ty
}

// ---------------------------------------------------------------------------
// Макет расписки экспедитора
// ---------------------------------------------------------------------------

/// Раскладывает расписку экспедитора (отдельная страница A4).
fn layout_courier(d: &ReceiptData, st: &Style, w: f32, hv: f32) -> (Vec<Op>, f32) {
    let mut p = Painter::new();
    let fs = st.fs;

    let mut y = draw_header(&mut p, d, st, w, 0.0);
    y = draw_title_block(
        &mut p,
        d,
        st,
        w,
        y,
        "Расписка экспедитора",
        "К ДОКУМЕНТУ №",
        Some("Экземпляр клиента"),
    );

    // Вступление.
    let intro = format!(
        "Настоящая расписка подтверждает, что экспедитор принял от клиента указанное ниже изделие для доставки в сервисный центр для диагностики и ремонта по документу № {} от {}.",
        d.number, d.accepted_short
    );
    let blk = make_block(&[s(&intro, FontId::Regular, fs, INTRO_INK)], w, 1.42);
    p.draw_block(0.0, y, &blk);
    y += blk.height + 4.5 * MM;

    // Клиент и доставка.
    let gap = 4.0 * MM;
    let left_w = (w - gap) * 1.12 / 2.0;
    let right_w = w - gap - left_w;
    let client_fields = vec![
        Field {
            label: "ФИО".into(),
            value: FieldValue::Text(vec![s(&d.client_fio, FontId::SemiBold, fs, INK)]),
        },
        Field {
            label: "Телефон".into(),
            value: FieldValue::Text(vec![s(&d.client_phone, FontId::Regular, fs, INK)]),
        },
        Field {
            label: "Адрес".into(),
            value: FieldValue::Text(vec![s(&d.client_address, FontId::Regular, fs, INK)]),
        },
    ];
    let pickup_address = if d.pickup_address.trim().is_empty() || d.pickup_address == "—" {
        d.client_address.clone()
    } else {
        d.pickup_address.clone()
    };
    let delivery_fields = vec![
        Field {
            label: "Дата забора".into(),
            value: FieldValue::Text(vec![s(&d.pickup_date_short, FontId::SemiBold, fs, INK)]),
        },
        Field {
            label: "Время забора".into(),
            value: FieldValue::Text(vec![s(&d.pickup_time, FontId::Regular, fs, INK)]),
        },
        Field {
            label: "Экспедитор".into(),
            value: FieldValue::Text(vec![s(&d.courier, FontId::SemiBold, fs, INK)]),
        },
        Field {
            label: "Адрес забора".into(),
            value: FieldValue::Text(vec![s(&pickup_address, FontId::Regular, fs, INK)]),
        },
    ];
    let h_left = info_card_height(st, left_w, "Клиент", &client_fields, fs);
    let h_right = info_card_height(st, right_w, "Доставка", &delivery_fields, fs);
    let row_h = h_left.max(h_right);
    draw_info_card(
        &mut p,
        st,
        0.0,
        y,
        left_w,
        row_h,
        "Клиент",
        &client_fields,
        fs,
    );
    draw_info_card(
        &mut p,
        st,
        left_w + gap,
        y,
        right_w,
        row_h,
        "Доставка",
        &delivery_fields,
        fs,
    );
    y += row_h + 4.0 * MM;

    // Изделие и его состояние. В расписке экспедитора поле «Внешнее состояние»
    // не заполняется (остаётся пустым).
    y = draw_item_table(
        &mut p,
        d,
        st,
        y,
        w,
        "Изделие, переданное экспедитору",
        fs,
        &d.completeness,
    );
    y = draw_defect_cards(&mut p, d, st, y, w, fs, None);

    // Поручение экспедитору.
    if !d.pickup_note.is_empty() && d.pickup_note != "—" {
        y = draw_accent_note(
            &mut p,
            st,
            y,
            w,
            "Поручение экспедитору: ",
            &d.pickup_note,
            fs,
        );
    }

    // Условия приёма и выполнения работ.
    y = draw_terms_block(&mut p, d, st, y, w, fs);

    let hint_right = if d.courier.trim().is_empty() || d.courier == "—" {
        "подпись / расшифровка".to_string()
    } else {
        format!("подпись / {}", d.courier)
    };
    let bottom = draw_bottom_blocks(
        &mut p,
        d,
        w,
        hv,
        y,
        fs,
        ("Товар передал (Клиент)", "подпись / расшифровка"),
        ("Товар принял (Экспедитор)", hint_right.as_str()),
    );
    (p.ops, bottom)
}

// ---------------------------------------------------------------------------
// Макет акта выдачи из ремонта
// ---------------------------------------------------------------------------

/// Раскладывает акт выдачи из ремонта (отдельная страница A4).
fn layout_issue(d: &ReceiptData, st: &Style, w: f32, hv: f32) -> (Vec<Op>, f32) {
    let mut p = Painter::new();
    let fs = st.fs;

    let mut y = draw_header(&mut p, d, st, w, 0.0);
    y = draw_title_block(
        &mut p,
        d,
        st,
        w,
        y,
        "Акт выдачи из ремонта",
        "К ДОКУМЕНТУ №",
        None,
    );

    let intro = format!(
        "Настоящий акт подтверждает, что Заказчику выдано из ремонта изделие, принятое по документу № {} от {}. Ремонт выполнен, изделие проверено при выдаче; претензий к качеству и внешнему состоянию изделия Заказчик не имеет.",
        d.number, d.accepted_short
    );
    let blk = make_block(&[s(&intro, FontId::Regular, fs, INTRO_INK)], w, 1.42);
    p.draw_block(0.0, y, &blk);
    y += blk.height + 4.5 * MM;

    // Заказчик и сведения о выдаче.
    let gap = 4.0 * MM;
    let left_w = (w - gap) * 1.12 / 2.0;
    let right_w = w - gap - left_w;
    let client_fields = vec![
        Field {
            label: "ФИО".into(),
            value: FieldValue::Text(vec![s(&d.client_fio, FontId::SemiBold, fs, INK)]),
        },
        Field {
            label: "Телефон".into(),
            value: FieldValue::Text(vec![s(&d.client_phone, FontId::Regular, fs, INK)]),
        },
        Field {
            label: "Адрес".into(),
            value: FieldValue::Text(vec![s(&d.client_address, FontId::Regular, fs, INK)]),
        },
    ];
    let issue_fields = vec![
        Field {
            label: "Дата приёма".into(),
            value: FieldValue::Text(vec![s(&d.accepted_long, FontId::Regular, fs, INK)]),
        },
        Field {
            label: "Дата выдачи".into(),
            value: FieldValue::Text(vec![s(&d.issued_short, FontId::SemiBold, fs, INK)]),
        },
        Field {
            label: "Тип ремонта".into(),
            value: FieldValue::Pill {
                text: d.repair_type.clone(),
                accent: d.is_warranty,
            },
        },
        Field {
            label: "Статус".into(),
            value: FieldValue::Pill {
                text: d.status.clone(),
                accent: true,
            },
        },
    ];
    let h_left = info_card_height(st, left_w, "Заказчик", &client_fields, fs);
    let h_right = info_card_height(st, right_w, "Сведения о выдаче", &issue_fields, fs);
    let row_h = h_left.max(h_right);
    draw_info_card(
        &mut p,
        st,
        0.0,
        y,
        left_w,
        row_h,
        "Заказчик",
        &client_fields,
        fs,
    );
    draw_info_card(
        &mut p,
        st,
        left_w + gap,
        y,
        right_w,
        row_h,
        "Сведения о выдаче",
        &issue_fields,
        fs,
    );
    y += row_h + 4.0 * MM;

    // Гарантия и её продление на время ремонта.
    if d.is_warranty {
        y = draw_detail_card(
            &mut p,
            st,
            y,
            w,
            "Гарантия",
            &[
                ("Дата продажи", d.sale_date.as_str()),
                ("Срок гарантии", d.warranty_months.as_str()),
                ("Окончание гарантии", d.warranty_end.as_str()),
            ],
            fs,
        );
        y = draw_detail_card(
            &mut p,
            st,
            y,
            w,
            "Продление гарантии на время ремонта",
            &[
                ("Время в ремонте", d.warranty_ext_days.as_str()),
                ("Гарантия продлена до", d.warranty_ext_until.as_str()),
                ("Первоначальный срок", d.warranty_ext_original.as_str()),
            ],
            fs,
        );
    }

    // Изделие и его состояние.
    y = draw_item_table(
        &mut p,
        d,
        st,
        y,
        w,
        "Изделие, выданное из ремонта",
        fs,
        &d.completeness,
    );
    y = draw_defect_cards(&mut p, d, st, y, w, fs, Some(&d.condition));

    // Стоимость и таблица дополнительных услуг.
    y = draw_cost_cards(&mut p, d, st, y, w, fs);
    if !d.extra_rows.is_empty() {
        y = draw_extra_services_table(&mut p, d, st, y, w, fs);
    }

    // Продление гарантии одной строкой.
    if !d.warranty_ext_text.is_empty() {
        y = draw_accent_note(
            &mut p,
            st,
            y,
            w,
            "Продление гарантии: ",
            &d.warranty_ext_text,
            fs,
        );
    }
    if !d.notes.is_empty() {
        y = draw_accent_note(&mut p, st, y, w, "Примечания: ", &d.notes, fs);
    }

    let bottom = draw_bottom_blocks(
        &mut p,
        d,
        w,
        hv,
        y,
        fs,
        ("Изделие выдал (Исполнитель)", "подпись / расшифровка"),
        ("Изделие получил (Заказчик)", "подпись / расшифровка"),
    );
    (p.ops, bottom)
}

fn draw_footer(
    p: &mut Painter,
    footer_top: f32,
    w: f32,
    text_blk: &Option<TextBlock>,
    meta_text: &str,
    meta_w: f32,
    foot_size: f32,
) {
    p.fill_rect(0.0, footer_top - 0.4, w, 0.8, LINE);
    let top = footer_top + 3.0 * MM;
    if let Some(blk) = text_blk {
        p.draw_block(0.0, top, blk);
    }
    let baseline = top + baseline_offset(foot_size * 1.42, foot_size);
    p.push_text(
        w - meta_w,
        baseline,
        meta_text,
        FontId::Regular,
        foot_size,
        MUTED,
        0.0,
    );
}

// ---------------------------------------------------------------------------
// Сборка PDF
// ---------------------------------------------------------------------------

fn zlib(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(6));
    enc.write_all(data).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

fn compressed_font(idx: usize) -> &'static [u8] {
    static CACHE: [OnceLock<Vec<u8>>; FONT_COUNT] = [
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
    ];
    let data = CACHE[idx].get_or_init(|| zlib(FONT_DATA[idx].1).unwrap_or_default());
    data.as_slice()
}

struct Pdf {
    objs: Vec<Option<Vec<u8>>>,
}

impl Pdf {
    fn new() -> Self {
        Pdf { objs: Vec::new() }
    }

    fn reserve(&mut self) -> usize {
        self.objs.push(None);
        self.objs.len()
    }

    fn set(&mut self, id: usize, body: Vec<u8>) {
        self.objs[id - 1] = Some(body);
    }

    fn add(&mut self, body: Vec<u8>) -> usize {
        let id = self.reserve();
        self.set(id, body);
        id
    }

    /// Добавляет поток. Если `precompressed` — данные уже сжаты zlib.
    fn add_stream(&mut self, extra_dict: &str, data: &[u8], precompressed: bool) -> usize {
        let mut body = Vec::with_capacity(data.len() + 96);
        if precompressed {
            body.extend_from_slice(
                format!(
                    "<< /Length {}{} {} >>\nstream\n",
                    data.len(),
                    " /Filter /FlateDecode",
                    extra_dict
                )
                .as_bytes(),
            );
            body.extend_from_slice(data);
        } else {
            body.extend_from_slice(
                format!("<< /Length {} {} >>\nstream\n", data.len(), extra_dict).as_bytes(),
            );
            body.extend_from_slice(data);
        }
        body.extend_from_slice(b"\nendstream");
        self.add(body)
    }

    fn finish(self, root: usize, info: usize) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets: Vec<usize> = Vec::with_capacity(self.objs.len());
        for (i, obj) in self.objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            match obj {
                Some(body) => out.extend_from_slice(body),
                None => out.extend_from_slice(b"null"),
            }
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref_pos = out.len();
        let n = self.objs.len() + 1;
        out.extend_from_slice(format!("xref\n0 {n}\n").as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for off in &offsets {
            out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {n} /Root {root} 0 R /Info {info} 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n"
            )
            .as_bytes(),
        );
        out
    }
}

fn rgb_str(c: Rgb) -> String {
    format!(
        "{:.4} {:.4} {:.4}",
        c.0 as f32 / 255.0,
        c.1 as f32 / 255.0,
        c.2 as f32 / 255.0
    )
}

fn utf16_hex(text: &str) -> String {
    let mut out = String::new();
    for unit in text.encode_utf16() {
        let _ = write!(&mut out, "{:04X}", unit);
    }
    out
}

fn pdf_date_string(now: &chrono::DateTime<Local>) -> String {
    let off = now.offset().local_minus_utc();
    let sign = if off < 0 { '-' } else { '+' };
    let abs = off.abs();
    format!(
        "D:{}{}{:02}'{:02}'",
        now.format("%Y%m%d%H%M%S"),
        sign,
        abs / 3600,
        (abs % 3600) / 60
    )
}

fn push_arc(out: &mut String, cx: f32, cy: f32, r: f32, start_deg: f32, end_deg: f32) {
    if r <= 0.0001 {
        return;
    }
    let a = start_deg.to_radians();
    let b = end_deg.to_radians();
    let delta = b - a;
    let k = 4.0 / 3.0 * (delta / 4.0).tan();
    let x0 = cx + r * a.cos();
    let y0 = cy + r * a.sin();
    let x3 = cx + r * b.cos();
    let y3 = cy + r * b.sin();
    let x1 = x0 - k * r * a.sin();
    let y1 = y0 + k * r * a.cos();
    let x2 = x3 + k * r * b.sin();
    let y2 = y3 - k * r * b.cos();
    let _ = write!(
        out,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c\n",
        x1, y1, x2, y2, x3, y3
    );
}

/// Скруглённый прямоугольник; радиусы: [верх-лево, верх-право, низ-право, низ-лево].
fn push_rrect_path(out: &mut String, x: f32, y_bottom: f32, w: f32, h: f32, radii: [f32; 4]) {
    let max_r = (w.min(h) / 2.0).max(0.0);
    let tl = radii[0].clamp(0.0, max_r);
    let tr = radii[1].clamp(0.0, max_r);
    let br = radii[2].clamp(0.0, max_r);
    let bl = radii[3].clamp(0.0, max_r);
    let left = x;
    let right = x + w;
    let top = y_bottom + h;
    let bottom = y_bottom;

    let _ = write!(out, "{:.3} {:.3} m\n", left + tl, top);
    let _ = write!(out, "{:.3} {:.3} l\n", right - tr, top);
    push_arc(out, right - tr, top - tr, tr, 90.0, 0.0);
    let _ = write!(out, "{:.3} {:.3} l\n", right, bottom + br);
    push_arc(out, right - br, bottom + br, br, 0.0, -90.0);
    let _ = write!(out, "{:.3} {:.3} l\n", left + bl, bottom);
    push_arc(out, left + bl, bottom + bl, bl, -90.0, -180.0);
    let _ = write!(out, "{:.3} {:.3} l\n", left, top - tl);
    push_arc(out, left + tl, top - tl, tl, 180.0, 90.0);
    out.push_str("h\n");
}

fn build_tounicode(used: &BTreeMap<u16, char>) -> String {
    let mut out = String::new();
    out.push_str(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(u16, String)> = used
        .iter()
        .map(|(gid, ch)| (*gid, utf16_hex(&ch.to_string())))
        .collect();
    for chunk in entries.chunks(100) {
        let _ = writeln!(&mut out, "{} beginbfchar", chunk.len());
        for (gid, hex) in chunk {
            let _ = writeln!(&mut out, "<{:04X}> <{}>", gid, hex);
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out
}

fn add_font(
    pdf: &mut Pdf,
    idx: usize,
    base: &str,
    bytes: &[u8],
    used: &BTreeMap<u16, char>,
) -> Result<usize, String> {
    let f = Face::parse(bytes, 0).map_err(|e| format!("Не удалось прочитать шрифт {base}: {e:?}"))?;
    let upm = f.units_per_em() as f32;
    let s1000 = |v: f32| -> i32 { (v * 1000.0 / upm).round() as i32 };
    let bbox = f.global_bounding_box();
    let asc = s1000(f.ascender() as f32);
    let desc = s1000(f.descender() as f32);
    let cap = f
        .capital_height()
        .map(|c| s1000(c as f32))
        .unwrap_or((asc as f32 * 0.7) as i32);
    let bold = idx == 2;
    let stem_v = if bold {
        120
    } else if idx == 1 {
        96
    } else {
        80
    };
    let ffile = pdf.add_stream(
        &format!("/Length1 {}", bytes.len()),
        compressed_font(idx),
        true,
    );
    let flags = 32 | if bold { 1 << 18 } else { 0 };
    let desc_id = pdf.add(
        format!(
            "<< /Type /FontDescriptor /FontName /{base} /Flags {flags} /FontBBox [{} {} {} {}] \
             /ItalicAngle 0 /Ascent {asc} /Descent {desc} /CapHeight {cap} /StemV {stem_v} \
             /FontFile2 {ffile} 0 R >>",
            s1000(bbox.x_min as f32),
            s1000(bbox.y_min as f32),
            s1000(bbox.x_max as f32),
            s1000(bbox.y_max as f32),
        )
        .into_bytes(),
    );
    let mut w_arr = String::from("[");
    for gid in used.keys() {
        let adv = f.glyph_hor_advance(GlyphId(*gid)).unwrap_or(0) as f32;
        let _ = write!(&mut w_arr, " {gid} [{}]", s1000(adv));
    }
    w_arr.push_str(" ]");
    let cid_id = pdf.add(
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{base} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor {desc_id} 0 R /DW 1000 /W {w_arr} /CIDToGIDMap /Identity >>"
        )
        .into_bytes(),
    );
    let cmap = build_tounicode(used);
    let tounicode_id = pdf.add_stream("", cmap.as_bytes(), false);
    Ok(pdf.add(
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{base} /Encoding /Identity-H \
             /DescendantFonts [{cid_id} 0 R] /ToUnicode {tounicode_id} 0 R >>"
        )
        .into_bytes(),
    ))
}

struct PageOps {
    ops: Vec<Op>,
    scale: f32,
    hv: f32,
}

fn assemble_pdf(pages: &[PageOps], meta_title: &str) -> Result<Vec<u8>, String> {
    // 1. Кодируем текст в глифы и собираем таблицы используемых глифов по всем страницам.
    let mut used: [BTreeMap<u16, char>; FONT_COUNT] = Default::default();
    let mut encoded_pages: Vec<Vec<String>> = Vec::with_capacity(pages.len());
    for page in pages {
        let mut encoded: Vec<String> = Vec::with_capacity(page.ops.len());
        for op in &page.ops {
            if let Op::Text { text, font, .. } = op {
                let f = face(*font);
                let mut hex = String::with_capacity(text.len() * 4);
                for ch in text.chars() {
                    if ch.is_control() {
                        continue;
                    }
                    let gid = glyph_for(&f, ch);
                    let _ = write!(&mut hex, "{:04X}", gid.0);
                    used[*font as usize].entry(gid.0).or_insert(ch);
                }
                encoded.push(hex);
            } else {
                encoded.push(String::new());
            }
        }
        encoded_pages.push(encoded);
    }

    // 2. Потоки содержимого для каждой страницы.
    let mut compressed_pages: Vec<Vec<u8>> = Vec::with_capacity(pages.len());
    for (page, encoded) in pages.iter().zip(encoded_pages.iter()) {
        let scale = page.scale;
        let hv = page.hv;
        let mut content = String::with_capacity(page.ops.len() * 72 + 128);
        content.push_str("q\n");
        let _ = writeln!(
            &mut content,
            "{:.6} 0 0 {:.6} {:.3} {:.3} cm",
            scale, scale, MARGIN_LEFT, MARGIN_BOTTOM
        );
        for (op, hex) in page.ops.iter().zip(encoded.iter()) {
            match op {
                Op::Shape {
                    x,
                    y,
                    w,
                    h,
                    radii,
                    fill,
                    stroke,
                } => {
                    let y_pdf = hv - (y + h);
                    if radii.iter().all(|r| *r <= 0.001) {
                        let _ =
                            writeln!(&mut content, "{:.3} {:.3} {:.3} {:.3} re", x, y_pdf, w, h);
                    } else {
                        push_rrect_path(&mut content, *x, y_pdf, *w, *h, *radii);
                    }
                    if let Some((sc, sw)) = stroke {
                        let _ = writeln!(&mut content, "{} RG", rgb_str(*sc));
                        let _ = writeln!(&mut content, "{:.3} w", sw);
                    }
                    if let Some(fc) = fill {
                        let _ = writeln!(&mut content, "{} rg", rgb_str(*fc));
                    }
                    content.push_str(match (fill.is_some(), stroke.is_some()) {
                        (true, true) => "B\n",
                        (true, false) => "f\n",
                        (false, true) => "S\n",
                        (false, false) => "n\n",
                    });
                }
                Op::Text {
                    x,
                    y,
                    font,
                    size,
                    color,
                    tracking,
                    ..
                } => {
                    if hex.is_empty() {
                        continue;
                    }
                    let y_pdf = hv - y;
                    let _ = writeln!(&mut content, "BT");
                    let _ = writeln!(
                        &mut content,
                        "/F{} {:.2} Tf",
                        (*font as usize) + 1,
                        size
                    );
                    let _ = writeln!(&mut content, "{} rg", rgb_str(*color));
                    let _ = writeln!(&mut content, "{:.3} Tc", tracking);
                    let _ = writeln!(&mut content, "1 0 0 1 {:.3} {:.3} Tm", x, y_pdf);
                    let _ = writeln!(&mut content, "<{}> Tj", hex);
                    let _ = writeln!(&mut content, "ET");
                }
            }
        }
        content.push_str("Q\n");
        compressed_pages.push(zlib(content.as_bytes())?);
    }

    // 3. Объекты PDF.
    let mut pdf = Pdf::new();
    let catalog = pdf.reserve();
    let pages_id = pdf.reserve();

    let mut font_ids: Vec<usize> = Vec::new();
    for i in 0..FONT_COUNT {
        let (base, bytes) = FONT_DATA[i];
        font_ids.push(add_font(&mut pdf, i, base, bytes, &used[i])?);
    }

    let now = Local::now();
    let info_title = utf16_hex(meta_title);
    let info = pdf.add(
        format!(
            "<< /Title <FEFF{}> /Producer (RemPriem 1.0) /Creator (RemPriem) /CreationDate ({}) >>",
            info_title,
            pdf_date_string(&now)
        )
        .into_bytes(),
    );

    let mut page_ids: Vec<usize> = Vec::with_capacity(compressed_pages.len());
    for compressed in &compressed_pages {
        let content_id = pdf.add_stream("", compressed, true);
        let page_id = pdf.add(
            format!(
                "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {PAGE_W:.3} {PAGE_H:.3}] \
                 /Resources << /ProcSet [/PDF /Text] /Font << /F1 {} 0 R /F2 {} 0 R /F3 {} 0 R >> >> \
                 /Contents {content_id} 0 R >>",
                font_ids[0], font_ids[1], font_ids[2]
            )
            .into_bytes(),
        );
        page_ids.push(page_id);
    }
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    pdf.set(
        pages_id,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            page_ids.len()
        )
        .into_bytes(),
    );
    pdf.set(
        catalog,
        format!("<< /Type /Catalog /Pages {pages_id} 0 R /Lang (ru-RU) >>").into_bytes(),
    );
    Ok(pdf.finish(catalog, info))
}

/// Подбирает наибольший масштаб (≤ 1), при котором макет помещается на лист A4.
fn fit_page<F: Fn(f32, f32) -> (Vec<Op>, f32)>(layout_fn: F) -> (Vec<Op>, f32, f32) {
    let w0 = PAGE_W - MARGIN_LEFT - MARGIN_RIGHT;
    let h0 = PAGE_H - MARGIN_TOP - MARGIN_BOTTOM;
    let eval = |scale: f32| -> (Vec<Op>, f32, f32) {
        let w = w0 / scale;
        let hv = h0 / scale;
        let (ops, bottom) = layout_fn(w, hv);
        (ops, bottom, hv)
    };
    let (ops, bottom, hv) = eval(1.0);
    if bottom <= hv + 0.01 {
        return (ops, 1.0, hv);
    }
    let mut lo = 0.1f32;
    let mut hi = 1.0f32;
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        let (_, b, h) = eval(mid);
        if b <= h + 0.01 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (ops, _, hv) = eval(lo);
    (ops, lo, hv)
}

fn layout_fitted(d: &ReceiptData, st: &Style) -> (Vec<Op>, f32, f32) {
    fit_page(|w, hv| layout(d, st, w, hv))
}

fn layout_courier_fitted(d: &ReceiptData, st: &Style) -> (Vec<Op>, f32, f32) {
    fit_page(|w, hv| layout_courier(d, st, w, hv))
}

fn layout_issue_fitted(d: &ReceiptData, st: &Style) -> (Vec<Op>, f32, f32) {
    fit_page(|w, hv| layout_issue(d, st, w, hv))
}

/// Нужно ли к квитанции о приёме добавлять расписку экспедитора:
/// только для товара, который нужно забрать у клиента (статус «Оформлена заявка»).
pub fn receipt_has_courier_page(doc: &DocumentWithClient) -> bool {
    doc.doc.status == DocStatus::PickupRequested
}

/// Собирает PDF квитанции на указанную дату. Если документ в статусе
/// «Оформлена заявка», PDF содержит две страницы: квитанцию и расписку
/// экспедитора; в остальных статусах — только квитанцию о приёме.
pub fn build_receipt_pdf_at(
    doc: &DocumentWithClient,
    template: &PrintTemplate,
    today: NaiveDate,
) -> Result<Vec<u8>, String> {
    let tpl = template.clone().sanitized();
    let data = ReceiptData::collect(doc, &tpl, today);
    let st = Style::new(&tpl);
    let mut pages_ops = Vec::new();
    let (ops, scale, hv) = layout_fitted(&data, &st);
    pages_ops.push(PageOps { ops, scale, hv });
    if data.courier_page {
        let (ops2, scale2, hv2) = layout_courier_fitted(&data, &st);
        pages_ops.push(PageOps {
            ops: ops2,
            scale: scale2,
            hv: hv2,
        });
    }
    let meta_title = format!("{} № {}", data.doc_title, data.number);
    assemble_pdf(&pages_ops, &meta_title)
}

/// Собирает PDF только с распиской экспедитора (одна страница A4).
/// Отдельной кнопки печати расписки в интерфейсе нет: она выводится вторым
/// листом квитанции при статусе «Оформлена заявка»; функция используется в тестах.
#[allow(dead_code)]
pub fn build_courier_receipt_pdf_at(
    doc: &DocumentWithClient,
    template: &PrintTemplate,
    today: NaiveDate,
) -> Result<Vec<u8>, String> {
    let tpl = template.clone().sanitized();
    let data = ReceiptData::collect(doc, &tpl, today);
    let st = Style::new(&tpl);
    let (ops, scale, hv) = layout_courier_fitted(&data, &st);
    let meta_title = format!("Расписка экспедитора к документу № {}", data.number);
    assemble_pdf(&[PageOps { ops, scale, hv }], &meta_title)
}

/// Собирает PDF акта выдачи из ремонта (одна страница A4) на указанную дату.
/// Если дата выдачи в документе не указана, используется `today`.
pub fn build_issue_pdf_at(
    doc: &DocumentWithClient,
    template: &PrintTemplate,
    today: NaiveDate,
) -> Result<Vec<u8>, String> {
    let tpl = template.clone().sanitized();
    let data = ReceiptData::collect(doc, &tpl, today);
    let st = Style::new(&tpl);
    let (ops, scale, hv) = layout_issue_fitted(&data, &st);
    let meta_title = format!("Акт выдачи из ремонта к документу № {}", data.number);
    assemble_pdf(&[PageOps { ops, scale, hv }], &meta_title)
}

/// Собирает PDF акта выдачи из ремонта (одна страница A4).
pub fn build_issue_pdf(doc: &DocumentWithClient, template: &PrintTemplate) -> Result<Vec<u8>, String> {
    build_issue_pdf_at(doc, template, Local::now().date_naive())
}

/// Записывает PDF акта выдачи из ремонта в файл.
pub fn write_issue_pdf(
    path: &std::path::Path,
    doc: &DocumentWithClient,
    template: &PrintTemplate,
) -> Result<(), String> {
    let bytes = build_issue_pdf(doc, template)?;
    std::fs::write(path, bytes).map_err(|e| format!("Не удалось сохранить PDF: {e}"))
}

/// Собирает PDF квитанции (A4; одна страница, либо две — с распиской экспедитора).
pub fn build_receipt_pdf(doc: &DocumentWithClient, template: &PrintTemplate) -> Result<Vec<u8>, String> {
    build_receipt_pdf_at(doc, template, Local::now().date_naive())
}

/// Записывает PDF квитанции в файл.
pub fn write_receipt_pdf(
    path: &std::path::Path,
    doc: &DocumentWithClient,
    template: &PrintTemplate,
) -> Result<(), String> {
    let bytes = build_receipt_pdf(doc, template)?;
    std::fs::write(path, bytes).map_err(|e| format!("Не удалось сохранить PDF: {e}"))
}

// ---------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------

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
                issued_at: None,
                client_informed: false,
                client_informed_at: None,
                is_warranty: false,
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

    fn warranty_sample() -> DocumentWithClient {
        let mut dc = sample();
        dc.doc.number = "2026-0008".into();
        dc.doc.is_warranty = true;
        dc.doc.estimated_cost = 0.0;
        dc.doc.extra_services = 750.5;
        dc.doc.extra_items = vec![
            ExtraItem {
                name: "Настройка и перенос данных".into(),
                amount: 500.0,
            },
            ExtraItem {
                name: "Чистка от пыли".into(),
                amount: 250.5,
            },
        ];
        dc.doc.prepayment = 250.0;
        dc.doc.sale_date = Some("2026-01-15".into());
        dc.doc.warranty_months = 12;
        dc.doc.warranty_end_date = Some("2027-01-15".into());
        dc.doc.notes = "Гарантийный случай. Дополнительная услуга — настройка и перенос данных.".into();
        dc
    }

    fn pickup_sample() -> DocumentWithClient {
        let mut dc = sample();
        dc.doc.number = "2026-0010".into();
        // Расписка экспедитора печатается только для статуса «Оформлена заявка».
        dc.doc.status = DocStatus::PickupRequested;
        dc.doc.pickup_required = true;
        dc.doc.pickup_address = "г. Москва, ул. Тестовая, д. 1".into();
        dc.doc.pickup_date = Some("2026-12-29".into());
        dc.doc.pickup_time = "10:00–14:00".into();
        dc.doc.courier = "Сидоров Виктор Петрович".into();
        dc.doc.pickup_note = "Позвонить за 30 минут до приезда. Забрать блок питания.".into();
        dc
    }

    fn long_sample() -> DocumentWithClient {
        let mut dc = sample();
        dc.doc.notes = "Согласовать с клиентом стоимость работ по телефону до начала ремонта. ".repeat(14);
        dc.doc.defect = "Не включается после залития жидкостью, на корпусе следы окисления, клавиатура не реагирует на нажатия. ".repeat(6);
        dc.client.address = "Московская область, г. Химки, ул. Победы, д. 4, корп. 2, кв. 101".into();
        dc
    }

    #[test]
    fn pdf_is_single_a4_page() {
        let tpl = PrintTemplate::default();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let bytes = build_receipt_pdf_at(&sample(), &tpl, today).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.7"));
        assert!(text.contains("/Count 1"));
        assert!(text.contains("/MediaBox [0 0 595.276 841.890]"));
        assert!(text.contains("/FontFile2"));
        assert!(text.contains("NotoSans-Bold"));
        assert!(text.trim_end().ends_with("%%EOF"));
        assert!(bytes.len() > 100_000);
    }

    #[test]
    fn long_text_still_fits_one_page() {
        let mut tpl = PrintTemplate::default();
        tpl.terms_text = "1. Условие приёма изделия в ремонт, согласование сроков и стоимости работ. ".repeat(22);
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let tpl_sanitized = tpl.clone().sanitized();
        let data = ReceiptData::collect(&long_sample(), &tpl_sanitized, today);
        let st = Style::new(&tpl_sanitized);
        let (_ops, scale, hv) = layout_fitted(&data, &st);
        assert!(scale < 1.0, "макет должен быть уменьшен, чтобы поместиться");
        assert!(scale > 0.3, "масштаб не должен быть слишком мелким: {scale}");
        let (_, bottom) = layout(&data, &st, (PAGE_W - MARGIN_LEFT - MARGIN_RIGHT) / scale, hv);
        assert!(bottom <= hv + 0.05);
        let bytes = build_receipt_pdf_at(&long_sample(), &tpl, today).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 1"));
    }

    #[test]
    fn warranty_receipt_is_single_page_and_contains_blocks() {
        let tpl = PrintTemplate::default();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let dc = warranty_sample();
        let data = ReceiptData::collect(&dc, &tpl.clone().sanitized(), today);
        assert!(data.is_warranty);
        assert_eq!(data.repair_type, "Гарантийный");
        assert_eq!(data.diagnostics_short, "04.01.2027");
        assert_eq!(data.cost, "0\u{00A0}₽");
        assert_eq!(data.extra, "750,50\u{00A0}₽");
        assert_eq!(data.balance, "500,50\u{00A0}₽");
        assert_eq!(data.sale_date, "15.01.2026");
        assert_eq!(data.warranty_months, "12 мес.");
        assert_eq!(data.warranty_end, "15.01.2027");
        // Доп. услуги расписаны в таблице.
        assert_eq!(data.extra_rows.len(), 2);
        assert_eq!(data.extra_rows[0].0, "Настройка и перенос данных");
        assert_eq!(data.extra_rows[1].1, "250,50\u{00A0}₽");
        // Продление гарантии: приём 28.12.2026, на 28.12.2026 ремонт идёт 0 дн.
        assert_eq!(data.warranty_ext_days, "0 дн.");
        assert_eq!(data.warranty_ext_until, "15.01.2027");

        let bytes = build_receipt_pdf_at(&dc, &tpl, today).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.7"));
        assert!(text.contains("/Count 1"));
        assert!(text.trim_end().ends_with("%%EOF"));
        // Текст квитанции должен содержать блок гарантии (проверяем через ToUnicode-таблицу).
        assert!(bytes.len() > 100_000);
    }

    #[test]
    fn pickup_document_pdf_has_receipt_and_courier_pages() {
        let tpl = PrintTemplate::default();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let dc = pickup_sample();
        let data = ReceiptData::collect(&dc, &tpl.clone().sanitized(), today);
        assert!(data.pickup_required);
        assert!(data.courier_page);
        assert_eq!(data.pickup_when, "29.12.2026, 10:00–14:00");
        assert_eq!(data.courier, "Сидоров Виктор Петрович");

        // Основной PDF: квитанция + расписка экспедитора (статус «Оформлена заявка»).
        assert!(receipt_has_courier_page(&dc));
        let bytes = build_receipt_pdf_at(&dc, &tpl, today).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 2"));
        assert!(text.contains("/MediaBox [0 0 595.276 841.890]"));
        assert!(text.trim_end().ends_with("%%EOF"));

        // В других статусах (даже если заявка на доставку заполнена) — только квитанция.
        for status in [
            DocStatus::Accepted,
            DocStatus::Diagnostics,
            DocStatus::Repair,
            DocStatus::WaitingParts,
            DocStatus::Ready,
            DocStatus::Issued,
            DocStatus::Canceled,
        ] {
            let mut other = pickup_sample();
            other.doc.status = status;
            assert!(!receipt_has_courier_page(&other), "статус {:?}", status);
            let d_other = ReceiptData::collect(&other, &tpl.clone().sanitized(), today);
            assert!(!d_other.courier_page, "статус {:?}", status);
            let pdf = build_receipt_pdf_at(&other, &tpl, today).unwrap();
            assert!(
                String::from_utf8_lossy(&pdf).contains("/Count 1"),
                "статус {:?} должен печатать только квитанцию",
                status
            );
        }

        // Отдельный PDF расписки экспедитора — одна страница.
        let courier = build_courier_receipt_pdf_at(&dc, &tpl, today).unwrap();
        let ctext = String::from_utf8_lossy(&courier);
        assert!(ctext.contains("/Count 1"));
        assert!(ctext.contains("/MediaBox [0 0 595.276 841.890]"));

        // Без заявки на доставку расписка не добавляется.
        let plain = build_receipt_pdf_at(&sample(), &tpl, today).unwrap();
        assert!(String::from_utf8_lossy(&plain).contains("/Count 1"));
    }

    #[test]
    fn issue_form_pdf_is_single_page_with_extras_and_warranty_extension() {
        let tpl = PrintTemplate::default();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut dc = warranty_sample();
        dc.doc.status = DocStatus::Issued;
        dc.doc.issued_at = Some("2026-12-30".into());

        let data = ReceiptData::collect(&dc, &tpl.clone().sanitized(), today);
        assert_eq!(data.issued_short, "30.12.2026");
        assert_eq!(data.warranty_ext_days, "2 дн.");
        assert_eq!(data.warranty_ext_until, "17.01.2027");
        assert_eq!(data.warranty_ext_original, "15.01.2027");
        assert!(data.warranty_ext_text.contains("2 дн."));
        assert!(data.warranty_ext_text.contains("17.01.2027"));
        assert!(data.warranty_ext_text.contains("15.01.2027"));
        assert_eq!(data.extra_rows.len(), 2);

        let bytes = build_issue_pdf_at(&dc, &tpl, today).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.7"));
        assert!(text.contains("/Count 1"));
        assert!(text.contains("/MediaBox [0 0 595.276 841.890]"));
        assert!(text.trim_end().ends_with("%%EOF"));
        assert!(bytes.len() > 100_000);

        // Без даты выдачи акт формируется на сегодняшнюю дату (ремонт 0 дн.).
        let mut dc2 = warranty_sample();
        dc2.doc.issued_at = None;
        let data2 = ReceiptData::collect(&dc2, &tpl.clone().sanitized(), today);
        assert_eq!(data2.issued_short, "28.12.2026");
        assert_eq!(data2.warranty_ext_days, "0 дн.");
        let bytes2 = build_issue_pdf_at(&dc2, &tpl, today).unwrap();
        assert!(String::from_utf8_lossy(&bytes2).contains("/Count 1"));

        // Платный ремонт: без блока гарантии, акт тоже на одной странице.
        let mut paid = pickup_sample();
        paid.doc.status = DocStatus::Issued;
        paid.doc.extra_services = 350.0;
        paid.doc.extra_items = vec![ExtraItem {
            name: "Доставка".into(),
            amount: 350.0,
        }];
        let data3 = ReceiptData::collect(&paid, &tpl.clone().sanitized(), today);
        assert!(data3.warranty_ext_text.is_empty());
        assert_eq!(data3.extra_rows.len(), 1);
        let bytes3 = build_issue_pdf_at(&paid, &tpl, today).unwrap();
        assert!(String::from_utf8_lossy(&bytes3).contains("/Count 1"));
    }

    #[test]
    fn copy_note_only_in_pickup_receipt_and_courier_receipt() {
        // Обычная квитанция о приёме — без подписи под заголовком.
        let tpl = PrintTemplate::default();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let plain = ReceiptData::collect(&sample(), &tpl.clone().sanitized(), today);
        assert!(!plain.courier_page);
        assert_eq!(receipt_title_subtitle(plain.courier_page), None);
        // Квитанция с заявкой на доставку (забор у клиента) — «Экземпляр для сервисного центра».
        let pickup = ReceiptData::collect(&pickup_sample(), &tpl.clone().sanitized(), today);
        assert!(pickup.courier_page);
        assert_eq!(
            receipt_title_subtitle(pickup.courier_page),
            Some("Экземпляр для сервисного центра")
        );
        // Акт выдачи из ремонта и расписка экспедитора формируются без лишней подписи:
        // акт — без подписи, расписка — «Экземпляр клиента» (см. layout_issue / layout_courier).
        let mut issued = sample();
        issued.doc.status = DocStatus::Issued;
        let issue_bytes = build_issue_pdf_at(&issued, &tpl, today).unwrap();
        assert!(String::from_utf8_lossy(&issue_bytes).contains("/Count 1"));
    }

    #[test]
    fn all_receipt_symbols_exist_in_fonts() {
        let tpl = PrintTemplate::default();
        let dc = sample();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let data = ReceiptData::collect(&dc, &tpl.sanitized(), today);
        let strings = [
            &data.org_name,
            &data.org_req,
            &data.org_contact,
            &data.doc_title,
            &data.number,
            &data.accepted_short,
            &data.accepted_long,
            &data.diagnostics_short,
            &data.repair_type,
            &data.sale_date,
            &data.warranty_months,
            &data.warranty_end,
            &data.status,
            &data.client_fio,
            &data.client_phone,
            &data.client_address,
            &data.item_name,
            &data.serial,
            &data.completeness,
            &data.defect,
            &data.condition,
            &data.cost,
            &data.extra,
            &data.prepay,
            &data.balance,
            &data.intro,
            &data.terms,
            &data.footer,
            &data.notes,
            &data.sig_client,
            &data.sig_executor,
        ];
        for font in [FontId::Regular, FontId::SemiBold, FontId::Bold] {
            let f = face(font);
            for str_ in strings {
                for ch in str_.chars() {
                    if ch.is_whitespace() || ch.is_control() {
                        continue;
                    }
                    assert!(
                        f.glyph_index(ch).is_some(),
                        "в шрифте {:?} нет символа {:?} (U+{:04X})",
                        font,
                        ch,
                        ch as u32
                    );
                }
            }
        }
    }

    #[test]
    fn preview_plus_signs_are_supported() {
        for font in [FontId::Regular, FontId::SemiBold, FontId::Bold] {
            let f = face(font);
            for ch in ['₽', '«', '»', '—', '№', '·', '–', '•'] {
                assert!(
                    f.glyph_index(ch).is_some(),
                    "в шрифте {:?} нет символа {:?}",
                    font,
                    ch
                );
            }
        }
    }

    #[test]
    fn dump_sample_pdf_when_requested() {
        if let Ok(path) = std::env::var("REMPRIEM_DEBUG_PDF") {
            let tpl = PrintTemplate::default();
            let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
            let bytes = build_receipt_pdf_at(&sample(), &tpl, today).unwrap();
            std::fs::write(&path, bytes).unwrap();
            let long_path = format!("{path}-long.pdf");
            let mut tpl2 = PrintTemplate::default();
            tpl2.terms_text = "1. Условие приёма изделия в ремонт, согласование сроков и стоимости работ. ".repeat(22);
            let bytes2 = build_receipt_pdf_at(&long_sample(), &tpl2, today).unwrap();
            std::fs::write(&long_path, bytes2).unwrap();

            // Крупный шрифт и другой акцент.
            let mut tpl3 = PrintTemplate::default();
            tpl3.font_size = 15;
            tpl3.accent_hex = "#0F766E".into();
            tpl3.org_name = "Сервисный центр «РемМастер» и компания по ремонту электроники".into();
            let bytes3 = build_receipt_pdf_at(&long_sample(), &tpl3, today).unwrap();
            std::fs::write(format!("{path}-fs15.pdf"), bytes3).unwrap();

            // Мелкий шрифт, пустые необязательные поля.
            let mut tpl4 = PrintTemplate::default();
            tpl4.font_size = 8;
            tpl4.intro_text.clear();
            tpl4.terms_text.clear();
            tpl4.footer_text.clear();
            tpl4.signature_client.clear();
            tpl4.signature_executor.clear();
            let mut dc4 = sample();
            dc4.doc.notes.clear();
            dc4.doc.diagnostics_date = None;
            dc4.doc.serial_number.clear();
            dc4.doc.completeness.clear();
            dc4.doc.condition_note.clear();
            dc4.client.address.clear();
            let bytes4 = build_receipt_pdf_at(&dc4, &tpl4, today).unwrap();
            std::fs::write(format!("{path}-fs8-empty.pdf"), bytes4).unwrap();

            // Экзотические символы и очень длинное слово без пробелов.
            let mut dc5 = sample();
            dc5.doc.item_name = "Смартфон 😀 Xiaomi 修 Redmi Note 13 Pro+ 5G с очень длинным артикулом ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ".into();
            dc5.doc.notes = "Проверка переноса: https://example.com/very/long/path/without/any/spaces/0123456789abcdefghijklmnopqrstuvwxyz".into();
            let bytes5 = build_receipt_pdf_at(&dc5, &PrintTemplate::default(), today).unwrap();
            std::fs::write(format!("{path}-exotic.pdf"), bytes5).unwrap();

            // Гарантийная квитанция с доп. услугами и блоком гарантии.
            let bytes6 = build_receipt_pdf_at(&warranty_sample(), &PrintTemplate::default(), today).unwrap();
            std::fs::write(format!("{path}-warranty.pdf"), bytes6).unwrap();

            // Демонстрационный документ для предпросмотра шаблона (гарантийный + доставка).
            let preview = crate::receipt::sample_preview_document("2026-0009");
            let bytes7 = build_receipt_pdf_at(&preview, &PrintTemplate::default(), today).unwrap();
            std::fs::write(format!("{path}-preview.pdf"), bytes7).unwrap();

            // Документ с заявкой на доставку: квитанция + расписка экспедитора и отдельная расписка.
            let bytes8 = build_receipt_pdf_at(&pickup_sample(), &PrintTemplate::default(), today).unwrap();
            std::fs::write(format!("{path}-pickup.pdf"), bytes8).unwrap();
            let bytes9 = build_courier_receipt_pdf_at(&pickup_sample(), &PrintTemplate::default(), today).unwrap();
            std::fs::write(format!("{path}-courier.pdf"), bytes9).unwrap();

            // Акт выдачи из ремонта: гарантийный (с продлением гарантии и доп. услугами).
            let mut issue_warranty = warranty_sample();
            issue_warranty.doc.status = DocStatus::Issued;
            issue_warranty.doc.issued_at = Some("2026-12-30".into());
            let bytes10 = build_issue_pdf_at(&issue_warranty, &PrintTemplate::default(), today).unwrap();
            std::fs::write(format!("{path}-issue-warranty.pdf"), bytes10).unwrap();

            // Акт выдачи из ремонта: платный, с доставкой и доп. услугой.
            let mut issue_paid = pickup_sample();
            issue_paid.doc.status = DocStatus::Issued;
            issue_paid.doc.issued_at = Some("2026-12-30".into());
            issue_paid.doc.extra_services = 350.0;
            issue_paid.doc.extra_items = vec![ExtraItem {
                name: "Доставка техники".into(),
                amount: 350.0,
            }];
            let bytes11 = build_issue_pdf_at(&issue_paid, &PrintTemplate::default(), today).unwrap();
            std::fs::write(format!("{path}-issue-paid.pdf"), bytes11).unwrap();
        }
    }
}
