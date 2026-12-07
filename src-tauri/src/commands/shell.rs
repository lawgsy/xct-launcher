use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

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

pub struct CommandHelpSpec {
    pub name: &'static str,
    pub summary: &'static str,
    pub usage: &'static str,
    pub allowed_flags: &'static [&'static str],
#[allow(dead_code)]    pub literal_args: &'static str,
    pub examples: &'static [&'static str],
}

const COMMAND_SPECS: &[CommandHelpSpec] = &[
    CommandHelpSpec {
        name: "help",
        summary: "Show allowed commands, usage, and permitted flags",
        usage: "help [command]",
        allowed_flags: &["none"],
        literal_args: "optional [command] name (no '--' terminator needed)",
        examples: &["help", "help ls", "help echo"],
    },
    CommandHelpSpec {
        name: "echo",
        summary: "Print text safely without shell expansion",
        usage: "echo [-n] [--] <text...>",
        allowed_flags: &["-n"],
        literal_args: "<text...> tokens (use '--' before text starting with '-')",
        examples: &["echo hello world", "echo -n no trailing newline", "echo -- -literal-dash"],
    },
    CommandHelpSpec {
        name: "ls",
        summary: "List directory entries (no path traversal or shell operators)",
        usage: "ls [-a] [-l] [-1] [-h] [--all] [--long] [--] [path...]",
        allowed_flags: &["-a", "-l", "-1", "-h", "--all", "--long"],
        literal_args: "[path...] relative/allowed targets (use '--' before paths starting with '-')",
        examples: &["ls", "ls -la", "ls src", "ls -- -weird-dir"],
    },

    CommandHelpSpec {
        name: "clear",
        summary: "Clear the output pane",
        usage: "clear",
        allowed_flags: &["none"],
        literal_args: "none",
        examples: &["clear"],
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedCommand {
    program: String,
    flags: Vec<String>,
    positional: Vec<String>,
}

enum AllowedCommand {
    Help(Option<String>),
    Echo {
        no_newline: bool,
        args: Vec<String>,
    },
    Ls {
        include_hidden: bool,
        long_format: bool,
        one_per_line: bool,
        paths: Vec<String>,
    },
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
        return Err("Working directory is not a folder".to_string());
    }
    Ok(Some(canonical))
}

fn parse_with_allowed_flags(
    tokens: &[String],
    allowed_short: &[char],
    allowed_long: &[&str],
) -> Result<ParsedCommand, String> {
    let Some((prog, rest)) = tokens.split_first() else {
        return Err("Empty command".to_string());
    };

    let mut flags = Vec::new();
    let mut positional = Vec::new();
    let mut end_of_flags = false;

    for token in rest {
        if end_of_flags {
            positional.push(token.clone());
            continue;
        }

        if token == "--" {
            end_of_flags = true;
            continue;
        }

        if let Some(long_name) = token.strip_prefix("--") {
            if long_name.is_empty() {
                return Err("Blocked: invalid flag '--'".to_string());
            }
            if !allowed_long.contains(&long_name) {
                return Err(format!(
                    "Blocked: flag '--{long_name}' is not allowed for '{prog}'"
                ));
            }
            flags.push(format!("--{long_name}"));
            continue;
        }

        if let Some(short_chars) = token.strip_prefix('-') {
            if short_chars.is_empty() {
                return Err("Blocked: invalid flag '-'".to_string());
            }
            for ch in short_chars.chars() {
                if !allowed_short.contains(&ch) {
                    return Err(format!(
                        "Blocked: flag '-{ch}' is not allowed for '{prog}'"
                    ));
                }
                flags.push(format!("-{ch}"));
            }
            continue;
        }

        positional.push(token.clone());
    }

    Ok(ParsedCommand {
        program: prog.to_lowercase(),
        flags,
        positional,
    })
}

fn parse_whitelisted_command(command: &str) -> Result<AllowedCommand, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("Empty command".to_string());
    }
    if contains_shell_metachars(trimmed) {
        return Err("Blocked: shell operators, redirects, and subshells are not allowed".to_string());
    }

    let tokens = shlex::split(trimmed)
        .ok_or_else(|| "Blocked: malformed quotes in command".to_string())?;
    let prog = tokens
        .first()
        .ok_or_else(|| "Empty command".to_string())?
        .to_lowercase();

    match prog.as_str() {
        "help" => {
            let parsed = parse_with_allowed_flags(&tokens, &[], &[])?;
            if parsed.positional.len() > 1 {
                return Err("Usage: help [command]".to_string());
            }
            Ok(AllowedCommand::Help(parsed.positional.into_iter().next()))
        }
        "echo" => {
            let parsed = parse_with_allowed_flags(&tokens, &['n'], &[])?;
            let no_newline = parsed.flags.iter().any(|f| f == "-n");
            Ok(AllowedCommand::Echo {
                no_newline,
                args: parsed.positional,
            })
        }
        "ls" => {
            let parsed = parse_with_allowed_flags(
                &tokens,
                &['a', 'l', '1', 'h'],
                &["all", "long"],
            )?;

            let mut include_hidden = false;
            let mut long_format = false;
            let mut one_per_line = false;

            for flag in &parsed.flags {
                match flag.as_str() {
                    "-a" | "--all" => include_hidden = true,
                    "-l" | "--long" => long_format = true,
                    "-1" => one_per_line = true,
                    "-h" => {} // human-readable sizes
                    other => return Err(format!("Blocked: flag '{other}' is not allowed for ls")),
                }
            }

            for path_arg in &parsed.positional {
                if path_arg.contains("..") {
                    return Err("Blocked: '..' path traversal is not allowed".to_string());
                }
            }

            Ok(AllowedCommand::Ls {
                include_hidden,
                long_format,
                one_per_line,
                paths: parsed.positional,
            })
        }
        other => Err(format!(
            "Blocked: command '{other}' is not whitelisted (allowed: help, echo, ls)"
        )),
    }
}

fn format_general_help() -> Vec<String> {
    let mut lines = vec![
        "Allowed commands (**strict whitelist** — shell operators are blocked):".to_string(),
        String::new(),
    ];

    for spec in COMMAND_SPECS {
        lines.push(format!("  **{:<8}** {}", spec.name, spec.summary));
        lines.push(format!("           usage: {}", spec.usage));
    }

    lines.push(String::new());
    lines.push("Type '**help <command>**' for flags, literal args, and examples.".to_string());
    lines
}

fn format_command_help(target: &str) -> Result<Vec<String>, String> {
    let key = target.to_lowercase();
    let Some(spec) = COMMAND_SPECS.iter().find(|c| c.name == key) else {
        return Err(format!(
            "No help entry for '{target}'. Run 'help' to see allowed commands."
        ));
    };

    let mut lines = vec![
        format!("{} — {}", spec.name, spec.summary),
        format!("  Usage:         {}", spec.usage),
        format!("  Allowed flags: {}", spec.allowed_flags.join(", ")),
        "  Examples:".to_string(),
    ];

    for ex in spec.examples {
        lines.push(format!("    {ex}"));
    }

    Ok(lines)
}

fn emit_help_output(app: &AppHandle, run_id: &str, topic: Option<&str>) -> Result<(), String> {
    let lines = match topic {
        None => format_general_help(),
        Some(cmd_name) => format_command_help(cmd_name)?,
    };

    for line in lines {
        let _ = app.emit(
            "shell://chunk",
            ShellChunkPayload {
                run_id: run_id.to_string(),
                stream: "stdout".to_string(),
                line,
            },
        );
    }

    let _ = app.emit(
        "shell://done",
        ShellDonePayload {
            run_id: run_id.to_string(),
            code: Some(0),
        },
    );

    Ok(())
}

fn emit_echo_output(
    app: &AppHandle,
    run_id: &str,
    no_newline: bool,
    args: &[String],
) -> Result<(), String> {
    let text = args.join(" ");
    let line = if no_newline {
        format!("{text} [no newline]")
    } else {
        text
    };

    let _ = app.emit(
        "shell://chunk",
        ShellChunkPayload {
            run_id: run_id.to_string(),
            stream: "stdout".to_string(),
            line,
        },
    );

    let _ = app.emit(
        "shell://done",
        ShellDonePayload {
            run_id: run_id.to_string(),
            code: Some(0),
        },
    );

    Ok(())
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
        AllowedCommand::Help(topic) => {
            return emit_help_output(&app, &run_id, topic.as_deref());
        }
        AllowedCommand::Echo { no_newline, args } => {
            return emit_echo_output(&app, &run_id, no_newline, &args);
        }
        AllowedCommand::Ls {
            include_hidden,
            long_format,
            one_per_line,
            paths,
        } => {
            #[cfg(windows)]
            {
                let target_paths = if paths.is_empty() {
                    vec![".".to_string()]
                } else {
                    paths
                };
                let quoted_paths = target_paths
                    .iter()
                    .map(|p| format!("'{}'", p.replace('\'', "''")))
                    .collect::<Vec<_>>()
                    .join(", ");

                let force_part = if include_hidden { " -Force" } else { "" };
                let format_part = if one_per_line {
                    " | Select-Object -ExpandProperty Name"
                } else if long_format {
                    " | Select-Object Mode,LastWriteTime,Length,Name | Format-Table -AutoSize"
                } else {
                    " | Select-Object Mode,Length,Name | Format-Table -AutoSize"
                };

                let script = format!(
                    "Get-ChildItem -LiteralPath @({quoted_paths}){force_part}{format_part}"
                );

                let mut c = Command::new("powershell");
                c.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
                c
            }

            #[cfg(not(windows))]
            {
                let mut c = Command::new("ls");
                if include_hidden {
                    c.arg("-a");
                }
                if long_format {
                    c.arg("-l");
                }
                if one_per_line {
                    c.arg("-1");
                }
                if !paths.is_empty() {
                    c.arg("--");
                    c.args(&paths);
                }
                c
            }
        }
    };

    if let Some(dir) = safe_cwd {
        cmd.current_dir(dir);
    }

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

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn process: {e}"))?;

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
                            stream: "stderr".to_string(),
                            line: "[output truncated]".to_string(),
                        },
                    );
                    break;
                }
                count += 1;
                let _ = app_out.emit(
                    "shell://chunk",
                    ShellChunkPayload {
                        run_id: id_out.clone(),
                        stream: "stdout".to_string(),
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
                        stream: "stderr".to_string(),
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
        child
            .kill()
            .await
            .map_err(|e| format!("Failed to kill process: {e}"))?;
    }
    Ok(())
}