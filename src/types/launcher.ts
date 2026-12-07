export type Mode = "shell" | "ai";

export interface LogEntry {
  id: string;
  kind: "prompt" | "stdout" | "stderr" | "ai" | "system";
  text: string;
}

export interface ShellChunkEvent {
  run_id: string;
  stream: "stdout" | "stderr";
  line: string;
}

export interface ShellDoneEvent {
  run_id: string;
  code: number | null;
}

export interface LlmTokenEvent {
  request_id: string;
  delta: string;
}

export interface LlmDoneEvent {
  request_id: string;
  error: string | null;
}