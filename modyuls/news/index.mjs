import { Modyul } from "../../host/modyul-base.mjs";
// import { openUrl, openPath, revealItemInDir } from "@tauri-apps/plugin-opener";

export default class NewsModyul extends Modyul {
  id = "xct-news";
  name = "news";
  author = "Rusty";
  description = "Open Google News externally via open_url.";
  version = "0.1.0";
  license = "MIT";
  enabled = true;
  triggers = ["news"];

  invocation = {
    usage: "news [topic...]",
    aliases: [],
    allowedFlags: [],
    examples: ["news", "news Manila"],
  };

  help = {
    short: "Open Google News externally",
    detailed: "news [topic...] — Opens https://news.google.com (or a topic search) in your external browser.",
  };

  async run(_trigger, args, ctx) {
    const topic = args.join(" ").trim();
    const url = topic
      ? `https://news.google.com/search?q=${encodeURIComponent(topic)}`
      : "https://news.google.com";

    ctx.ipc.send("open_url", { url });

    // await openUrl(url);
    // await revealItemInDir("C:\\path\\to\\file.txt");
    return `Opened ${url} externally.`;
  }
}