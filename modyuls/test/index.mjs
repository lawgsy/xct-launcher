import os from "node:os";
import path from "node:path";
import { appendFile } from 'node:fs/promises';


let logPath = null;
export default {
  triggers: ["test"],

  invocation: {
    usage: "test",
    aliases: [],
    allowedFlags: [],
    examples: [
      'test',
    ],
  },

  help: {
    short: "Dump context for testing",
    detailed:
      "TEST Modyul\n" +
      "  **test**   Dump context.\n"
  },

  async initialize(ctx) {
    // const notePath = path.join(os.tmpdir(), "xct-test-modyul.txt");
    const modyulsRoot =
    process.env.XCT_MODYULS_DIR || path.resolve(process.cwd(), "modyuls");
    const modyulName =
    ctx?.modyulId || ctx?.id || ctx?.name || "test";
    
    let logDir = path.join(modyulsRoot, modyulName);
    logPath = path.join(logDir, "log.txt");
    // await ctx.fs.appendText(logPath, `${new Date().toISOString()} Initialized.\n`);
    // ctx.log.info(`TEST modyul initialized on ${os.platform()}`);
    ctx.ipc.send("status", { modyul: "test", ready: true });
  },

  async run(trigger, args, ctx) {
    if (trigger === "test") {
      ctx.ipc.emitOutput('Dumping context for testing...', { trigger, args });
      return { context: ctx, woop: "woopahz" };
    }
  },

  async wrap_up(ctx) {
    // ctx.log.info("TEST modyul wrapping up...");
    // await ctx.fs.appendText(logPath, `${new Date().toISOString()} Wrapping up (unloading)...\n`);
    ctx.ipc.send("wrapped_up", { modyul: "test" });
  },

  async xct_exit(ctx) {
    // ctx.log.info("TEST modyul cleaning up before xct exits.");
    // await ctx.fs.appendText(logPath, `${new Date().toISOString()} CXT is exiting, final call.\n`);
    ctx.ipc.send("exiting", { modyul: "test" });
  },
};