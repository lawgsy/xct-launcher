pub mod js_host;
pub mod plugins;
pub mod state;

use crate::js_host::{list_modyuls, run_modyul_trigger, update_modyul_ctx, JsHostBridge};
use crate::plugins::llm::{check_health, stream_local_llm};
use crate::plugins::{
    PluginCallContext, PluginInfo, PluginRegistry, SharedPluginRegistry,
};
use crate::state::AppState;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tokio::sync::RwLock;

#[derive(Default)]
pub struct ToggleGuard(Mutex<Option<Instant>>);

fn show_and_focus_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit("launcher://focus-input", ());
    }
}

fn open_in_mode(app: &AppHandle, target_mode: &str) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let is_visible = win.is_visible().unwrap_or(false);
        let is_focused = win.is_focused().unwrap_or(false);

        if is_visible && is_focused {
            let _ = app.emit("launcher://hotkey-mode", target_mode);
        } else {
            show_and_focus_main(app);
            let _ = app.emit("launcher://set-mode", target_mode);
        }
    }
    Ok(())
}

#[tauri::command]
fn start_window_drag(window: tauri::Window) -> Result<(), String> {
    window.start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
fn hide_launcher(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    Ok(())
}

#[tauri::command]
fn toggle_launcher(app: AppHandle, guard: State<'_, ToggleGuard>) -> Result<(), String> {
    {
        let mut last = guard.0.lock().map_err(|e| e.to_string())?;
        let now = Instant::now();
        if let Some(prev) = *last {
            if now.duration_since(prev) < Duration::from_millis(180) {
                return Ok(());
            }
        }
        *last = Some(now);
    }

    if let Some(win) = app.get_webview_window("main") {
        let is_visible = win.is_visible().unwrap_or(false);
        let is_focused = win.is_focused().unwrap_or(false);
        if is_visible && is_focused {
            let _ = win.hide();
        } else {
            show_and_focus_main(&app);
        }
    }
    Ok(())
}

#[tauri::command]
fn complete_splash(app: AppHandle) -> Result<(), String> {
    show_and_focus_main(&app);
    if let Some(splash_win) = app.get_webview_window("splash") {
        let _ = splash_win.close();
    }
    Ok(())
}

#[tauri::command]
fn open_devtools(app: AppHandle) -> Result<(), String> {
    #[cfg(debug_assertions)]
    if let Some(win) = app.get_webview_window("main") {
        win.open_devtools();
    }
    Ok(())
}

#[tauri::command]
async fn open_webview_window(
    app: AppHandle,
    label: Option<String>,
    title: Option<String>,
    url: String,
    width: Option<f64>,
    height: Option<f64>,
) -> Result<(), String> {
    let win_label = label
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "webview_popup".to_string());

    println!("[open_webview_window] start label={win_label} url={url}");

    let parsed_url: tauri::Url = url.parse().map_err(|e| {
        let msg = format!("Invalid URL '{url}': {e}");
        eprintln!("[open_webview_window] {msg}");
        msg
    })?;

    let w = width.unwrap_or(980.0);
    let h = height.unwrap_or(700.0);
    let win_title = title.unwrap_or_else(|| "XCT Browser".to_string());

    let profile_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Failed to resolve app data dir: {e}"))?
        .join("webview_profiles")
        .join(&win_label);

    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let app_for_ui = app.clone();
    let label_for_ui = win_label.clone();
    let title_for_ui = win_title.clone();
    let url_for_ui = parsed_url.clone();

    app.run_on_main_thread(move || {
        let res = (|| -> Result<(), String> {
            if let Some(existing) = app_for_ui.get_webview_window(&label_for_ui) {
                println!("[open_webview_window] reusing existing window '{label_for_ui}'");
                if let Err(e) = existing.navigate(url_for_ui) {
                    eprintln!("[open_webview_window] navigate error: {e}");
                }
                if let Err(e) = existing.set_title(&title_for_ui) {
                    eprintln!("[open_webview_window] set_title error: {e}");
                }
                if let Err(e) = existing.unminimize() {
                    eprintln!("[open_webview_window] unminimize error: {e}");
                }
                if let Err(e) = existing.show() {
                    eprintln!("[open_webview_window] show error: {e}");
                }
                if let Err(e) = existing.set_focus() {
                    eprintln!("[open_webview_window] set_focus error: {e}");
                }
                println!("[open_webview_window] reused window ready");
                return Ok(());
            }

            println!(
                "[open_webview_window] building new window '{label_for_ui}' ({w}x{h})..."
            );

            let built = tauri::WebviewWindowBuilder::new(
                &app_for_ui,
                &label_for_ui,
                tauri::WebviewUrl::External(url_for_ui),
            )
            .title(title_for_ui)
            .inner_size(w, h)
            .min_inner_size(420.0, 300.0)
            .background_color(tauri::window::Color(27, 31, 28, 255))
            .data_directory(profile_dir)
            .decorations(true)
            .resizable(true)
            .on_page_load(|window, payload| {
                println!(
                    "[webview:{}] event={:?} url={}",
                    window.label(),
                    payload.event(),
                    payload.url()
                );
            })
            .build();

            match built {
                Ok(_win) => {
                    println!("[open_webview_window] build succeeded for '{label_for_ui}'");
                    Ok(())
                }
                Err(e) => {
                    let msg = format!("Failed to open webview window '{label_for_ui}': {e}");
                    eprintln!("[open_webview_window] {msg}");
                    Err(msg)
                }
            }
        })();

        let _ = tx.send(res);
    })
    .map_err(|e| format!("Failed to schedule UI task: {e}"))?;

    rx.await
        .map_err(|_| "Window creation task dropped before completing".to_string())?
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let parsed: tauri::Url = url.parse().map_err(|e| format!("Invalid URL: {e}"))?;
    let scheme = parsed.scheme().to_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(format!("Unsupported URL scheme '{scheme}'."));
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(parsed.as_str())
            .spawn()
            .map_err(|e| format!("Failed to open URL: {e}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(parsed.as_str())
            .spawn()
            .map_err(|e| format!("Failed to open URL: {e}"))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(parsed.as_str())
            .spawn()
            .map_err(|e| format!("Failed to open URL: {e}"))?;
    }

    Ok(())
}

#[tauri::command]
async fn list_plugins(
    registry: State<'_, SharedPluginRegistry>,
) -> Result<Vec<PluginInfo>, String> {
    let guard = registry.read().await;
    Ok(guard.list_plugins())
}

#[tauri::command]
async fn set_plugin_enabled(
    registry: State<'_, SharedPluginRegistry>,
    plugin_id: String,
    enabled: bool,
) -> Result<(), String> {
    let mut guard = registry.write().await;
    guard.set_plugin_enabled(&plugin_id, enabled)
}

#[tauri::command]
async fn set_all_plugins_enabled(
    registry: State<'_, SharedPluginRegistry>,
    enabled: bool,
) -> Result<(), String> {
    let mut guard = registry.write().await;
    guard.set_all_plugins_enabled(enabled)
}

#[tauri::command]
async fn reload_plugins(
    app: AppHandle,
    registry: State<'_, SharedPluginRegistry>,
) -> Result<(), String> {
    {
        let mut guard = registry.write().await;
        guard.load_all(&app).await?;
    }

    if let Some(bridge) = app.try_state::<JsHostBridge>() {
        let bridge = bridge.inner().clone();
        let _ = bridge.reload_modyuls().await?;
    }

    Ok(())
}

#[tauri::command]
async fn set_modyul_enabled(
    bridge: State<'_, JsHostBridge>,
    modyul_id: String,
    enabled: bool,
) -> Result<(), String> {
    bridge.set_modyul_enabled(&modyul_id, enabled).await
}

#[tauri::command]
async fn set_launcher_height(app: AppHandle, height: f64) -> Result<(), String> {
    let clamped = height.clamp(44.0, 900.0);
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let app_for_ui = app.clone();

    app.run_on_main_thread(move || {
        let res = (|| -> Result<(), String> {
            let Some(win) = app_for_ui.get_webview_window("main") else {
                return Ok(());
            };
            let current_size = win
                .outer_size()
                .map_err(|e| format!("Failed to read window size: {e}"))?;
            let width = current_size.width as f64;
            win.set_size(tauri::Size::Logical(tauri::LogicalSize::new(
                width, clamped,
            )))
            .map_err(|e| format!("Failed to resize window: {e}"))?;
            Ok(())
        })();
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Failed to schedule resize: {e}"))?;

    rx.await
        .map_err(|_| "Resize task dropped before completing".to_string())?
}

#[tauri::command]
async fn run_plugin_command(
    app: AppHandle,
    registry: State<'_, SharedPluginRegistry>,
    run_id: String,
    command_line: String,
    cwd: Option<String>,
) -> Result<(), String> {
    let tokens = shlex::split(command_line.trim())
        .ok_or_else(|| "Malformed quotes in command".to_string())?;
    let Some((prog, args)) = tokens.split_first() else {
        return Ok(());
    };

    let plugin = {
        let guard = registry.read().await;
        if prog.eq_ignore_ascii_case("help") {
            if let Some(topic) = args.first() {
                let matched_plugin = guard
                    .find_plugin_by_command_or_id(topic)
                    .map(|p| (p.invocation(), p.help()));

                if let Some((inv, h)) = matched_plugin {
                    let _ = app.emit(
                        "shell://chunk",
                        crate::plugins::PluginOutputChunk {
                            run_id: run_id.clone(),
                            stream: "stdout".into(),
                            line: h.detailed,
                        },
                    );
                    let flags = if inv.allowed_flags.is_empty() {
                        "-".to_string()
                    } else {
                        inv.allowed_flags.join(", ")
                    };
                    let aliases = if inv.aliases.is_empty() {
                        "-".to_string()
                    } else {
                        inv.aliases.join(", ")
                    };
                    let _ = app.emit(
                        "shell://chunk",
                        crate::plugins::PluginOutputChunk {
                            run_id: run_id.clone(),
                            stream: "stdout".into(),
                            line: format!(
                                "Usage: {} | Aliases: {} | Flags: {} | Examples: {}",
                                inv.usage,
                                aliases,
                                flags,
                                inv.examples.join(", ")
                            ),
                        },
                    );
                } else if let Some(bridge) = app.try_state::<JsHostBridge>() {
                    let bridge = bridge.inner().clone();
                    let topic_lower = topic.to_lowercase();
                    let bare_id = topic_lower.strip_prefix("modyul:").unwrap_or(&topic_lower);

                    let matched_modyul = bridge.list_modyuls().await.ok().and_then(|list| {
                        list.into_iter().find(|m| {
                            m.id.eq_ignore_ascii_case(bare_id)
                                || m.triggers.iter().any(|t| t.eq_ignore_ascii_case(topic))
                        })
                    });

                    if let Some(m) = matched_modyul {
                        let _ = app.emit(
                            "shell://chunk",
                            crate::plugins::PluginOutputChunk {
                                run_id: run_id.clone(),
                                stream: "stdout".into(),
                                line: m.help.detailed,
                            },
                        );
                        let flags = if m.invocation.allowed_flags.is_empty() {
                            "-".to_string()
                        } else {
                            m.invocation.allowed_flags.join(", ")
                        };
                        let aliases = if m.invocation.aliases.is_empty() {
                            "-".to_string()
                        } else {
                            m.invocation.aliases.join(", ")
                        };
                        let _ = app.emit(
                            "shell://chunk",
                            crate::plugins::PluginOutputChunk {
                                run_id: run_id.clone(),
                                stream: "stdout".into(),
                                line: format!(
                                    "Triggers: {} | Usage: {} | Aliases: {} | Flags: {} | Examples: {}",
                                    m.triggers.join(", "),
                                    m.invocation.usage,
                                    aliases,
                                    flags,
                                    m.invocation.examples.join(", ")
                                ),
                            },
                        );
                    } else {
                        let _ = app.emit(
                            "shell://chunk",
                            crate::plugins::PluginOutputChunk {
                                run_id: run_id.clone(),
                                stream: "stderr".into(),
                                line: format!("No help found for '{topic}'."),
                            },
                        );
                    }
                } else {
                    let _ = app.emit(
                        "shell://chunk",
                        crate::plugins::PluginOutputChunk {
                            run_id: run_id.clone(),
                            stream: "stderr".into(),
                            line: format!("No help found for '{topic}'."),
                        },
                    );
                }
            } else {
                let plugin_lines: Vec<String> = guard
                    .list_plugins()
                    .into_iter()
                    .map(|p| {
                        let status = if p.enabled { "on" } else { "off" };
                        let cmds = if p.commands.is_empty() {
                            "-".to_string()
                        } else {
                            p.commands.join(", ")
                        };
                        format!("[{status}] ({cmds}) — {}", p.help.short)
                    })
                    .collect();

                for line in plugin_lines {
                    let _ = app.emit(
                        "shell://chunk",
                        crate::plugins::PluginOutputChunk {
                            run_id: run_id.clone(),
                            stream: "stdout".into(),
                            line,
                        },
                    );
                }

                if let Some(bridge) = app.try_state::<JsHostBridge>() {
                    let bridge = bridge.inner().clone();
                    if let Ok(modyuls) = bridge.list_modyuls().await {
                        for m in modyuls {
                            let status = if m.enabled { "on" } else { "off" };
                            let triggers = if m.triggers.is_empty() {
                                "-".to_string()
                            } else {
                                m.triggers.join(", ")
                            };
                            let _ = app.emit(
                                "shell://chunk",
                                crate::plugins::PluginOutputChunk {
                                    run_id: run_id.clone(),
                                    stream: "stdout".into(),
                                    line: format!(
                                        "[{status}] [modyul:{}] ({triggers}) — {}",
                                        m.id, m.invocation.usage
                                    ),
                                },
                            );
                        }
                    }
                }
            }

            let _ = app.emit(
                "shell://done",
                crate::plugins::PluginOutputDone {
                    run_id,
                    code: Some(0),
                },
            );
            return Ok(());
        }

        guard.resolve_command(prog)
    };

    let Some(plugin) = plugin else {
        if let Some(bridge) = app.try_state::<JsHostBridge>() {
            let json_args: Vec<serde_json::Value> = args
                .iter()
                .map(|s| serde_json::Value::String(s.clone()))
                .collect();

            if !bridge.is_trigger_enabled(prog).await {
                return Err(format!("Modyul for trigger '{prog}' is disabled."));
            }

            match bridge.trigger(prog, json_args).await {
                Ok(val) => {
                    let line = match val {
                        serde_json::Value::String(s) => s,
                        other => other.to_string(),
                    };
                    let _ = app.emit(
                        "shell://chunk",
                        crate::plugins::PluginOutputChunk {
                            run_id: run_id.clone(),
                            stream: "stdout".into(),
                            line,
                        },
                    );
                    let _ = app.emit(
                        "shell://done",
                        crate::plugins::PluginOutputDone {
                            run_id,
                            code: Some(0),
                        },
                    );
                    return Ok(());
                }
                Err(err) => {
                    return Err(format!(
                        "Command '{prog}' is unavailable in plugins or modyuls ({err})."
                    ));
                }
            }
        }

        return Err(format!(
            "Command '{prog}' is unavailable or its plugin is disabled. Type 'help' or 'plugins'."
        ));
    };

    let ctx = {
        let guard = registry.read().await;
        guard.context_for(&app, plugin.as_ref())
    };

    let call_ctx = PluginCallContext {
        run_id,
        raw_input: command_line,
        mode: "plugin".to_string(),
        cwd,
    };

    plugin.on_call(args, &ctx, &call_ctx).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let plugin_registry: SharedPluginRegistry = Arc::new(RwLock::new(PluginRegistry::default()));
    let registry_for_setup = plugin_registry.clone();
    let registry_for_exit = plugin_registry.clone();

    let app = tauri::Builder::default()
        .manage(AppState::default())
        .manage(ToggleGuard::default())
        .manage(plugin_registry)
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let alt_x = Shortcut::new(Some(Modifiers::ALT), Code::KeyX);
                    let alt_a = Shortcut::new(Some(Modifiers::ALT), Code::KeyA);

                    if event.state() == ShortcutState::Pressed {
                        if shortcut == &alt_x {
                            let _ = open_in_mode(app, "shell");
                        } else if shortcut == &alt_a {
                            let _ = open_in_mode(app, "ai");
                        }
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            let reg_handle = registry_for_setup.clone();

            let modyuls_dir = crate::js_host::find_project_root().join("modyuls");

            let js_handle = handle.clone();
            let modyuls_dir_clone = modyuls_dir.clone();
            tauri::async_runtime::spawn(async move {
                match JsHostBridge::spawn(js_handle.clone(), modyuls_dir_clone).await {
                    Ok(bridge) => {
                        let _ = bridge.lifecycle("initialize").await;
                        js_handle.manage(bridge);
                    }
                    Err(e) => {
                        eprintln!("Failed to start JS modyul host: {e}");
                    }
                }
            });

            let mut reg = PluginRegistry::new(&handle)?;
            let _ = reg.set_plugin_enabled("shell", false);
            let reg_arc = Arc::new(RwLock::new(reg));
            {
                let reg_clone = reg_arc.clone();
                let handle_clone = handle.clone();
                let target_shared = reg_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let mut r = reg_clone.write().await;
                    let _ = r.load_all(&handle_clone).await;
                    let snapshot = std::mem::take(&mut *r);
                    drop(r);
                    let mut shared_guard = target_shared.write().await;
                    *shared_guard = snapshot;
                });
            }

            #[cfg(desktop)]
            {
                let alt_x = Shortcut::new(Some(Modifiers::ALT), Code::KeyX);
                let alt_a = Shortcut::new(Some(Modifiers::ALT), Code::KeyA);
                let _ = app.global_shortcut().register(alt_x);
                let _ = app.global_shortcut().register(alt_a);

                let show_item =
                    MenuItem::with_id(app, "toggle", "Toggle XCT (Alt+X)", true, None::<&str>)?;
                let quit_item = MenuItem::with_id(app, "quit", "Quit XCT", true, None::<&str>)?;
                let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

                let mut tray_builder = TrayIconBuilder::new()
                    .menu(&tray_menu)
                    .show_menu_on_left_click(false)
                    .tooltip("eXeCuTe / XCT Launcher")
                    .on_menu_event(|app, event| match event.id().as_ref() {
                        "toggle" => {
                            let _ = open_in_mode(app, "shell");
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
                            let _ = open_in_mode(tray.app_handle(), "shell");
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
            start_window_drag,
            hide_launcher,
            toggle_launcher,
            complete_splash,
            open_devtools,
            open_webview_window,
            open_external_url,
            check_health,
            stream_local_llm,
            list_plugins,
            set_plugin_enabled,
            set_all_plugins_enabled,
            reload_plugins,
            run_plugin_command,
            run_modyul_trigger,
            update_modyul_ctx,
            list_modyuls,
            set_modyul_enabled,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(move |app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            let reg = registry_for_exit.clone();
            let handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                let guard = reg.read().await;
                guard.exit_all(&handle).await;
            });

            if let Some(bridge) = app_handle.try_state::<JsHostBridge>() {
                let bridge = bridge.inner().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = bridge.lifecycle("wrap_up").await;
                    let _ = bridge.lifecycle("xct_exit").await;
                });
            }
        }
    });
}