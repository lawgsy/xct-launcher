mod commands;
mod state;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

// use tauri::Manager;
use tauri::{AppHandle, Manager};

use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

// TODO:
// - Make window "main" remember its last position and size when closed, and restore that when reopened. (Maybe use a plugin for this?)

#[tauri::command]
fn complete_splash(app: AppHandle) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }
    if let Some(splash_win) = app.get_webview_window("splash") {
        let _ = splash_win.close();
    }
    Ok(())
}

#[tauri::command]
fn start_window_drag(window: tauri::Window) -> Result<(), String> {
    window.start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_launcher(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        let is_visible = window.is_visible().unwrap_or(false);
        if is_visible {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
    Ok(())
}

#[tauri::command]
#[allow(dead_code)] fn hide_launcher(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let primary = Shortcut::new(Some(Modifiers::ALT), Code::KeyX);
    let fallback = Shortcut::new(Some(Modifiers::ALT | Modifiers::CONTROL), Code::KeyX);
    // let primary = Shortcut::new(Some(Modifiers::ALT), Code::Space);
    // let fallback = Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::Space);

    tauri::Builder::default()
        .manage(state::AppState::default())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() == ShortcutState::Pressed
                        && (shortcut == &primary || shortcut == &fallback)
                    {
                        let _ = toggle_launcher(app.clone());
                    }
                })
                .build(),
        )
        .setup(move |app| {
            #[cfg(desktop)]
            {
                if let Err(err) = app.global_shortcut().register(primary) {
                    eprintln!("Could not register Alt+Space ({err}), trying Alt+Shift+Space...");
                    if let Err(fb_err) = app.global_shortcut().register(fallback) {
                        eprintln!("Could not register fallback shortcut either: {fb_err}");
                    }
                }


    
                let show_item = MenuItem::with_id(app, "toggle", "Toggle XCT", true, None::<&str>)?;
                let quit_item = MenuItem::with_id(app, "quit", "Quit XCT", true, None::<&str>)?;
                let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

                let mut tray_builder = TrayIconBuilder::new()
                    .menu(&tray_menu)
                    .show_menu_on_left_click(false)
                    .tooltip("XCT Launcher")
                    .on_menu_event(|app, event| match event.id().as_ref() {
                        "toggle" => {
                            let _ = toggle_launcher(app.clone());
                        }
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            let _ = toggle_launcher(tray.app_handle().clone());
                        }
                    });

                if let Some(icon) = app.default_window_icon().cloned() {
                    tray_builder = tray_builder.icon(icon);
                }

                let _tray = tray_builder.build(app)?;

            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            toggle_launcher,
            commands::shell::run_shell_command,
            commands::shell::cancel_shell_command,
            commands::llm::stream_local_llm,
            start_window_drag,
            hide_launcher,
            complete_splash
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}