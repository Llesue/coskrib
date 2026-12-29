import "@fontsource-variable/fraunces";
import "@fontsource-variable/manrope";
import "@fontsource-variable/jetbrains-mono";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { applyTheme, themeState } from "./lib/theme.svelte.js";

applyTheme(themeState.value);

const root = document.getElementById("root");
if (root) {
  // Remove the Rust-rendered SEO/404/private shell before mounting the SPA.
  root.replaceChildren();
  mount(App, { target: root });
}
