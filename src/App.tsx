import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./styles/theme.css";
import { FormattedLine } from "./components/FormattedLine";
import themeCssRaw from "./styles/theme.css?raw";

type LauncherMode = "shell" | "ai";
type LogKind = "command" | "stdout" | "stderr" | "system" | "ai";
type LlmPhase = "idle" | "thinking" | "streaming";
type OutputView =
  | { kind: "hidden" }
  | { kind: "stream" }
  | { kind: "url"; url: string; title?: string }
  | { kind: "html"; html: string; title?: string };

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

interface ChatTurn {
  role: "user" | "assistant";
  content: string;
}

interface ModyulInfo {
  id: string;
  name: string;
  tier: "built_in" | "user";
  priority: number;
  commands: string[];
  enabled: boolean;
  protected: boolean;
}

const DEFAULT_LLM_ENDPOINT = "http://localhost:11434/v1/chat/completions";
const DEFAULT_LLM_MODEL = "qwen2.5-coder:7b";

function buildDynamicSystemPrompt(params: {
  mode: LauncherMode;
  theme: "xct-sage" | "xct-dark";
  model: string;
  modyuls: ModyulInfo[];
}): string {
  const { mode, theme, model, modyuls } = params;

  const formatModyulList = (items: ModyulInfo[]) => {
    if (items.length === 0) return "  (none)";
    return items
      .map((p) => {
        const state = p.enabled ? "enabled" : "disabled";
        const cmds = p.commands.length > 0 ? p.commands.join(", ") : "no commands";
        const lock = p.protected ? ", protected" : "";
        return `  - ${p.name} (id: ${p.id}, ${state}${lock}, prio ${p.priority}): [${cmds}]`;
      })
      .join("\n");
  };

  const userModyuls = modyuls.filter((p) => p.tier === "user");
  const builtInModyuls = modyuls.filter((p) => p.tier === "built_in");

  return [
    "You are the built-in assistant inside XCT (eXeCuTe), a keyboard-first launcher built with Tauri v2, Rust, and React/Vite by Rusty.",
    "Be friendly, concise and direct. Do not invent facts, user names, or placeholder values like '[Your Name]'.",
    "Be spontaneous and creative when appropriate, but do not fabricate information and do not force yourself upon the user.",
    "If something is not in the conversation or known context, say so plainly.",
    "",
    "Current Launcher State:",
    `- Active mode: ${mode.toUpperCase()}`,
    `- Active theme: ${theme}`,
    `- Active model: ${model}`,
    `- Built-in slash/mode prefixes: '?' or '/ai ' for AI, '>' or '/sh ' for shell/modyul commands, 'clear' to wipe logs, 'reset' to clear chat history, 'modyuls' to toggle the modyul drawer, 'devtools' to open DevTools.`,
    "",
    "User Modyuls:",
    formatModyulList(userModyuls),
    "",
    "Built-in Plugins:",
    formatModyulList(builtInModyuls),
    "",
    "When a user asks about available tools or commands, reference only the enabled modyuls above and note if a helpful modyul is currently disabled.",
  ].join("\n");
}

interface JsModyulRaw {
  id: string;
  enabled: boolean;
  triggers: string[];
  invocation: {
    usage: string;
    aliases: string[];
    allowed_flags: string[];
    examples: string[];
  };
  help: {
    short: string;
    detailed: string;
  };
}

interface ModyulEventPayload {
  modyulId: string;
  event: string;
  payload: unknown;
}

function buildEmbedSrcDoc(fragmentHtml: string, currentTheme: "xct-sage" | "xct-dark") {
  return `<!doctype html>
<html lang="en" data-theme="${currentTheme}">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <style>${themeCssRaw}</style>
  <style>
    html, body {
      margin: 0;
      padding: 0;
      min-height: 100%;
      background: transparent;
    }
  </style>
</head>
<body>${fragmentHtml}</body>
</html>`;
}

export function App() {
  const [mode, setMode] = useState<LauncherMode>("shell");
  const [theme, setTheme] = useState<"xct-sage" | "xct-dark">("xct-sage");
  const [input, setInput] = useState("");
  const [history, setHistory] = useState<string[]>([]);
  const [historyIdx, setHistoryIdx] = useState<number>(-1);
  const [chatHistory, setChatHistory] = useState<ChatTurn[]>([]);
  const [llmPhase, setLlmPhase] = useState<LlmPhase>("idle");
  const [modyuls, setModyuls] = useState<ModyulInfo[]>([]);
  const [showModyulDrawer, setShowModyulDrawer] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [modyulFilter, setModyulFilter] = useState<"all" | "user" | "built_in">("all");
  const [outputView, setOutputView] = useState<OutputView>({ kind: "stream" });
  const [logs, setLogs] = useState<LogEntry[]>([
    {
      id: "welcome-1",
      kind: "system",
      text: "Type **help** or **modyuls** (try `calc 2+2*5`, `convert 100 c f`, `ls`), switch modes with **Alt+C** / **Ctrl+M**, **Alt+X** for shell, **Alt+A** for AI, or **Esc** to hide.",
    },
  ]);

  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [activeRunKind, setActiveRunKind] = useState<"shell" | "ai" | null>(null);

  const modeRef = useRef<LauncherMode>(mode);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const outputRef = useRef<HTMLDivElement | null>(null);
  const menuAnchorRef = useRef<HTMLDivElement | null>(null);
  const activeAiLogIdRef = useRef<string | null>(null);
  const pendingAiPromptRef = useRef<string | null>(null);
  const pendingAiTextRef = useRef<string>("");
  const isDevToolsOpenRef = useRef(false);

  const focusPromptInput = () => {
    requestAnimationFrame(() => {
      inputRef.current?.focus();
    });
  };

  useEffect(() => {
    modeRef.current = mode;
  }, [mode]);

  const refreshModyuls = async () => {
    const merged: ModyulInfo[] = [];

    try {
      const builtIns = await invoke<ModyulInfo[]>("list_plugins");
      merged.push(...builtIns);
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "stderr", text: `Built-in list error: ${String(err)}` },
      ]);
    }

    try {
      const jsList = await invoke<JsModyulRaw[]>("list_modyuls");
      for (const m of jsList) {
        merged.push({
          id: m.id,
          name: m.help?.short || m.id,
          tier: "user",
          priority: 200,
          commands: m.triggers ?? [],
          enabled: m.enabled ?? true,
          protected: false,
        });
      }
    } catch (err) {
      const msg = String(err);
      if (!msg.includes("state not managed for field `bridge`")) {
        setLogs((prev) => [
          ...prev,
          { id: crypto.randomUUID(), kind: "stderr", text: `Modyul list error: ${msg}` },
        ]);
      }
    }

    setModyuls(merged);
  };

  const handleToggleModyul = async (modyulId: string, nextEnabled: boolean) => {
    try {
      const isUserModyul = modyuls.some((m) => m.id === modyulId && m.tier === "user");
      if (isUserModyul) {
        await invoke("set_modyul_enabled", { modyulId, enabled: nextEnabled });
      } else {
        await invoke("set_plugin_enabled", { pluginId: modyulId, enabled: nextEnabled });
      }
      await refreshModyuls();
      setLogs((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          kind: "system",
          text: `Modyul **${modyulId}** ${nextEnabled ? "enabled" : "disabled"}.`,
        },
      ]);
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
      ]);
    }
  };

  const handleSetAllModyuls = async (enabled: boolean) => {
    try {
      await invoke("set_all_plugins_enabled", { enabled });
      await refreshModyuls();
      setLogs((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          kind: "system",
          text: `All non-protected modyuls ${enabled ? "enabled" : "disabled"}.`,
        },
      ]);
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
      ]);
    }
  };

  const handleReloadModyuls = async () => {
    try {
      await invoke("reload_plugins");
      await refreshModyuls();
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "system", text: "Modyuls **reloaded**." },
      ]);
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
      ]);
    }
  };

  const handleOpenDevTools = async () => {
    setMenuOpen(false);
    isDevToolsOpenRef.current = true;
    try {
      await invoke("open_devtools");
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "stderr", text: `DevTools error: ${String(err)}` },
      ]);
    }
  };

  // const handleBackFromEmbed = () => {
  //   setOutputView({ kind: "stream" });
  //   focusPromptInput();
  // };

  const handleCloseEmbed = () => {
    setOutputView({ kind: "stream" });
    focusPromptInput();
  };

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    if (outputRef.current) {
      outputRef.current.scrollTop = outputRef.current.scrollHeight;
    }
  }, [logs, outputView.kind]);

  useEffect(() => {
    if (!menuOpen) return;
    const onDocMouseDown = (e: MouseEvent) => {
      if (menuAnchorRef.current && !menuAnchorRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocMouseDown);
    return () => document.removeEventListener("mousedown", onDocMouseDown);
  }, [menuOpen]);

  const switchMode = (nextMode?: LauncherMode) => {
    setMenuOpen(false);
    const current = modeRef.current;
    const target: LauncherMode = nextMode ?? (current === "shell" ? "ai" : "shell");
    if (target === current) {
      focusPromptInput();
      return;
    }

    modeRef.current = target;
    setMode(target);
    setLogs((prev) => [
      ...prev,
      { id: crypto.randomUUID(), kind: "system", text: `Mode switched to **${target.toUpperCase()}**` },
    ]);
    focusPromptInput();
  };

  useEffect(() => {
    focusPromptInput();
    void refreshModyuls();

    let disposed = false;
    let unlistens: UnlistenFn[] = [];

    const onWindowKeyDown = (e: KeyboardEvent) => {
      if (e.repeat) return;

      if (e.key === "Escape") {
        e.preventDefault();
        if (menuOpen) {
          setMenuOpen(false);
          return;
        }
        void invoke("hide_launcher");
      } else if (e.key === "F12") {
        e.preventDefault();
        void handleOpenDevTools();
      } else if (e.altKey && !e.ctrlKey && !e.shiftKey) {
        const key = e.key.toLowerCase();
        if (key === "c") {
          e.preventDefault();
          switchMode();
        } else if (key === "a") {
          e.preventDefault();
          switchMode("ai");
        } else if (key === "x") {
          e.preventDefault();
          switchMode("shell");
        }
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

        pendingAiTextRef.current += delta;
        setLlmPhase((prev) => (prev === "thinking" ? "streaming" : prev));

        setLogs((prev) =>
          prev.map((item) =>
            item.id === targetId ? { ...item, text: item.text + delta } : item
          )
        );
      });

      const u4 = await listen<LlmDonePayload>("llm://done", (event) => {
        const { error } = event.payload;
        const promptText = pendingAiPromptRef.current;
        const assistantText = pendingAiTextRef.current.trim();

        activeAiLogIdRef.current = null;
        pendingAiPromptRef.current = null;
        pendingAiTextRef.current = "";
        setActiveRunId(null);
        setActiveRunKind(null);
        setLlmPhase("idle");

        if (error) {
          setLogs((prev) => [
            ...prev,
            { id: crypto.randomUUID(), kind: "stderr", text: error },
          ]);
          return;
        }

        if (promptText && assistantText) {
          setChatHistory((prev) => [
            ...prev.slice(-10),
            { role: "user", content: promptText },
            { role: "assistant", content: assistantText },
          ]);
        }
      });

      const appWindow = getCurrentWindow();
      const u5 = await appWindow.onFocusChanged(({ payload: focused }) => {
        if (!focused && !disposed && !isDevToolsOpenRef.current) {
          setMenuOpen(false);
          void invoke("hide_launcher");
        }
      });

      const u6 = await listen("launcher://focus-input", () => {
        if (!disposed) {
          focusPromptInput();
        }
      });

      const u7 = await listen("xct://js-host-ready", () => {
        if (!disposed) {
          void refreshModyuls();
        }
      });

      const u8 = await listen<ModyulEventPayload>("xct://modyul-event", (event) => {
        if (disposed) return;
        const { modyulId, event: kind, payload } = event.payload;

        if (kind === "reloaded" || kind === "state_changed") {
          void refreshModyuls();
          return;
        }

        if (modyulId === "xct_host" && kind === "log" && payload && typeof payload === "object") {
          const p = payload as { level?: string; msg?: string };
          if (p.level === "error" || p.level === "warn") {
            setLogs((prev) => [
              ...prev,
              {
                id: crypto.randomUUID(),
                kind: p.level === "error" ? "stderr" : "system",
                text: `[modyul-host] ${p.msg ?? ""}`,
              },
            ]);
          }
          return;
        }

        if (kind === "view" && payload && typeof payload === "object") {
          const v = payload as {
            kind?: string;
            url?: string;
            html?: string;
            title?: string;
          };
          if (v.kind === "url" && typeof v.url === "string") {
            setOutputView({ kind: "url", url: v.url, title: v.title });
          } else if (v.kind === "html" && typeof v.html === "string") {
            setOutputView({ kind: "html", html: v.html, title: v.title });
          }
          return;
        }

        if (kind === "open_window" && payload && typeof payload === "object") {
          const opts = payload as {
            label?: string;
            title?: string;
            url?: string;
            width?: number;
            height?: number;
          };
          if (typeof opts.url === "string") {
            setMenuOpen(false);
            setLogs((prev) => [
              ...prev,
              { id: crypto.randomUUID(), kind: "system", text: `Opening window: ${opts.url}` },
            ]);
            void invoke("open_webview_window", {
              label: opts.label ?? null,
              title: opts.title ?? null,
              url: opts.url,
              width: opts.width ?? null,
              height: opts.height ?? null,
            }).catch((err) => {
              setLogs((prev) => [
                ...prev,
                {
                  id: crypto.randomUUID(),
                  kind: "stderr",
                  text: `open_webview_window failed: ${String(err)}`,
                },
              ]);
            });
          }
          return;
        }

        if (kind === "open_url" && payload && typeof payload === "object") {
          const opts = payload as { url?: string };
          if (typeof opts.url === "string") {
            setMenuOpen(false);
            void invoke("hide_launcher");
            void invoke("open_external_url", { url: opts.url }).catch((err) => {
              setLogs((prev) => [
                ...prev,
                {
                  id: crypto.randomUUID(),
                  kind: "stderr",
                  text: `open_external_url failed: ${String(err)}`,
                },
              ]);
            });
          }
        }
      });

      const u9 = await listen<LauncherMode>("launcher://set-mode", (event) => {
        if (disposed) return;
        const next = event.payload;
        if (next === "shell" || next === "ai") {
          modeRef.current = next;
          setMode(next);
          focusPromptInput();
        }
      });

      const u10 = await listen<LauncherMode>("launcher://hotkey-mode", (event) => {
        if (disposed) return;
        const target = event.payload;
        if (target !== "shell" && target !== "ai") return;

        if (modeRef.current !== target) {
          switchMode(target);
        } else {
          focusPromptInput();
        }
      });

      const all = [u1, u2, u3, u4, u5, u6, u7, u8, u9, u10];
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
  }, [menuOpen]);

  const handleWindowMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!e.ctrlKey || e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest("button")) return;

    e.preventDefault();
    void invoke("start_window_drag");
  };

  const toggleWindowVisibility = async () => {
    setMenuOpen(false);
    try {
      await invoke("toggle_launcher");
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "stderr", text: `Failed to toggle window: ${String(err)}` },
      ]);
    }
  };

  const handleStopProcess = async () => {
    setMenuOpen(false);
    if (!activeRunId || !activeRunKind) return;

    const idToCancel = activeRunId;
    const kindToCancel = activeRunKind;

    try {
      if (kindToCancel === "shell") {
        await invoke("cancel_shell_command", { runId: idToCancel }).catch(() => {});
      } else {
        activeAiLogIdRef.current = null;
        pendingAiPromptRef.current = null;
        pendingAiTextRef.current = "";
        setLlmPhase("idle");
      }
      setActiveRunId(null);
      setActiveRunKind(null);
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "system", text: `**Stopped** ${kindToCancel} run (${idToCancel.slice(0, 8)})` },
      ]);
    } catch (err) {
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "stderr", text: `Stop failed: ${String(err)}` },
      ]);
    }
  };

  const handleSubmit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    setMenuOpen(false);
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

    if (payloadText.toLowerCase() === "clear") {
      setLogs([]);
      return;
    }

    if (payloadText.toLowerCase() === "reset" || payloadText.toLowerCase() === "/reset") {
      setChatHistory([]);
      setOutputView({ kind: "stream" });
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "system", text: "Conversation context **reset**." },
      ]);
      return;
    }

    const lower = payloadText.toLowerCase();
    if (lower === "devtools") {
      await handleOpenDevTools();
      return;
    }
    if (lower === "modyuls") {
      await refreshModyuls();
      setShowModyulDrawer((prev) => !prev);
      return;
    }
    if (lower === "modyul reload") {
      await handleReloadModyuls();
      return;
    }
    if (lower === "modyul enable-all") {
      await handleSetAllModyuls(true);
      return;
    }
    if (lower === "modyul disable-all") {
      await handleSetAllModyuls(false);
      return;
    }
    if (lower.startsWith("modyul enable ") || lower.startsWith("modyul disable ")) {
      const enableFlag = lower.startsWith("modyul enable ");
      const targetId = payloadText.slice(enableFlag ? 14 : 15).trim();
      if (targetId) {
        await handleToggleModyul(targetId, enableFlag);
      }
      return;
    }

    const runId = crypto.randomUUID();

    if (effectiveMode === "shell") {
      setOutputView({ kind: "stream" });
      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "command", text: `$ ${payloadText}` },
      ]);
      setActiveRunId(runId);
      setActiveRunKind("shell");

      try {
        await invoke("run_plugin_command", {
          runId,
          commandLine: payloadText,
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
      if (activeRunId && activeRunKind === "ai") {
        activeAiLogIdRef.current = null;
        pendingAiPromptRef.current = null;
        pendingAiTextRef.current = "";
      }

      const aiLogId = crypto.randomUUID();
      activeAiLogIdRef.current = aiLogId;
      pendingAiPromptRef.current = payloadText;
      pendingAiTextRef.current = "";
      setActiveRunId(runId);
      setActiveRunKind("ai");
      setLlmPhase("thinking");
      setOutputView({ kind: "stream" });

      setLogs((prev) => [
        ...prev,
        { id: crypto.randomUUID(), kind: "command", text: `? ${payloadText}` },
        { id: aiLogId, kind: "ai", text: "" },
      ]);

      try {
        const dynamicSystemPrompt = buildDynamicSystemPrompt({
          mode: effectiveMode,
          theme,
          model: DEFAULT_LLM_MODEL,
          modyuls,
        });

        await invoke("stream_local_llm", {
          requestId: runId,
          endpointUrl: DEFAULT_LLM_ENDPOINT,
          model: DEFAULT_LLM_MODEL,
          systemPrompt: dynamicSystemPrompt,
          history: chatHistory,
          userPrompt: payloadText,
        });
      } catch (err) {
        activeAiLogIdRef.current = null;
        pendingAiPromptRef.current = null;
        pendingAiTextRef.current = "";
        setActiveRunId(null);
        setActiveRunKind(null);
        setLlmPhase("idle");
        setLogs((prev) => [
          ...prev,
          { id: crypto.randomUUID(), kind: "stderr", text: String(err) },
        ]);
      }
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.repeat) return;

    if (e.key === "Escape") {
      e.preventDefault();
      if (menuOpen) {
        setMenuOpen(false);
        return;
      }
      void toggleWindowVisibility();
      return;
    }

    if (e.ctrlKey && e.key.toLowerCase() === "m") {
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

  const indicatorClass =
    mode === "ai"
      ? llmPhase === "thinking"
        ? "xct-prompt-indicator--thinking"
        : llmPhase === "streaming"
          ? "xct-prompt-indicator--streaming"
          : ""
      : "";

  const statusLabel =
    mode === "ai"
      ? llmPhase === "thinking"
        ? `${DEFAULT_LLM_MODEL} · thinking`
        : llmPhase === "streaming"
          ? `${DEFAULT_LLM_MODEL} · streaming`
          : `${DEFAULT_LLM_MODEL} · ${Math.floor(chatHistory.length / 2)} turns`
      : "regular mode · idle";

  const statusCornerClass =
    mode === "ai" && llmPhase === "thinking"
      ? "xct-status-corner--thinking"
      : mode === "ai" && llmPhase === "streaming"
        ? "xct-status-corner--streaming"
        : "";

  const isEmbedView = outputView.kind === "url" || outputView.kind === "html";


  
  return (
    <div
      className="xct-shell"
      data-theme={theme}
      onMouseDown={handleWindowMouseDown}
      style={{ minWidth: 0, maxWidth: "100%", overflow: "hidden" }}
    >
      {outputView.kind !== "hidden" && (
        <div
          className="xct-output-wrap"
          style={{ position: "relative", minWidth: 0, maxWidth: "100%" }}
        >
          {outputView.kind === "stream" && (
            <>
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

              <span className={`xct-status-corner ${statusCornerClass}`}>
                {statusLabel}
              </span>
            </>
          )}

          {isEmbedView && (
            <div
              style={{
                position: "absolute",
                top: "8px",
                right: "8px",
                zIndex: 10,
                display: "flex",
                alignItems: "center",
                gap: "6px",
              }}
            >
              {outputView.title && (
                <span className="xct-status-corner" style={{ position: "static" }}>
                  {outputView.title}
                </span>
              )}
              {/* <button
                type="button"
                className="xct-ctrl-btn"
                onClick={handleBackFromEmbed}
                title="Return to console output"
              >
                BACK
              </button> */}
              <button
                type="button"
                className="xct-ctrl-btn xct-ctrl-btn-embed"
                onClick={handleCloseEmbed}
                title="Close output view"
              >
                CLOSE
              </button>
            </div>
          )}

          {outputView.kind === "html" && (
            <iframe
              srcDoc={buildEmbedSrcDoc(outputView.html, theme)}
              title={outputView.title || "HTML Output"}
              sandbox="allow-scripts"
              className="xct-embed-frame"
              style={{ width: "100%", height: "100%", border: 0 }}
            />
          )}
        </div>
      )}

      {showModyulDrawer && (
        <section aria-label="Modyul manager" className="xct-modyul-drawer">
          <div className="xct-modyul-drawer-header">
            <strong>
              Modyuls ({modyuls.filter((p) => p.tier === "user").length} user /{" "}
              {modyuls.length} total)
            </strong>

            <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
              <button
                type="button"
                className="xct-ctrl-btn"
                onClick={() => setModyulFilter("all")}
                style={modyulFilter === "all" ? { color: "var(--bar-fg)" } : undefined}
              >
                ALL
              </button>
              <button
                type="button"
                className="xct-ctrl-btn"
                onClick={() => setModyulFilter("user")}
                style={modyulFilter === "user" ? { color: "var(--bar-fg)" } : undefined}
              >
                USER
              </button>
              <button
                type="button"
                className="xct-ctrl-btn"
                onClick={() => setModyulFilter("built_in")}
                style={modyulFilter === "built_in" ? { color: "var(--bar-fg)" } : undefined}
              >
                BUILT-IN
              </button>
              <button
                type="button"
                className="xct-ctrl-btn"
                onClick={() => void handleReloadModyuls()}
              >
                RELOAD
              </button>
              <button
                type="button"
                className="xct-ctrl-btn"
                onClick={() => setShowModyulDrawer(false)}
              >
                CLOSE MODYUL DRAWER
              </button>
            </div>
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: "4px", paddingTop: "6px" }}>
            {modyuls
              .filter((p) => (modyulFilter === "all" ? true : p.tier === modyulFilter))
              .map((p) => (
                <div
                  key={p.id}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: "8px",
                    padding: "3px 6px",
                    opacity: p.enabled ? 1 : 0.65,
                  }}
                >
                  <span>
                    <strong>{p.id}</strong>{" "}
                    <span style={{ color: "var(--bar-muted)" }}>
                      [{p.tier === "user" ? "USER" : "built-in"}, prio {p.priority}]
                    </span>{" "}
                    — {p.name}
                    {p.commands.length > 0 && (
                      <span style={{ color: "var(--bar-muted)" }}>
                        {" "}
                        ({p.commands.join(", ")})
                      </span>
                    )}
                  </span>
                  <button
                    type="button"
                    className="xct-ctrl-btn"
                    disabled={p.protected}
                    onClick={() => void handleToggleModyul(p.id, !p.enabled)}
                  >
                    {p.protected ? "LOCKED" : p.enabled ? "ON" : "OFF"}
                  </button>
                </div>
              ))}
          </div>
        </section>
      )}

      <form
        className="xct-topbar"
        onSubmit={handleSubmit}
        style={{ minWidth: 0, maxWidth: "100%" }}
      >
        <div className="xct-input-wrap" style={{ minWidth: 0, flex: 1 }}>
          <span className="xct-prompt-prefix" aria-hidden="true">
            <span
              className={`xct-prompt-indicator ${indicatorClass}`}
              title={mode === "ai" ? `LLM status: ${llmPhase}` : "Modyul mode"}
              aria-hidden="true"
            >
              {mode === "shell" ? "$" : "?"}
            </span>
          </span>
          <input
            ref={inputRef}
            className="xct-input"
            style={{ minWidth: 0, width: "100%" }}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={handleKeyDown}
            placeholder={
              mode === "shell"
                ? "Run command (help, modyuls, calc, convert, ls, clear)..."
                : "Ask local LLM ('clear' wipes output, 'reset' clears memory)..."
            }
            spellCheck={false}
            autoComplete="off"
          />
        </div>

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

        <div className="xct-menu-anchor" ref={menuAnchorRef}>
          {menuOpen && (
            <div className="xct-dropdown" role="menu" aria-label="XCT actions">
              <button
                type="button"
                role="menuitem"
                className="xct-dropdown-item"
                onClick={() => switchMode()}
              >
                <span>Mode: {mode === "shell" ? "AI" : "SHELL"}</span>
                <span className="xct-dropdown-meta">Alt+C</span>
              </button>

              <button
                type="button"
                role="menuitem"
                className="xct-dropdown-item"
                onClick={() => {
                  setMenuOpen(false);
                  void refreshModyuls();
                  setShowModyulDrawer((v) => !v);
                }}
              >
                <span>Modyuls</span>
                <span className="xct-dropdown-meta">
                  {showModyulDrawer ? "CLOSE" : `${modyuls.length}`}
                </span>
              </button>

              <button
                type="button"
                role="menuitem"
                className="xct-dropdown-item"
                onClick={() => {
                  setMenuOpen(false);
                  setTheme((t) => (t === "xct-sage" ? "xct-dark" : "xct-sage"));
                }}
              >
                <span>Theme</span>
                <span className="xct-dropdown-meta">
                  {theme === "xct-sage" ? "SAGE -> DARK" : "DARK -> SAGE"}
                </span>
              </button>

              <button
                type="button"
                role="menuitem"
                className="xct-dropdown-item"
                onClick={() => void handleOpenDevTools()}
              >
                <span>DevTools</span>
                <span className="xct-dropdown-meta">F12</span>
              </button>

              {activeRunId && (
                <>
                  <div className="xct-dropdown-sep" />
                  <button
                    type="button"
                    role="menuitem"
                    className="xct-dropdown-item xct-dropdown-item--danger"
                    onClick={handleStopProcess}
                  >
                    <span>Stop Run</span>
                    <span className="xct-dropdown-meta">{activeRunId.slice(0, 6)}</span>
                  </button>
                </>
              )}

              <div className="xct-dropdown-sep" />

              <button
                type="button"
                role="menuitem"
                className="xct-dropdown-item"
                onClick={() => void toggleWindowVisibility()}
              >
                <span>Hide Window</span>
                <span className="xct-dropdown-meta">Esc</span>
              </button>
            </div>
          )}

          <button
            type="button"
            className="xct-badge"
            aria-expanded={menuOpen}
            aria-haspopup="menu"
            onClick={() => setMenuOpen((o) => !o)}
            title="XCT menu (Ctrl+Drag background to move)"
          >
            <span>XCT</span>
            <span className="xct-badge-caret" aria-hidden="true">
              {menuOpen ? "▾" : "▴"}
            </span>
          </button>
        </div>
      </form>
    </div>
  );
}

export default App;