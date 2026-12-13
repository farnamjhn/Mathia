// Applies the monochrome theme by toggling `.dark` on <html>. The choice is
// stored under "mathia-theme" (the reference design's key) and mirrored to the
// native window frame through Tauri. Runs synchronously in <head> so the first
// paint is already correct.
(function () {
  "use strict";

  const STORAGE_KEY = "mathia-theme";
  const LEGACY_KEY = "color-scheme";
  const root = document.documentElement;
  const darkMedia = window.matchMedia
    ? window.matchMedia("(prefers-color-scheme: dark)")
    : null;

  function readStored() {
    try {
      const value = localStorage.getItem(STORAGE_KEY);
      if (value === "light" || value === "dark") return value;
      const legacy = localStorage.getItem(LEGACY_KEY);
      if (legacy === "light" || legacy === "dark") {
        localStorage.setItem(STORAGE_KEY, legacy);
        localStorage.removeItem(LEGACY_KEY);
        return legacy;
      }
    } catch (_) {
      /* Storage may be blocked; fall back to the system preference. */
    }
    return null;
  }

  function writeStored(value) {
    try {
      localStorage.setItem(STORAGE_KEY, value);
    } catch (_) {
      /* Keep applying the choice in memory. */
    }
  }

  function systemTheme() {
    return darkMedia && darkMedia.matches ? "dark" : "light";
  }

  let stored = readStored();
  let current = stored || systemTheme();

  function updateMeta(theme) {
    const meta = document.querySelector('meta[name="color-scheme"]');
    if (meta) meta.content = theme === "dark" ? "dark" : "light";
  }

  function updateButton(theme) {
    const button = document.getElementById("theme-toggle");
    if (!button) return;
    button.title =
      theme === "dark"
        ? "Switch to light monochrome"
        : "Switch to dark monochrome";
    button.setAttribute(
      "aria-label",
      theme === "dark" ? "Switch to light theme" : "Switch to dark theme"
    );
  }

  function syncNative(theme) {
    const invoke = window.__TAURI__?.core?.invoke;
    if (typeof invoke !== "function") return;
    invoke("set_window_theme", { theme }).catch(() => {
      /* Ignore outside Tauri or before native sync is ready. */
    });
  }

  function apply(theme, persist) {
    current = theme === "dark" ? "dark" : "light";
    root.classList.toggle("dark", current === "dark");
    root.style.colorScheme = current;
    updateMeta(current);
    updateButton(current);
    if (persist) {
      stored = current;
      writeStored(current);
    }
    syncNative(current);
  }

  // Paint the right theme before the body is parsed.
  apply(current, false);

  document.addEventListener("DOMContentLoaded", () => {
    updateButton(current);

    const button = document.getElementById("theme-toggle");
    if (button) {
      button.addEventListener("click", () => {
        apply(current === "dark" ? "light" : "dark", true);
      });
    }

    window.addEventListener("storage", (event) => {
      if (event.key === STORAGE_KEY || event.key === null) {
        const next = readStored();
        apply(next || systemTheme(), false);
      }
    });

    if (darkMedia) {
      darkMedia.addEventListener("change", () => {
        // Only follow the OS when the reader has not pinned a theme.
        if (!readStored()) apply(systemTheme(), false);
      });
    }
  });
})();
