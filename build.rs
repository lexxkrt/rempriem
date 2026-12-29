//! Встраивает в RemPriem.exe иконку и сведения о программе и разработчике
//! (свойства файла в Проводнике Windows): «Северный Ветер», «РемПриём».
//!
//! Ресурсы компилируются утилитой `windres` (входит в MinGW-w64) в COFF-объект,
//! который затем линкуется в исполняемый файл.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const RES_RC: &str = r#"#pragma code_page(65001)
1 ICON "rempriem.ico"
1 VERSIONINFO
FILEVERSION 1,0,0,0
PRODUCTVERSION 1,0,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041904B0"
    BEGIN
      VALUE "CompanyName", "Северный Ветер"
      VALUE "FileDescription", "РемПриём — учёт приёма товаров в ремонт"
      VALUE "FileVersion", "1.0.0.0"
      VALUE "InternalName", "RemPriem"
      VALUE "LegalCopyright", "© 2026 Северный Ветер"
      VALUE "OriginalFilename", "RemPriem.exe"
      VALUE "ProductName", "РемПриём"
      VALUE "ProductVersion", "1.0.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x419, 1200
  END
END
"#;

/// Подставляет версию из Cargo.toml (`CARGO_PKG_VERSION`) в ресурс VERSIONINFO.
fn render_res_rc(version: &str) -> String {
    let nums: Vec<u32> = version
        .split(['.', '-', '+'])
        .take(3)
        .map(|p| p.parse::<u32>().unwrap_or(0))
        .collect();
    let (a, b, c) = (
        nums.first().copied().unwrap_or(0),
        nums.get(1).copied().unwrap_or(0),
        nums.get(2).copied().unwrap_or(0),
    );
    RES_RC
        .replace("FILEVERSION 1,0,0,0", &format!("FILEVERSION {a},{b},{c},0"))
        .replace("PRODUCTVERSION 1,0,0,0", &format!("PRODUCTVERSION {a},{b},{c},0"))
        .replace(
            "VALUE \"FileVersion\", \"1.0.0.0\"",
            &format!("VALUE \"FileVersion\", \"{a}.{b}.{c}.0\""),
        )
        .replace(
            "VALUE \"ProductVersion\", \"1.0.0\"",
            &format!("VALUE \"ProductVersion\", \"{version}\""),
        )
}

fn main() {
    println!("cargo:rerun-if-changed=installer/rempriem.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let res_rc = render_res_rc(&version);

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "gnu" {
        return;
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "release".to_string());
    let installer_dir = manifest_dir.join("installer");
    let target_dir = manifest_dir.join("target");

    // GNU windres не открывает пути с кириллицей и пробелами, поэтому запускаем
    // его из папки installer с относительными путями (..\target\...).
    let rc_rel = format!("..\\target\\rempriem_res_{profile}.rc");
    let obj_rel = format!("..\\target\\rempriem_res_{profile}.o");
    let rc_abs = target_dir.join(format!("rempriem_res_{profile}.rc"));
    let obj_abs = target_dir.join(format!("rempriem_res_{profile}.o"));

    if let Err(err) = fs::create_dir_all(&target_dir) {
        eprintln!("Не удалось создать папку target: {err}");
        std::process::exit(1);
    }
    if let Err(err) = fs::write(&rc_abs, res_rc) {
        eprintln!("Не удалось записать файл ресурсов {}: {err}", rc_abs.display());
        std::process::exit(1);
    }

    let status = match Command::new("windres")
        .current_dir(&installer_dir)
        .args(["-c", "65001", &rc_rel, "-O", "coff", "-o", &obj_rel])
        .status()
    {
        Ok(status) => status,
        Err(err) => {
            eprintln!(
                "Не удалось запустить windres (нужен MinGW-w64 в PATH): {err}. \
                 Сборка без встроенной иконки и сведений о программе невозможна."
            );
            std::process::exit(1);
        }
    };
    if !status.success() {
        eprintln!("windres завершился с ошибкой: {status}");
        std::process::exit(1);
    }

    println!("cargo:rustc-link-arg={}", obj_abs.display());
}
