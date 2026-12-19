// Shared build-script helper: embed the Wallpaper AI application icon into a
// Windows executable as a Win32 icon resource.
//
// Usage from a crate's build.rs (every crate lives at crates/<name>/build.rs):
//     include!("../../scripts/build_support/embed_icon.rs");
//     fn main() { embed_app_icon(); }
//
// Requires rc.exe from the Windows SDK. When it is unavailable the build still
// succeeds with a cargo warning instead of failing.

use std::path::PathBuf;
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

fn embed_app_icon() {
    println!("cargo:rerun-if-changed=../../assets/wallpaperai.ico");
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
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("wallpaperai_icon.rc");
    let res_path = out_dir.join("wallpaperai_icon.res");
    let icon_escaped = icon.display().to_string().replace('\\', "\\\\");
    // Resource ID 1 is the executable's default icon shown by Explorer, the
    // taskbar, shortcuts, Add/Remove Programs and the GUI window.
    let rc_text = format!("1 ICON \"{icon_escaped}\"\n");
    if let Err(e) = std::fs::write(&rc_path, rc_text) {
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
