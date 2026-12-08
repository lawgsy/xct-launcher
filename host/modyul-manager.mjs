import fs from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { watch } from "node:fs";
import readline from "node:readline";

const execFileAsync = promisify(execFile);

function createModyulContext(modyulId, emitEvent) {
  let currentCtx = {
    modyulId,
    fs: {
      readText: (filePath) => fs.readFile(filePath, "utf8"),
      writeText: (filePath, content) => fs.writeFile(filePath, content, "utf8"),
      appendText: async (filePath, content) => {
        await fs.mkdir(path.dirname(filePath), { recursive: true });
        await fs.appendFile(filePath, content, "utf8");
      },
      exists: async (filePath) => {
        try {
          await fs.access(filePath);
          return true;
        } catch {
          return false;
        }
      },
    },
    shell: {
      exec: async (cmd, args = [], options = {}) => {
        const { stdout, stderr } = await execFileAsync(cmd, args, {
          ...options,
          maxBuffer: 10 * 1024 * 1024,
        });
        return { stdout, stderr };
      },
    },
    ipc: {
      send: (eventName, payload) => {
        emitEvent(modyulId, eventName, payload);
      },
      emitOutput: (text, data = null) => {
        emitEvent(modyulId, "output", { text, data });
      },
    },
    log: {
      info: (...args) =>
        emitEvent(modyulId, "log", { level: "info", message: args.join(" ") }),
      warn: (...args) =>
        emitEvent(modyulId, "log", { level: "warn", message: args.join(" ") }),
      error: (...args) =>
        emitEvent(modyulId, "log", { level: "error", message: args.join(" ") }),
    },
  };

  return {
    get: () => currentCtx,
    update: (patch = {}) => {
      currentCtx = {
        ...currentCtx,
        ...patch,
        fs: { ...currentCtx.fs, ...(patch.fs ?? {}) },
        shell: { ...currentCtx.shell, ...(patch.shell ?? {}) },
        ipc: { ...currentCtx.ipc, ...(patch.ipc ?? {}) },
        log: { ...currentCtx.log, ...(patch.log ?? {}) },
      };
      return currentCtx;
    },
  };
}

export class ModyulManager {
  constructor(modyulsDir, emitEvent) {
    this.modyulsDir = modyulsDir;
    this.emitEvent = emitEvent;
    this.modyuls = new Map(); // modyulId -> { id, module, ctxStore, triggers }
    this.triggerIndex = new Map(); // triggerWord -> modyulId
    this.reloadCounter = 0;
  }

  async discoverAndLoad({ runInitialize = false } = {}) {
    await fs.mkdir(this.modyulsDir, { recursive: true });
    const entries = await fs.readdir(this.modyulsDir, { withFileTypes: true });
    this.reloadCounter += 1;

    this.modyuls.clear();
    this.triggerIndex.clear();

    for (const entry of entries) {
      if (!entry.isDirectory()) continue;
      const modyulId = entry.name;
      const entryPath = path.join(this.modyulsDir, modyulId, "index.mjs");

      try {
        await fs.access(entryPath);
      } catch {
        this.emitEvent(modyulId, "log", {
          level: "warn",
          message: `Skipped ${modyulId}: missing index.mjs`,
        });
        continue;
      }

      try {
        const ctxStore = createModyulContext(modyulId, this.emitEvent);
        const moduleUrl = `${pathToFileURL(entryPath).href}?reload=${this.reloadCounter}`;
        const imported = await import(moduleUrl);
        const modyul =
          typeof imported.default === "function"
            ? await imported.default(ctxStore.get())
            : imported.default ?? imported;

        const triggers = Array.isArray(modyul.triggers)
          ? modyul.triggers.map((t) => String(t).trim()).filter(Boolean)
          : [];

        const registeredTriggers = [];
        for (const word of triggers) {
          if (this.triggerIndex.has(word)) {
            const owner = this.triggerIndex.get(word);
            this.emitEvent(modyulId, "log", {
              level: "warn",
              message: `Trigger "${word}" already claimed by "${owner}"; ignoring duplicate in "${modyulId}".`,
            });
            continue;
          }
          this.triggerIndex.set(word, modyulId);
          registeredTriggers.push(word);
        }

        const invocation = normalizeInvocation(modyulId, registeredTriggers, modyul.invocation);
        const help = normalizeHelp(modyulId, invocation, modyul.help);

        this.modyuls.set(modyulId, {
          id: modyulId,
          module: modyul,
          ctxStore,
          triggers: registeredTriggers,
          invocation,
          help,
        });

        this.emitEvent(modyulId, "log", {
          level: "info",
          message: `Loaded modyul "${modyulId}" with triggers: [${registeredTriggers.join(", ")}]`,
        });
      } catch (err) {
        this.emitEvent(modyulId, "log", {
          level: "error",
          message: `Failed loading ${modyulId}: ${err instanceof Error ? err.message : String(err)}`,
        });
      }

      // this.modyuls.set(modyulId, {
      //   id: modyulId,
      //   module: modyul,
      //   ctxStore,
      //   triggers: registeredTriggers,
      //   invocation,
      //   help,
      // });

      // this.emitEvent(modyulId, "log", {
      //   level: "info",
      //   message: `Loaded modyul "${modyulId}" with triggers: [${registeredTriggers.join(", ")}]`,
      // });
    }

    if (runInitialize) {
      await this.runLifecycle("initialize");
    }
  }

  updateAllContexts(patch) {
    for (const record of this.modyuls.values()) {
      record.ctxStore.update(patch);
    }
  }

  async runLifecycle(hookName) {
    const validHooks = ["initialize", "wrap_up", "xct_exit"];
    if (!validHooks.includes(hookName)) {
      throw new Error(`Unknown lifecycle hook: ${hookName}`);
    }

    const results = {};
    for (const [modyulId, record] of this.modyuls.entries()) {
      const fn = record.module?.[hookName];
      const ctx = record.ctxStore.get();
      if (typeof fn === "function") {
        results[modyulId] = await fn.call(record.module, ctx);
      }
    }
    return results;
  }

  async dispatchTrigger(triggerWord, args = []) {
    const modyulId = this.triggerIndex.get(triggerWord);
    if (!modyulId) {
      throw new Error(`No modyul registered for trigger word "${triggerWord}"`);
    }

    const record = this.modyuls.get(modyulId);
    const ctx = record.ctxStore.get();

    if (typeof record.module.run === "function") {
      return await record.module.run.call(record.module, triggerWord, args, ctx);
    }
    if (
      record.module.handlers &&
      typeof record.module.handlers[triggerWord] === "function"
    ) {
      return await record.module.handlers[triggerWord].call(
        record.module,
        args,
        ctx
      );
    }

    throw new Error(
      `Modyul "${modyulId}" has no run() or handlers["${triggerWord}"]`
    );
  }
}

const modyulsDir =
  process.env.XCT_MODYULS_DIR || path.resolve(process.cwd(), "modyuls");

function sendJson(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

const manager = new ModyulManager(modyulsDir, (modyulId, event, payload) => {
  sendJson({ type: "event", modyulId, event, payload });
});

await manager.discoverAndLoad();
sendJson({ type: "ready" });

// WATCH SETUP
let watchTimer = null;
let reloading = false;

const WATCHED_EXTS = new Set([".mjs", ".js", ".json"]);

const shouldTriggerReload = (filename) => {
  if (!filename) return true; // directory create/delete on some platforms
  const base = path.basename(filename);
  if (base.startsWith(".")) return false; // ignore temp/hidden editor swap files
  const ext = path.extname(base).toLowerCase();
  return ext === "" || WATCHED_EXTS.has(ext);
};


const scheduleReload = (filename) => {
  if (watchTimer) clearTimeout(watchTimer);
  watchTimer = setTimeout(async () => {
    if (reloading) return;
    reloading = true;
    // console.log(`Detected change in modyuls (${filename ?? "unknown"}), reloading...`);
    try {
      // TODO: only reload the affected modyul(s) instead of all of them
      sendJson({
        type: "event",
        modyulId: "xct_host",
        event: "log",
        payload: {
          level: "info",
          message: `Detected change in modyuls (${filename ?? "unknown"}), reloading...`,
        },
      });
      await manager.discoverAndLoad({ runInitialize: true });
    } catch (err) {
      sendJson({
        type: "event",
        modyulId: "xct_host",
        event: "log",
        payload: {
          level: "error",
          message: `Auto-reload failed: ${err instanceof Error ? err.message : String(err)}`,
        },
      });
    } finally {
      reloading = false;
    }
  }, 150);
};

try {
  watch(modyulsDir, { recursive: true }, (_eventType, filename) => {
    if (reloading) return;
    if (!shouldTriggerReload(filename)) return;
    scheduleReload(filename);
  });
} catch (err) {
  sendJson({
    type: "event",
    modyulId: "xct_host",
    event: "log",
    payload: {
      level: "warn",
      message: `Directory watch unavailable: ${err instanceof Error ? err.message : String(err)}`,
    },
  });
}

// END WATCH SETUP

const rl = readline.createInterface({
  input: process.stdin,
  crlfDelay: Infinity,
});

rl.on("line", async (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;

  let msg;
  try {
    msg = JSON.parse(trimmed);
  } catch (err) {
    sendJson({ type: "error", error: `Invalid JSON on stdin: ${err.message}` });
    return;
  }

  if (msg.type !== "cmd") return;

  try {
    let result;
    if (msg.action === "lifecycle") {
      result = await manager.runLifecycle(msg.hook);
    } else if (msg.action === "trigger") {
      result = await manager.dispatchTrigger(msg.trigger, msg.args ?? []);
    } else if (msg.action === "update_ctx") {
      manager.updateAllContexts(msg.patch ?? {});
      result = { updated: true };
    } else if (msg.action === "reload") {
      await manager.runLifecycle("wrap_up"); // unload module
      await manager.discoverAndLoad({ runInitialize: true });
      result = { reloaded: true, count: manager.modyuls.size };
    } else if (msg.action === "list_modyuls") {
      result = Array.from(manager.modyuls.values()).map((rec) => ({
        id: rec.id,
        triggers: rec.triggers,
        invocation: rec.invocation,
        help: rec.help,
      }));
    } else {
      throw new Error(`Unknown action: ${msg.action}`);
    }

    sendJson({ type: "response", id: msg.id, ok: true, result });
  } catch (err) {
    sendJson({
      type: "response",
      id: msg.id,
      ok: false,
      error: err instanceof Error ? err.message : String(err),
    });
  }
});

function normalizeInvocation(modyulId, triggers, raw) {
  const primary = triggers[0] ?? modyulId;
  const spec = raw && typeof raw === "object" ? raw : {};

  const aliases = Array.isArray(spec.aliases)
    ? spec.aliases.map(String)
    : Array.isArray(spec.alias)
      ? spec.alias.map(String)
      : triggers.slice(1);

  const allowedFlags = Array.isArray(spec.allowed_flags)
    ? spec.allowed_flags.map(String)
    : Array.isArray(spec.allowedFlags)
      ? spec.allowedFlags.map(String)
      : [];

  const examples =
    Array.isArray(spec.examples) && spec.examples.length > 0
      ? spec.examples.map(String)
      : [primary];

  return {
    usage:
      typeof spec.usage === "string" && spec.usage.trim()
        ? spec.usage.trim()
        : `${primary} [args...]`,
    aliases,
    allowed_flags: allowedFlags,
    examples,
  };
}

function normalizeHelp(modyulId, invocation, rawHelp) {
  const h = rawHelp && typeof rawHelp === "object" ? rawHelp : {};
  return {
    short:
      typeof h.short === "string" && h.short.trim()
        ? h.short.trim()
        : `${modyulId} modyul`,
    detailed:
      typeof h.detailed === "string" && h.detailed.trim()
        ? h.detailed.trim()
        : `${modyulId} modyul\nUsage: ${invocation.usage}`,
  };
}