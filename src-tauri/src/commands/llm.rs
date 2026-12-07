use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Serialize)]
struct ChatMessage {
    role: String,
    content: String,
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

#[tauri::command]
pub async fn stream_local_llm(
    app: AppHandle,
    request_id: String,
    endpoint_url: String,
    model: String,
    system_prompt: String,
    user_prompt: String,
) -> Result<(), String> {
    let client = reqwest::Client::new();

    let payload = ChatCompletionRequest {
        model,
        messages: vec![
            ChatMessage {
                role: "system".into(),
                content: system_prompt,
            },
            ChatMessage {
                role: "user".into(),
                content: user_prompt,
            },
        ],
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
        return Err(err_msg);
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