use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if kits_bin.is_dir() {
        let mut versions: Vec<PathBuf> = fs::read_dir(kits_bin)
            .ok()?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|p| p.join("x64").join("rc.exe").is_file())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return Some(latest.join("x64").join("rc.exe"));
        }
    }
    Some(PathBuf::from("rc.exe"))
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/app-logo-tc.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR missing"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let ico_path = manifest_dir.join("assets").join("icons").join("app-logo-tc.ico");
    assert!(ico_path.is_file(), "Missing icon file: {}", ico_path.display());

    // Forward slashes avoid backslash escaping inside the resource script string literal.
    let ico_literal = ico_path.to_string_lossy().replace('\\', "/");
    let rc_path = out_dir.join("app_icon.rc");
    let res_path = out_dir.join("app_icon.res");
    fs::write(&rc_path, format!("1 ICON \"{ico_literal}\"\n"))
        .expect("Failed to write app_icon.rc");

    let rc_exe = find_rc_exe().expect("Unable to locate rc.exe");
    let output = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run {}: {e}", rc_exe.display()));

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        panic!("rc.exe failed ({}): {stdout}{stderr}", output.status);
    }

    // Link only into the binary so unit test harnesses do not pull in the app resource.
    println!("cargo:rustc-link-arg-bin=t3-code-navbar={}", res_path.display());
}
