/* global __APP_VERSION__ */
// Injected from the repository VERSION file by vite.config.js.
export const APP_VERSION = typeof __APP_VERSION__ === "string" ? __APP_VERSION__ : "0.0.1-beta.1";
export const APP_VERSION_LABEL = `v${APP_VERSION}`;
