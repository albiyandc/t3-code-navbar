use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegGetValueW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, MessageBoxW, PostMessageW, IDNO, MB_ICONERROR,
    MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, WM_DESTROY,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const APP_EXE_NAME: &str = "t3-code-navbar.exe";
const APP_ICO_NAME: &str = "t3-code-navbar.ico";
const UNINSTALL_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\T3CodeNavbar";
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "T3CodeNavbar";
const SHORTCUT_NAME: &str = "T3 Code Navbar.lnk";

pub fn default_install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Programs").join("T3 Code Navbar")
}

fn start_menu_shortcut_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join(SHORTCUT_NAME)
}

fn settings_dir_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("t3-code-navbar")
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn reg_set_sz(hkey: HKEY, name: &str, value: &str) -> Result<(), String> {
    let name_w = wide_null(name);
    let val_w = wide_null(value);
    let bytes = unsafe {
        std::slice::from_raw_parts(val_w.as_ptr() as *const u8, val_w.len() * 2)
    };
    let status = unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_SZ, Some(bytes)) };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("Failed writing registry value '{name}': {status:?}"))
    }
}

fn reg_set_dword(hkey: HKEY, name: &str, value: u32) -> Result<(), String> {
    let name_w = wide_null(name);
    let bytes = value.to_le_bytes();
    let status = unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_DWORD, Some(&bytes)) };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("Failed writing registry dword '{name}': {status:?}"))
    }
}

fn reg_read_sz(subkey: &str, name: &str) -> Option<String> {
    let subkey_w = wide_null(subkey);
    let name_w = wide_null(name);
    let mut size: u32 = 0;
    let first = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(name_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if first.is_err() || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(name_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn create_shortcut(lnk_path: &Path, exe_path: &Path, ico_path: &Path) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("ShellLink failed: {e}"))?;
        link.SetPath(&HSTRING::from(exe_path.to_string_lossy().as_ref()))
            .map_err(|e| format!("SetPath failed: {e}"))?;
        if let Some(dir) = exe_path.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.to_string_lossy().as_ref()))
                .map_err(|e| format!("SetWorkingDirectory failed: {e}"))?;
        }
        link.SetDescription(w!("T3 Code Navbar"))
            .map_err(|e| format!("SetDescription failed: {e}"))?;
        link.SetIconLocation(&HSTRING::from(ico_path.to_string_lossy().as_ref()), 0)
            .map_err(|e| format!("SetIconLocation failed: {e}"))?;

        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("IPersistFile cast failed: {e}"))?;
        persist
            .Save(&HSTRING::from(lnk_path.to_string_lossy().as_ref()), true)
            .map_err(|e| format!("Shortcut Save failed: {e}"))?;
    }
    Ok(())
}

pub const APP_ICO_BYTES: &[u8] = include_bytes!("../assets/icons/app-logo-tc.ico");

pub fn build_tc_ico_bytes() -> Vec<u8> {
    APP_ICO_BYTES.to_vec()
}

fn write_tc_ico(path: &Path) -> Result<(), String> {
    fs::write(path, build_tc_ico_bytes()).map_err(|e| format!("Failed writing icon: {e}"))
}

fn stop_running_instances() {
    let self_pid = std::process::id();
    for _ in 0..40 {
        let found = unsafe { FindWindowW(w!("T3CodeNavbarTaskbar"), PCWSTR::null()) }
            .ok()
            .filter(|h| !h.0.is_null());
        let Some(hwnd) = found else { break };
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 || pid == self_pid {
            break;
        }
        unsafe {
            let _ = PostMessageW(hwnd, WM_DESTROY, WPARAM(0), LPARAM(0));
        }
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_millis(120));
}

fn show_info(msg: &str, title: &str) {
    let msg_w = wide_null(msg);
    let title_w = wide_null(title);
    unsafe {
        MessageBoxW(
            HWND::default(),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

pub fn show_error(msg: &str) {
    let msg_w = wide_null(msg);
    unsafe {
        MessageBoxW(
            HWND::default(),
            PCWSTR(msg_w.as_ptr()),
            w!("T3 Code Navbar"),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn is_autostart_enabled() -> bool {
    reg_read_sz(RUN_SUBKEY, RUN_VALUE_NAME).is_some()
}

pub fn set_autostart_for(enabled: bool, exe_path: &Path) -> Result<(), String> {
    let mut run_key = HKEY::default();
    let run_w = wide_null(RUN_SUBKEY);
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(run_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut run_key,
            None,
        )
    };
    if status.is_err() {
        return Err(format!("Failed opening startup registry key: {status:?}"));
    }
    let res = if enabled {
        reg_set_sz(run_key, RUN_VALUE_NAME, &format!("\"{}\"", exe_path.to_string_lossy()))
    } else {
        let val_w = wide_null(RUN_VALUE_NAME);
        let _ = unsafe { RegDeleteValueW(run_key, PCWSTR(val_w.as_ptr())) };
        Ok(())
    };
    unsafe {
        let _ = RegCloseKey(run_key);
    }
    res
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let target = reg_read_sz(UNINSTALL_SUBKEY, "InstallLocation")
        .map(|d| PathBuf::from(d).join(APP_EXE_NAME))
        .filter(|p| p.exists())
        .or_else(|| std::env::current_exe().ok())
        .ok_or_else(|| "Cannot resolve executable path for startup entry".to_string())?;
    set_autostart_for(enabled, &target)
}

pub fn install(
    install_dir: PathBuf,
    autostart: bool,
    launch: bool,
    quiet: bool,
    has_console: bool,
) -> Result<(), String> {
    stop_running_instances();

    fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Failed creating install directory {}: {e}", install_dir.display()))?;

    let src_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dst_exe = install_dir.join(APP_EXE_NAME);
    let dst_ico = install_dir.join(APP_ICO_NAME);

    let same_file = fs::canonicalize(&src_exe)
        .ok()
        .zip(fs::canonicalize(&dst_exe).ok())
        .is_some_and(|(a, b)| a == b);
    if !same_file {
        fs::copy(&src_exe, &dst_exe)
            .map_err(|e| format!("Failed copying binary to {}: {e}", dst_exe.display()))?;
    }
    write_tc_ico(&dst_ico)?;

    let lnk = start_menu_shortcut_path();
    create_shortcut(&lnk, &dst_exe, &dst_ico)?;

    let exe_kb = fs::metadata(&dst_exe)
        .map(|m| (m.len() / 1024).max(1) as u32)
        .unwrap_or(1850);
    let dir_str = install_dir.to_string_lossy();
    let exe_str = dst_exe.to_string_lossy();
    let ico_str = dst_ico.to_string_lossy();

    let mut uninst_key = HKEY::default();
    let uninst_w = wide_null(UNINSTALL_SUBKEY);
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(uninst_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut uninst_key,
            None,
        )
    };
    if status.is_err() {
        return Err(format!("Failed creating uninstall registry key: {status:?}"));
    }
    let reg_res: Result<(), String> = (|| {
        reg_set_sz(uninst_key, "DisplayName", "T3 Code Navbar")?;
        reg_set_sz(uninst_key, "DisplayVersion", env!("CARGO_PKG_VERSION"))?;
        reg_set_sz(uninst_key, "Publisher", "T3 Code Navbar")?;
        reg_set_sz(uninst_key, "InstallLocation", &dir_str)?;
        reg_set_sz(uninst_key, "DisplayIcon", &ico_str)?;
        reg_set_sz(uninst_key, "UninstallString", &format!("\"{exe_str}\" --uninstall"))?;
        reg_set_sz(
            uninst_key,
            "QuietUninstallString",
            &format!("\"{exe_str}\" --uninstall --quiet"),
        )?;
        reg_set_dword(uninst_key, "EstimatedSize", exe_kb)?;
        reg_set_dword(uninst_key, "NoModify", 1)?;
        reg_set_dword(uninst_key, "NoRepair", 1)?;
        Ok(())
    })();
    unsafe {
        let _ = RegCloseKey(uninst_key);
    }
    reg_res?;

    let _ = set_autostart_for(autostart, &dst_exe);

    if launch {
        let _ = Command::new("explorer.exe")
            .arg(&dst_exe)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    let summary = format!(
        "Installed T3 Code Navbar to {}\nStart Menu shortcut created.\nAutostart: {}.",
        install_dir.display(),
        if autostart { "enabled" } else { "disabled" }
    );
    if has_console {
        println!("{summary}");
    } else if !quiet {
        show_info(&summary, "T3 Code Navbar Installed");
    }
    Ok(())
}

pub fn uninstall(purge_settings: bool, quiet: bool, has_console: bool) -> Result<(), String> {
    if !quiet && !has_console {
        let choice = unsafe {
            MessageBoxW(
                HWND::default(),
                w!("Uninstall T3 Code Navbar, Start Menu shortcut, and Windows startup entry?"),
                w!("Uninstall T3 Code Navbar"),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if choice == IDNO {
            return Ok(());
        }
    }

    let install_dir = reg_read_sz(UNINSTALL_SUBKEY, "InstallLocation")
        .map(PathBuf::from)
        .or_else(|| {
            let exe = std::env::current_exe().ok()?;
            let parent = exe.parent()?.to_path_buf();
            if parent.join(APP_EXE_NAME).exists() {
                Some(parent)
            } else {
                None
            }
        });

    stop_running_instances();

    let mut run_key = HKEY::default();
    let run_w = wide_null(RUN_SUBKEY);
    if unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(run_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut run_key,
            None,
        )
    }
    .is_ok()
    {
        let val_w = wide_null(RUN_VALUE_NAME);
        let _ = unsafe { RegDeleteValueW(run_key, PCWSTR(val_w.as_ptr())) };
        unsafe {
            let _ = RegCloseKey(run_key);
        }
    }

    let uninst_w = wide_null(UNINSTALL_SUBKEY);
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(uninst_w.as_ptr())) };

    let lnk = start_menu_shortcut_path();
    if lnk.exists() {
        let _ = fs::remove_file(&lnk);
    }

    if purge_settings {
        let cfg_dir = settings_dir_path();
        if cfg_dir.exists() {
            let _ = fs::remove_dir_all(&cfg_dir);
        }
    }

    if let Some(dir) = &install_dir {
        // Refuse deleting arbitrary directories or roots if InstallLocation was tampered with.
        let safe_to_clean = dir.parent().is_some()
            && dir.join(APP_EXE_NAME).exists()
            && !dir.join("Cargo.toml").exists();
        if safe_to_clean {
            let exe_path = dir.join(APP_EXE_NAME);
            let ico_path = dir.join(APP_ICO_NAME);
            // Use ping instead of timeout so the wait works with no console stdin.
            let cmdline = format!(
                "/C \"ping -n 3 127.0.0.1 >nul & del /f /q \"{}\" \"{}\" & rmdir \"{}\"\"",
                exe_path.display(),
                ico_path.display(),
                dir.display()
            );
            let _ = Command::new("cmd.exe")
                .raw_arg(cmdline)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
                .spawn();
        }
    }

    let msg = if purge_settings {
        "T3 Code Navbar and its settings were removed."
    } else {
        "T3 Code Navbar was uninstalled. Settings in %APPDATA%\\t3-code-navbar were kept."
    };
    if has_console {
        println!("{msg}");
    } else if !quiet {
        show_info(msg, "T3 Code Navbar Uninstalled");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ico_header_is_valid_multi_size() {
        let bytes = build_tc_ico_bytes();
        assert_eq!(&bytes[0..4], &[0, 0, 1, 0]);
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        assert_eq!(count, 6);
        let mut widths = Vec::with_capacity(count);
        for i in 0..count {
            let entry = 6 + i * 16;
            widths.push(bytes[entry]);
            let size = u32::from_le_bytes(bytes[entry + 8..entry + 12].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(bytes[entry + 12..entry + 16].try_into().unwrap()) as usize;
            assert!(size > 0);
            assert!(offset.checked_add(size).is_some_and(|end| end <= bytes.len()));
            if bytes[entry] == 0 {
                assert_eq!(&bytes[offset..offset + 4], &[0x89, 0x50, 0x4E, 0x47]);
            }
        }
        assert_eq!(widths, vec![16, 24, 32, 48, 64, 0]);
    }
}
