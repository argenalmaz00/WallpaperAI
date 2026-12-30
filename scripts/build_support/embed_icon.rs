// Shared build-script helper: embed the Wallpaper AI application icon and a
// Windows VERSIONINFO resource into a Windows executable.
//
// Usage from a crate's build.rs (every crate lives at crates/<name>/build.rs):
//     include!("../../scripts/build_support/embed_icon.rs");
//     fn main() {
//         embed_app_metadata(
//             "WallpaperAIService.exe",
//             "Wallpaper AI Background Service",
//             "Wallpaper AI — служба фоновой генерации",
//         );
//     }
//
// The VERSIONINFO carries English (040904B0) and Russian (041904B0) string
// tables; Task Manager / Explorer show the description matching the user's UI
// language. Version numbers come from Cargo's CARGO_PKG_VERSION at build time.
// `embed_app_icon()` is kept as a generic fallback (icon + generic metadata).
//
// Requires rc.exe from the Windows SDK. When it is unavailable the build still
// succeeds with a cargo warning instead of failing.

use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("RC_EXE") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    // Windows SDK: <Windows Kits>\10\bin\<version>\x64\rc.exe, newest first.
    for base in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let base = PathBuf::from(base);
        let mut versions: Vec<PathBuf> = std::fs::read_dir(&base)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join("x64").join("rc.exe").is_file())
            .collect();
        versions.sort();
        versions.reverse();
        if let Some(v) = versions.into_iter().next() {
            return Some(v.join("x64").join("rc.exe"));
        }
    }
    // Fall back to rc.exe on PATH.
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    for dir in path_dirs {
        let candidate = dir.join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Generic fallback: embeds the icon plus generic Wallpaper AI metadata.
#[allow(dead_code)]
fn embed_app_icon() {
    embed_app_metadata(
        "WallpaperAI.exe",
        "Wallpaper AI",
        "Wallpaper AI — приложение Wallpaper AI",
    );
}

/// Embeds the Wallpaper AI icon (resource ID 1) and a VERSIONINFO resource
/// into the executable being built for this package.
///
/// `exe_name` is the exact output executable name (e.g. `"WallpaperAIService.exe"`),
/// used for `OriginalFilename` and (without `.exe`) `InternalName`.
/// `description_en` / `description_ru` become `FileDescription` in the English
/// and Russian string tables respectively.
fn embed_app_metadata(exe_name: &str, description_en: &str, description_ru: &str) {
    println!("cargo:rerun-if-changed=../../assets/wallpaperai.ico");
    println!("cargo:rerun-if-changed=../../scripts/build_support/embed_icon.rs");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest
        .join("..")
        .join("..")
        .join("assets")
        .join("wallpaperai.ico");
    if !icon.is_file() {
        println!(
            "cargo:warning=Wallpaper AI icon not found at {}; executable icon not embedded",
            icon.display()
        );
        return;
    }
    let Some(rc) = find_rc_exe() else {
        println!("cargo:warning=rc.exe (Windows SDK) not found; executable icon not embedded");
        return;
    };
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("wallpaperai_icon.rc");
    let res_path = out_dir.join("wallpaperai_icon.res");
    let rc_text = build_rc_script(&icon, exe_name, description_en, description_ru, &version);
    if let Err(e) = write_rc_utf16(&rc_path, &rc_text) {
        println!(
            "cargo:warning=could not write {}.rc: {e}",
            rc_path.display()
        );
        return;
    }
    let output = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .output();
    match output {
        Ok(out) if out.status.success() => {
            println!("cargo:rustc-link-arg={}", res_path.display());
        }
        Ok(out) => {
            println!(
                "cargo:warning=rc.exe failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Err(e) => println!("cargo:warning=could not run rc.exe ({}): {e}", rc.display()),
    }
}

/// Parses the leading `major.minor.patch` of a semver string into the three
/// 16-bit components used by FILEVERSION/PRODUCTVERSION. Missing, non-numeric
/// or out-of-range parts fall back to 0 instead of failing the build.
fn parse_version_numbers(version: &str) -> (u16, u16, u16) {
    let core = version.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.');
    let next = |part: Option<&str>| -> u16 {
        part.and_then(|s| s.parse::<u32>().ok())
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(0)
    };
    (next(parts.next()), next(parts.next()), next(parts.next()))
}

/// Escapes a value for use inside a quoted RC string.
fn rc_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => escaped.push_str("\"\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn string_table_block(lang: &str, description: &str, fields: &[(&str, &str)]) -> String {
    let mut block = format!(
        "    BLOCK \"{lang}\"\n    BEGIN\n      VALUE \"FileDescription\", \"{}\"\n",
        rc_escape(description)
    );
    for (name, value) in fields {
        block.push_str(&format!(
            "      VALUE \"{name}\", \"{}\"\n",
            rc_escape(value)
        ));
    }
    block.push_str("    END\n");
    block
}

fn build_rc_script(
    icon: &Path,
    exe_name: &str,
    description_en: &str,
    description_ru: &str,
    version: &str,
) -> String {
    let (major, minor, patch) = parse_version_numbers(version);
    let file_version = format!("{major}.{minor}.{patch}.0");
    let internal_name = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name);

    let fields = [
        ("CompanyName", "Wallpaper AI"),
        ("FileVersion", file_version.as_str()),
        ("InternalName", internal_name),
        ("LegalCopyright", "© Wallpaper AI"),
        ("OriginalFilename", exe_name),
        ("ProductName", "Wallpaper AI"),
        ("ProductVersion", version),
    ];

    let icon_escaped = rc_escape(&icon.display().to_string());
    format!(
        "// Generated by scripts/build_support/embed_icon.rs\n\
         1 ICON \"{icon_escaped}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {major},{minor},{patch},0\n\
         PRODUCTVERSION {major},{minor},{patch},0\n\
         FILEFLAGSMASK 0x3fL\n\
         FILEFLAGS 0x0L\n\
         FILEOS 0x40004L\n\
         FILETYPE 0x1L\n\
         FILESUBTYPE 0x0L\n\
         BEGIN\n\
         \x20 BLOCK \"StringFileInfo\"\n\
         \x20 BEGIN\n\
         {en}\
         {ru}\
         \x20 END\n\
         \x20 BLOCK \"VarFileInfo\"\n\
         \x20 BEGIN\n\
         \x20   VALUE \"Translation\", 0x0409, 0x04B0, 0x0419, 0x04B0\n\
         \x20 END\n\
         END\n",
        en = string_table_block("040904B0", description_en, &fields),
        ru = string_table_block("041904B0", description_ru, &fields),
    )
}

/// Writes the RC script as UTF-16LE with BOM so rc.exe compiles the Cyrillic
/// and © characters verbatim on every Windows SDK version.
fn write_rc_utf16(path: &Path, text: &str) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(path, bytes)
}
