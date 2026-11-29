// Color Palette window. Edits the global document color scheme and saves it
// through the Rust side; the main window receives the same scheme as an event.
(function () {
  "use strict";

  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);

  const els = {
    fields: $("color-fields"),
    modeToggle: $("mode-toggle"),
    pickerLabel: $("picker-label"),
    pickerHex: $("picker-hex"),
    square: $("picker-square"),
    thumb: $("picker-thumb"),
    hue: $("picker-hue"),
    sample: $("palette-sample"),
    status: $("colors-status"),
    export: $("colors-export"),
    import: $("colors-import"),
    reset: $("colors-reset"),
    close: $("colors-close"),
  };

  let fields = [];
  let scheme = null;
  let mode = "light";
  let selectedKey = "text";
  let hue = 0;
  let sat = 1;
  let val = 1;
  let saveTimer = null;
  let saveSeq = 0;
  let lastSave = Promise.resolve();
  const rows = new Map();

  function status(text, isError) {
    els.status.textContent = text;
    els.status.classList.toggle("error", Boolean(isError));
  }

  function normalizeHex(raw) {
    const trimmed = String(raw).trim();
    if (!trimmed.startsWith("#")) return null;
    const hex = trimmed.slice(1);
    if (!/^[0-9a-fA-F]+$/.test(hex)) return null;
    const lower = hex.toLowerCase();
    if (lower.length === 3 || lower.length === 4) {
      return "#" + Array.from(lower, (c) => c + c).join("");
    }
    if (lower.length === 6 || lower.length === 8) return "#" + lower;
    return null;
  }

  function parseHex(hex) {
    const h = hex.slice(1);
    return {
      r: parseInt(h.slice(0, 2), 16),
      g: parseInt(h.slice(2, 4), 16),
      b: parseInt(h.slice(4, 6), 16),
      a: h.length === 8 ? parseInt(h.slice(6, 8), 16) : null,
    };
  }

  function toHex({ r, g, b, a }) {
    const rgb = [r, g, b].map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");
    return "#" + rgb + (a == null ? "" : a.toString(16).padStart(2, "0"));
  }

  function rgbToHsv(r, g, b) {
    const rr = r / 255;
    const gg = g / 255;
    const bb = b / 255;
    const max = Math.max(rr, gg, bb);
    const min = Math.min(rr, gg, bb);
    const d = max - min;
    let h = 0;
    if (d !== 0) {
      if (max === rr) h = ((gg - bb) / d) % 6;
      else if (max === gg) h = (bb - rr) / d + 2;
      else h = (rr - gg) / d + 4;
      h *= 60;
      if (h < 0) h += 360;
    }
    return { h, s: max === 0 ? 0 : d / max, v: max };
  }

  function hsvToRgb(h, s, v) {
    const c = v * s;
    const hp = (((h % 360) + 360) % 360) / 60;
    const x = c * (1 - Math.abs((hp % 2) - 1));
    let r = 0;
    let g = 0;
    let b = 0;
    if (hp < 1) [r, g, b] = [c, x, 0];
    else if (hp < 2) [r, g, b] = [x, c, 0];
    else if (hp < 3) [r, g, b] = [0, c, x];
    else if (hp < 4) [r, g, b] = [0, x, c];
    else if (hp < 5) [r, g, b] = [x, 0, c];
    else [r, g, b] = [c, 0, x];
    const m = v - c;
    return { r: (r + m) * 255, g: (g + m) * 255, b: (b + m) * 255 };
  }

  function fieldByKey(key) {
    return fields.find((field) => field.key === key);
  }

  function setPickerVars() {
    els.square.style.setProperty("--picker-hue", String(hue));
    els.square.style.setProperty("--picker-s", String(sat));
    els.square.style.setProperty("--picker-v", String(val));
    els.hue.style.setProperty("--picker-hue", String(hue));
  }

  function updateSample() {
    for (const field of fields) {
      els.sample.style.setProperty(field.css_var, scheme[mode][field.key]);
    }
  }

  function updateRow(key, syncInput) {
    const row = rows.get(key);
    if (!row) return;
    const value = scheme[mode][key];
    row.swatch.style.background = value;
    if (syncInput && document.activeElement !== row.input) {
      row.input.value = value;
    }
  }

  function selectField(key) {
    if (!fieldByKey(key)) return;
    selectedKey = key;
    for (const [rowKey, row] of rows) {
      row.row.setAttribute("aria-selected", String(rowKey === key));
    }
    const field = fieldByKey(key);
    const value = scheme[mode][key];
    els.pickerLabel.textContent = field.label;
    els.pickerHex.textContent = value;
    const { r, g, b } = parseHex(value);
    const hsv = rgbToHsv(r, g, b);
    if (hsv.s > 0) hue = hsv.h;
    sat = hsv.s;
    val = hsv.v;
    els.hue.value = String(Math.round(hue));
    setPickerVars();
  }

  function applyPickerColor() {
    const { r, g, b } = hsvToRgb(hue, sat, val);
    const current = parseHex(scheme[mode][selectedKey]);
    const hex = toHex({ r, g, b, a: current.a });
    scheme[mode][selectedKey] = hex;
    els.pickerHex.textContent = hex;
    updateRow(selectedKey, true);
    updateSample();
    scheduleSave();
  }

  function onHexInput(key, input) {
    const normalized = normalizeHex(input.value);
    if (!normalized) {
      input.classList.add("invalid");
      return;
    }
    input.classList.remove("invalid");
    scheme[mode][key] = normalized;
    updateRow(key, false);
    if (key === selectedKey) {
      els.pickerHex.textContent = normalized;
      const { r, g, b } = parseHex(normalized);
      const hsv = rgbToHsv(r, g, b);
      if (hsv.s > 0) hue = hsv.h;
      sat = hsv.s;
      val = hsv.v;
      els.hue.value = String(Math.round(hue));
      setPickerVars();
    }
    updateSample();
    scheduleSave();
  }

  function renderFields() {
    rows.clear();
    els.fields.replaceChildren();
    for (const field of fields) {
      const row = document.createElement("div");
      row.className = "color-row";
      row.dataset.key = field.key;
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", "false");

      const label = document.createElement("span");
      label.className = "color-label";
      label.textContent = field.label;

      const swatch = document.createElement("span");
      swatch.className = "color-swatch";

      const input = document.createElement("input");
      input.className = "color-hex";
      input.type = "text";
      input.spellcheck = false;
      input.autocomplete = "off";
      input.setAttribute("aria-label", field.label + " hex color");

      row.append(label, swatch, input);
      row.addEventListener("click", (event) => {
        if (event.target !== input) selectField(field.key);
      });
      input.addEventListener("focus", () => selectField(field.key));
      input.addEventListener("input", () => onHexInput(field.key, input));
      input.addEventListener("blur", () => {
        input.classList.remove("invalid");
        input.value = scheme[mode][field.key];
      });
      els.fields.append(row);
      rows.set(field.key, { row, swatch, input });
    }
  }

  function renderMode() {
    for (const button of els.modeToggle.querySelectorAll("[data-mode]")) {
      button.setAttribute("aria-checked", String(button.dataset.mode === mode));
    }
    for (const field of fields) updateRow(field.key, true);
    updateSample();
    selectField(fieldByKey(selectedKey) ? selectedKey : fields[0]?.key);
  }

  function applyView(view) {
    if (saveTimer) {
      window.clearTimeout(saveTimer);
      saveTimer = null;
    }
    scheme = view.scheme;
    fields = view.fields || [];
    renderFields();
    renderMode();
  }

  function scheduleSave() {
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(save, 150);
  }

  async function save() {
    const seq = ++saveSeq;
    const request = invoke("set_color_scheme", { scheme });
    lastSave = request.catch(() => {});
    try {
      await request;
      if (seq === saveSeq) status("");
    } catch (error) {
      if (seq === saveSeq) status(String(error), true);
    }
  }

  function setupPicker() {
    let dragging = false;
    const update = (event) => {
      const rect = els.square.getBoundingClientRect();
      const x = Math.min(Math.max(event.clientX - rect.left, 0), rect.width);
      const y = Math.min(Math.max(event.clientY - rect.top, 0), rect.height);
      sat = rect.width === 0 ? 0 : x / rect.width;
      val = rect.height === 0 ? 0 : 1 - y / rect.height;
      setPickerVars();
      applyPickerColor();
    };
    els.square.addEventListener("pointerdown", (event) => {
      dragging = true;
      els.square.setPointerCapture(event.pointerId);
      update(event);
    });
    els.square.addEventListener("pointermove", (event) => {
      if (dragging) update(event);
    });
    const stop = (event) => {
      dragging = false;
      if (els.square.hasPointerCapture(event.pointerId)) {
        els.square.releasePointerCapture(event.pointerId);
      }
    };
    els.square.addEventListener("pointerup", stop);
    els.square.addEventListener("pointercancel", stop);
    els.hue.addEventListener("input", () => {
      hue = Number(els.hue.value);
      setPickerVars();
      applyPickerColor();
    });
  }

  els.modeToggle.addEventListener("click", (event) => {
    const button = event.target.closest("[data-mode]");
    if (!button || button.dataset.mode === mode) return;
    if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
    mode = button.dataset.mode;
    renderMode();
  });

  els.export.addEventListener("click", async () => {
    try {
      if (saveTimer) {
        window.clearTimeout(saveTimer);
        saveTimer = null;
        await save();
      }
      const dest = await invoke("export_color_scheme");
      if (dest) status("Saved to " + dest);
    } catch (error) {
      status(String(error), true);
    }
  });

  els.import.addEventListener("click", async () => {
    try {
      await lastSave;
      const view = await invoke("import_color_scheme");
      if (view) {
        applyView(view);
        status("Color scheme imported");
      }
    } catch (error) {
      status(String(error), true);
    }
  });

  els.reset.addEventListener("click", async () => {
    try {
      await lastSave;
      const view = await invoke("reset_color_scheme");
      applyView(view);
      status("Restored the built-in colors");
    } catch (error) {
      status(String(error), true);
    }
  });

  els.close.addEventListener("click", async () => {
    if (saveTimer) {
      window.clearTimeout(saveTimer);
      saveTimer = null;
      await save();
    }
    window.__TAURI__.window.getCurrentWindow().close();
  });

  window.addEventListener("beforeunload", () => {
    if (saveTimer) {
      window.clearTimeout(saveTimer);
      saveTimer = null;
      invoke("set_color_scheme", { scheme }).catch(() => {});
    }
  });

  listen("color-scheme-changed", (event) => {
    const view = event.payload;
    if (!view || !view.scheme) return;
    if (JSON.stringify(view.scheme) !== JSON.stringify(scheme)) applyView(view);
  });

  setupPicker();
  invoke("get_color_scheme")
    .then(applyView)
    .catch((error) => status(String(error), true));
})();
