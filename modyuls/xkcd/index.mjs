import { Modyul } from "../../host/modyul-base.mjs";
import { escapeHtml, renderXctCallout, renderXctCard } from "../../host/html-layouts.mjs";

function formatDate(comic) {
  const { year, month, day } = comic;
  if (!year || !month || !day) return "";
  return `${year}-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
}

function buildComicArticle(comic) {
  const num = comic.num ? `#${comic.num}` : "";
  const dateStr = formatDate(comic);
  const meta = [num, dateStr].filter(Boolean).join(" · ");
  const title = comic.safe_title || comic.title || "xkcd";
  const imgUrl = escapeHtml(comic.img || "");
  const altText = typeof comic.alt === "string" ? comic.alt.trim() : "";

  const stageHtml = `<div class="xct-media-stage xct-media-stage--light"><img class="xct-comic-img" src="${imgUrl}" alt="${escapeHtml(altText || title)}" title="${escapeHtml(altText)}" /></div>`;
  const altCallout = renderXctCallout("ALT TEXT", altText, "accent");

  return renderXctCard({
    title,
    meta,
    bodyHtml: stageHtml,
    footerHtml: altCallout,
    extraClass: "xct-xkcd-article",
  });
}

export default class XkcdModyul extends Modyul {
  id = "xct-xkcd";
  name = "xkcd";
  author = "Rusty";
  description = "Fetch and render an xkcd comic with its alt text in XCT's HTML view.";
  version = "0.3.0";
  license = "MIT";
  enabled = true;
  triggers = ["xkcd"];

  invocation = {
    usage: "xkcd [number]",
    aliases: [],
    allowedFlags: [],
    examples: ["xkcd", "xkcd 303", "xkcd 149"],
  };

  help = {
    short: "Embedded xkcd comic & alt-text viewer",
    detailed: "xkcd [number] — Fetches the latest comic or a specific comic number and renders it with its alt text.",
  };

  async run(_trigger, args, ctx) {
    const rawNum = args[0]?.trim();
    let apiUrl = "https://xkcd.com/info.0.json";

    if (rawNum) {
      if (!/^\d+$/.test(rawNum)) {
        throw new Error(`Expected a comic number, got '${rawNum}'.`);
      }
      apiUrl = `https://xkcd.com/${rawNum}/info.0.json`;
    }

    const res = await fetch(apiUrl, {
      headers: { "User-Agent": "XCT-Launcher/0.3.0" },
    });

    if (!res.ok) {
      throw new Error(`Failed to fetch xkcd (${res.status} ${res.statusText}) from ${apiUrl}`);
    }

    const comic = await res.json();
    const articleHtml = buildComicArticle(comic);
    const label = comic.num ? `xkcd #${comic.num}` : "xkcd";

    ctx.ipc.emitHtml(articleHtml, label);
    // return `Displayed ${label}: ${comic.safe_title || comic.title || "xkcd"}`;
  }
}