import { Modyul } from "../../host/modyul-base.mjs";

export default class XkcdModyul extends Modyul {
  id = "xct-xkcd";
  name = "xkcd";
  author = "Rusty";
  description = "Open https://xkcd.com/ inside XCT's embedded iframe view.";
  version = "0.1.0";
  license = "MIT";
  enabled = true;
  triggers = ["xkcd"];

  invocation = {
    usage: "xkcd",
    aliases: [],
    allowedFlags: [],
    examples: ["xkcd"],
  };

  help = {
    short: "Embedded xkcd viewer",
    detailed: "xkcd — Displays https://xkcd.com/ inside XCT's output panel.",
  };

  async run(_trigger, _args, ctx) {
    ctx.ipc.emitUrl("https://xkcd.com/", "xkcd");
    return "Opened https://xkcd.com/ in embedded view.";
  }
}