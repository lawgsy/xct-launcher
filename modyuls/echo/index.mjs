import os from "node:os";
import path from "node:path";

export default {
  triggers: ["echo"],

  invocation: {
    usage: "echo <text> [--loud]",
    aliases: ["ping"],
    allowedFlags: ["--loud", "-q"],
    examples: [
      'echo "Hello, World!"',
      "echo --loud 'This is loud!' -> **THIS IS LOUD!**",
    ],
  },

  help: {
    short: "Echo text with optional loudness",
    detailed:
      "Echo Modyul\n" +
      "  echo <text> [--loud]   Emit the provided text.\n" +
      "  --loud                 Convert text to uppercase and add emphasis.",},

  async initialize(ctx) {
    ctx.ipc.send("status", { modyul: "echo", ready: true });
  },

//   async run(trigger, args, ctx) {
//     if (trigger === "echo") {
//       const [text = "", ...flags] = args;
//       let message = text;
//       if (flags.includes("--loud")) {
//         message = `**${message.toUpperCase()}**`;
//       }
//     //   ctx.ipc.emitOutput(message, { trigger, args });
//       return message;
//     }

//   },
  async run(trigger, args) {
    if (trigger === "echo") {
        const hasLoud = args.includes("--loud");
        const positional = args.filter((a) => a !== "--loud" && a !== "-q");
        let message = positional.join(" ");
        if (hasLoud) {
            message = `**${message.toUpperCase()}**!!`;
        }
        return message;
    }
    },

//   async wrap_up(ctx) {},
//   async xct_exit(ctx) {},
};