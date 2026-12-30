import { dateLocale } from "./i18n-core.js";

const ANON_COLORS = [
  "#B84A2B",
  "#2F6F8F",
  "#3F6B58",
  "#84539A",
  "#A56A16",
  "#B04365",
  "#4863B0",
  "#7A6425",
  "#2A8173",
  "#994333",
  "#566B32",
  "#7B4FA3",
];

export function slugifyHeading(text) {
  let out = "";
  let lastDash = false;
  for (const ch of String(text || "").toLowerCase()) {
    if (/[\p{L}\p{N}]/u.test(ch)) {
      out += ch;
      lastDash = false;
    } else if ((/\s/.test(ch) || ch === "-") && out && !lastDash) {
      out += "-";
      lastDash = true;
    }
  }
  const trimmed = out.replace(/^-+|-+$/g, "");
  return trimmed || "section";
}

export function anonColor(anonNumber) {
  return ANON_COLORS[Math.abs(Number(anonNumber) || 0) % ANON_COLORS.length];
}

export function anonNumberFromName(value) {
  const digits = String(value ?? "").replace(/\D/g, "");
  return digits ? Number(digits) : 0;
}

export function anonInitials(value) {
  const digits = String(value ?? "").replace(/\D/g, "");
  return digits ? digits.slice(-2).padStart(2, "0") : "··";
}

export function formatFullTime(tsSeconds) {
  return new Date(tsSeconds * 1000).toLocaleString(dateLocale(), {
    year: "numeric",
    month: "long",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

export function suggestSlug() {
  const adjectives = [
    "quiet",
    "amber",
    "gentle",
    "brave",
    "misty",
    "lunar",
    "tidal",
    "velvet",
    "paper",
    "mossy",
  ];
  const nouns = [
    "otter",
    "heron",
    "willow",
    "harbor",
    "meadow",
    "comet",
    "lantern",
    "river",
    "clover",
    "wren",
  ];
  const pick = (list) => list[Math.floor(Math.random() * list.length)];
  const digits = String(Math.floor(Math.random() * 10_000)).padStart(4, "0");
  return `${pick(adjectives)}-${pick(nouns)}-${digits}`;
}

export function slugifyInput(raw) {
  return raw
    .toLowerCase()
    .trim()
    .replace(/[^a-z0-9-]+/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^-+/, "")
    .slice(0, 48);
}

export async function copyText(value) {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(value);
      return true;
    }
  } catch {
    // Fall back to execCommand below (non-secure contexts / denied permission).
  }
  try {
    const area = document.createElement("textarea");
    area.value = value;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  } catch {
    return false;
  }
}

const URL_SCHEME = /^(https?:\/\/|mailto:)/i;

function hasUnsafeUrlChars(value) {
  for (const ch of value) {
    const code = ch.codePointAt(0) ?? 0;
    if (code <= 0x20 || code === 0x7f) return true;
  }
  return false;
}

export function normalizeLinkUrl(raw) {
  let value = String(raw ?? "").trim();
  if (!value) return null;
  if (!URL_SCHEME.test(value)) {
    if (/^[a-z][a-z0-9+.-]*:/i.test(value)) return null;
    value = `https://${value}`;
  }
  if (hasUnsafeUrlChars(value)) return null;
  if (/^mailto:/i.test(value)) {
    return value.length > 7 ? value : null;
  }
  try {
    const parsed = new URL(value);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
    return parsed.href;
  } catch {
    return null;
  }
}

export function isSafeLinkUrl(raw) {
  const value = String(raw ?? "").trim();
  if (!URL_SCHEME.test(value)) return false;
  return !hasUnsafeUrlChars(value);
}

export function imageVariantUrl(url, variant) {
  const base = String(url ?? "").split("?")[0];
  return `${base}?variant=${encodeURIComponent(variant)}`;
}

export function imageDownloadUrl(url) {
  const base = String(url ?? "").split("?")[0];
  return `${base}?download=1`;
}

export function truncateText(value, max = 80) {
  const chars = Array.from(String(value ?? ""));
  return chars.length > max ? `${chars.slice(0, max - 1).join("")}…` : chars.join("");
}
