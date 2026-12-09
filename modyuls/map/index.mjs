import { Modyul } from "../../host/modyul-base.mjs";

function escapeHtml(str) {
  return String(str)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

export default class MapModyul extends Modyul {
  id = "xct-map";
  name = "map";
  author = "Rusty";
  description = "Display an interactive Leaflet map inside XCT's HTML output panel.";
  version = "0.1.0";
  license = "MIT";
  enabled = true;
  triggers = ["map"];

  invocation = {
    usage: "map <location...>",
    aliases: [],
    allowedFlags: [],
    examples: ["map Manila", "map Utrecht"],
  };

  help = {
    short: "Interactive embedded map (Leaflet + OSM)",
    detailed: "map <location...> — Geocodes a place and renders an interactive Leaflet map in the output window.",
  };

  async run(_trigger, args, ctx) {
    const query = args.join(" ").trim() || "Manila";
    let lat = 14.5995;
    let lon = 120.9842;
    let displayName = query;

    try {
      const res = await fetch(
        `https://nominatim.openstreetmap.org/search?format=json&limit=1&q=${encodeURIComponent(query)}`,
        {
          headers: {
            "User-Agent": "xct-launcher/0.1",
          },
        }
      );
      if (res.ok) {
        const rows = await res.json();
        if (Array.isArray(rows) && rows.length > 0) {
          lat = Number(rows[0].lat) || lat;
          lon = Number(rows[0].lon) || lon;
          displayName = rows[0].display_name || query;
        }
      }
    } catch {
      // Fall back to default coordinates if network/geocoding fails
    }

    const safeTitle = escapeHtml(query);
    const safeLabel = escapeHtml(displayName);

    const html = `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Map: ${safeTitle}</title>
  <link rel="stylesheet" href="https://unpkg.com/leaflet@1.9.4/dist/leaflet.css" />
  <style>
    html, body, #map {
      margin: 0;
      padding: 0;
      width: 100%;
      height: 100%;
      background: #1b1f1c;
      font-family: system-ui, -apple-system, sans-serif;
    }
    .xct-map-badge {
      position: fixed;
      top: 8px;
      left: 8px;
      z-index: 900;
      background: rgba(20, 24, 21, 0.88);
      color: #eef2ec;
      padding: 5px 10px;
      border-radius: 4px;
      font-size: 12px;
      max-width: 70vw;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      border: 1px solid rgba(255, 255, 255, 0.14);
    }
  </style>
</head>
<body>
  <div class="xct-map-badge">${safeLabel}</div>
  <div id="map"></div>
  <script src="https://unpkg.com/leaflet@1.9.4/dist/leaflet.js"></script>
  <script>
    const map = L.map("map").setView([${lat}, ${lon}], 12);
    L.tileLayer(
    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Street_Map/MapServer/tile/{z}/{y}/{x}",
    {
        maxZoom: 19,
        attribution: "Tiles &copy; Esri"
    }
    ).addTo(map);
    L.marker([${lat}, ${lon}]).addTo(map).bindPopup(${JSON.stringify(displayName)}).openPopup();
  </script>
</body>
</html>`;

    ctx.ipc.emitHtml(html, `Map: ${query}`);
    return `Opened embedded map for ${query}.`;
  }
}
    // L.tileLayer("https://{s}.tile.openstreetmap.org/{z}/{x}/{y}.png", {
// https://basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}.png?key=
// https://{s}[.basemaps.cartocdn.com/rastertiles/voyager/](https://.basemaps.cartocdn.com/rastertiles/voyager/){z}/{x}/{y}{r}.png