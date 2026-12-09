export function escapeHtml(value = "") {
  return String(value)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/**
 * Wraps content in a themed XCT card article using existing xct-* classes.
 * @param {object} opts
 * @param {string} [opts.title]
 * @param {string} [opts.meta]
 * @param {string} opts.bodyHtml - Pre-escaped inner HTML for the card body
 * @param {string} [opts.footerHtml] - Optional pre-escaped footer/callout HTML
 * @param {string} [opts.extraClass]
 */
export function renderXctCard({ title = "", meta = "", bodyHtml = "", footerHtml = "", extraClass = "" }) {
  const cls = ["xct-card", extraClass].filter(Boolean).join(" ");
  const hasHeader = Boolean(title || meta);

  const headerHtml = hasHeader
    ? `<header class="xct-card-header">${
        title ? `<h2 class="xct-card-title">${escapeHtml(title)}</h2>` : ""
      }${meta ? `<span class="xct-card-meta">${escapeHtml(meta)}</span>` : ""}</header>`
    : "";

  const bodySection = `<div class="xct-card-body">${bodyHtml}</div>`;
  const footerSection = footerHtml ? `<footer class="xct-card-footer">${footerHtml}</footer>` : "";

  return `<article class="${escapeHtml(cls)}">${headerHtml}${bodySection}${footerSection}</article>`;
}

/**
 * Renders a two-column or key-value summary list using xct-* classes.
 * @param {Array<{ label: string, value: string }>} items
 */
export function renderXctKeyValueList(items = []) {
  const rows = items
    .map(
      ({ label, value }) =>
        `<div class="xct-kv-row"><dt class="xct-kv-key">${escapeHtml(label)}</dt><dd class="xct-kv-val">${escapeHtml(value)}</dd></div>`
    )
    .join("");

  return `<dl class="xct-kv-list">${rows}</dl>`;
}

/**
 * Renders a callout block (such as alt text, notes, or warnings) using xct-* classes.
 * @param {string} label
 * @param {string} text
 * @param {"info" | "accent" | "warn"} [tone]
 */
export function renderXctCallout(label, text, tone = "accent") {
  if (!text) return "";
  return `<aside class="xct-callout xct-callout--${escapeHtml(tone)}"><div class="xct-callout-label">${escapeHtml(label)}</div><p class="xct-callout-text">${escapeHtml(text)}</p></aside>`;
}