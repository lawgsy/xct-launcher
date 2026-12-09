import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { pathToFileURL } from "node:url";

function sendJson(obj) {
  process.stdout.write(`${JSON.stringify(obj)}\n`);
}

function createLogger(modyulId) {
  return {
    debug: (msg, meta) =>
      sendJson({ type: "log", modyulId, level: "debug", msg: String(msg), meta }),
    info: (msg, meta) =>
      sendJson({ type: "log", modyulId, level: "info", msg: String(msg), meta }),
    warn: (msg, meta) =>
      sendJson({ type: "log", modyulId, level: "warn", msg: String(msg), meta }),
    error: (msg, meta) =>
      sendJson({ type: "log", modyulId, level: "error", msg: String(msg), meta }),
  };
}

function createModyulContext(modyulId, ctxStore) {
  const logger = createLogger(modyulId);
  const emitEvent = (event, payload) => {
    sendJson({ type: "event", modyulId, event, payload });
  };

  return {
    get xct() {
      return ctxStore.get();
    },
    log: logger,
    ipc: {
      send: (event, payload) => {
        emitEvent(event, payload);
      },
      emitOutput: (text, data = null) => {
        emitEvent("output", { text, data });
      },
      emitUrl: (url, title = "") => {
        emitEvent("view", { kind: "url", url, title });
      },
      emitHtml: (html, title = "") => {
        emitEvent("view", { kind: "html", html, title });
      },
    },
  };
}

class ContextStore {
  constructor(initial = {}) {
    this.value = {
      activeWindow: null,
      selectedText: "",
      clipboardText: "",
      timestamp: Date.now(),
      ...initial,
    };
  }

  get() {
    return { ...this.value };
  }

  update(patch = {}) {
    this.value = {
      ...this.value,
      ...patch,
      timestamp: Date.now(),
    };
    return this.get();
  }
}

export class ModyulManager {
  constructor(modyulsDir, options = {}) {
    this.modyulsDir = modyulsDir;
    this.ctxStore = new ContextStore(options.initialCtx || {});
    this.modyuls = new Map();
    this.triggerIndex = new Map();
    this.watchers = [];
    this.reloadTimer = null;
    this.reloading = false;
    this.pendingReload = false;
    this.hostLog = createLogger("xct_host");
  }

  updateContext(patch) {
    return this.ctxStore.update(patch);
  }

  getContext() {
    return this.ctxStore.get();
  }

  normalizeModyul(rawExport, filePath) {
    const mod =
      typeof rawExport === "function"
        ? new rawExport()
        : rawExport && typeof rawExport === "object"
          ? rawExport
          : null;

    if (!mod || typeof mod !== "object") {
      throw new Error(`Modyul at ${filePath} must export an object or class`);
    }

    const id = typeof mod.id === "string" && mod.id.trim() ? mod.id.trim() : null;
    if (!id) {
      throw new Error(`Modyul at ${filePath} is missing a valid 'id'`);
    }

    const triggers = Array.isArray(mod.triggers)
      ? mod.triggers.map((t) => String(t).trim().toLowerCase()).filter(Boolean)
      : [];

    const runFn = typeof mod.run === "function" ? mod.run.bind(mod) : null;
    if (!runFn) {
      throw new Error(`Modyul '${id}' must implement run(trigger, args, ctx)`);
    }

    const hooks =
      mod.hooks && typeof mod.hooks === "object"
        ? mod.hooks
        : typeof mod.getHooks === "function"
          ? mod.getHooks()
          : {};

    const enabled = typeof mod.enabled === "boolean" ? mod.enabled : true;

    const invocationRaw =
      mod.invocation && typeof mod.invocation === "object" ? mod.invocation : {};
    const invocation = {
      usage:
        typeof invocationRaw.usage === "string" && invocationRaw.usage.trim()
          ? invocationRaw.usage.trim()
          : triggers[0] || id,
      aliases: Array.isArray(invocationRaw.aliases)
        ? invocationRaw.aliases.map(String)
        : [],
      allowed_flags: Array.isArray(invocationRaw.allowed_flags ?? invocationRaw.allowedFlags)
        ? (invocationRaw.allowed_flags ?? invocationRaw.allowedFlags).map(String)
        : [],
      examples: Array.isArray(invocationRaw.examples)
        ? invocationRaw.examples.map(String)
        : [],
    };

    const helpRaw = mod.help && typeof mod.help === "object" ? mod.help : {};
    const help = {
      short:
        typeof helpRaw.short === "string" && helpRaw.short.trim()
          ? helpRaw.short.trim()
          : typeof mod.description === "string" && mod.description.trim()
            ? mod.description.trim()
            : id,
      detailed:
        typeof helpRaw.detailed === "string" && helpRaw.detailed.trim()
          ? helpRaw.detailed.trim()
          : typeof helpRaw.short === "string" && helpRaw.short.trim()
            ? helpRaw.short.trim()
            : `Modyul '${id}'`,
    };

    return {
      id,
      name: typeof mod.name === "string" && mod.name.trim() ? mod.name.trim() : id,
      version: typeof mod.version === "string" ? mod.version : "0.1.0",
      description: typeof mod.description === "string" ? mod.description : "",
      enabled,
      triggers,
      invocation,
      help,
      run: runFn,
      hooks,
      module: mod,
      filePath,
      ctx: createModyulContext(id, this.ctxStore),
    };
  }

  async discoverAndLoad({ runInitialize = false } = {}) {
    if (this.reloading) {
      this.pendingReload = true;
      return;
    }
    this.reloading = true;

    try {
      await this.runLifecycle("wrap_up").catch(() => {});

      this.modyuls.clear();
      this.triggerIndex.clear();

      if (!fs.existsSync(this.modyulsDir)) {
        fs.mkdirSync(this.modyulsDir, { recursive: true });
      }

      const entries = fs.readdirSync(this.modyulsDir, { withFileTypes: true });
      const candidates = [];

      for (const entry of entries) {
        if (entry.name.startsWith(".") || entry.name.startsWith("_")) continue;
        const fullPath = path.join(this.modyulsDir, entry.name);
        if (entry.isDirectory()) {
          const indexMjs = path.join(fullPath, "index.mjs");
          const indexJs = path.join(fullPath, "index.js");
          if (fs.existsSync(indexMjs)) candidates.push(indexMjs);
          else if (fs.existsSync(indexJs)) candidates.push(indexJs);
        } else if (
          entry.isFile() &&
          (entry.name.endsWith(".mjs") || entry.name.endsWith(".js"))
        ) {
          candidates.push(fullPath);
        }
      }

      for (const filePath of candidates) {
        try {
          const url = new URL(pathToFileURL(filePath).href);
          url.searchParams.set("t", `${Date.now()}-${Math.random().toString(36).slice(2)}`);
          const imported = await import(url.href);
          const rawExport = imported?.default ?? imported?.modyul ?? imported;
          const record = this.normalizeModyul(rawExport, filePath);

          if (this.modyuls.has(record.id)) {
            this.hostLog.warn(`Duplicate modyul id '${record.id}' in ${filePath}; skipping.`);
            continue;
          }

          this.modyuls.set(record.id, record);

          if (record.enabled) {
            for (const word of record.triggers) {
              if (!this.triggerIndex.has(word)) {
                this.triggerIndex.set(word, record.id);
              } else {
                this.hostLog.warn(
                  `Trigger '${word}' already claimed by '${this.triggerIndex.get(word)}'; '${record.id}' did not override.`
                );
              }
            }
          } else {
            this.hostLog.info(
              `Loaded disabled modyul "${record.id}" (triggers inactive: [${record.triggers.join(", ")}])`
            );
          }
        } catch (err) {
          this.hostLog.error(`Failed loading modyul ${filePath}: ${err?.stack || err}`);
        }
      }

      if (runInitialize) {
        await this.runLifecycle("initialize").catch(() => {});
      }
    } finally {
      this.reloading = false;
      if (this.pendingReload) {
        this.pendingReload = false;
        await this.discoverAndLoad({ runInitialize: true });
      }
    }
  }

  async setModyulEnabled(modyulId, enabled) {
    const record = this.modyuls.get(modyulId);
    if (!record) {
      throw new Error(`Unknown modyul "${modyulId}"`);
    }

    const nextEnabled = Boolean(enabled);
    if (record.enabled === nextEnabled) {
      return { id: modyulId, enabled: record.enabled };
    }

    record.enabled = nextEnabled;
    if (record.module && typeof record.module === "object") {
      record.module.enabled = nextEnabled;
    }

    if (nextEnabled) {
      for (const word of record.triggers) {
        if (!this.triggerIndex.has(word)) {
          this.triggerIndex.set(word, modyulId);
        }
      }
      const initFn = record.hooks?.initialize ?? record.module?.initialize;
      if (typeof initFn === "function") {
        await initFn.call(record.module, record.ctxStore.get());
      }
    } else {
      for (const [word, ownerId] of this.triggerIndex.entries()) {
        if (ownerId === modyulId) {
          this.triggerIndex.delete(word);
        }
      }
      const wrapUpFn = record.hooks?.wrap_up ?? record.module?.wrap_up;
      if (typeof wrapUpFn === "function") {
        await wrapUpFn.call(record.module, record.ctxStore.get());
      }
    }

    return { id: modyulId, enabled: record.enabled };
  }

  startWatching() {
    this.stopWatching();
    if (!fs.existsSync(this.modyulsDir)) return;

    const scheduleReload = (changedName) => {
      if (this.reloadTimer) clearTimeout(this.reloadTimer);
      this.reloadTimer = setTimeout(async () => {
        this.hostLog.info(`Detected change in modyuls (${changedName || "unknown"}); reloading...`);
        await this.discoverAndLoad({ runInitialize: true });
        sendJson({
          type: "event",
          modyulId: "xct_host",
          event: "reloaded",
          payload: { count: this.modyuls.size },
        });
      }, 150);
    };

    try {
      const rootWatcher = fs.watch(
        this.modyulsDir,
        { recursive: true },
        (_eventType, filename) => {
          if (filename && (String(filename).endsWith(".mjs") || String(filename).endsWith(".js"))) {
            scheduleReload(String(filename));
          }
        }
      );
      this.watchers.push(rootWatcher);
    } catch (err) {
      this.hostLog.warn(`fs.watch failed on ${this.modyulsDir}: ${err?.message || err}`);
    }
  }

  stopWatching() {
    if (this.reloadTimer) {
      clearTimeout(this.reloadTimer);
      this.reloadTimer = null;
    }
    for (const w of this.watchers) {
      try {
        w.close();
      } catch {
        // ignore
      }
    }
    this.watchers = [];
  }

  listModyuls() {
    return Array.from(this.modyuls.values()).map((m) => ({
      id: m.id,
      name: m.name,
      version: m.version,
      description: m.description,
      enabled: m.enabled,
      triggers: m.triggers,
      invocation: m.invocation,
      help: m.help,
    }));
  }

  async runLifecycle(hookName, extra = {}) {
    const currentCtx = { ...this.ctxStore.get(), ...extra };
    const results = [];

    for (const record of this.modyuls.values()) {
      if (!record.enabled) continue;
      const fn = record.hooks?.[hookName] ?? record.module?.[hookName];
      if (typeof fn === "function") {
        try {
          const res = await fn.call(record.module, currentCtx, record.ctx);
          results.push({ id: record.id, ok: true, result: res ?? null });
        } catch (err) {
          record.ctx.log.error(`Lifecycle '${hookName}' failed: ${err?.stack || err}`);
          results.push({ id: record.id, ok: false, error: String(err) });
        }
      }
    }

    return results;
  }

  async dispatchTrigger(trigger, args = [], ctxPatch = null) {
    if (ctxPatch && typeof ctxPatch === "object") {
      this.ctxStore.update(ctxPatch);
    }

    const key = String(trigger || "").trim().toLowerCase();
    const ownerId = this.triggerIndex.get(key);
    if (!ownerId) {
      throw new Error(`No enabled modyul registered for trigger '${trigger}'`);
    }

    const record = this.modyuls.get(ownerId);
    if (!record || !record.enabled) {
      throw new Error(`Modyul '${ownerId}' is not active`);
    }

    const res = await record.run(key, Array.isArray(args) ? args : [], record.ctx);
    if (res && typeof res === "object") {
      if (res.view === "url" && typeof res.url === "string") {
        record.ctx.ipc.emitUrl(res.url, res.title || "");
      } else if (res.view === "html" && typeof res.html === "string") {
        record.ctx.ipc.emitHtml(res.html, res.title || "");
      }
    }
    return res ?? null;
  }
}

async function main() {
  const args = process.argv.slice(2);
  const dirIdx = args.indexOf("--modyuls-dir");
  const envDir = process.env.XCT_MODYULS_DIR;
  const modyulsDir =
    dirIdx !== -1 && args[dirIdx + 1]
      ? path.resolve(args[dirIdx + 1])
      : envDir && envDir.trim()
        ? path.resolve(envDir.trim())
        : path.resolve(process.cwd(), "modyuls");

  const manager = new ModyulManager(modyulsDir);
  await manager.discoverAndLoad({ runInitialize: true });
  manager.startWatching();

  sendJson({ type: "ready", modyulsDir, count: manager.modyuls.size });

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
      sendJson({ type: "error", id: null, error: `Invalid JSON: ${err.message}` });
      return;
    }

    const id = msg.id ?? null;
    try {
      let result = null;
      if (msg.action === "ping") {
        result = { pong: true, time: Date.now() };
      } else if (msg.action === "list" || msg.action === "list_modyuls") {
        result = manager.listModyuls();
      } else if (msg.action === "reload") {
        await manager.discoverAndLoad({ runInitialize: true });
        result = manager.listModyuls();
        sendJson({
          type: "event",
          modyulId: "xct_host",
          event: "reloaded",
          payload: { count: manager.modyuls.size },
        });
      } else if (msg.action === "set_modyul_enabled") {
        result = await manager.setModyulEnabled(msg.modyulId, msg.enabled);
      } else if (msg.action === "update_ctx") {
        result = manager.updateContext(msg.ctx || {});
      } else if (msg.action === "get_ctx") {
        result = manager.getContext();
      } else if (msg.action === "lifecycle") {
        result = await manager.runLifecycle(msg.hook, msg.ctx || null);
      } else if (msg.action === "trigger") {
        result = await manager.dispatchTrigger(msg.trigger, msg.args || [], msg.ctx || null);
      } else {
        throw new Error(`Unknown action '${msg.action}'`);
      }

      sendJson({ type: "response", id, ok: true, result });
    } catch (err) {
      sendJson({ type: "response", id, ok: false, error: err?.message || String(err) });
    }
  });

  rl.on("close", async () => {
    manager.stopWatching();
    await manager.runLifecycle("wrap_up").catch(() => {});
    await manager.runLifecycle("xct_exit").catch(() => {});
    process.exit(0);
  });
}

main().catch((err) => {
  sendJson({ type: "fatal", error: err?.stack || String(err) });
  process.exit(1);
});