use crate::plugins::{HelpSpec, InvocationSpec};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
pub use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{oneshot, Mutex, RwLock};

fn default_modyul_enabled() -> bool {
    true
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ModyulInfo {
    pub id: String,
    pub triggers: Vec<String>,
    pub invocation: InvocationSpec,
    pub help: HelpSpec,
    #[serde(default = "default_modyul_enabled")]
    pub enabled: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(tag = "type")]
enum NodeMessage {
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "response")]
    Response {
        id: String,
        ok: bool,
        result: Option<Value>,
        error: Option<String>,
    },
    #[serde(rename = "event")]
    Event {
        #[serde(rename = "modyulId")]
        modyul_id: String,
        event: String,
        payload: Value,
    },
    #[serde(rename = "log")]
    Log {
        #[serde(rename = "modyulId")]
        modyul_id: String,
        level: String,
        msg: String,
        meta: Option<Value>,
    },
    #[serde(rename = "error")]
    Error { error: String },
}

#[derive(Clone)]
pub struct JsHostBridge {
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>>,
    next_id: Arc<AtomicU64>,
    disabled_ids: Arc<RwLock<HashSet<String>>>,
}

pub fn find_project_root() -> PathBuf {
    let mut candidates = Vec::new();

    #[cfg(debug_assertions)]
    {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(parent) = manifest_dir.parent() {
            candidates.push(parent.to_path_buf());
        }
        candidates.push(manifest_dir);
    }

    if let Ok(cwd) = std::env::current_dir() {
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.to_path_buf());
        }
        candidates.push(cwd);
    }

    for dir in &candidates {
        if dir.join("host").is_dir() || dir.join("modyuls").is_dir() {
            return dir.clone();
        }
    }

    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("."))
}

fn resolve_host_script(app: &AppHandle, project_root: &Path) -> PathBuf {
    let filenames = ["modyul-manager.mjs", "modyul_manager.mjs"];
    let mut search_roots = Vec::new();

    if let Ok(res_dir) = app.path().resource_dir() {
        search_roots.push(res_dir);
    }
    search_roots.push(project_root.to_path_buf());
    search_roots.push(project_root.join("src-tauri"));

    for root in &search_roots {
        for name in filenames {
            let candidate = root.join("host").join(name);
            if candidate.exists() {
                return candidate;
            }
        }
    }

    project_root.join("host").join("modyul-manager.mjs")
}

impl JsHostBridge {
    pub async fn spawn(app: AppHandle, modyuls_dir: PathBuf) -> Result<Self, String> {
        let project_root = find_project_root();
        let host_script = resolve_host_script(&app, &project_root);

        println!(
            "[js-host] cwd={:?} project_root={:?} host_script={:?} exists={}",
            std::env::current_dir(),
            project_root,
            host_script,
            host_script.exists()
        );
        // let host_script = app
        //     .path()
        //     .resource_dir()
        //     .map(|d| d.join("host").join("modyul-manager.mjs"))
        //     .ok()
        //     .filter(|p| p.exists())
        //     .or_else(|| {
        //         std::env::current_dir()
        //             .ok()
        //             .map(|d| d.join("host").join("modyul-manager.mjs"))
        //             .filter(|p| p.exists())
        //     })
        //     .unwrap_or_else(|| PathBuf::from("../host/modyul-manager.mjs"));

        let mut child = Command::new("node")
            .arg(host_script)
            .env("XCT_MODYULS_DIR", modyuls_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn node host: {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to open node stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to open node stdout".to_string())?;
        let stderr = child.stderr.take();

        let bridge = Self {
            stdin: Arc::new(Mutex::new(stdin)),
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicU64::new(1)),
            disabled_ids: Arc::new(RwLock::new(HashSet::new())),
        };

        let pending_reader = bridge.pending.clone();
        let app_reader = app.clone();

        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if line.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<NodeMessage>(&line) {
                    Ok(NodeMessage::Ready) => {
                        let _ = app_reader.emit("xct://js-host-ready", json!({}));
                    }
                    Ok(NodeMessage::Response {
                        id,
                        ok,
                        result,
                        error,
                    }) => {
                        if let Some(tx) = pending_reader.lock().await.remove(&id) {
                            if ok {
                                let _ = tx.send(Ok(result.unwrap_or(Value::Null)));
                            } else {
                                let _ =
                                    tx.send(Err(error.unwrap_or_else(|| "Unknown error".into())));
                            }
                        }
                    }
                    Ok(NodeMessage::Event {
                        modyul_id,
                        event,
                        payload,
                    }) => {
                        // TODO: make this optional, useful debug info
                        if event == "view" {
                            let kind = payload.get("kind").and_then(|v| v.as_str()).unwrap_or("null");
                            let title = payload.get("title").and_then(|v| v.as_str()).unwrap_or("null");
                            println!("[modyul:{modyul_id}] {event}: {kind} - {title}");
                        } else {
                            println!("[modyul:{modyul_id}] {event}: {payload}");
                        }
                        let _ = app_reader.emit(
                            "xct://modyul-event",
                            json!({
                                "modyulId": modyul_id,
                                "event": event,
                                "payload": payload,
                            }),
                        );
                    }
                    Ok(NodeMessage::Log {
                        modyul_id,
                        level,
                        msg,
                        meta,
                    }) => {
                        let payload = json!({
                            "level": level,
                            "msg": msg,
                            "meta": meta,
                        });
                        let _ = app_reader.emit(
                            "xct://modyul-event",
                            json!({
                                "modyulId": modyul_id,
                                "event": "log",
                                "payload": payload,
                            }),
                        );
                    }
                    Ok(NodeMessage::Error { error }) => {
                        eprintln!("[js-host-error] {error}");
                    }
                    Err(e) => {
                        eprintln!("[js-host-parse-error] {e} | line={line}");
                    }
                }
            }
        });

        if let Some(stderr) = stderr {
            tauri::async_runtime::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    eprintln!("[node-stderr] {line}");
                }
            });
        }

        tauri::async_runtime::spawn(async move {
            let _ = child.wait().await;
        });

        Ok(bridge)
    }

    pub async fn send_cmd(
        &self,
        action: &str,
        mut extra: serde_json::Map<String, Value>,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let (tx, rx) = oneshot::channel();

        self.pending.lock().await.insert(id.clone(), tx);

        extra.insert("type".into(), Value::String("cmd".into()));
        extra.insert("id".into(), Value::String(id.clone()));
        extra.insert("action".into(), Value::String(action.into()));

        let mut payload = serde_json::to_string(&Value::Object(extra))
            .map_err(|e| format!("Serialize error: {e}"))?;
        payload.push('\n');

        {
            let mut guard = self.stdin.lock().await;
            guard
                .write_all(payload.as_bytes())
                .await
                .map_err(|e| format!("Write to node stdin failed: {e}"))?;
            guard
                .flush()
                .await
                .map_err(|e| format!("Flush node stdin failed: {e}"))?;
        }

        rx.await
            .map_err(|_| "Response channel dropped before reply".to_string())?
    }

    pub async fn trigger(&self, trigger: &str, args: Vec<Value>) -> Result<Value, String> {
        let mut map = serde_json::Map::new();
        map.insert("trigger".into(), Value::String(trigger.into()));
        map.insert("args".into(), Value::Array(args));
        self.send_cmd("trigger", map).await
    }

    pub async fn lifecycle(&self, hook: &str) -> Result<Value, String> {
        let mut map = serde_json::Map::new();
        map.insert("hook".into(), Value::String(hook.into()));
        self.send_cmd("lifecycle", map).await
    }

    pub async fn update_ctx(&self, patch: Value) -> Result<Value, String> {
        let mut map = serde_json::Map::new();
        map.insert("patch".into(), patch);
        self.send_cmd("update_ctx", map).await
    }

    pub async fn list_modyuls(&self) -> Result<Vec<ModyulInfo>, String> {
        let val = self
            .send_cmd("list_modyuls", serde_json::Map::new())
            .await?;
        serde_json::from_value(val).map_err(|e| format!("Failed parsing modyul list: {e}"))
    }

    // pub async fn set_modyul_enabled(&self, modyul_id: &str, enabled: bool) {
    //     let mut guard = self.disabled_ids.write().await;
    //     if enabled {
    //         guard.remove(modyul_id);
    //     } else {
    //         guard.insert(modyul_id.to_string());
    //     }
    // }
    pub async fn set_modyul_enabled(&self, modyul_id: &str, enabled: bool) -> Result<(), String> {
        let mut map = serde_json::Map::new();
        map.insert("modyulId".into(), Value::String(modyul_id.to_string()));
        map.insert("enabled".into(), Value::Bool(enabled));
        self.send_cmd("set_modyul_enabled", map).await?;

        let mut guard = self.disabled_ids.write().await;
        if enabled {
            guard.remove(modyul_id);
        } else {
            guard.insert(modyul_id.to_string());
        }
        Ok(())
    }

    pub async fn is_trigger_enabled(&self, trigger: &str) -> bool {
        let Ok(list) = self.list_modyuls().await else {
            return true;
        };
        !list
            .iter()
            .any(|m| m.triggers.iter().any(|t| t.eq_ignore_ascii_case(trigger)) && !m.enabled)
    }

    pub async fn is_modyul_enabled(&self, modyul_id: &str) -> bool {
        !self.disabled_ids.read().await.contains(modyul_id)
    }

    // pub async fn is_trigger_enabled(&self, trigger: &str) -> bool {
    //     let Ok(list) = self.list_modyuls().await else {
    //         return true;
    //     };
    //     let disabled = self.disabled_ids.read().await;
    //     !list.iter().any(|m| {
    //         m.triggers.iter().any(|t| t.eq_ignore_ascii_case(trigger))
    //             && (!m.enabled || disabled.contains(&m.id))
    //     })
    // }

    pub async fn list_modyuls_with_state(&self) -> Result<Vec<ModyulInfo>, String> {
        let mut list = self.list_modyuls().await?;
        let disabled = self.disabled_ids.read().await;
        for m in &mut list {
            m.enabled = m.enabled && !disabled.contains(&m.id);
        }
        Ok(list)
    }

    pub async fn reload_modyuls(&self) -> Result<Value, String> {
        self.send_cmd("reload", serde_json::Map::new()).await
    }
}

#[tauri::command]
pub async fn run_modyul_trigger(
    bridge: State<'_, JsHostBridge>,
    trigger: String,
    args: Option<Vec<Value>>,
) -> Result<Value, String> {
    bridge.trigger(&trigger, args.unwrap_or_default()).await
}

#[tauri::command]
pub async fn update_modyul_ctx(
    bridge: State<'_, JsHostBridge>,
    patch: Value,
) -> Result<Value, String> {
    bridge.update_ctx(patch).await
}

// #[tauri::command]
// pub async fn list_modyuls(
//     bridge: State<'_, JsHostBridge>,
// ) -> Result<Vec<ModyulInfo>, String> {
//     bridge.list_modyuls().await
// }
#[tauri::command]
pub async fn list_modyuls(bridge: State<'_, JsHostBridge>) -> Result<Vec<ModyulInfo>, String> {
    bridge.list_modyuls().await
}
