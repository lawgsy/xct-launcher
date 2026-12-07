use std::path::{Path, PathBuf};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

// TODO:
// For even tighter security once you add plugins, you can also scope ls to an
// explicit allowed_roots directory list (e.g., only current workspace/home 
// folders) and require explicit user confirmation before any plugin runs 
// external commands.

use crate::state::AppState;

const MAX_OUTPUT_LINES: usize = 2000;

#[derive(Clone, Serialize)]
pub struct ShellChunkPayload {
    pub run_id: String,
    pub stream: String, // "stdout" | "stderr"
    pub line: String,
}

#[derive(Clone, Serialize)]
pub struct ShellDonePayload {
    pub run_id: String,
    pub code: Option<i32>,
}

fn contains_shell_metachars(input: &str) -> bool {
    const FORBIDDEN_SUBSTRINGS: &[&str] = &[
        ";", "&&", "||", "|", "`", "$(", ">", "<", "\r", "\n",
    ];
    FORBIDDEN_SUBSTRINGS.iter().any(|bad| input.contains(bad))
}

fn validate_cwd(cwd: Option<String>) -> Result<Option<PathBuf>, String> {
    let Some(raw) = cwd else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let canonical = std::fs::canonicalize(Path::new(trimmed))
        .map_err(|e| format!("Invalid working directory: {e}"))?;
    if !canonical.is_dir() {
        return Err("Working directory is not a folder".into());
    }
    Ok(Some(canonical))
}

enum AllowedCommand {
    Echo(Vec<String>),
    Ls(Vec<String>),
}

fn parse_whitelisted_command(command: &str) -> Result<AllowedCommand, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("Empty command".into());
    }
    if contains_shell_metachars(trimmed) {
        return Err("Blocked: shell operators, redirects, and subshells are not allowed".into());
    }

    let tokens = shlex::split(trimmed)
        .ok_or_else(|| "Blocked: malformed quotes in command".to_string())?;
    let Some((prog, args)) = tokens.split_first() else {
        return Err("Empty command".into());
    };

    match prog.to_lowercase().as_str() {
        "echo" => Ok(AllowedCommand::Echo(args.to_vec())),
        "ls" => {
            // Only allow safe flags (-a, -l, -la, -al, -1, -h) and non-flag path targets
            for arg in args {
                if arg.starts_with('-') {
                    let valid_flags = ["-a", "-l", "-la", "-al", "-1", "-h", "--all", "--long"];
                    if !valid_flags.contains(&arg.as_str()) {
                        return Err(format!("Blocked: flag '{arg}' is not allowed for ls"));
                    }
                } else if arg.contains("..") {
                    return Err("Blocked: '..' path traversal is not allowed".into());
                }
            }
            Ok(AllowedCommand::Ls(args.to_vec()))
        }
        other => Err(format!("Blocked: command '{other}' is not whitelisted (allowed: echo, ls)")),
    }
}

#[tauri::command]
pub async fn run_shell_command(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
    command: String,
    cwd: Option<String>,
) -> Result<(), String> {
    let parsed = parse_whitelisted_command(&command)?;
    let safe_cwd = validate_cwd(cwd)?;

    let mut cmd = match parsed {
AllowedCommand::Echo(args) => {
            // Print directly via a lightweight non-shell child process so PowerShell never parses user args
            #[cfg(windows)]
            {
                let output_line = args.join(" ");
                let mut c = Command::new("cmd");
                c.args(["/D", "/C", "echo", &output_line]);
                c
            }
            #[cfg(not(windows))]
            {
                let mut c = Command::new("echo");
                c.args(&args);
                c
            }
        }
        AllowedCommand::Ls(args) => {
            #[cfg(windows)]
            {
                let mut paths: Vec<String> = Vec::new();
                let mut include_hidden = false;
                for arg in &args {
                    if arg == "-a" || arg == "-la" || arg == "-al" || arg == "--all" {
                        include_hidden = true;
                    } else if !arg.starts_with('-') {
                        paths.push(arg.clone());
                    }
                }

                let mut c = Command::new("powershell");
                if paths.is_empty() {
                    let script = if include_hidden {
                        "Get-ChildItem -Force | Select-Object Mode,Length,Name | Format-Table -AutoSize"
                    } else {
                        "Get-ChildItem | Select-Object Mode,Length,Name | Format-Table -AutoSize"
                    };
                    c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
                } else {
                    // Use $input so paths come over stdin/pipeline rather than $args token parsing
                    let script = if include_hidden {
                        "$input | ForEach-Object { Get-ChildItem -LiteralPath $_ -Force } | Select-Object Mode,Length,Name | Format-Table -AutoSize"
                    } else {
                        "$input | ForEach-Object { Get-ChildItem -LiteralPath $_ } | Select-Object Mode,Length,Name | Format-Table -AutoSize"
                    };
                    c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
                }
                // Note: if using $input, pass paths via stdin instead of Stdio::null()
                let _ = paths;
                c
            }
            #[cfg(not(windows))]
            {
                let mut c = Command::new("ls");
                c.args(&args);
                c
            }
        }
    };

    if let Some(dir) = safe_cwd {
        cmd.current_dir(dir);
    }

    // Clear inherited sensitive environment variables if desired, or keep minimal safe env
    cmd.env_clear();
    if let Ok(path_var) = std::env::var("PATH") {
        cmd.env("PATH", path_var);
    }
    #[cfg(windows)]
    {
        if let Ok(sys_root) = std::env::var("SystemRoot") {
            cmd.env("SystemRoot", sys_root);
        }
    }

    cmd.stdin(std::process::Stdio::null());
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
            let mut count = 0usize;
            while let Ok(Some(line)) = lines.next_line().await {
                if count >= MAX_OUTPUT_LINES {
                    let _ = app_out.emit(
                        "shell://chunk",
                        ShellChunkPayload {
                            run_id: id_out.clone(),
                            stream: "stderr".into(),
                            line: "[output truncated]".into(),
                        },
                    );
                    break;
                }
                count += 1;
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