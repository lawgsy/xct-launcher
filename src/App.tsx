import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import "./styles/theme.css";
import { FormattedLine } from "./components/FormattedLine";
import { getCurrentWindow } from "@tauri-apps/api/window";

type LauncherMode = "shell" | "ai";
type LogKind = "command" | "stdout" | "stderr" | "system" | "ai";

interface LogEntry {
  id: string;
  kind: LogKind;
  text: string;
}

interface ShellChunkPayload {
  run_id: string;
  stream: "stdout" | "stderr";
  line: string;
}

interface ShellDonePayload {
  run_id: string;
  code: number | null;
}

interface LlmTokenPayload {
  request_id: string;
  delta: string;
}

interface LlmDonePayload {
  request_id: string;
  error: string | null;
}

const DEFAULT_LLM_ENDPOINT = "http://localhost:11434/v1/chat/completions";
const DEFAULT_LLM_MODEL = "qwen2.5-coder:7b";

export function App() {
  const [mode, setMode] = useState<LauncherMode>("shell");
  const [theme, setTheme] = useState<"xct-sage" | "xct-dark">("xct-sage");
  const [input, setInput] = useState("");
  const [history, setHistory] = useState<string[]>([]);
  const [historyIdx, setHistoryIdx] = useState<number>(-1);
  const [logs, setLogs] = useState<LogEntry[]>([
    {
      id: "welcome-1",
      kind: "system",
      text: "Type **help** for allowed commands (`echo`, `ls`, `help`), switch modes with **Tab** / **Ctrl+M**, **Alt+X** to toggle visibility (globally), or press **Esc** to hide.",
    },
  ]);

  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [activeRunKind, setActiveRunKind] = useState<"shell" | "ai" | null>(null);

  const inputRef = useRef<HTMLInputElement | null>(null);
  const outputRef = useRef<HTMLDivElement | null>(null);
  const activeAiLogIdRef = useRef<string | null>(null);

  const focusPromptInput = () => {
    requestAnimationFrame(() => {
      inputRef.current?.focus();
    });
  };

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    if (outputRef.current) {
      outputRef.current.scrollTop = outputRef.current.scrollHeight;
    }
  }, [logs]);

  useEffect(() => {
    focusPromptInput();

    let disposed = false;
    let unlistens: UnlistenFn[] = [];

    const onWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void invoke("hide_launcher");
      }
    };

    window.addEventListener("keydown", onWindowKeyDown);

    const setupListeners = async () => {
      const u1 = await listen<ShellChunkPayload>("shell://chunk", (event) => {
        const { stream, line } = event.payload;
        setLogs((prev) => [
          ...prev,
          { id: crypto.randomUUID(), kind: stream, text: line },
        ]);
      });

      const u2 = await listen<ShellDonePayload>("shell://done", (event) => {
        const { code } = event.payload;
        setActiveRunId(null);
        setActiveRunKind(null);
        setLogs((prev) => [
          ...prev,
          {
            id: crypto.randomUUID(),
            kind: "system",
            text: `[exit ${code ?? "?"}]`,
          },
        ]);
      });

      const u3 = await listen<LlmTokenPayload>("llm://token", (event) => {
        const { delta } = event.payload;
        const targetId = activeAiLogIdRef.current;
        if (!targetId) return;
        setLogs((prev) =>
          prev.map((item) =>
            item.id === targetId ? { ...item, text: item.text + delta } : item
          )
        );
      });

      const u4 = await listen<LlmDonePayload>("llm://done", (event) => {
        const { error } = event.payload;
        activeAiLogIdRef.current = null;
        setActiveRunId(null);
        setActiveRunKind(null);
        if (error) {
          setLogs((prev) => [
            ...prev,
            { id: crypto.randomUUID(), kind: "stderr", text: error },
          ]);
        }
      });

      const appWindow = getCurrentWindow();
      const u5 = await appWindow.onFocusChanged(({ payload: focused }) => {
        if (!focused && !disposed) {
          void invoke("hide_launcher");
        }
      });

      const u6 = await listen("launcher://focus-input", () => {
        if (!disposed) {
          focusPromptInput();
        }
      });

      const all = [u1, u2, u3, u4, u5, u6];
      if (disposed) {
        all.forEach((fn) => fn());
      } else {
        unlistens = all;
      }
    };

    void setupListeners();

    return () => {
      disposed = true;
      window.removeEventListener("keydown", onWindowKeyDown);
      unlistens.forEach((fn) => fn());
    };
  }, []);

  const handleWindowMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!e.ctrlKey || e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest("button")) return;

    e.preventDefault();
    void invoke("start_window_drag");
  };

  const toggleWindowVisibility = async () => {
    try {
      await invoke("toggle_launcher");
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          kind: "stderr",
          text: `Failed to toggle window: ${String(err)}`,
        },
      ]);
    }
  };

  const switchMode = (nextMode?: LauncherMode) => {
    const target: LauncherMode =
      nextMode ?? (mode === "shell" ? "ai" : "shell");
    if (target === mode) {
      inputRef.current?.focus();
      return;
    }

    setMode(target);
    setLogs((prev) => [
      ...prev,
      {
        id: crypto.randomUUID(),
        kind: "system",
        text: `Mode switched to **${target.toUpperCase()}**`,
      },
    ]);
    inputRef.current?.focus();
  };

  const handleStopProcess = async () => {
    if (!activeRunId || !activeRunKind) return;

    const idToCancel = activeRunId;
    const kindToCancel = activeRunKind;

    try {
      if (kindToCancel === "shell") {
        await invoke("cancel_shell_command", { runId: idToCancel });
      } else {
        activeAiLogIdRef.current = null;
      }
      setActiveRunId(null);
      setActiveRunKind(null);
      setLogs((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          kind: "system",
          text: `**Stopped** ${kindToCancel} run (${idToCancel.slice(0, 8)})`,
        },
      ]);
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          kind: "stderr",
          text: `Stop failed: ${String(err)}`,
        },
      ]);
    }
  };

  const handleSubmit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    const raw = input.trim();
    if (!raw) return;

    let effectiveMode: LauncherMode = mode;
    let payloadText = raw;

    if (raw.startsWith("?") || raw.toLowerCase().startsWith("/ai ")) {
      effectiveMode = "ai";
      payloadText = raw.startsWith("?") ? raw.slice(1).trim() : raw.slice(4).trim();
    } else if (raw.startsWith(">") || raw.toLowerCase().startsWith("/sh ")) {
      effectiveMode = "shell";
      payloadText = raw.startsWith(">") ? raw.slice(1).trim() : raw.slice(4).trim();
    }

    if (!payloadText) return;

    setHistory((prev) => [raw, ...prev.slice(0, 99)]);
    setHistoryIdx(-1);
    setInput("");

    // Built-in client-side "clear" works across all modes without touching the shell
    if (payloadText.toLowerCase() === "clear") {
      setLogs([]);
      return;
    }

    const runId = crypto.randomUUID();

    if (effectiveMode === "shell") {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "command", text: `$ ${payloadText}` },
      ]);
      setActiveRunId(runId);
      setActiveRunKind("shell");

      try {
        await invoke("run_shell_command", {
          runId,
          command: payloadText,
          cwd: null,
        });
      } catch (err) {
        setActiveRunId(null);
        setActiveRunKind(null);
        setLogs((prev) => [
          ...prev,
          { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
        ]);
      }
    } else {
      const aiLogId = crypto.randomUUID();
      activeAiLogIdRef.current = aiLogId;
      setActiveRunId(runId);
      setActiveRunKind("ai");

      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "command", text: `? ${payloadText}` },
        { id: aiLogId, kind: "ai", text: "" },
      ]);

      try {
        await invoke("stream_local_llm", {
          requestId: runId,
          endpointUrl: DEFAULT_LLM_ENDPOINT,
          model: DEFAULT_LLM_MODEL,
          systemPrompt:
            "You are a concise, keyboard-first terminal assistant inside xct launcher. Use **bold** sparingly for emphasis.",
          userPrompt: payloadText,
        });
      } catch (err) {
        activeAiLogIdRef.current = null;
        setActiveRunId(null);
        setActiveRunKind(null);
        setLogs((prev) => [
          ...prev,
          { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
        ]);
      }
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      void toggleWindowVisibility();
      return;
    }

    if ((e.altKey && e.key.toLowerCase() === "c") || (e.ctrlKey && e.key.toLowerCase() === "m")) {
    // if (e.key === "Tab" || (e.ctrlKey && e.key.toLowerCase() === "m")) {
      e.preventDefault();
      switchMode();
      return;
    }

    if (e.key === "ArrowUp") {
      if (history.length === 0) return;
      e.preventDefault();
      const nextIdx = Math.min(historyIdx + 1, history.length - 1);
      setHistoryIdx(nextIdx);
      setInput(history[nextIdx]);
      return;
    }

    if (e.key === "ArrowDown") {
      if (history.length === 0) return;
      e.preventDefault();
      const nextIdx = historyIdx - 1;
      if (nextIdx < 0) {
        setHistoryIdx(-1);
        setInput("");
      } else {
        setHistoryIdx(nextIdx);
        setInput(history[nextIdx]);
      }
    }
  };

  return (
    <div
      className="xct-shell"
      data-theme={theme}
      onMouseDown={handleWindowMouseDown}
    >
      <form className="xct-topbar" onSubmit={handleSubmit}>
        <div className="xct-input-wrap">
          <span className="xct-prompt-prefix" aria-hidden="true">
            {mode === "shell" ? "$" : "?"}
          </span>
          <input
            ref={inputRef}
            className="xct-input"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={
              mode === "shell"
                ? "Run whitelisted command (help, echo, ls, clear)..."
                : "Ask local LLM or type 'clear'..."
            }
            spellCheck={false}
            autoComplete="off"
          />
        </div>

        <button
          type="button"
          className="xct-ctrl-btn"
          onClick={() => switchMode()}
          title="Switch mode (Alt+C or Ctrl+M)"
        >
          {mode === "shell" ? "SHELL" : "AI"}
        </button>

        {activeRunId && (
          <button
            type="button"
            className="xct-ctrl-btn xct-ctrl-btn--stop"
            onClick={handleStopProcess}
            title="Stop running process"
          >
            STOP
          </button>
        )}

        <button
          type="button"
          className="xct-ctrl-btn"
          onClick={() =>
            setTheme((t) => (t === "xct-sage" ? "xct-dark" : "xct-sage"))
          }
          title="Toggle theme"
        >
          THEME
        </button>

        <button
          type="button"
          className="xct-ctrl-btn"
          onClick={() => void toggleWindowVisibility()}
          title="Hide launcher window (Esc)"
        >
          HIDE
        </button>

        <div className="xct-badge" title="xct launcher (Ctrl+Drag to move)">
          XCT
        </div>
      </form>

      <main ref={outputRef} className="xct-output" role="log" aria-live="polite">
        {logs.map((entry) => {
          const kindClass =
            entry.kind === "stderr"
              ? "xct-line--stderr"
              : entry.kind === "system"
                ? "xct-line--system"
                : entry.kind === "command"
                  ? "xct-line--command"
                  : "";

          return (
            <div key={entry.id} className={`xct-line ${kindClass}`}>
              <FormattedLine text={entry.text} />
            </div>
          );
        })}
      </main>
    </div>
  );
}

export default App;