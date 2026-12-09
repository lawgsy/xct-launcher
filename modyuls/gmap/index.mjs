import { Modyul } from "../../host/modyul-base.mjs";

export default class GmapModyul extends Modyul {
  id = "xct-gmap";
  name = "gmap";
  author = "Rusty";
  description = "Open Google Maps in a separate WebviewWindow.";
  version = "0.1.0";
  license = "MIT";
  enabled = true;
  triggers = ["gmap"];

  invocation = {
    usage: "gmap <location...>",
    aliases: [],
    allowedFlags: [],
    examples: ["gmap Manila", "gmap Quezon City"],
  };

  help = {
    short: "Open Google Maps in a separate window",
    detailed: "gmap <location...> — Opens Google Maps in its own WebviewWindow.",
  };

  async run(_trigger, args, ctx) {
    const query = args.join(" ").trim() || "Manila";
    const url = `https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(query)}`;

    ctx.ipc.send("open_window", {
      label: "xct_gmap_window",
      title: `Google Maps — ${query}`,
      url,
      width: 1024,
      height: 720,
    });

    return `Opened Google Maps window for ${query}.`;
  }
}