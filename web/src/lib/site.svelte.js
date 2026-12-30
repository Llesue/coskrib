import { syncLanguage } from "./i18n-core.js";

export const langState = $state({ value: "zh" });

export const siteState = $state({
  name: "Coskrib",
  tagline: "A real-time shared sheet",
  accent: "#c25430",
  footer: "A real-time shared sheet",
  language: "zh",
  privacyContact: "",
  logoUrl: "",
});

function browserLanguage() {
  if (typeof navigator === "undefined") return "";
  const candidates =
    Array.isArray(navigator.languages) && navigator.languages.length > 0
      ? navigator.languages
      : [navigator.language || ""];
  for (const raw of candidates) {
    const value = String(raw || "").toLowerCase();
    if (value.startsWith("zh")) return "zh";
    if (value.startsWith("en")) return "en";
  }
  return "";
}

function resolveLanguage() {
  try {
    const saved = localStorage.getItem("coskrib-lang");
    if (saved === "zh" || saved === "en") return saved;
  } catch {
    // ignore storage failures
  }
  // No manual choice yet: follow the browser language (zh* -> 中文, en* -> English).
  return browserLanguage() || (siteState.language === "en" ? "en" : "zh");
}

export function applySite() {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  if (/^#[0-9a-fA-F]{3,8}$/.test(siteState.accent || "")) {
    root.style.setProperty("--accent", siteState.accent);
    root.style.setProperty("--brand-dot", siteState.accent);
  }
  const lang = resolveLanguage();
  root.lang = lang === "en" ? "en" : "zh-CN";
  root.dataset.lang = lang;
  langState.value = lang;
  syncLanguage(lang);
}

if (typeof window !== "undefined" && !window.__coskribLanguageListener) {
  window.__coskribLanguageListener = true;
  window.addEventListener("languagechange", () => {
    try {
      if (!localStorage.getItem("coskrib-lang")) applySite();
    } catch {
      applySite();
    }
  });
}

export async function loadSite() {
  try {
    const response = await fetch("/api/site", { credentials: "same-origin" });
    if (response.ok) {
      const data = await response.json();
      if (data && typeof data === "object") {
        if (typeof data.name === "string" && data.name.trim()) siteState.name = data.name.trim();
        if (typeof data.tagline === "string") siteState.tagline = data.tagline;
        if (typeof data.accent === "string") siteState.accent = data.accent;
        if (typeof data.footer === "string") siteState.footer = data.footer;
        if (typeof data.language === "string") siteState.language = data.language;
        if (typeof data.privacyContact === "string") siteState.privacyContact = data.privacyContact;
        if (typeof data.logoUrl === "string") siteState.logoUrl = data.logoUrl;
      }
    }
  } catch {
    // Keep default branding when offline.
  }
  applySite();
}

export function currentLanguage() {
  return langState.value;
}

export function setLanguage(lang) {
  const next = lang === "en" ? "en" : "zh";
  try {
    localStorage.setItem("coskrib-lang", next);
  } catch {
    // ignore persistence failures
  }
  applySite();
}
