const STORAGE_KEY = "writer-theme";

function initialTheme() {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "light" || saved === "dark") return saved;
  } catch {
    // localStorage may be unavailable; default to the warm light theme.
  }
  return "light";
}

function initialContrast() {
  try {
    return localStorage.getItem("coskrib-contrast") === "1";
  } catch {
    return false;
  }
}

export const themeState = $state({ value: initialTheme(), highContrast: initialContrast() });

export function applyTheme(value) {
  document.documentElement.classList.toggle("dark", value === "dark");
  document.documentElement.classList.toggle("high-contrast", themeState.highContrast);
  document.documentElement.style.colorScheme = value;
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute("content", value === "dark" ? "#141210" : "#f1ecdf");
}

export function toggleHighContrast() {
  themeState.highContrast = !themeState.highContrast;
  try {
    localStorage.setItem("coskrib-contrast", themeState.highContrast ? "1" : "0");
  } catch {
    // ignore persistence failures
  }
  applyTheme(themeState.value);
}

export function setTheme(value) {
  themeState.value = value;
  try {
    localStorage.setItem(STORAGE_KEY, value);
  } catch {
    // ignore persistence failures
  }
  applyTheme(value);
}

export function toggleTheme() {
  setTheme(themeState.value === "dark" ? "light" : "dark");
}
