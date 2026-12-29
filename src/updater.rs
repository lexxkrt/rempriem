//! Автоматическое обновление программы из GitHub Releases.
//!
//! При запуске (и по кнопке «Проверить обновления» в настройках) программа
//! запрашивает последний опубликованный релиз репозитория `GITHUB_REPO`,
//! сравнивает его версию с текущей и, если доступна новая, предлагает скачать
//! установщик `RemPriem-Setup-<версия>.exe` и запустить его.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use eframe::egui::Context;

use crate::app::app_data_dir;
use crate::models::format_date_short;

/// Репозиторий GitHub, из релизов которого обновляется программа.
pub const GITHUB_REPO: &str = "lexxkrt/rempriem";
/// Текущая версия программы (из Cargo.toml).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const USER_AGENT: &str = "RemPriem-Updater";

/// Информация о релизе GitHub.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseInfo {
    /// Версия без префикса «v» (например, «1.0.1»).
    pub version: String,
    /// Тег релиза (например, «v1.0.1»).
    pub tag: String,
    pub name: String,
    /// Описание изменений (текст релиза).
    pub notes: String,
    pub html_url: String,
    /// Дата публикации в ISO (как пришла с GitHub).
    pub published_at: String,
    /// Имя файла установщика в ассетах релиза.
    pub asset_name: Option<String>,
    /// Ссылка на скачивание установщика.
    pub asset_url: Option<String>,
    /// Размер установщика в байтах (для проверки загрузки).
    pub asset_size: Option<u64>,
}

/// Сообщения фоновых задач обновления.
#[derive(Debug)]
pub enum UpdateMsg {
    Checked(Result<ReleaseInfo, String>),
    DownloadProgress { downloaded: u64, total: u64 },
    Downloaded(Result<PathBuf, String>),
}

/// Состояние обновления в интерфейсе.
#[derive(Clone, Debug, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Downloading {
        version: String,
        downloaded: u64,
        total: u64,
    },
    Downloaded {
        version: String,
        path: PathBuf,
    },
    Error(String),
}

pub fn releases_page_url() -> String {
    format!("https://github.com/{GITHUB_REPO}/releases")
}

pub fn latest_api_url() -> String {
    format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest")
}

/// Публичная Atom-лента релизов GitHub (не имеет ограничений API по числу запросов).
pub fn releases_atom_url() -> String {
    format!("https://github.com/{GITHUB_REPO}/releases.atom")
}

/// Разбирает версию вида «1.2.3» (допускается префикс v и суффикс -beta).
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let s = text.trim();
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    let core = s.split(['-', '+']).next().unwrap_or(s);
    let mut parts = core.split('.');
    let major: u32 = parts.next()?.trim().parse().ok()?;
    let minor: u32 = parts
        .next()
        .map(|p| p.trim().parse().ok())
        .unwrap_or(Some(0))?;
    let patch: u32 = parts
        .next()
        .map(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().ok()
        })
        .unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

/// Версия `latest` новее, чем `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Разбирает JSON ответа GitHub API `/releases/latest`.
pub fn parse_release_json(json: &str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Некорректный ответ сервера обновлений: {e}"))?;
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if tag.is_empty() {
        return Err("В ответе сервера обновлений не указана версия релиза.".to_string());
    }
    let version = tag
        .strip_prefix(['v', 'V'])
        .unwrap_or(&tag)
        .to_string();
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let notes = v
        .get("body")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let html_url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let published_at = v
        .get("published_at")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();

    // Ищем в ассетах релиза установщик RemPriem-Setup-*.exe.
    let mut asset_name = None;
    let mut asset_url = None;
    let mut asset_size = None;
    if let Some(assets) = v.get("assets").and_then(|a| a.as_array()) {
        for a in assets {
            let n = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
            let low = n.to_lowercase();
            if low.starts_with("rempriem-setup-") && low.ends_with(".exe") {
                asset_name = Some(n.to_string());
                asset_url = a
                    .get("browser_download_url")
                    .and_then(|x| x.as_str())
                    .map(str::to_string);
                asset_size = a.get("size").and_then(|x| x.as_u64());
                break;
            }
        }
    }

    Ok(ReleaseInfo {
        version,
        tag,
        name,
        notes,
        html_url,
        published_at,
        asset_name,
        asset_url,
        asset_size,
    })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(20))
        .timeout_write(Duration::from_secs(20))
        .build()
}

enum FetchErr {
    NotFound,
    Other(String),
}

fn http_get(url: &str, accept: &str) -> Result<String, FetchErr> {
    match agent()
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", accept)
        .call()
    {
        Ok(resp) => resp
            .into_string()
            .map_err(|e| FetchErr::Other(format!("Не удалось прочитать ответ сервера: {e}"))),
        Err(ureq::Error::Status(404, _)) => Err(FetchErr::NotFound),
        Err(ureq::Error::Status(code, _)) => {
            Err(FetchErr::Other(format!("сервер обновлений вернул ошибку {code}")))
        }
        Err(other) => Err(FetchErr::Other(format!("нет связи с GitHub: {other}"))),
    }
}

/// Запрашивает последний релиз с GitHub (синхронно, для фонового потока).
///
/// Основной канал — GitHub API `/releases/latest`. Если API недоступен или
/// исчерпан лимит запросов для IP (ошибка 403), используется публичная
/// Atom-лента релизов `releases.atom`, у которой таких ограничений нет.
pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    match http_get(&latest_api_url(), "application/vnd.github+json") {
        Ok(body) => parse_release_json(&body),
        Err(FetchErr::NotFound) => Err("На GitHub ещё нет опубликованных релизов.".to_string()),
        Err(FetchErr::Other(api_err)) => {
            match http_get(&releases_atom_url(), "application/atom+xml, application/xml;q=0.9, */*;q=0.8")
            {
                Ok(atom) => parse_atom_release(&atom),
                Err(FetchErr::NotFound) => {
                    Err("На GitHub ещё нет опубликованных релизов.".to_string())
                }
                Err(FetchErr::Other(atom_err)) => {
                    Err(format!("{api_err}; резервный канал: {atom_err}"))
                }
            }
        }
    }
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Превращает HTML-описание релиза (в XML-экранированном виде) в обычный текст.
fn html_to_text(escaped_html: &str) -> String {
    let mut s = xml_unescape(escaped_html).replace("\r\n", "\n");
    for tag in [
        "</p>", "</li>", "</h1>", "</h2>", "</h3>", "</h4>", "</div>", "</tr>", "<br>", "<br/>",
        "<br />",
    ] {
        s = s.replace(tag, "\n");
    }
    let decoded = xml_unescape(&strip_tags(&s));
    let mut lines: Vec<String> = Vec::new();
    for line in decoded.lines() {
        let cleaned = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !cleaned.is_empty() {
            lines.push(cleaned);
        }
    }
    lines.join("\n")
}

/// Разбирает первый (самый свежий) релиз из Atom-ленты GitHub `releases.atom`.
pub fn parse_atom_release(xml: &str) -> Result<ReleaseInfo, String> {
    let start = xml
        .find("<entry>")
        .ok_or_else(|| "На GitHub ещё нет опубликованных релизов.".to_string())?;
    let rest = &xml[start + "<entry>".len()..];
    let end = rest.find("</entry>").unwrap_or(rest.len());
    let entry = &rest[..end];

    let tag_of = |name: &str| -> Option<String> {
        let open = format!("<{name}");
        let s = entry.find(&open)?;
        let gt = entry[s..].find('>')? + s;
        let close = format!("</{name}>");
        let e = entry[gt..].find(&close)? + gt;
        Some(entry[gt + 1..e].to_string())
    };

    let id = tag_of("id").ok_or_else(|| "В ленте релизов GitHub не найден номер версии.".to_string())?;
    let tag = id.rsplit('/').next().unwrap_or("").trim().to_string();
    let first_ok = tag
        .chars()
        .next()
        .map(|c| c == 'v' || c == 'V' || c.is_ascii_digit())
        .unwrap_or(false);
    if tag.is_empty() || !first_ok {
        return Err("Не удалось определить версию последнего релиза.".to_string());
    }
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(&tag).to_string();
    let name = xml_unescape(tag_of("title").unwrap_or_default().trim());
    let published_at = tag_of("updated").unwrap_or_default().trim().to_string();
    let notes = html_to_text(&tag_of("content").unwrap_or_default());
    let html_url = entry
        .find("rel=\"alternate\"")
        .and_then(|p| {
            let sub = &entry[p..];
            let h = sub.find("href=\"")? + 6;
            let e = sub[h..].find('"')? + h;
            Some(xml_unescape(&sub[h..e]))
        })
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases/tag/{tag}"));
    let asset_name = format!("RemPriem-Setup-{version}.exe");
    let asset_url = format!(
        "https://github.com/{GITHUB_REPO}/releases/download/{tag}/{asset_name}"
    );
    Ok(ReleaseInfo {
        version,
        tag,
        name,
        notes,
        html_url,
        published_at,
        asset_name: Some(asset_name),
        asset_url: Some(asset_url),
        asset_size: None,
    })
}

/// Папка для скачанных обновлений.
pub fn updates_dir() -> PathBuf {
    app_data_dir().join("updates")
}

/// Скачивает установщик из релиза (синхронно, для фонового потока) и возвращает путь к файлу.
pub fn download_update(
    info: &ReleaseInfo,
    tx: &Sender<UpdateMsg>,
    ctx: &Context,
) -> Result<PathBuf, String> {
    let url = info.asset_url.clone().ok_or_else(|| {
        "В релизе не найден файл установщика (RemPriem-Setup-*.exe). Откройте страницу релиза на GitHub и скачайте его вручную.".to_string()
    })?;
    let raw_name = info
        .asset_name
        .clone()
        .unwrap_or_else(|| format!("RemPriem-Setup-{}.exe", info.version));
    let safe_name: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку обновлений: {e}"))?;
    let path = dir.join(safe_name);
    let tmp = dir.join("download.tmp");

    let resp = agent()
        .get(&url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("Не удалось скачать обновление: {e}"))?;
    let total = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .or(info.asset_size)
        .unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = File::create(&tmp).map_err(|e| format!("Не удалось создать файл обновления: {e}"))?;
    let mut buf = [0u8; 32 * 1024];
    let mut done: u64 = 0;
    let mut last_sent = Instant::now();
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Ошибка загрузки обновления: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Не удалось записать файл обновления: {e}"))?;
        done += n as u64;
        if last_sent.elapsed() >= Duration::from_millis(120) {
            let _ = tx.send(UpdateMsg::DownloadProgress {
                downloaded: done,
                total: total.max(done),
            });
            ctx.request_repaint();
            last_sent = Instant::now();
        }
    }
    let _ = file.flush();
    drop(file);
    let _ = tx.send(UpdateMsg::DownloadProgress {
        downloaded: done,
        total: total.max(done),
    });
    if let Some(expected) = info.asset_size {
        if expected > 0 && done != expected {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "Файл обновления загружен не полностью ({done} из {expected} байт). Попробуйте ещё раз."
            ));
        }
    }
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|e| format!("Не удалось сохранить файл обновления: {e}"))?;
    Ok(path)
}

/// Размер в человекочитаемом виде («8,4 МБ»).
pub fn format_size(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 0.1 {
        format!("{:.1} МБ", mb).replace('.', ",")
    } else {
        format!("{} КБ", (bytes + 1023) / 1024)
    }
}

/// Дата релиза из ISO-строки GitHub («2026-12-29T10:00:00Z» → «29.12.2026»).
pub fn release_date(iso: &str) -> String {
    iso.get(0..10)
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .map(format_date_short)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert_eq!(parse_version("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("V2.0"), Some((2, 0, 0)));
        assert_eq!(parse_version("1.0.10-beta.1"), Some((1, 0, 10)));
        assert_eq!(parse_version("abc"), None);
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("v1.1.0", "1.0.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.1"));
        assert!(!is_newer("1.0.0", "not-a-version"));
    }

    #[test]
    fn release_json_parsing() {
        let json = r#"{
            "tag_name": "v1.2.0",
            "name": "РемПриём 1.2.0",
            "body": "Что нового:\r\n- исправления",
            "html_url": "https://github.com/lexxkrt/rempriem/releases/tag/v1.2.0",
            "published_at": "2026-12-29T10:00:00Z",
            "assets": [
                {"name": "RemPriem.exe", "browser_download_url": "https://example.com/RemPriem.exe", "size": 100},
                {"name": "RemPriem-Setup-1.2.0.exe", "browser_download_url": "https://example.com/RemPriem-Setup-1.2.0.exe", "size": 8400000}
            ]
        }"#;
        let info = parse_release_json(json).unwrap();
        assert_eq!(info.version, "1.2.0");
        assert_eq!(info.tag, "v1.2.0");
        assert_eq!(info.name, "РемПриём 1.2.0");
        assert!(info.notes.contains("исправления"));
        assert_eq!(info.asset_name.as_deref(), Some("RemPriem-Setup-1.2.0.exe"));
        assert_eq!(
            info.asset_url.as_deref(),
            Some("https://example.com/RemPriem-Setup-1.2.0.exe")
        );
        assert_eq!(info.asset_size, Some(8_400_000));
        assert_eq!(release_date(&info.published_at), format_date_short(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap()));
        assert!(is_newer(&info.version, CURRENT_VERSION));
    }

    #[test]
    fn release_without_assets_and_broken_json() {
        let info = parse_release_json(r#"{"tag_name": "v1.0.0"}"#).unwrap();
        assert_eq!(info.version, "1.0.0");
        assert!(info.asset_url.is_none());
        assert!(parse_release_json("not json").is_err());
        assert!(parse_release_json(r#"{"name": "без тега"}"#).is_err());
        assert_eq!(format_size(8_842_000), "8,4 МБ");
        assert_eq!(format_size(500), "1 КБ");
    }

    #[test]
    fn atom_release_parsing() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Release notes from rempriem</title>
  <entry>
    <id>tag:github.com,2008:Repository/1516124876/v1.2.0</id>
    <updated>2026-12-29T05:28:27Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/lexxkrt/rempriem/releases/tag/v1.2.0"/>
    <title>РемПриём v1.2.0</title>
    <content type="html">&lt;p&gt;Что нового:&lt;/p&gt;
&lt;ul&gt;
&lt;li&gt;Исправлена &lt;strong&gt;ошибка&lt;/strong&gt; печати&lt;/li&gt;
&lt;li&gt;Ускорена загрузка&lt;/li&gt;
&lt;/ul&gt;</content>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1516124876/v1.1.0</id>
    <updated>2026-12-01T00:00:00Z</updated>
    <title>Старый релиз</title>
  </entry>
</feed>"#;
        let info = parse_atom_release(xml).unwrap();
        assert_eq!(info.version, "1.2.0");
        assert_eq!(info.tag, "v1.2.0");
        assert_eq!(info.name, "РемПриём v1.2.0");
        assert!(info.notes.contains("Что нового:"));
        assert!(info.notes.contains("Исправлена ошибка печати"));
        assert!(info.notes.contains("Ускорена загрузка"));
        assert!(!info.notes.contains("Старый релиз"));
        assert_eq!(
            info.html_url,
            "https://github.com/lexxkrt/rempriem/releases/tag/v1.2.0"
        );
        assert_eq!(info.asset_name.as_deref(), Some("RemPriem-Setup-1.2.0.exe"));
        assert_eq!(
            info.asset_url.as_deref(),
            Some("https://github.com/lexxkrt/rempriem/releases/download/v1.2.0/RemPriem-Setup-1.2.0.exe")
        );
        assert_eq!(info.published_at, "2026-12-29T05:28:27Z");
        assert!(parse_atom_release("<feed></feed>").is_err());
    }

    #[test]
    #[ignore = "сетевой тест: обращается к GitHub и скачивает установщик из последнего релиза"]
    fn live_check_and_download_latest_release() {
        let info = fetch_latest_release().expect("последний релиз должен определяться");
        assert!(!info.version.is_empty());
        let ctx = Context::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let path = download_update(&info, &tx, &ctx).expect("установщик должен скачаться");
        let len = std::fs::metadata(&path).unwrap().len();
        assert!(len > 1_000_000, "файл обновления слишком маленький: {len}");
        if let Some(expected) = info.asset_size {
            assert_eq!(len, expected);
        }
        let progress_msgs = rx.try_iter().count();
        assert!(progress_msgs > 0);
    }
}
