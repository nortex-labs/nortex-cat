//! Встраивает в claudecat.exe:
//! - манифест с современными элементами Windows (Common Controls 6): тёмные
//!   полосы прокрутки и современное меню;
//! - значок котика и описание файла «Nortex Cat» с версией — их показывают
//!   Проводник, «Диспетчер задач», автозагрузка и Защитник.
//!
//! Ресурсы собирает rc.exe из Windows SDK (build.ps1 кладёт его в PATH).
//! Нет rc.exe — exe собирается без значка.

use std::path::PathBuf;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' \
         version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
    println!("cargo:rerun-if-changed=assets/nortexcat.ico");
    println!("cargo:rerun-if-changed=build.rs");
    // подписанное расширение Firefox встраивается, только если оно есть
    println!("cargo::rustc-check-cfg=cfg(signed_xpi)");
    println!("cargo:rerun-if-changed=browser/nortex-cat.xpi");
    if std::path::Path::new("browser/nortex-cat.xpi").is_file() {
        println!("cargo:rustc-cfg=signed_xpi");
    }

    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let nums: Vec<u32> = ver.split(['.', '-']).filter_map(|p| p.parse().ok()).chain([0, 0, 0, 0]).take(4).collect();
    let comma = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let icon = dir.join("assets").join("nortexcat.ico").display().to_string().replace('\\', "\\\\");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {comma}
PRODUCTVERSION {comma}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041904B0"
    BEGIN
      VALUE "CompanyName", "Nortex Labs"
      VALUE "FileDescription", "Nortex Cat"
      VALUE "ProductName", "Nortex Cat"
      VALUE "FileVersion", "{ver}"
      VALUE "ProductVersion", "{ver}"
      VALUE "InternalName", "claudecat"
      VALUE "OriginalFilename", "claudecat.exe"
      VALUE "LegalCopyright", "© 2026 Nortex Labs, MIT"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x419, 1200
  END
END
"#
    );
    let rc_path = out.join("app.rc");
    let res_path = out.join("app.res");
    std::fs::write(&rc_path, rc).unwrap();
    let ok = std::process::Command::new("rc")
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    } else {
        println!("cargo:warning=rc.exe не найден — exe без значка (собирайте через build.ps1)");
    }
}
