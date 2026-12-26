#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod data;
mod installer;
mod theme;
mod ui;

use config::LayoutMode;
use data::DemoState;
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::Threading::CreateMutexW;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--install") {
        let has_console = unsafe { AttachConsole(ATTACH_PARENT_PROCESS).is_ok() };
        let install_dir = args
            .iter()
            .position(|a| a == "--install-dir")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(installer::default_install_dir);
        let autostart = !args.iter().any(|a| a == "--no-autostart");
        let launch = !args.iter().any(|a| a == "--no-launch");
        let quiet = args.iter().any(|a| a == "--quiet");
        if let Err(err) = installer::install(install_dir, autostart, launch, quiet, has_console) {
            if has_console {
                eprintln!("install failed: {err}");
            } else if !quiet {
                installer::show_error(&err);
            }
            std::process::exit(1);
        }
        return;
    }

    if args.iter().any(|a| a == "--uninstall") {
        let has_console = unsafe { AttachConsole(ATTACH_PARENT_PROCESS).is_ok() };
        let purge = args.iter().any(|a| a == "--purge-settings");
        let quiet = args.iter().any(|a| a == "--quiet");
        if let Err(err) = installer::uninstall(purge, quiet, has_console) {
            if has_console {
                eprintln!("uninstall failed: {err}");
            } else if !quiet {
                installer::show_error(&err);
            }
            std::process::exit(1);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--render-previews") {
        unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
        let out_dir = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("preview-captures"));
        if let Err(err) = ui::render_previews(&out_dir) {
            eprintln!("render-previews failed: {err}");
            std::process::exit(1);
        }
        println!("rendered previews to {}", out_dir.display());
        return;
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
        println!("T3 Code Navbar");
        println!("  --install                 Install app, Start Menu shortcut, and autostart");
        println!("  --install-dir <dir>       Custom install folder for --install");
        println!("  --no-autostart            Skip Windows startup registration");
        println!("  --no-launch               Do not launch after --install");
        println!("  --uninstall               Remove app, shortcut, startup, and Installed apps entry");
        println!("  --purge-settings          Also delete %APPDATA%\\t3-code-navbar");
        println!("  --quiet                   Suppress confirmation and status dialogs");
        println!("  --demo                    Use sample data tagged as demo");
        println!("  --demo-state <state>      running | fail-low | idle | syncing | offline");
        println!("  --demo-layout <layout>    single | dual5h | stackedAll | switcher");
        println!("  --open-settings           Open Settings window on startup");
        println!("  --render-previews <dir>   Render UI verification PNGs to <dir>");
        return;
    }

    let _mutex = unsafe {
        let handle = CreateMutexW(None, true, w!("Local\\T3CodeNavbarSingleInstance"));
        if let Ok(h) = handle {
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return;
            }
            Some(h)
        } else {
            None
        }
    };

    let demo_flag = args.iter().any(|a| a == "--demo");
    let demo_state = args
        .iter()
        .position(|a| a == "--demo-state")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| match v.as_str() {
            "running" => Some(DemoState::RunningHealthy),
            "fail-low" => Some(DemoState::FailLow),
            "idle" => Some(DemoState::Idle),
            "syncing" => Some(DemoState::Syncing),
            "offline" => Some(DemoState::Offline),
            _ => None,
        })
        .or(if demo_flag { Some(DemoState::FailLow) } else { None });

    let demo_layout = args
        .iter()
        .position(|a| a == "--demo-layout")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| match v.as_str() {
            "single" => Some(LayoutMode::Single),
            "dual5h" => Some(LayoutMode::Dual5h),
            "stackedAll" => Some(LayoutMode::StackedAll),
            "switcher" => Some(LayoutMode::Switcher),
            _ => None,
        });

    let open_settings_on_start = args.iter().any(|a| a == "--open-settings");

    if let Err(err) = ui::run(demo_state, demo_layout, open_settings_on_start) {
        unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
        eprintln!("t3-code-navbar failed: {err}");
        std::process::exit(1);
    }
}
