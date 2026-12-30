// History-backed overlay guards so Android system back, hardware back and
// browser back all close the topmost in-page layer before leaving the page.
// The stack uses a single synthetic history entry while at least one guard is
// active; browser back pops that entry, we close the top layer and re-arm the
// entry if more layers remain.

let guards = [];
let seq = 0;
let entryActive = false;
let entryUrl = "";
let pendingCleanup = null;
let suppressPop = false;
let listening = false;

function currentUrl() {
  return `${window.location.pathname}${window.location.search}`;
}

function armEntry({ replace = false } = {}) {
  const token = ++seq;
  const state = { ...window.history.state, __coskribBack: token };
  if (replace) {
    window.history.replaceState(state, "", window.location.href);
  } else {
    window.history.pushState(state, "", window.location.href);
  }
  entryUrl = currentUrl();
  entryActive = true;
}

function handlePop() {
  if (suppressPop) {
    suppressPop = false;
    entryActive = false;
    return;
  }
  if (!entryActive) return;
  entryActive = false;
  if (guards.length === 0) return;
  const top = guards.pop();
  try {
    top.onClose?.();
  } catch {
    // Closing an overlay must never break history handling.
  }
  queueMicrotask(() => {
    if (guards.length > 0 && !entryActive && currentUrl() === entryUrl) {
      armEntry();
    }
  });
}

function ensureListener() {
  if (listening || typeof window === "undefined") return;
  listening = true;
  window.addEventListener("popstate", handlePop);
}

export function acquireBackGuard(onClose) {
  if (typeof window === "undefined") return 0;
  ensureListener();
  const id = ++seq;
  const wasEmpty = guards.length === 0;
  guards.push({ id, onClose });
  if (wasEmpty) {
    if (pendingCleanup) {
      clearTimeout(pendingCleanup);
      pendingCleanup = null;
    }
    if (entryActive) {
      armEntry({ replace: true });
    } else {
      armEntry();
    }
  }
  return id;
}

export function releaseBackGuard(id) {
  if (!id || typeof window === "undefined") return;
  const index = guards.findIndex((guard) => guard.id === id);
  if (index === -1) return;
  guards.splice(index, 1);
  if (guards.length > 0 || !entryActive || pendingCleanup) return;
  pendingCleanup = setTimeout(() => {
    pendingCleanup = null;
    if (guards.length > 0 || !entryActive) return;
    if (currentUrl() !== entryUrl) {
      entryActive = false;
      return;
    }
    suppressPop = true;
    window.history.back();
  }, 0);
}

// Called before route navigation. If an overlay history entry is current,
// navigation replaces that entry instead of stacking another duplicate one.
export function prepareNavigation() {
  if (pendingCleanup) {
    clearTimeout(pendingCleanup);
    pendingCleanup = null;
  }
  const hadEntry = entryActive;
  guards = [];
  entryActive = false;
  return hadEntry;
}
