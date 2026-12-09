import os from "node:os";
import path from "node:path";
import { Modyul } from "../../host/modyul-base.mjs";

export default new class HelloModyul extends Modyul {
/* or:
class HelloModyul extends Modyul {
  ...
}
export default new HelloModyul();
*/
  constructor() {
    super({
      id: "xct-hello",
      name: "hello",
      author: "Rusty",
      license: "MIT",
      description: "A simple greeting modyul for demonstration purposes.",
      version: "0.1.0",
      repository: "https://",
      enabled: true,
      triggers: ["greet", "ping"],
    });
  }
  /*
  If you don't pass the super constructor an options object, you can define the 
  properties directly on the class instance. 
  The following is equivalent to the above constructor:

  constructor() {
    super();
  }

  id = "xct-hello";
  name = "hello";
  ...
   */
  
  invocation = {
    usage: "greet <name> [punctuation] | ping [target]",
    aliases: ["ping"],
    allowedFlags: ["--loud", "-q"],
    examples: [
      'greet Ada "!"',
      "ping 127.0.0.1",
    ],
  };

  help = {
    short: "Greet someone or run a quick ping check",
    detailed:
      "Hello Modyul\n" +
      "  greet <name> [punctuation]   Emit a greeting.\n" +
      "  ping [target]                Emit a pong/ping check.",
  };

  async initialize(ctx) {
    const notePath = path.join(os.tmpdir(), "xct-hello-modyul.txt");
    await ctx.fs.writeText(notePath, `Started at ${new Date().toISOString()}\n`);
    // ctx.log.info(`Hello modyul initialized on ${os.platform()}`);
    ctx.ipc.send("status", { modyul: "hello", ready: true });
  }

  async run(trigger, args, ctx) {
    if (trigger === "greet") {
      const [name = "there", punctuation = "!"] = args;
      const message = `Hello, ${name}${punctuation}`;
      ctx.ipc.emitOutput(message, { trigger, args });
      return { greeting: message };
    }

    if (trigger === "ping") {
      const target = args[0] || "localhost";
      ctx.log.info(`Pinging ${target}...`);
      const { stdout } = await ctx.shell.exec("node", [
        "-e",
        `console.log("pong from ${target}")`,
      ]);
      const text = stdout.trim();
      ctx.ipc.emitOutput(text, { trigger, target });
      return { pong: text };
    }
  }

  async wrap_up(ctx) {
    // ctx.log.info("Hello modyul wrapping up...");
    ctx.ipc.send("wrapped_up", { modyul: "hello" });
  }

  async xct_exit(ctx) {
    // ctx.log.info("Hello modyul cleaning up before xct exits.");
    ctx.ipc.send("exiting", { modyul: "hello" });
  }
};
