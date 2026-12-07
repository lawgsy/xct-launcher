import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { launcherApi } from "./lib/tauriClient";
import type { LogEntry, Mode } from "./types/launcher";

const DEFAULT_LLM_URL = "http://127.0.0.1:8080/v1/chat/completions";
const DEFAULT_MODEL = "gemma-4";

export function App() {
  const [input, setInput] = useState("");
  const [mode, setMode] = useState<Mode>("shell");
  const [history, setHistory] = useState<string[]>([]);
  const [historyIdx, setHistoryIdx] = useState<number>(-1);
  const [logs, setLogs] = useState<LogEntry[]>([
    {
      id: "welcome",
      kind: "system",
      text: "xct ready — type a shell command, start with '?' for local AI, or press Esc to hide.",
    },
  ]);
  const [activeRunId, setActiveRunId] = useState<string | null>(null);

  const activeAiIdRef = useRef<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();

    let disposed = false;
    let unsubFn: (() => void) | undefined;

    launcherApi
      .subscribeAll({
        onShellChunk: ({ stream, line }) => {
          setLogs((prev) => [
            ...prev,
            { id: crypto.randomUUID(), kind: stream, text: line },
          ]);
        },
        onShellDone: ({ code }) => {
          setActiveRunId(null);
          setLogs((prev) => [
            ...prev,
            { id: crypto.randomUUID(), kind: "system", text: `[exit ${code ?? "?"}]` },
          ]);
        },
        onLlmToken: ({ delta }) => {
          const targetId = activeAiIdRef.current;
          if (!targetId) return;
          setLogs((prev) =>
            prev.map((item) =>
              item.id === targetId ? { ...item, text: item.text + delta } : item
            )
          );
        },
        onLlmDone: ({ error }) => {
          activeAiIdRef.current = null;
          setActiveRunId(null);
          if (error) {
            setLogs((prev) => [
              ...prev,
              { id: crypto.randomUUID(), kind: "stderr", text: error },
            ]);
          }
        },
      })
      .then((unsub) => {
        if (disposed) {
          unsub();
        } else {
          unsubFn = unsub;
        }
      });

    return () => {
      disposed = true;
      unsubFn?.();
    };
  }, []);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    const raw = input.trim();
    if (!raw) return;

    setHistory((prev) => [raw, ...prev]);
    setHistoryIdx(-1);
    setInput("");

    const isAiQuery = mode === "ai" || raw.startsWith("?");
    const queryText = raw.startsWith("?") ? raw.slice(1).trim() : raw;
    const runId = crypto.randomUUID();

    setLogs((prev) => [
      ...prev,
      {
        id: crypto.randomUUID(),
        kind: "prompt",
        text: isAiQuery ? `ai> ${queryText}` : `$ ${queryText}`,
      },
    ]);

    setActiveRunId(runId);

    if (isAiQuery) {
      const aiMsgId = crypto.randomUUID();
      activeAiIdRef.current = aiMsgId;
      setLogs((prev) => [...prev, { id: aiMsgId, kind: "ai", text: "" }]);

      try {
        await launcherApi.streamLlm({
          requestId: runId,
          endpointUrl: DEFAULT_LLM_URL,
          model: DEFAULT_MODEL,
          systemPrompt:
            "You are xct, a concise terminal assistant. Give direct answers and short shell commands.",
          userPrompt: queryText,
        });
      } catch (err) {
        activeAiIdRef.current = null;
        setActiveRunId(null);
        setLogs((prev) => [
          ...prev,
          { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
        ]);
      }
    } else {
      try {
        await launcherApi.runShell(runId, queryText);
      } catch (err) {
        setActiveRunId(null);
        setLogs((prev) => [
          ...prev,
          { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
        ]);
      }
    }
  }

  async function handleKeyDown(e: React.KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Escape") {
      await getCurrentWindow().hide();
    } else if (e.key === "ArrowUp" && history.length > 0) {
      e.preventDefault();
      const nextIdx = Math.min(historyIdx + 1, history.length - 1);
      setHistoryIdx(nextIdx);
      setInput(history[nextIdx]);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      if (historyIdx <= 0) {
        setHistoryIdx(-1);
        setInput("");
      } else {
        const nextIdx = historyIdx - 1;
        setHistoryIdx(nextIdx);
        setInput(history[nextIdx]);
      }
    } else if (e.key === "Tab") {
      e.preventDefault();
      setMode((m) => (m === "shell" ? "ai" : "shell"));
    }
  }

  return (
    <div className="min-h-screen bg-zinc-950 text-zinc-100 font-mono text-sm flex flex-col p-3 gap-2">
      <div className="flex items-center justify-between text-xs text-zinc-400 border-b border-zinc-800 pb-1.5">
        <span>
          MODE: <strong className="text-emerald-400">{mode.toUpperCase()}</strong> (Tab to switch)
        </span>
        {activeRunId ? (
          <button
            type="button"
            onClick={() => launcherApi.cancelShell(activeRunId)}
            className="text-rose-400 hover:underline"
          >
            Stop process
          </button>
        ) : (
          <span>Alt+Space: toggle · Esc: hide</span>
        )}
      </div>

      <div className="flex-1 overflow-y-auto space-y-1 pr-1">
        {logs.map((entry) => (
          <div
            key={entry.id}
            className={
              entry.kind === "prompt"
                ? "text-sky-400 font-semibold"
                : entry.kind === "stderr"
                  ? "text-rose-400"
                  : entry.kind === "ai"
                    ? "text-amber-200 whitespace-pre-wrap"
                    : entry.kind === "system"
                      ? "text-zinc-500"
                      : "text-zinc-200 whitespace-pre-wrap"
            }
          >
            {entry.text}
          </div>
        ))}
      </div>

      <form onSubmit={handleSubmit} className="flex items-center gap-2 border-t border-zinc-800 pt-2">
        <span className="text-emerald-400 select-none">{mode === "ai" ? "ai>" : "$"}</span>
        <input
          ref={inputRef}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={handleKeyDown}
          placeholder={
            mode === "ai"
              ? "Ask your local LLM..."
              : "Run a command or prefix with '?' for AI..."
          }
          className="flex-1 bg-transparent outline-none text-zinc-100 placeholder:text-zinc-600"
        />
      </form>
    </div>
  );
}

export default App;