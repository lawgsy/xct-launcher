use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const XCT_SYSTEM_PROMPT: &str = "\
You are the built-in assistant inside XCT (eXeCuTe), a keyboard-first launcher \
built with Tauri v2, Rust, and React/Vite by Rusty. \
Be concise, direct, and technical. \
Do not invent facts, user names, or placeholder values like '[Your Name]'. \
If something is not in the conversation or known context, say so plainly.";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String, // "system" | "user" | "assistant"
    pub content: String,
}

#[derive(Serialize)]
struct ChatCompletionRequest {
    model: String,
    messages: Vec<ChatMessage>,
    stream: bool,
    temperature: f32,
}

#[derive(Deserialize)]
struct StreamDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct StreamChoice {
    delta: StreamDelta,
}

#[derive(Deserialize)]
struct StreamChunk {
    choices: Vec<StreamChoice>,
}

#[derive(Clone, Serialize)]
pub struct LlmTokenPayload {
    pub request_id: String,
    pub delta: String,
}

#[derive(Clone, Serialize)]
pub struct LlmDonePayload {
    pub request_id: String,
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct HealthStatus {
    pub backend_ok: bool,
    pub llm_reachable: bool,
    pub endpoint: String,
    pub detail: String,
}

fn models_url_from_chat_url(endpoint_url: &str) -> String {
    let trimmed = endpoint_url.trim_end_matches('/');
    if let Some(prefix) = trimmed.strip_suffix("/chat/completions") {
        format!("{prefix}/models")
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/models")
    } else {
        format!("{trimmed}/v1/models")
    }
}

#[tauri::command]
pub async fn check_health(endpoint_url: Option<String>) -> HealthStatus {
    let chat_url = endpoint_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:11434/v1/chat/completions".to_string());
    let probe_url = models_url_from_chat_url(&chat_url);

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(900))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return HealthStatus {
                backend_ok: true,
                llm_reachable: false,
                endpoint: probe_url,
                detail: format!("Client init error: {e}"),
            };
        }
    };

    match client.get(&probe_url).send().await {
        Ok(resp) if resp.status().is_success() => HealthStatus {
            backend_ok: true,
            llm_reachable: true,
            endpoint: probe_url,
            detail: "Backend & LLM online".to_string(),
        },
        Ok(resp) => HealthStatus {
            backend_ok: true,
            llm_reachable: false,
            endpoint: probe_url,
            detail: format!("LLM returned HTTP {}", resp.status()),
        },
        Err(_) => HealthStatus {
            backend_ok: true,
            llm_reachable: false,
            endpoint: probe_url,
            detail: "LLM unreachable (shell & launcher ready)".to_string(),
        },
    }
}

#[tauri::command]
pub async fn stream_local_llm(
    app: AppHandle,
    request_id: String,
    endpoint_url: String,
    model: String,
    system_prompt: Option<String>,
    history: Option<Vec<ChatMessage>>,
    user_prompt: String,
) -> Result<(), String> {
    let client = reqwest::Client::new();

    let resolved_system = system_prompt
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| XCT_SYSTEM_PROMPT.to_string());

    let mut messages = vec![ChatMessage {
        role: "system".to_string(),
        content: resolved_system,
    }];

    if let Some(hist) = history {
        let keep_from = hist.len().saturating_sub(8);
        for msg in &hist[keep_from..] {
            if msg.role == "user" || msg.role == "assistant" {
                messages.push(msg.clone());
            }
        }
    }

    messages.push(ChatMessage {
        role: "user".to_string(),
        content: user_prompt,
    });

    let payload = ChatCompletionRequest {
        model,
        messages,
        stream: true,
        temperature: 0.2,
    };

    let res = client
        .post(&endpoint_url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("LLM request failed: {e}"))?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        let err_msg = format!("LLM HTTP {status}: {body}");
        let _ = app.emit(
            "llm://done",
            LlmDonePayload {
                request_id,
                error: Some(err_msg.clone()),
            },
        );
        return Ok(());
    }

    let mut byte_stream = res.bytes_stream();
    let mut buffer = String::new();

    while let Some(chunk_res) = byte_stream.next().await {
        let bytes = match chunk_res {
            Ok(b) => b,
            Err(e) => {
                let _ = app.emit(
                    "llm://done",
                    LlmDonePayload {
                        request_id,
                        error: Some(format!("Stream error: {e}")),
                    },
                );
                return Ok(());
            }
        };

        buffer.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(newline_idx) = buffer.find('\n') {
            let raw_line = buffer[..newline_idx].trim().to_string();
            buffer.drain(..=newline_idx);

            if raw_line.is_empty() || !raw_line.starts_with("data:") {
                continue;
            }

            let data = raw_line.trim_start_matches("data:").trim();
            if data == "[DONE]" {
                let _ = app.emit(
                    "llm://done",
                    LlmDonePayload {
                        request_id,
                        error: None,
                    },
                );
                return Ok(());
            }

            if let Ok(parsed) = serde_json::from_str::<StreamChunk>(data) {
                for choice in parsed.choices {
                    if let Some(token) = choice.delta.content {
                        if !token.is_empty() {
                            let _ = app.emit(
                                "llm://token",
                                LlmTokenPayload {
                                    request_id: request_id.clone(),
                                    delta: token,
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    let _ = app.emit(
        "llm://done",
        LlmDonePayload {
            request_id,
            error: None,
        },
    );

    Ok(())
}
