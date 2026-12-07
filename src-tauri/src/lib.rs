mod commands;
mod state;

use tauri::Manager;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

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
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            toggle_launcher,
            commands::shell::run_shell_command,
            commands::shell::cancel_shell_command,
            commands::llm::stream_local_llm,
            start_window_drag,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}