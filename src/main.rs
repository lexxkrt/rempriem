#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod db;
mod models;
mod pages;
mod receipt;
mod receipt_pdf;
mod theme;
mod updater;
mod widgets;

use std::fs;
use std::path::PathBuf;

use eframe::egui;

const APP_TITLE: &str = "РемПриём — учёт приёма товаров в ремонт";

#[cfg(windows)]
fn fatal_message(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let wide = |s: &str| -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    };
    let body = wide(text);
    let caption = wide("РемПриём — ошибка запуска");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn fatal_message(text: &str) {
    eprintln!("{text}");
}

fn open_database() -> Result<(db::Database, PathBuf), String> {
    let data_dir = app::app_data_dir();
    fs::create_dir_all(&data_dir).map_err(|e| {
        format!(
            "Не удалось создать папку для данных:\n{}\n\n{e}",
            data_dir.display()
        )
    })?;
    let db_path = data_dir.join("rempriem.db");
    let db = db::Database::open(&db_path)
        .map_err(|e| format!("Не удалось открыть базу данных:\n{}\n\n{e}", db_path.display()))?;
    Ok((db, db_path))
}

fn main() {
    let (db, db_path) = match open_database() {
        Ok(pair) => pair,
        Err(err) => {
            fatal_message(&err);
            std::process::exit(1);
        }
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([1180.0, 740.0])
            .with_title(APP_TITLE)
            .with_app_id("RemPriem")
            .with_icon(app::make_window_icon()),
        centered: true,
        ..Default::default()
    };

    let result = eframe::run_native(
        "РемПриём",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, db, db_path)))),
    );

    if let Err(err) = result {
        fatal_message(&format!(
            "Не удалось запустить графический интерфейс:\n{err}\n\nУбедитесь, что на компьютере доступны актуальные драйверы видеокарты (OpenGL)."
        ));
        std::process::exit(1);
    }
}
