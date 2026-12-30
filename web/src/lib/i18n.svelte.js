import { langState } from "./site.svelte.js";
import { syncLanguage, translate } from "./i18n-core.js";

export function t(source, params, context) {
  const lang = langState.value;
  syncLanguage(lang);
  return translate(lang, source, params, context);
}

export function dateLocale() {
  return langState.value === "en" ? "en-US" : "zh-CN";
}
