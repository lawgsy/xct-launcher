use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::state::AppState;

#[derive(Clone, Serialize)]
pub struct ShellChunkPayload {
    pub run_id: String,
    pub stream: String,
    pub line: String,
}

#[derive(Clone, Serialize)]
pub struct ShellDonePayload {
    pub run_id: String,
    pub code: Option<i32>,
}

#[tauri::command]
pub async fn run_shell_command(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
    command: String,
    cwd: Option<String>,
) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", &command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-lc", &command]);
        c
    };

    if let Some(dir) = cwd {
        if !dir.trim().is_empty() {
            cmd.current_dir(dir);
        }
    }

    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| format!("Failed to spawn process: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    {
        let mut procs = state.running_procs.lock().await;
        procs.insert(run_id.clone(), child);
    }

    let app_out = app.clone();
    let id_out = run_id.clone();
    let out_task = tokio::spawn(async move {
        if let Some(out) = stdout {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = app_out.emit(
                    "shell://chunk",
                    ShellChunkPayload {
                        run_id: id_out.clone(),
                        stream: "stdout".into(),
                        line,
                    },
                );
            }
        }
    });

    let app_err = app.clone();
    let id_err = run_id.clone();
    let err_task = tokio::spawn(async move {
        if let Some(err) = stderr {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = app_err.emit(
                    "shell://chunk",
                    ShellChunkPayload {
                        run_id: id_err.clone(),
                        stream: "stderr".into(),
                        line,
                    },
                );
            }
        }
    });

    let _ = tokio::join!(out_task, err_task);

    let exit_code = {
        let mut procs = state.running_procs.lock().await;
        if let Some(mut child_handle) = procs.remove(&run_id) {
            child_handle.wait().await.ok().and_then(|s| s.code())
        } else {
            None
        }
    };

    let _ = app.emit(
        "shell://done",
        ShellDonePayload {
            run_id,
            code: exit_code,
        },
    );

    Ok(())
}

#[tauri::command]
pub async fn cancel_shell_command(state: State<'_, AppState>, run_id: String) -> Result<(), String> {
    let mut procs = state.running_procs.lock().await;
    if let Some(mut child) = procs.remove(&run_id) {
        child.kill().await.map_err(|e| format!("Failed to kill process: {e}"))?;
    }
    Ok(())
}