export class Modyul {
  constructor(options = {}) {
    this.id = options.id ?? null;
    this.name = options.name ?? null;
    this.author = options.author ?? "";
    this.description = options.description ?? "";
    this.version = options.version ?? "0.1.0";
    this.license = options.license ?? "";
    this.repository = options.repository ?? "";
    this.enabled = options.enabled ?? true;
    this.triggers = Array.isArray(options.triggers) ? [...options.triggers] : [];
    this.invocation = options.invocation ?? {};
    this.help = options.help ?? {};
  }

  /** Called once when the JS host starts or reloads modyuls. */
  async initialize(_ctx) {}

  /** Main trigger handler: called when a matching trigger is invoked. */
  async run(_trigger, _args, _ctx) {
    return null;
  }

  /** Optional cleanup hook when unloading/reloading or wrapping up. */
  async wrap_up(_ctx) {}

  /** Optional cleanup hook right before XCT exits. */
  async xct_exit(_ctx) {}
}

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

function normalizeHelp(modyulId, name, triggers, invocation, rawHelp) {
  const h = rawHelp && typeof rawHelp === "object" ? rawHelp : {};
  const triggerList = triggers.length > 0 ? triggers.join(", ") : modyulId;

  return {
    short:
      typeof h.short === "string" && h.short.trim()
        ? h.short.trim()
        : `${name} (${triggerList})`,
    detailed:
      typeof h.detailed === "string" && h.detailed.trim()
        ? h.detailed.trim()
        : `${name}\nUsage: ${invocation.usage}`,
  };
}

export function normalizeModyul(modyulId, rawExport) {
  const mod =
    typeof rawExport === "function"
      ? new rawExport()
      : rawExport && typeof rawExport === "object"
        ? rawExport
        : {};

  const name =
    typeof mod.name === "string" && mod.name.trim() ? mod.name.trim() : modyulId;
  const enabled = typeof mod.enabled === "boolean" ? mod.enabled : true;
  const triggers = Array.isArray(mod.triggers)
    ? mod.triggers.map(String).filter(Boolean)
    : [];
  const invocation = normalizeInvocation(modyulId, triggers, mod.invocation);
  const help = normalizeHelp(modyulId, name, triggers, invocation, mod.help);

  return {
    id: modyulId,
    name,
    author: typeof mod.author === "string" ? mod.author : "",
    description: typeof mod.description === "string" ? mod.description : "",
    version: typeof mod.version === "string" ? mod.version : "0.1.0",
    license: typeof mod.license === "string" ? mod.license : "",
    repository: typeof mod.repository === "string" ? mod.repository : "",
    enabled,
    triggers,
    invocation,
    help,
    hooks: {
      initialize: typeof mod.initialize === "function" ? mod.initialize.bind(mod) : null,
      run: typeof mod.run === "function" ? mod.run.bind(mod) : null,
      wrap_up: typeof mod.wrap_up === "function" ? mod.wrap_up.bind(mod) : null,
      xct_exit: typeof mod.xct_exit === "function" ? mod.xct_exit.bind(mod) : null,
    },
  };
}