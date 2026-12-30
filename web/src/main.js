import "@fontsource-variable/fraunces";
import "@fontsource-variable/manrope";
import "@fontsource-variable/jetbrains-mono";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { applyTheme, setTheme, themeState } from "./lib/theme.svelte.js";
import { applySite, loadSite } from "./lib/site.svelte.js";

applyTheme(themeState.value);
applySite();
loadSite();

// Native shell (Android WebView) can drive the resolved light/dark theme.
window.__coskribSetTheme = (value) => {
  setTheme(value === "dark" ? "dark" : "light");
};

const root = document.getElementById("root");
if (root) {
  // Remove the Rust-rendered SEO/404/private shell before mounting the SPA.
  root.replaceChildren();
  mount(App, { target: root });
}

if ("serviceWorker" in navigator && (location.protocol === "https:" || location.hostname === "localhost" || location.hostname === "127.0.0.1")) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/sw.js").catch(() => undefined);
  });
}
