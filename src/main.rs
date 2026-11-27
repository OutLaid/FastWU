#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod config;
mod i18n;
mod logger;
mod ui;

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{mpsc as std_mpsc, Arc};

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW, WM_CLOSE,
};

use crate::app::{FastWuApp, TrayAction, TrayState};
use crate::backend::BackendCommand;
use crate::config::{AppConfig, Language};
use crate::ui::theme;

const WINDOW_ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
const TRAY_ICON_PNG: &[u8] = include_bytes!("../assets/icon_32.png");

fn parse_ui_audit_dir() -> Option<std::path::PathBuf> {
    #[cfg(debug_assertions)]
    {
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            if arg == "--ui-audit" {
                let dir = args
                    .next()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| std::path::PathBuf::from("target/ui_audit"));
                return Some(dir);
            }
            if let Some(rest) = arg.strip_prefix("--ui-audit=") {
                return Some(std::path::PathBuf::from(rest));
            }
        }
    }
    None
}

fn parse_live_audit_dir() -> Option<std::path::PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--live-audit" {
            let dir = args
                .next()
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("target/live_audit"));
            return Some(dir);
        }
        if let Some(rest) = arg.strip_prefix("--live-audit=") {
            return Some(std::path::PathBuf::from(rest));
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let ui_audit_dir = parse_ui_audit_dir();
    let live_audit_dir = if ui_audit_dir.is_none() {
        parse_live_audit_dir()
    } else {
        None
    };
    let is_audit_mode = ui_audit_dir.is_some() || live_audit_dir.is_some();
    let start_in_background =
        !is_audit_mode && std::env::args().skip(1).any(|arg| arg == "--background");

    let (config, data_dir, config_warning) = AppConfig::load();
    let storage_mode = if std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d == data_dir))
        .unwrap_or(false)
        && data_dir.join(config::PORTABLE_FLAG_FILENAME).is_file()
    {
        "portable"
    } else {
        "installed"
    };
    logger::init(&data_dir);
    logger::install_panic_hook();

    logger::info(&format!(
        "FastWU v{} starting (mode={storage_mode}, background={}, ui_audit={}, live_audit={}, data_dir='{}').",
        env!("CARGO_PKG_VERSION"),
        start_in_background,
        ui_audit_dir.is_some(),
        live_audit_dir.is_some(),
        data_dir.display()
    ));
    if let Some(warning) = config_warning {
        logger::warn(&warning);
    }

    let window_icon = decode_window_icon(WINDOW_ICON_PNG);
    let tray_icon_image = decode_tray_icon(TRAY_ICON_PNG);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("fastwu-tokio")
        .build()
        .expect("Failed to initialize Tokio multi-threaded runtime");

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("FastWU")
        .with_inner_size([1080.0, 700.0])
        .with_min_inner_size([860.0, 560.0])
        .with_visible(!start_in_background);

    if let Some(icon) = window_icon {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let force_exit = Arc::new(AtomicBool::new(false));
    let hwnd_slot = Arc::new(AtomicIsize::new(0));

    eframe::run_native(
        "FastWU",
        native_options,
        Box::new(move |cc| {
            capture_win32_hwnd(cc, &hwnd_slot);

            theme::load_fonts(&cc.egui_ctx);
            theme::apply_theme(&cc.egui_ctx, config.theme);

            let (tray_tx, tray_rx) = std_mpsc::channel::<TrayAction>();
            let tray = if !is_audit_mode {
                setup_tray(
                    config.language,
                    tray_icon_image,
                    tray_tx,
                    cc.egui_ctx.clone(),
                    Arc::clone(&hwnd_slot),
                    Arc::clone(&force_exit),
                )
            } else {
                None
            };

            let (backend_tx, backend_rx) =
                backend::spawn_backend_worker(&runtime, cc.egui_ctx.clone());
            if !is_audit_mode {
                let _ = backend_tx.send(BackendCommand::RefreshSystemStatus {
                    cache_dir: config.effective_cache_dir(&data_dir),
                });
                if !crate::backend::updater::is_placeholder_repo() {
                    let _ = backend_tx.send(BackendCommand::CheckSelfUpdate {
                        proxy_url: config.proxy_url.clone(),
                        silent: true,
                    });
                }
            } else if live_audit_dir.is_some() {
                let _ = backend_tx.send(BackendCommand::RunLiveAudit {
                    cache_dir: config.effective_cache_dir(&data_dir),
                    proxy_url: config.proxy_url.clone(),
                });
            }

            #[allow(unused_mut)]
            let mut app = FastWuApp::new(
                &cc.egui_ctx,
                config,
                data_dir,
                runtime,
                backend_tx,
                backend_rx,
                tray,
                tray_rx,
                !start_in_background,
                force_exit,
            );
            #[cfg(debug_assertions)]
            if let Some(dir) = ui_audit_dir {
                app.enable_ui_audit(&cc.egui_ctx, dir);
            }
            if let Some(dir) = live_audit_dir {
                app.enable_live_audit(&cc.egui_ctx, dir);
            }
            Ok(Box::new(app))
        }),
    )
}

fn capture_win32_hwnd(cc: &eframe::CreationContext<'_>, slot: &Arc<AtomicIsize>) {
    if let Ok(handle) = cc.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            slot.store(win32.hwnd.get(), Ordering::SeqCst);
        }
    }
}

fn restore_win32_window(hwnd_slot: &AtomicIsize) {
    let raw = hwnd_slot.load(Ordering::SeqCst);
    if raw != 0 {
        let hwnd = raw as HWND;
        // SAFETY: `hwnd` was captured from the main eframe window on startup and remains valid
        // for the lifetime of the event loop. Calling ShowWindow/SetForegroundWindow wakes hidden
        // Win32 windows whose WM_PAINT delivery stops when hidden to tray.
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

fn close_win32_window(hwnd_slot: &AtomicIsize) {
    let raw = hwnd_slot.load(Ordering::SeqCst);
    if raw != 0 {
        let hwnd = raw as HWND;
        // SAFETY: Posts WM_CLOSE to the valid main window handle so hidden tray exits complete.
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

fn setup_tray(
    lang: Language,
    icon: Option<tray_icon::Icon>,
    tray_tx: std_mpsc::Sender<TrayAction>,
    ctx: egui::Context,
    hwnd_slot: Arc<AtomicIsize>,
    force_exit: Arc<AtomicBool>,
) -> Option<TrayState> {
    let s = i18n::tr(lang);
    let show_item = MenuItem::new(s.tray_show, true, None);
    let check_item = MenuItem::new(s.tray_check_updates, true, None);
    let exit_item = MenuItem::new(s.tray_exit, true, None);
    let separator = PredefinedMenuItem::separator();

    let menu = Menu::new();
    if let Err(err) = menu.append_items(&[&show_item, &check_item, &separator, &exit_item]) {
        logger::warn(&format!("Failed to populate tray menu: {err}"));
        return None;
    }

    let mut builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("FastWU");

    if let Some(tray_icon) = icon {
        builder = builder.with_icon(tray_icon);
    }

    let tray_icon = match builder.build() {
        Ok(icon) => icon,
        Err(err) => {
            logger::warn(&format!("Failed to initialize system tray icon: {err}"));
            return None;
        }
    };

    let show_id = show_item.id().clone();
    let check_id = check_item.id().clone();
    let exit_id = exit_item.id().clone();

    let menu_tx = tray_tx.clone();
    let menu_ctx = ctx.clone();
    let menu_hwnd = Arc::clone(&hwnd_slot);
    let menu_force_exit = Arc::clone(&force_exit);

    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == show_id {
            let _ = menu_tx.send(TrayAction::Show);
            restore_win32_window(&menu_hwnd);
            menu_ctx.request_repaint();
        } else if event.id == check_id {
            let _ = menu_tx.send(TrayAction::CheckForUpdates);
            restore_win32_window(&menu_hwnd);
            menu_ctx.request_repaint();
        } else if event.id == exit_id {
            menu_force_exit.store(true, Ordering::SeqCst);
            let _ = menu_tx.send(TrayAction::Exit);
            close_win32_window(&menu_hwnd);
            menu_ctx.request_repaint();
        }
    }));

    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
        | TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => {
            let _ = tray_tx.send(TrayAction::Show);
            restore_win32_window(&hwnd_slot);
            ctx.request_repaint();
        }
        _ => {}
    }));

    logger::info("System tray icon initialized.");
    Some(TrayState::new(tray_icon, show_item, check_item, exit_item))
}

fn decode_window_icon(bytes: &[u8]) -> Option<egui::IconData> {
    match image::load_from_memory(bytes) {
        Ok(img) => {
            let rgba = img.into_rgba8();
            let (width, height) = rgba.dimensions();
            Some(egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            })
        }
        Err(err) => {
            logger::warn(&format!("Failed to decode embedded window icon: {err}"));
            None
        }
    }
}

fn decode_tray_icon(bytes: &[u8]) -> Option<tray_icon::Icon> {
    match image::load_from_memory(bytes) {
        Ok(img) => {
            let rgba = img.into_rgba8();
            let (width, height) = rgba.dimensions();
            match tray_icon::Icon::from_rgba(rgba.into_raw(), width, height) {
                Ok(icon) => Some(icon),
                Err(err) => {
                    logger::warn(&format!("Failed to construct tray icon: {err}"));
                    None
                }
            }
        }
        Err(err) => {
            logger::warn(&format!("Failed to decode embedded tray icon: {err}"));
            None
        }
    }
}
