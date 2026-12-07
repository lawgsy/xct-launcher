import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  LlmDoneEvent,
  LlmTokenEvent,
  ShellChunkEvent,
  ShellDoneEvent,
} from "../types/launcher";

export const launcherApi = {
  runShell(runId: string, command: string, cwd?: string) {
    return invoke<void>("run_shell_command", { runId, command, cwd });
  },

  cancelShell(runId: string) {
    return invoke<void>("cancel_shell_command", { runId });
  },

  streamLlm(params: {
    requestId: string;
    endpointUrl: string;
    model: string;
    systemPrompt: string;
    userPrompt: string;
  }) {
    return invoke<void>("stream_local_llm", {
      requestId: params.requestId,
      endpointUrl: params.endpointUrl,
      model: params.model,
      systemPrompt: params.systemPrompt,
      userPrompt: params.userPrompt,
    });
  },

  async subscribeAll(handlers: {
    onShellChunk: (e: ShellChunkEvent) => void;
    onShellDone: (e: ShellDoneEvent) => void;
    onLlmToken: (e: LlmTokenEvent) => void;
    onLlmDone: (e: LlmDoneEvent) => void;
  }): Promise<() => void> {
    const unlisteners: UnlistenFn[] = await Promise.all([
      listen<ShellChunkEvent>("shell://chunk", (ev) => handlers.onShellChunk(ev.payload)),
      listen<ShellDoneEvent>("shell://done", (ev) => handlers.onShellDone(ev.payload)),
      listen<LlmTokenEvent>("llm://token", (ev) => handlers.onLlmToken(ev.payload)),
      listen<LlmDoneEvent>("llm://done", (ev) => handlers.onLlmDone(ev.payload)),
    ]);

    return () => {
      unlisteners.forEach((fn) => fn());
    };
  },
};