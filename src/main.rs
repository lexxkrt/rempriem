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
use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use eframe::wgpu;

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

// ---------------------------------------------------------------------------
// Выбор графического рендерера
// ---------------------------------------------------------------------------

/// Приоритет адаптеров wgpu: сначала аппаратные (дискретная, встроенная, виртуальная,
/// прочая), затем программный WARP (Cpu). `software_only` — принудительно только программный.
fn pick_adapter_index(
    adapters: &[wgpu::AdapterInfo],
    surface_ok: &[bool],
    software_only: bool,
) -> Option<usize> {
    fn rank(t: wgpu::DeviceType) -> u8 {
        match t {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            wgpu::DeviceType::Other => 3,
            wgpu::DeviceType::Cpu => 4,
        }
    }
    adapters
        .iter()
        .enumerate()
        .filter(|(i, info)| {
            surface_ok.get(*i).copied().unwrap_or(false)
                && (!software_only || info.device_type == wgpu::DeviceType::Cpu)
        })
        .min_by_key(|(_, info)| rank(info.device_type))
        .map(|(i, _)| i)
}

/// Выбирает адаптер для окна: аппаратный DirectX 12, а если его нет — программный WARP.
fn select_adapter(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
    software_only: bool,
) -> Result<wgpu::Adapter, String> {
    let infos: Vec<wgpu::AdapterInfo> = adapters.iter().map(|a| a.get_info()).collect();
    let surface_ok: Vec<bool> = adapters
        .iter()
        .map(|a| surface.map_or(true, |s| a.is_surface_supported(s)))
        .collect();
    if let Some(idx) = pick_adapter_index(&infos, &surface_ok, software_only) {
        return Ok(adapters[idx].clone());
    }
    let list = if infos.is_empty() {
        "адаптеров не найдено".to_string()
    } else {
        infos
            .iter()
            .map(|i| format!("{} ({:?}, {:?})", i.name, i.backend, i.device_type))
            .collect::<Vec<_>>()
            .join(", ")
    };
    Err(format!("подходящий адаптер DirectX 12 не найден: {list}"))
}

/// Настройки wgpu: только бэкенд DirectX 12 и собственный выбор адаптера
/// (аппаратный, а при его отсутствии — программный WARP).
fn wgpu_configuration(software_only: bool) -> WgpuConfiguration {
    let mut create_new = WgpuSetupCreateNew::default();
    create_new.instance_descriptor = wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        flags: wgpu::InstanceFlags::from_build_config().with_env(),
        backend_options: wgpu::BackendOptions::from_env_or_default(),
    };
    create_new.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        select_adapter(adapters, surface, software_only)
    }));
    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(create_new),
        ..Default::default()
    }
}

fn native_options(renderer: eframe::Renderer, software_only: bool) -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([1180.0, 740.0])
            .with_title(APP_TITLE)
            .with_app_id("RemPriem")
            .with_icon(app::make_window_icon()),
        centered: true,
        renderer,
        ..Default::default()
    };
    if renderer == eframe::Renderer::Wgpu {
        options.wgpu_options = wgpu_configuration(software_only);
    }
    options
}

/// Один запуск графического интерфейса выбранным рендерером.
fn run_gui(renderer: eframe::Renderer, software_only: bool) -> Result<(), String> {
    let (db, db_path) = open_database()?;
    let options = native_options(renderer, software_only);
    eframe::run_native(
        "РемПриём",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, db, db_path)))),
    )
    .map_err(|err| err.to_string())
}

fn main() {
    // Проверяем базу данных до создания окна, чтобы ошибка открытия была понятной.
    if let Err(err) = open_database() {
        fatal_message(&err);
        std::process::exit(1);
    }

    // Основной рендерер — DirectX 12 (wgpu): OpenGL не требуется, а на компьютерах без
    // аппаратного драйвера выбирается программный WARP. Если DX12 недоступен, пробуем
    // программный WARP принудительно, затем OpenGL (glow).
    // Переменная REMPRIEM_RENDERER=wgpu|software|glow принудительно выбирает один путь (диагностика).
    let forced = std::env::var("REMPRIEM_RENDERER")
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let attempts: Vec<(&str, eframe::Renderer, bool)> = match forced.as_str() {
        "wgpu" | "dx12" => vec![("DirectX 12", eframe::Renderer::Wgpu, false)],
        "software" | "warp" => vec![("DirectX 12 (программный WARP)", eframe::Renderer::Wgpu, true)],
        "glow" | "opengl" => vec![("OpenGL", eframe::Renderer::Glow, false)],
        _ => vec![
            ("DirectX 12", eframe::Renderer::Wgpu, false),
            ("DirectX 12 (программный WARP)", eframe::Renderer::Wgpu, true),
            ("OpenGL", eframe::Renderer::Glow, false),
        ],
    };
    let mut errors: Vec<String> = Vec::new();
    for (label, renderer, software_only) in attempts {
        match run_gui(renderer, software_only) {
            Ok(()) => return,
            Err(err) => errors.push(format!("{label}: {err}")),
        }
    }
    fatal_message(&format!(
        "Не удалось запустить графический интерфейс.\n\n{}\n\nУбедитесь, что на компьютере установлены актуальные драйверы видеокарты (DirectX 12 или OpenGL).",
        errors.join("\n")
    ));
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str, device_type: wgpu::DeviceType) -> wgpu::AdapterInfo {
        wgpu::AdapterInfo {
            name: name.to_string(),
            vendor: 0,
            device: 0,
            device_type,
            driver: String::new(),
            driver_info: String::new(),
            backend: wgpu::Backend::Dx12,
        }
    }

    #[test]
    fn adapter_priority_prefers_hardware_then_warp() {
        use wgpu::DeviceType::*;
        let adapters = vec![
            info("Microsoft Basic Render Driver", Cpu),
            info("Intel UHD Graphics", IntegratedGpu),
            info("NVIDIA GeForce", DiscreteGpu),
        ];
        let ok = [true, true, true];
        // Аппаратный дискретный адаптер в приоритете.
        assert_eq!(pick_adapter_index(&adapters, &ok, false), Some(2));
        // Если дискретный не поддерживает поверхность — берём встроенный.
        assert_eq!(pick_adapter_index(&adapters, &[true, true, false], false), Some(1));
        // Аппаратных нет — выбираем программный WARP.
        assert_eq!(pick_adapter_index(&adapters[..1], &[true], false), Some(0));
        // Режим «только программный» игнорирует аппаратные адаптеры.
        assert_eq!(pick_adapter_index(&adapters, &ok, true), Some(0));
        // Ни один адаптер не поддерживает поверхность.
        assert_eq!(pick_adapter_index(&adapters, &[false, false, false], false), None);
        assert_eq!(pick_adapter_index(&[], &[], false), None);
    }
}
