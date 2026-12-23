import { bindPopup, choice, createFormatPicker, styleSelect } from "./demo-pickers.js";

const clamp = (value, min, max) => Math.min(max, Math.max(min, value));
const center = { pan: 0, tilt: 0, zoom: 1 };
const arrows = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
const isoSteps = [100, 125, 160, 200, 250, 320, 400, 500, 640, 800, 1000, 1250, 1600, 2000, 2500, 3200];
const shutterSteps = [30, 40, 50, 60, 80, 100, 120, 160, 200, 240, 320, 400, 500, 640, 800, 1000, 1600, 2000, 4000, 8000];
const colorFields = ["brightness", "contrast", "saturation", "sharpness"];
const autoFields = ["auto-exposure", "auto-focus", "auto-wb", "exposure", "focus", "temperature", "iso", "shutter"];
const profileFields = [...autoFields, ...colorFields, "filter"];
const storageKey = "open-360-link.web-presets";
const profilesStorageKey = "open-360-link.web-profiles";
const nameMaxLength = 64;

const cameraSpecs = {
  link2: {
    serial: "INSTA360SIM0001",
    slots: 6,
    gimbal: true,
    modes: ["manual", "tracking", "auto-frame", "whiteboard", "smart-whiteboard", "desk"],
    wideButtons: ["manual", "tracking", "whiteboard", "desk"],
  },
  link: {
    serial: "INSTA360SIM0002",
    slots: 10,
    gimbal: true,
    modes: ["manual", "tracking", "whiteboard", "overhead", "desk"],
    wideButtons: ["manual", "tracking", "whiteboard", "overhead", "desk"],
  },
  link2c: {
    serial: "INSTA360SIM0003",
    slots: 0,
    gimbal: false,
    modes: ["manual", "auto-frame", "whiteboard", "smart-whiteboard", "desk"],
    wideButtons: ["manual", "auto-frame", "whiteboard", "desk"],
  },
};

const modeTextKey = {
  manual: "manual",
  tracking: "aiTracking",
  "auto-frame": "autoFrame",
  whiteboard: "whiteboard",
  "smart-whiteboard": "smartWhiteboard",
  overhead: "overhead",
  desk: "deskView",
};

function sanitizePreset(entry) {
  if (!entry || typeof entry !== "object") return null;
  if (!Object.keys(center).every(key => Number.isFinite(entry[key]))) return null;
  if (Math.abs(entry.pan) > 1 || Math.abs(entry.tilt) > 1 || entry.zoom < 1 || entry.zoom > 4) return null;
  const preset = { pan: entry.pan, tilt: entry.tilt, zoom: entry.zoom };
  if (typeof entry.name === "string") {
    const trimmed = entry.name.trim().slice(0, nameMaxLength);
    if (trimmed) preset.name = trimmed;
  }
  return preset;
}

function loadPresets(camera) {
  const count = cameraSpecs[camera]?.slots ?? 6;
  if (!count) return [];
  try {
    const saved = JSON.parse(localStorage.getItem(`${storageKey}.${camera}`));
    if (Array.isArray(saved)) {
      return Array.from({ length: count }, (_, index) => sanitizePreset(saved[index]));
    }
  } catch {
    // Web storage can be disabled or cleared.
  }
  return Array(count).fill(null);
}

function defaultLegacyProfileName(index, used) {
  let n = index + 1;
  while (used.has(`Profile ${n}`)) n += 1;
  return `Profile ${n}`;
}

function loadProfiles(camera) {
  try {
    const saved = JSON.parse(localStorage.getItem(`${profilesStorageKey}.${camera}`));
    if (Array.isArray(saved)) {
      const entries = [];
      const used = new Set();
      for (const [index, entry] of saved.entries()) {
        let name = null;
        let values = null;
        if (Array.isArray(entry) && entry.length === profileFields.length) {
          // Legacy web demo format: bare array of field values.
          name = defaultLegacyProfileName(index, used);
          values = entry;
        } else if (
          entry && typeof entry === "object"
          && typeof entry.name === "string"
          && Array.isArray(entry.values)
          && entry.values.length === profileFields.length
        ) {
          const trimmed = entry.name.trim().slice(0, nameMaxLength);
          if (trimmed && !used.has(trimmed)) {
            name = trimmed;
            values = entry.values;
          }
        }
        if (name && values) {
          used.add(name);
          entries.push({ name, values });
        }
      }
      return entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    }
  } catch {
    // Web storage can be disabled or cleared.
  }
  return [];
}

function initializeInspectorScrollbar(root) {
  const inspector = root.querySelector(".demo-inspector");
  const scrollbar = root.querySelector(".demo-scrollbar");
  if (!scrollbar || !("ResizeObserver" in window)) return;
  const thumb = scrollbar.firstElementChild;
  let thumbHeight = 0;
  let grabOffset = 0;

  function syncScroll() {
    if (scrollbar.hidden) return;
    const height = inspector.clientHeight;
    const scrollRange = inspector.scrollHeight - height;
    const offset = scrollRange > 0 ? (height - thumbHeight) * inspector.scrollTop / scrollRange : 0;
    scrollbar.style.setProperty("--thumb-top", `${offset}px`);
  }

  function syncSize() {
    const height = inspector.clientHeight;
    const content = inspector.scrollHeight;
    scrollbar.hidden = !height || content <= height || getComputedStyle(inspector).overflowY === "visible";
    inspector.tabIndex = scrollbar.hidden ? -1 : 0;
    if (scrollbar.hidden) return;
    thumbHeight = clamp(height * height / content, 18, height);
    scrollbar.style.setProperty("--thumb-height", `${thumbHeight}px`);
    scrollbar.style.setProperty("--scrollbar-top", `${inspector.offsetTop}px`);
    scrollbar.style.setProperty("--scrollbar-height", `${height}px`);
    syncScroll();
  }

  function dragTo(clientY) {
    const travel = inspector.clientHeight - thumbHeight;
    if (travel <= 0) return;
    const offset = clientY - scrollbar.getBoundingClientRect().top - grabOffset;
    inspector.scrollTop = offset / travel * (inspector.scrollHeight - inspector.clientHeight);
  }

  scrollbar.addEventListener("pointerdown", event => {
    if (!event.isPrimary || event.button !== 0) return;
    event.preventDefault();
    grabOffset = thumb.contains(event.target) ? event.clientY - thumb.getBoundingClientRect().top : thumbHeight / 2;
    scrollbar.setPointerCapture(event.pointerId);
    dragTo(event.clientY);
  });
  scrollbar.addEventListener("pointermove", event => {
    if (scrollbar.hasPointerCapture(event.pointerId)) dragTo(event.clientY);
  });
  inspector.addEventListener("scroll", syncScroll, { passive: true });
  inspector.toggleAttribute("data-custom-scrollbar", true);
  const observer = new ResizeObserver(syncSize);
  observer.observe(inspector);
  for (const panel of inspector.children) observer.observe(panel);
  syncSize();
}

function initializeOverlays(element, text) {
  const board = element("board");
  const outline = board.querySelector("polygon");
  const defaults = [[18, 16], [82, 16], [82, 78], [18, 78]];
  let points;

  function drawBoard() {
    outline.setAttribute("points", points.join(" "));
    points.forEach(([x, y], index) => {
      handles[index].style.left = `${x}%`;
      handles[index].style.top = `${y}%`;
    });
  }

  const handles = defaults.map((_, index) => {
    const handle = document.createElement("button");
    handle.type = "button";
    function move(x, y) {
      points[index] = [clamp(x, 0, 100), clamp(y, 0, 100)];
      drawBoard();
    }
    handle.addEventListener("pointerdown", event => {
      if (event.isPrimary && event.button === 0) handle.setPointerCapture(event.pointerId);
    });
    handle.addEventListener("pointermove", event => {
      if (!handle.hasPointerCapture(event.pointerId)) return;
      const bounds = board.getBoundingClientRect();
      move((event.clientX - bounds.left) * 100 / bounds.width, (event.clientY - bounds.top) * 100 / bounds.height);
    });
    handle.addEventListener("keydown", event => {
      if (!Object.hasOwn(arrows, event.key)) return;
      event.preventDefault();
      const [dx, dy] = arrows[event.key];
      move(points[index][0] + dx, points[index][1] + dy);
    });
    board.append(handle);
    return handle;
  });
  element("rescan").addEventListener("click", () => {
    points = defaults.slice();
    drawBoard();
  });
  element("adjust-board").addEventListener("click", () => handles[0].focus());

  const zones = Array.from({ length: 4 }, () => {
    const area = document.createElement("span");
    const button = choice("", false, () => setActive(area.hidden));
    function setActive(active) {
      button.setAttribute("aria-pressed", String(active));
      area.hidden = !active;
    }
    element("exclusion-area").append(area);
    element("zones").append(button);
    return { area, button, setActive };
  });
  element("clear-zones").addEventListener("click", () => zones.forEach(zone => zone.setActive(false)));

  return {
    localize() {
      handles.forEach((handle, i) => {
        handle.title = text("corner", "Board corner {n}. Drag or use arrow keys.", { n: i + 1 });
        handle.setAttribute("aria-label", handle.title);
      });
      zones.forEach(({ button, area }, i) => {
        button.textContent = area.textContent = text("zone", "Zone {n}", { n: i + 1 });
      });
    },
    snapshot: () => ({ points, zones: zones.map(zone => !zone.area.hidden) }),
    restore(saved) {
      points = saved?.points ?? defaults.slice();
      drawBoard();
      zones.forEach((zone, i) => zone.setActive(saved?.zones[i] ?? false));
    },
  };
}

export function initializeDemo() {
  const root = document.getElementById("camera-demo");
  const element = name => document.getElementById(`demo-${name}`);
  const frame = element("frame");
  const scene = element("scene");
  const joystick = element("joystick");
  const cropBox = element("crop-box");
  const cropRect = element("crop-rect");
  const camera = element("camera");
  const lockButton = element("format-lock");
  const lockHint = element("lock-hint");
  const modes = Array.from(root.querySelectorAll("[data-demo-mode]"));
  const modePicker = element("mode-picker");
  const modeMenu = element("mode-menu");
  const deskPitch = element("desk-pitch");
  const mic = element("recording-mic");
  const flicker = element("antiflicker");
  const speeds = Array.from(root.querySelectorAll('[name="demo-speed"]'));
  const save = element("save");
  const presetFull = element("preset-full");
  const presetMenu = element("preset-menu");
  const presetMenuList = element("preset-menu-list");
  const presets = element("presets");
  const presetEditorEl = element("preset-editor");
  const presetGroupHead = root.querySelector(".demo-preset-group .demo-section-head");
  const presetNote = root.querySelector(".demo-preset-note");
  const profileSave = element("profile-save");
  const profiles = element("profiles");
  const profileEditorEl = element("profile-editor");
  const profileErrorEl = element("profile-error");
  const toolbar = element("toolbar");
  const toolbarPanel = element("toolbar-panel");
  const toolbarTabs = Array.from(toolbar.querySelectorAll("[data-toolbar-tab]"));
  const toolbarPanels = Array.from(toolbarPanel.querySelectorAll("[data-toolbar-panel]"));
  const controls = Object.fromEntries(profileFields.map(name => [name, element(name)]));
  const hdrControl = element("hdr");
  const rollControl = element("roll");
  const colorDetails = element("color-details");
  const cameraPresets = new Map();
  const cameraProfiles = new Map();
  const cameraSettings = new Map();
  const unsaved = new Set();
  const inspector = root.querySelector(".demo-inspector");
  const fields = [element("group"), deskPitch, ...inspector.querySelectorAll("input, select")];
  const isToggle = field => field.type === "checkbox" || field.type === "radio";
  const readFields = () => fields.map(field => isToggle(field) ? field.checked : field.value);
  const defaults = readFields();
  let strings = {};
  let view = { ...center };
  let mode = "manual";
  let pointer;
  let stick;
  let cropDrag;
  let selectedSlot;
  let presetEditor = null; // null | { kind: "rename", slot, draft } | { kind: "delete", slot }
  let profileEditor = null; // null | { kind: "name", old: string | null, draft } | { kind: "delete", name }
  let profileError = "";
  let activeToolbarTab = null;

  const text = (key, fallback, vars = null) => {
    let value = strings[key] ?? fallback;
    if (vars) {
      for (const [k, v] of Object.entries(vars)) value = value.replaceAll(`{${k}}`, String(v));
    }
    return value;
  };
  const formatPicker = createFormatPicker(root, element, text);
  const syncSelects = Array.from(root.querySelectorAll(".demo-select select"), styleSelect);
  const overlays = initializeOverlays(element, text);
  const closeMenus = (except = null) => {
    for (const menu of root.querySelectorAll("details.demo-preset-menu[open], details.demo-preset-card-menu[open], details.demo-profile-menu[open]")) {
      if (menu !== except) menu.open = false;
    }
  };
  const sortProfiles = list => list.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  const presetDisplayName = (slot, entry) => entry?.name || text("presetName", "Preset {n}", { n: slot + 1 });

  const spec = () => cameraSpecs[camera.value] ?? cameraSpecs.link2;
  const getSlots = () => {
    if (!cameraPresets.has(camera.value)) cameraPresets.set(camera.value, loadPresets(camera.value));
    return cameraPresets.get(camera.value);
  };
  const getProfiles = () => {
    if (!cameraProfiles.has(camera.value)) cameraProfiles.set(camera.value, loadProfiles(camera.value));
    return cameraProfiles.get(camera.value);
  };
  const measure = (name, fallback = 0) => controls[name]?.valueAsNumber ?? fallback;
  const enabled = name => controls[name]?.checked ?? true;
  const number = (value, signDisplay = "auto", digits = 1) => value.toLocaleString(document.documentElement.lang, {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
    signDisplay,
  });

  // At 1× the photo still has a margin to simulate the gimbal's range of motion.
  const sceneScale = zoom => zoom / 0.73;
  const travel = zoom => (sceneScale(zoom) - 1) / 2;
  const canDragPreview = () => spec().gimbal && mode === "manual" && !root.hasAttribute("data-paused");

  function setFraming(style, { pan, tilt, zoom }) {
    style.setProperty("--pan", `${-pan * travel(zoom) * 100}%`);
    style.setProperty("--tilt", `${-tilt * travel(zoom) * 100}%`);
    style.setProperty("--zoom", sceneScale(zoom));
  }

  function updateCropBox() {
    if (!cropBox || !cropRect) return;
    const fullLabel = cropBox.querySelector(".demo-crop-full");
    const zoomed = view.zoom > 1.01;
    fullLabel.hidden = zoomed;
    cropRect.hidden = !zoomed;
    if (!zoomed) return;
    const widthPct = 100 / view.zoom;
    const heightPct = 100 / view.zoom;
    const leftPct = (0.5 + view.pan * 0.5) * (100 - widthPct);
    const topPct = (0.5 + view.tilt * 0.5) * (100 - heightPct);
    cropRect.style.width = `${widthPct}%`;
    cropRect.style.height = `${heightPct}%`;
    cropRect.style.left = `${leftPct}%`;
    cropRect.style.top = `${topPct}%`;
  }

  function updateMicrophone() {
    for (const button of root.querySelectorAll(".demo-mic")) {
      button.setAttribute("aria-pressed", String(mic.checked));
      button.title = mic.checked ? text("micOn", "Microphone enabled for recording.") : text("micOff", "Microphone off.");
      button.querySelector("use").setAttribute("href", `./demo-icons.svg#${mic.checked ? "mic" : "mic-off"}`);
    }
  }
  for (const button of root.querySelectorAll(".demo-mic")) {
    button.addEventListener("click", () => {
      mic.checked = !mic.checked;
      updateMicrophone();
    });
  }
  mic.addEventListener("change", updateMicrophone);

  function updateToolbarChoices() {
    const speed = element("tb-speed");
    const antiFlicker = element("tb-flicker");
    const speedLabel = input => input.value === "quick" ? text("fast", "Fast") : input.parentElement.textContent;
    speed.replaceChildren(...speeds.map(input => choice(speedLabel(input), input.checked, () => {
      input.click();
      updateToolbarChoices();
      speed.querySelector('[aria-pressed="true"]').focus();
    })));
    antiFlicker.replaceChildren(...Array.from(flicker.options, option => choice(option.textContent, option.selected, () => {
      flicker.value = option.value;
      flicker.dispatchEvent(new Event("change", { bubbles: true }));
      updateToolbarChoices();
      antiFlicker.querySelector('[aria-pressed="true"]').focus();
    })));
  }

  function syncToolbarMirror() {
    const tbZoom = element("toolbar-zoom");
    if (tbZoom) tbZoom.value = String(view.zoom);
    const tbZoomVal = element("toolbar-zoom-value");
    if (tbZoomVal) tbZoomVal.value = `${number(view.zoom, "auto", 2)}×`;
    const tbOut = element("toolbar-zoom-out");
    const tbIn = element("toolbar-zoom-in");
    if (tbOut) tbOut.disabled = view.zoom <= 1;
    if (tbIn) tbIn.disabled = view.zoom >= 4;
    const modeLabel = element("toolbar-mode-name");
    if (modeLabel) {
      const key = modeTextKey[mode] ?? "manual";
      modeLabel.textContent = strings[key] ?? mode;
    }
    const syncCheck = (tbId, src) => {
      const target = element(tbId);
      if (target && src) target.checked = src.checked;
    };
    syncCheck("tb-hdr", hdrControl);
    syncCheck("tb-ae", controls["auto-exposure"]);
    syncCheck("tb-af", controls["auto-focus"]);
    syncCheck("tb-awb", controls["auto-wb"]);
    syncCheck("tb-gestures", element("gestures"));
    syncCheck("tb-palm", element("palm"));
    syncCheck("tb-v", element("gesture-v"));
    syncCheck("tb-l", element("gesture-l"));
    syncCheck("tb-mirror-h", element("mirror-h"));
    syncCheck("tb-mirror-v", element("mirror-v"));
    syncCheck("tb-denoise", element("denoise"));
    for (const id of ["tb-palm", "tb-v", "tb-l"]) {
      element(id).parentElement.hidden = !element("gestures").checked;
    }
    for (const button of toolbar.querySelectorAll(".demo-toolbar-gimbal button")) {
      button.disabled = mode !== "manual";
    }
    const tbAe = element("tb-ae");
    tbAe.parentElement.hidden = hdrControl.checked;
    element("tb-exposure").parentElement.hidden = hdrControl.checked || !tbAe.checked;
    for (const name of ["exposure", "brightness", "contrast", "saturation"]) {
      const target = element(`tb-${name}`);
      if (target && controls[name]) target.value = controls[name].value;
    }
  }

  function draw() {
    setFraming(scene.style, mode === "desk" ? { ...view, tilt: deskPitch.valueAsNumber / -90 } : view);
    element("desk-value").value = `${number(deskPitch.valueAsNumber)}°`;
    updateCropBox();
    element("zoom-value").value = `${number(view.zoom)}x`;
    element("zoom-in").disabled = view.zoom >= 4;
    element("zoom-out").disabled = view.zoom <= 1;

    const hdrOn = Boolean(hdrControl?.checked);
    for (const name of ["auto-exposure", "exposure", "iso", "shutter"]) {
      if (controls[name]) controls[name].disabled = hdrOn;
    }

    const exposure = measure("exposure");
    const focus = measure("focus", 100);
    element("exposure-value").value = `${number(exposure, "always")} EV`;
    element("focus-value").value = `${focus}%`;
    const isoIndex = clamp(Math.round(measure("iso", 0)), 0, isoSteps.length - 1);
    const shutterIndex = clamp(Math.round(measure("shutter", 3)), 0, shutterSteps.length - 1);
    const iso = isoSteps[isoIndex];
    const shutter = shutterSteps[shutterIndex];
    const brightness = measure("brightness", 50);
    const ev = (hdrOn || enabled("auto-exposure"))
      ? (hdrOn ? 0 : exposure)
      : Math.log2((iso / 100) * (60 / shutter));
    const temperature = measure("temperature", 6500);
    const warm = enabled("auto-wb") ? 0 : (temperature - 6500) / 9000;
    const outputs = { temperature: `${temperature}K`, iso, shutter: `1/${shutter} s` };
    for (const name of colorFields) outputs[name] = `${measure(name, 50)}%`;
    for (const [name, value] of Object.entries(outputs)) {
      const output = element(`${name}-value`);
      if (output) output.value = value;
    }

    const hdrBoost = hdrOn ? 1.06 : 1;
    const hdrContrast = hdrOn ? 0.94 : 1;
    const balance = Math.abs(warm);
    const contrast = Math.max(0, measure("contrast", 50) / 50) * hdrContrast;
    const saturation = Math.max(0, measure("saturation", 50) / 50) * (hdrOn ? 1.08 : 1);
    const sharpness = measure("sharpness", 50);
    const sharpContrast = 1 + (sharpness - 50) / 350;
    const blur = enabled("auto-focus") ? 0 : (100 - focus) / 18;
    const retouch = element("retouch")?.checked ? (element("retouch-intensity")?.valueAsNumber ?? 30) / 100 : 0;
    const totalBlur = blur + retouch * 0.65;
    const roll = camera.value === "link" ? (rollControl?.valueAsNumber ?? 0) : 0;
    if (element("roll-value")) element("roll-value").value = `${number(roll)}°`;

    scene.style.setProperty("--brightness", (0.5 + brightness / 100) * 2 ** (ev / 2) * hdrBoost);
    scene.style.setProperty("--contrast", contrast * sharpContrast);
    scene.style.setProperty("--saturation", saturation);
    scene.style.setProperty("--blur", `${totalBlur}px`);
    scene.style.setProperty("--sepia", balance);
    scene.style.setProperty("--hue", warm < 0 ? "155deg" : "0deg");
    scene.style.setProperty("--roll", `${roll}deg`);
    scene.style.setProperty("--mirror-x", element("mirror-h")?.checked ? -1 : 1);
    scene.style.setProperty("--mirror-y", element("mirror-v")?.checked ? -1 : 1);
    if (controls.filter) root.dataset.filter = controls.filter.value;
    syncToolbarMirror();
  }

  function clearSelectedShot() {
    if (selectedSlot === undefined) return;
    selectedSlot = undefined;
    const active = presets.querySelector('[data-selected="true"]');
    if (active) {
      active.dataset.selected = "false";
      active.querySelector("[data-demo-recall]").setAttribute("aria-pressed", "false");
    }
  }

  function aim(pan, tilt) {
    if (view.pan !== clamp(pan, -1, 1) || view.tilt !== clamp(tilt, -1, 1)) clearSelectedShot();
    view.pan = clamp(pan, -1, 1);
    view.tilt = clamp(tilt, -1, 1);
    setFraming(scene.style, view);
    updateCropBox();
  }

  function nudge(pan, tilt) {
    if (!spec().gimbal && view.zoom <= 1.01) return;
    aim(view.pan + 0.2 * pan, view.tilt + 0.2 * tilt);
  }

  function zoomTo(zoom) {
    if (view.zoom !== clamp(zoom, 1, 4)) clearSelectedShot();
    view.zoom = clamp(zoom, 1, 4);
    if (!spec().gimbal && view.zoom <= 1.01) {
      view.pan = 0;
      view.tilt = 0;
    }
    draw();
  }

  function updateToolbarModes() {
    const container = toolbarPanel.querySelector('[data-toolbar-panel="mode"]');
    if (!container) return;
    container.replaceChildren();
    for (const m of spec().modes) {
      container.append(choice(strings[modeTextKey[m]] ?? m, m === mode, () => {
        setMode(m);
        setToolbarTab(null);
        toolbar.querySelector('[data-toolbar-tab="mode"]').focus();
      }));
    }
  }

  function updateModeOptions() {
    const currentSpec = spec();
    for (const button of modes) {
      const visible = currentSpec.wideButtons.includes(button.dataset.demoMode);
      button.hidden = !visible;
    }
    modePicker.dataset.hasExtra = String(camera.value !== "link" || mode === "desk");
    modePicker.toggleAttribute("data-extra-active", !currentSpec.wideButtons.includes(mode));
    element("mode-label").textContent = strings[modeTextKey[mode]] ?? mode;
    updateToolbarModes();
  }

  function setMode(value) {
    if (!spec().modes.includes(value)) value = "manual";
    mode = value;
    root.dataset.mode = mode;
    for (const button of modes) button.setAttribute("aria-pressed", String(button.dataset.demoMode === value));
    updateModeOptions();
    draw();
    updatePresets();
  }

  function setPaused(paused) {
    root.toggleAttribute("data-paused", paused);
    const label = paused ? text("resume", "Resume preview") : text("pause", "Pause preview");
    element("pause").setAttribute("aria-label", label);
    element("pause").title = label;
    formatPicker.updateLock();
  }

  function setToolbarTab(tab) {
    activeToolbarTab = activeToolbarTab === tab ? null : tab;
    toolbarPanel.hidden = !activeToolbarTab;
    for (const btn of toolbarTabs) {
      btn.setAttribute("aria-pressed", String(btn.dataset.toolbarTab === activeToolbarTab));
    }
    for (const panel of toolbarPanels) {
      panel.hidden = panel.dataset.toolbarPanel !== activeToolbarTab;
    }
  }

  function setCompact(compact) {
    root.toggleAttribute("data-compact", compact);
    toolbar.hidden = !compact;
    element("compact").setAttribute("aria-pressed", String(compact));
    if (!compact) setToolbarTab(null);
    else {
      syncToolbarMirror();
      updateToolbarChoices();
    }
    element(compact ? "expand" : "compact").focus();
  }

  function savePresetToSlot(slot) {
    const slots = getSlots();
    if (!spec().gimbal || mode !== "manual" || slot < 0 || slot >= slots.length || slots[slot]) return;
    slots[slot] = { pan: view.pan, tilt: view.tilt, zoom: view.zoom };
    selectedSlot = slot;
    presetEditor = null;
    closeMenus();
    storeSlots();
    updatePresets();
  }

  function startPresetRename(slot) {
    const slots = getSlots();
    if (!slots[slot]) return;
    presetEditor = { kind: "rename", slot, draft: presetDisplayName(slot, slots[slot]) };
    closeMenus();
    updatePresets({ focusEditor: true, selectEditor: true });
  }

  function startPresetDelete(slot) {
    const slots = getSlots();
    if (!slots[slot]) return;
    presetEditor = { kind: "delete", slot };
    closeMenus();
    updatePresets({ focusEditor: true });
  }

  function commitPresetRename(slot, draft) {
    const trimmed = draft.trim().slice(0, nameMaxLength);
    if (!trimmed) return false;
    const slots = getSlots();
    if (!slots[slot]) return false;
    slots[slot].name = trimmed;
    presetEditor = null;
    storeSlots();
    updatePresets();
    presets.querySelector(`[data-preset-menu-trigger="${slot}"]`)?.focus();
    return true;
  }

  function commitPresetDelete(slot) {
    const slots = getSlots();
    if (!slots[slot]) return;
    slots[slot] = null;
    if (selectedSlot === slot) selectedSlot = undefined;
    presetEditor = null;
    storeSlots();
    updatePresets();
    (presets.querySelector("[data-preset-menu-trigger]") ?? presetMenu?.querySelector("summary"))?.focus();
  }

  function buildPresetActions(slot) {
    const renameBtn = document.createElement("button");
    renameBtn.type = "button";
    renameBtn.textContent = text("rename", "Rename");
    renameBtn.addEventListener("click", () => startPresetRename(slot));
    const deleteBtn = document.createElement("button");
    deleteBtn.type = "button";
    deleteBtn.textContent = text("delete", "Delete");
    deleteBtn.addEventListener("click", () => startPresetDelete(slot));
    return [renameBtn, deleteBtn];
  }

  function renderPresetEditor({ focusEditor = false, selectEditor = false } = {}) {
    if (!presetEditorEl) return;
    presetEditorEl.replaceChildren();
    if (!presetEditor) {
      presetEditorEl.hidden = true;
      return;
    }
    const slots = getSlots();
    const entry = slots[presetEditor.slot];
    if (!entry) {
      presetEditor = null;
      presetEditorEl.hidden = true;
      return;
    }
    presetEditorEl.hidden = false;
    const { slot } = presetEditor;
    if (presetEditor.kind === "rename") {
      const form = document.createElement("form");
      form.className = "demo-inline-editor";
      form.noValidate = true;

      const head = document.createElement("div");
      head.className = "demo-rename-head";
      const image = scene.querySelector("img");
      if (image?.currentSrc) {
        const thumb = document.createElement("span");
        thumb.className = "demo-rename-thumb";
        thumb.setAttribute("aria-hidden", "true");
        const photo = document.createElement("img");
        photo.alt = "";
        photo.src = image.currentSrc;
        setFraming(photo.style, entry);
        thumb.append(photo);
        head.append(thumb);
      }
      const title = document.createElement("h5");
      title.textContent = text("renamePresetHeading", "Rename preset {n}", { n: slot + 1 });
      head.append(title);

      const input = document.createElement("input");
      input.type = "text";
      input.maxLength = nameMaxLength;
      input.value = presetEditor.draft;
      input.placeholder = text("presetNameHint", "Preset name");
      input.setAttribute("aria-label", text("presetNameHint", "Preset name"));

      const actions = document.createElement("div");
      actions.className = "demo-inline-actions demo-inline-actions-end";

      const cancelBtn = document.createElement("button");
      cancelBtn.type = "button";
      cancelBtn.textContent = text("cancel", "Cancel");

      const saveBtn = document.createElement("button");
      saveBtn.type = "submit";
      saveBtn.className = "demo-primary-action";
      saveBtn.textContent = text("save", "Save");
      saveBtn.disabled = !presetEditor.draft.trim();

      input.addEventListener("input", () => {
        if (presetEditor?.kind === "rename") presetEditor.draft = input.value;
        saveBtn.disabled = !input.value.trim();
      });
      const cancelRename = () => {
        presetEditor = null;
        updatePresets();
        presets.querySelector(`[data-preset-menu-trigger="${slot}"]`)?.focus();
      };
      cancelBtn.addEventListener("click", cancelRename);
      form.addEventListener("keydown", event => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          cancelRename();
        }
      });
      form.addEventListener("submit", event => {
        event.preventDefault();
        commitPresetRename(slot, input.value);
      });

      actions.append(cancelBtn, saveBtn);
      form.append(head, input, actions);
      presetEditorEl.append(form);
      if (focusEditor) {
        input.focus();
        if (selectEditor) input.select();
      }
    } else if (presetEditor.kind === "delete") {
      const prompt = document.createElement("p");
      prompt.textContent = text("deletePresetConfirm", "Delete {name}?", {
        name: presetDisplayName(slot, entry),
      });
      const actions = document.createElement("div");
      actions.className = "demo-inline-actions";
      const confirmBtn = document.createElement("button");
      confirmBtn.type = "button";
      confirmBtn.textContent = text("deletePreset", "Delete preset");
      confirmBtn.addEventListener("click", () => commitPresetDelete(slot));
      const cancelBtn = document.createElement("button");
      cancelBtn.type = "button";
      cancelBtn.textContent = text("cancel", "Cancel");
      const cancelDelete = () => {
        presetEditor = null;
        updatePresets();
        presets.querySelector(`[data-preset-menu-trigger="${slot}"]`)?.focus();
      };
      cancelBtn.addEventListener("click", cancelDelete);
      presetEditorEl.onkeydown = event => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          cancelDelete();
        }
      };
      actions.append(confirmBtn, cancelBtn);
      presetEditorEl.append(prompt, actions);
      if (focusEditor) cancelBtn.focus();
    }
  }

  function updatePresets(options = {}) {
    const slots = getSlots();
    if (presetEditor && !slots[presetEditor.slot]) presetEditor = null;
    const renaming = presetEditor?.kind === "rename";
    const image = scene.querySelector("img");
    const canMove = spec().gimbal && mode === "manual";
    const firstFree = slots.findIndex(slot => !slot);
    const occupiedCount = slots.filter(Boolean).length;

    if (presetGroupHead) presetGroupHead.hidden = renaming;
    presets.hidden = renaming;
    const stored = !unsaved.has(`${storageKey}.${camera.value}`);
    presetNote.hidden = renaming || !spec().gimbal || !stored;
    element("preset-warning").hidden = stored;

    presets.replaceChildren();
    presets.dataset.columns = occupiedCount > 2 ? "3" : "2";
    for (const [index, saved] of slots.entries()) {
      if (!saved) continue;
      const name = presetDisplayName(index, saved);
      const card = document.createElement("div");
      card.className = "demo-preset-card";
      card.dataset.selected = String(index === selectedSlot);

      const button = document.createElement("button");
      button.type = "button";
      button.className = "demo-preset-recall";
      button.dataset.demoRecall = String(index);
      button.disabled = !canMove;
      button.setAttribute("aria-pressed", String(index === selectedSlot));
      button.title = text("recallPreset", "Recall {name}", { name });

      const thumbnail = document.createElement("span");
      thumbnail.className = "demo-preset-preview";
      thumbnail.setAttribute("aria-hidden", "true");
      const photo = document.createElement("img");
      photo.alt = "";
      if (image.currentSrc) photo.src = image.currentSrc;
      setFraming(photo.style, saved);
      thumbnail.append(photo);

      const caption = document.createElement("span");
      caption.className = "demo-preset-caption";
      const labelEl = document.createElement("span");
      labelEl.className = "demo-preset-name";
      labelEl.textContent = name;
      caption.append(labelEl);

      button.append(thumbnail, caption);

      const menuDetails = document.createElement("details");
      menuDetails.className = "demo-preset-card-menu";
      const summary = document.createElement("summary");
      summary.textContent = "…";
      summary.dataset.presetMenuTrigger = String(index);
      const optionsLabel = text("optionsFor", "Options for {name}", { name });
      summary.setAttribute("aria-label", optionsLabel);
      summary.title = optionsLabel;
      const menu = document.createElement("div");
      menu.className = "demo-menu";
      menu.append(...buildPresetActions(index));
      menuDetails.append(summary, menu);
      // Place the card menu below the card on the right; left-column cards open left-aligned if narrow.
      card.append(button, menuDetails);
      presets.append(card);
    }

    if (save) {
      save.hidden = !slots.length || firstFree < 0;
      save.disabled = !canMove || firstFree < 0;
    }
    if (presetFull) {
      const full = slots.length > 0 && firstFree < 0;
      presetFull.hidden = !full;
      if (full) {
        presetFull.textContent = text("presetsFull", "{n} of {total} saved", {
          n: slots.length,
          total: slots.length,
        });
      }
    }

    if (presetMenuList) {
      presetMenuList.replaceChildren();
      for (const [index, saved] of slots.entries()) {
        if (saved) {
          const name = presetDisplayName(index, saved);
          const sub = document.createElement("details");
          sub.className = "demo-submenu-group";
          const sum = document.createElement("summary");
          sum.textContent = `${index + 1}. ${name}`;
          const items = document.createElement("div");
          items.className = "demo-submenu-items";
          items.append(...buildPresetActions(index));
          sub.append(sum, items);
          presetMenuList.append(sub);
        } else {
          const saveBtn = document.createElement("button");
          saveBtn.type = "button";
          saveBtn.disabled = !canMove;
          saveBtn.textContent = text("saveToSlot", "Save to slot {n}", { n: index + 1 });
          saveBtn.addEventListener("click", () => savePresetToSlot(index));
          presetMenuList.append(saveBtn);
        }
      }
    }

    renderPresetEditor(options);
  }

  function storeForCamera(prefix, entries) {
    const key = `${prefix}.${camera.value}`;
    try {
      localStorage.setItem(key, JSON.stringify(entries));
      unsaved.delete(key);
    } catch {
      unsaved.add(key);
    }
  }

  function storeSlots() {
    storeForCamera(storageKey, getSlots());
  }

  function storeProfiles() {
    storeForCamera(profilesStorageKey, getProfiles());
  }

  function captureCurrentProfileValues() {
    return profileFields.map(name => {
      const control = controls[name];
      return control?.type === "checkbox" ? control.checked : control?.value;
    });
  }

  function applyProfileEntry(entry) {
    const hdrOn = Boolean(hdrControl?.checked);
    const aeIndex = profileFields.indexOf("auto-exposure");
    const evIndex = profileFields.indexOf("exposure");
    if (hdrOn) {
      const savedAuto = Boolean(entry.values[aeIndex]);
      const savedEv = Number(entry.values[evIndex]);
      const currentAuto = Boolean(controls["auto-exposure"]?.checked);
      const currentEv = measure("exposure");
      if (!savedAuto || !currentAuto || Math.abs(currentEv - savedEv) >= 0.01) {
        profileError = text("hdrExposureConflict", "Turn off HDR to recall this exposure profile.");
        updateProfileError();
        return;
      }
    }
    profileError = "";
    for (const [field, name] of profileFields.entries()) {
      if (hdrOn && ["auto-exposure", "exposure", "iso", "shutter"].includes(name)) continue;
      const control = controls[name];
      if (!control) continue;
      if (control.type === "checkbox") control.checked = Boolean(entry.values[field]);
      else control.value = String(entry.values[field]);
    }
    draw();
    for (const sync of syncSelects) sync();
    updateProfileError();
  }

  function updateProfileError() {
    if (!profileErrorEl) return;
    profileErrorEl.textContent = profileError;
    profileErrorEl.hidden = !profileError;
  }

  function startProfileSave() {
    profileError = "";
    profileEditor = { kind: "name", old: null, draft: "" };
    closeMenus();
    updateProfiles({ focusEditor: true });
  }

  function startProfileRename(name) {
    profileError = "";
    profileEditor = { kind: "name", old: name, draft: name };
    closeMenus();
    updateProfiles({ focusEditor: true, selectEditor: true });
  }

  function startProfileDelete(name) {
    profileError = "";
    profileEditor = { kind: "delete", name };
    closeMenus();
    updateProfiles({ focusEditor: true });
  }

  function commitProfileName(oldName, draft) {
    const trimmed = draft.trim().slice(0, nameMaxLength);
    if (!trimmed) {
      profileError = text("enterProfileName", "Enter a profile name.");
      updateProfiles({ focusEditor: true });
      return false;
    }
    const list = getProfiles();
    const conflict = list.some(entry => entry.name === trimmed && entry.name !== oldName);
    if (conflict) {
      profileError = text("duplicateProfileName", "A profile already has this name.");
      updateProfiles({ focusEditor: true });
      return false;
    }
    if (oldName === null) {
      list.push({ name: trimmed, values: captureCurrentProfileValues() });
    } else {
      const target = list.find(entry => entry.name === oldName);
      if (!target) return false;
      target.name = trimmed;
    }
    sortProfiles(list);
    profileError = "";
    profileEditor = null;
    storeProfiles();
    updateProfiles();
    const savedIndex = list.findIndex(entry => entry.name === trimmed);
    if (savedIndex >= 0) profiles?.querySelector(`[data-demo-profile="${savedIndex}"]`)?.focus();
    return true;
  }

  function commitProfileDelete(name) {
    const list = getProfiles();
    const index = list.findIndex(entry => entry.name === name);
    if (index >= 0) {
      list.splice(index, 1);
      storeProfiles();
    }
    profileError = "";
    profileEditor = null;
    updateProfiles();
    (profiles?.querySelector("[data-demo-profile]") ?? profileSave)?.focus();
  }

  function renderProfileEditor({ focusEditor = false, selectEditor = false } = {}) {
    if (!profileEditorEl) return;
    profileEditorEl.replaceChildren();
    if (!profileEditor) {
      profileEditorEl.hidden = true;
      return;
    }
    profileEditorEl.hidden = false;
    if (profileEditor.kind === "name") {
      const { old } = profileEditor;
      const form = document.createElement("form");
      form.className = "demo-inline-editor";
      form.noValidate = true;

      const input = document.createElement("input");
      input.type = "text";
      input.maxLength = nameMaxLength;
      input.value = profileEditor.draft;
      input.placeholder = text("profileNameHint", "Profile name");
      input.setAttribute("aria-label", text("profileNameHint", "Profile name"));

      const actions = document.createElement("div");
      actions.className = "demo-inline-actions";

      const submitBtn = document.createElement("button");
      submitBtn.type = "submit";
      submitBtn.textContent = old !== null ? text("rename", "Rename") : text("save", "Save");
      submitBtn.disabled = !profileEditor.draft.trim();

      const cancelBtn = document.createElement("button");
      cancelBtn.type = "button";
      cancelBtn.textContent = text("cancel", "Cancel");

      input.addEventListener("input", () => {
        if (profileEditor?.kind === "name") profileEditor.draft = input.value;
        submitBtn.disabled = !input.value.trim();
      });
      const cancelEdit = () => {
        const previousName = old;
        profileEditor = null;
        profileError = "";
        updateProfiles();
        if (previousName !== null) {
          const idx = getProfiles().findIndex(entry => entry.name === previousName);
          (profiles?.querySelector(`[data-profile-menu-trigger="${idx}"]`) ?? profileSave)?.focus();
        } else {
          profileSave?.focus();
        }
      };
      cancelBtn.addEventListener("click", cancelEdit);
      form.addEventListener("keydown", event => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          cancelEdit();
        }
      });
      form.addEventListener("submit", event => {
        event.preventDefault();
        commitProfileName(old, input.value);
      });

      actions.append(submitBtn, cancelBtn);
      form.append(input, actions);
      profileEditorEl.append(form);
      if (focusEditor) {
        input.focus();
        if (selectEditor) input.select();
      }
    } else if (profileEditor.kind === "delete") {
      const { name } = profileEditor;
      const prompt = document.createElement("p");
      prompt.textContent = text("deleteProfileConfirm", "Delete “{name}”?", { name });

      const actions = document.createElement("div");
      actions.className = "demo-inline-actions";
      const confirmBtn = document.createElement("button");
      confirmBtn.type = "button";
      confirmBtn.textContent = text("delete", "Delete");
      confirmBtn.addEventListener("click", () => commitProfileDelete(name));

      const cancelBtn = document.createElement("button");
      cancelBtn.type = "button";
      cancelBtn.textContent = text("cancel", "Cancel");
      const cancelDelete = () => {
        const targetIdx = getProfiles().findIndex(entry => entry.name === name);
        profileEditor = null;
        profileError = "";
        updateProfiles();
        (profiles?.querySelector(`[data-profile-menu-trigger="${targetIdx}"]`) ?? profileSave)?.focus();
      };
      cancelBtn.addEventListener("click", cancelDelete);
      profileEditorEl.onkeydown = event => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          cancelDelete();
        }
      };

      actions.append(confirmBtn, cancelBtn);
      profileEditorEl.append(prompt, actions);
      if (focusEditor) cancelBtn.focus();
    }
  }

  function setExclusion(active) {
    root.toggleAttribute("data-exclusion", active);
    element("exclusion-area").hidden = !active;
    element("exclusion").setAttribute("aria-pressed", String(active));
  }

  function restoreCamera(settings) {
    fields.forEach((field, index) => {
      if (isToggle(field)) field.checked = settings.values[index];
      else field.value = settings.values[index];
    });
    view = { ...settings.view };
    selectedSlot = settings.selectedSlot;
    presetEditor = null;
    profileEditor = null;
    profileError = "";
    setExclusion(false);
    overlays.restore(settings.overlays);
    for (const sync of syncSelects) sync();
    closeMenus();
    inspector.scrollTop = 0;
    element("gesture-actions").disabled = !element("gestures").checked;
    element("retouch-intensity-value").value = `${element("retouch-intensity").value}%`;
    formatPicker.restore(settings.format);
    if (element("serial")) element("serial").textContent = spec().serial;
    if (colorDetails) colorDetails.open = camera.value === "link";
    setMode(settings.mode);
    updateProfiles();
  }

  function switchCamera() {
    const previous = root.dataset.camera;
    if (previous) {
      cameraSettings.set(previous, {
        values: readFields(), view, mode, selectedSlot, format: formatPicker.snapshot(), overlays: overlays.snapshot(),
      });
    }
    root.dataset.camera = camera.value;
    restoreCamera(cameraSettings.get(camera.value) ?? { values: defaults, view: center, mode: "manual" });
  }

  function updateProfiles(options = {}) {
    if (!profiles) return;
    element("profile-warning").hidden = !unsaved.has(`${profilesStorageKey}.${camera.value}`);
    const list = getProfiles();
    if (profileEditor?.kind === "name" && profileEditor.old !== null && !list.some(entry => entry.name === profileEditor.old)) {
      profileEditor = null;
    }
    if (profileEditor?.kind === "delete" && !list.some(entry => entry.name === profileEditor.name)) {
      profileEditor = null;
    }
    profiles.replaceChildren();
    profileSave.disabled = Boolean(profileEditor);
    profiles.hidden = Boolean(profileEditor);
    const moreLabel = text("more", "More");
    for (const [index, entry] of list.entries()) {
      const row = document.createElement("div");
      row.className = "demo-profile-row";

      const button = document.createElement("button");
      button.type = "button";
      button.className = "demo-profile-apply";
      button.dataset.demoProfile = String(index);
      button.textContent = entry.name;
      button.title = text("applyProfile", "Apply {name}", { name: entry.name });

      const menuDetails = document.createElement("details");
      menuDetails.className = "demo-profile-menu";
      const summary = document.createElement("summary");
      summary.textContent = moreLabel;
      summary.dataset.profileMenuTrigger = String(index);
      const manageLabel = text("manageProfile", "Manage {name}", { name: entry.name });
      summary.setAttribute("aria-label", manageLabel);
      summary.title = manageLabel;

      const menu = document.createElement("div");
      menu.className = "demo-menu";
      const renameBtn = document.createElement("button");
      renameBtn.type = "button";
      renameBtn.textContent = text("rename", "Rename");
      renameBtn.addEventListener("click", () => startProfileRename(entry.name));
      const deleteBtn = document.createElement("button");
      deleteBtn.type = "button";
      deleteBtn.textContent = text("delete", "Delete");
      deleteBtn.addEventListener("click", () => startProfileDelete(entry.name));
      menu.append(renameBtn, deleteBtn);

      menuDetails.append(summary, menu);
      row.append(button, menuDetails);
      profiles.append(row);
    }
    renderProfileEditor(options);
    updateProfileError();
  }

  root.querySelectorAll("[data-demo-enable]").forEach(control => {
    control.disabled = false;
  });
  frame.tabIndex = 0;
  joystick.tabIndex = 0;
  initializeInspectorScrollbar(root);

  frame.addEventListener("pointerdown", event => {
    if (!event.isPrimary || event.button !== 0 || event.target.closest("button") || !canDragPreview()) return;
    frame.focus({ preventScroll: true });
    frame.setPointerCapture(event.pointerId);
    pointer = { id: event.pointerId, x: event.clientX, y: event.clientY };
  });
  frame.addEventListener("pointermove", event => {
    if (pointer?.id !== event.pointerId) return;
    const mirrorX = element("mirror-h")?.checked ? -1 : 1;
    const mirrorY = element("mirror-v")?.checked ? -1 : 1;
    aim(
      view.pan - mirrorX * (event.clientX - pointer.x) / (frame.clientWidth * travel(view.zoom)),
      view.tilt - mirrorY * (event.clientY - pointer.y) / (frame.clientHeight * travel(view.zoom)),
    );
    pointer.x = event.clientX;
    pointer.y = event.clientY;
  });
  frame.addEventListener("lostpointercapture", event => {
    if (pointer?.id === event.pointerId) pointer = undefined;
  });
  frame.addEventListener("wheel", event => {
    if (event.ctrlKey || !event.deltaY || root.hasAttribute("data-paused")) return;
    if ((view.zoom <= 1 && event.deltaY > 0) || (view.zoom >= 4 && event.deltaY < 0)) return;
    event.preventDefault();
    let delta = event.deltaY;
    if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) delta *= 16;
    if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) delta *= frame.clientHeight;
    zoomTo(view.zoom * Math.exp(-delta / 700));
  }, { passive: false });

  function useStick(event) {
    const bounds = joystick.getBoundingClientRect();
    const x = event.clientX - (bounds.left + bounds.width / 2);
    const y = event.clientY - (bounds.top + bounds.height / 2);
    const limit = bounds.width * 0.28;
    const scale = Math.min(1, limit / Math.hypot(x, y));
    stick.x = x * scale;
    stick.y = y * scale;
    joystick.style.setProperty("--stick-x", `${stick.x}px`);
    joystick.style.setProperty("--stick-y", `${stick.y}px`);
  }

  function moveStick() {
    if (Math.hypot(stick.x, stick.y) < 6) return;
    const now = performance.now();
    if (now - stick.lastMove < 70) return;
    stick.lastMove = now;
    const step = 0.2 / (joystick.clientWidth * 0.28);
    nudge(stick.x * step, stick.y * step);
  }

  joystick.addEventListener("pointerdown", event => {
    if (!event.isPrimary || event.button !== 0 || event.target.closest("button")) return;
    joystick.focus({ preventScroll: true });
    joystick.setPointerCapture(event.pointerId);
    stick = { id: event.pointerId, x: 0, y: 0, lastMove: -Infinity, timer: setInterval(moveStick, 70) };
    useStick(event);
    moveStick();
  });
  joystick.addEventListener("pointermove", event => {
    if (stick?.id !== event.pointerId) return;
    useStick(event);
    moveStick();
  });
  joystick.addEventListener("lostpointercapture", event => {
    if (stick?.id !== event.pointerId) return;
    clearInterval(stick.timer);
    stick = undefined;
    joystick.style.removeProperty("--stick-x");
    joystick.style.removeProperty("--stick-y");
  });

  if (cropBox) {
    cropBox.addEventListener("pointerdown", event => {
      if (!event.isPrimary || event.button !== 0 || view.zoom <= 1.01) return;
      cropBox.focus({ preventScroll: true });
      cropBox.setPointerCapture(event.pointerId);
      cropDrag = { id: event.pointerId, x: event.clientX, y: event.clientY };
    });
    cropBox.addEventListener("pointermove", event => {
      if (cropDrag?.id !== event.pointerId || view.zoom <= 1.01) return;
      const bounds = cropBox.getBoundingClientRect();
      const spanX = bounds.width * (1 - 1 / view.zoom);
      const spanY = bounds.height * (1 - 1 / view.zoom);
      if (spanX > 1 && spanY > 1) {
        aim(
          view.pan + 2 * (event.clientX - cropDrag.x) / spanX,
          view.tilt + 2 * (event.clientY - cropDrag.y) / spanY,
        );
      }
      cropDrag.x = event.clientX;
      cropDrag.y = event.clientY;
    });
    cropBox.addEventListener("lostpointercapture", event => {
      if (cropDrag?.id === event.pointerId) cropDrag = undefined;
    });
  }

  for (const target of [frame, joystick, cropBox].filter(Boolean)) {
    target.addEventListener("keydown", event => {
      if (!Object.hasOwn(arrows, event.key)) return;
      if (target === frame && !canDragPreview()) return;
      event.preventDefault();
      nudge(...arrows[event.key]);
    });
  }
  for (const button of root.querySelectorAll("[data-pan], [data-tilt]")) {
    button.addEventListener("click", () => nudge(Number(button.dataset.pan ?? 0), Number(button.dataset.tilt ?? 0)));
  }
  const resetView = () => {
    clearSelectedShot();
    view = { ...center };
    draw();
  };
  element("center").addEventListener("click", resetView);
  element("toolbar-center")?.addEventListener("click", resetView);
  element("zoom-in").addEventListener("click", () => zoomTo(Math.round((view.zoom + 0.1) * 10) / 10));
  element("zoom-out").addEventListener("click", () => zoomTo(Math.round((view.zoom - 0.1) * 10) / 10));
  element("toolbar-zoom-in")?.addEventListener("click", () => zoomTo(Math.round((view.zoom + 0.25) * 100) / 100));
  element("toolbar-zoom-out")?.addEventListener("click", () => zoomTo(Math.round((view.zoom - 0.25) * 100) / 100));
  element("toolbar-zoom")?.addEventListener("input", event => zoomTo(event.target.valueAsNumber));

  for (const btn of toolbarTabs) {
    btn.addEventListener("click", () => setToolbarTab(btn.dataset.toolbarTab));
  }
  const bindToolbarCheck = (tbId, srcEl) => {
    element(tbId)?.addEventListener("change", event => {
      if (!srcEl) return;
      srcEl.checked = event.target.checked;
      srcEl.dispatchEvent(new Event("input", { bubbles: true }));
      srcEl.dispatchEvent(new Event("change", { bubbles: true }));
    });
  };
  bindToolbarCheck("tb-hdr", hdrControl);
  bindToolbarCheck("tb-ae", controls["auto-exposure"]);
  bindToolbarCheck("tb-af", controls["auto-focus"]);
  bindToolbarCheck("tb-awb", controls["auto-wb"]);
  bindToolbarCheck("tb-gestures", element("gestures"));
  bindToolbarCheck("tb-palm", element("palm"));
  bindToolbarCheck("tb-v", element("gesture-v"));
  bindToolbarCheck("tb-l", element("gesture-l"));
  bindToolbarCheck("tb-mirror-h", element("mirror-h"));
  bindToolbarCheck("tb-mirror-v", element("mirror-v"));
  bindToolbarCheck("tb-denoise", element("denoise"));
  for (const name of ["exposure", "brightness", "contrast", "saturation"]) {
    element(`tb-${name}`)?.addEventListener("input", event => {
      if (!controls[name]) return;
      controls[name].value = event.target.value;
      draw();
    });
  }
  document.addEventListener("keydown", event => {
    if (event.key !== "Escape") return;
    if (root.querySelector(":popover-open, dialog[open]")) return;
    if (!lockHint.hidden) {
      lockHint.hidden = true;
      return;
    }
    const openMenu = root.querySelector("details.demo-preset-menu[open], details.demo-preset-card-menu[open], details.demo-profile-menu[open]");
    if (openMenu) {
      event.preventDefault();
      openMenu.open = false;
      openMenu.querySelector("summary")?.focus();
      return;
    }
    if (root.hasAttribute("data-compact")) {
      if (activeToolbarTab) {
        toolbar.querySelector(`[data-toolbar-tab="${activeToolbarTab}"]`).focus();
        setToolbarTab(null);
      } else setCompact(false);
    } else if (root.hasAttribute("data-exclusion")) {
      setExclusion(false);
      element("exclusion").focus();
    }
  });
  document.addEventListener("pointerdown", event => {
    if (!lockButton.contains(event.target)) lockHint.hidden = true;
    const insideMenu = event.target.closest?.("details.demo-preset-menu, details.demo-preset-card-menu, details.demo-profile-menu");
    closeMenus(insideMenu);
  });
  root.addEventListener("toggle", event => {
    const target = event.target;
    if (target.matches?.("details.demo-preset-menu, details.demo-preset-card-menu, details.demo-profile-menu") && target.open) {
      closeMenus(target);
    }
  }, true);

  camera.addEventListener("change", switchCamera);
  root.querySelector(".demo-tabs").addEventListener("change", () => {
    inspector.scrollTop = 0;
    setExclusion(false);
    closeMenus();
  });
  for (const button of modes) {
    button.addEventListener("click", () => setMode(button.dataset.demoMode));
  }
  bindPopup(modePicker, modeMenu, {
    prepare() {
      const wide = modes.some(button => button.offsetWidth);
      const options = spec().modes.filter(value => !wide || !spec().wideButtons.includes(value));
      element("mode-options").replaceChildren(...options.map(value => choice(strings[modeTextKey[value]], mode === value, () => {
        modeMenu.hidePopover();
        setMode(value);
        if (!modePicker.offsetWidth) modes.find(button => button.dataset.demoMode === mode)?.focus();
      })));
      element("group").parentElement.hidden = camera.value !== "link2";
      element("desk-angle").hidden = mode !== "desk";
    },
  });
  element("desk-angle").addEventListener("click", () => {
    modeMenu.hidePopover();
    element("desk-dialog").showModal();
  });
  deskPitch.addEventListener("input", draw);
  element("exit-board").addEventListener("click", () => setMode("manual"));
  element("finish-zones").addEventListener("click", () => {
    setExclusion(false);
    element("exclusion").focus({ preventScroll: true });
  });
  element("pause").addEventListener("click", () => setPaused(!root.hasAttribute("data-paused")));
  element("resume")?.addEventListener("click", () => {
    setPaused(false);
    element("pause").focus();
  });
  element("compact").addEventListener("click", () => setCompact(!root.hasAttribute("data-compact")));
  element("expand")?.addEventListener("click", () => setCompact(false));
  element("settings").addEventListener("click", () => {
    element("about-model").textContent = camera.selectedOptions[0].textContent;
    element("about-serial").textContent = spec().serial;
    element("about-firmware").textContent = element("firmware").textContent;
    element("settings-dialog").showModal();
  });
  element("exclusion")?.addEventListener("click", () => setExclusion(!root.hasAttribute("data-exclusion")));

  save.addEventListener("click", () => {
    const slots = getSlots();
    const index = slots.findIndex(slot => !slot);
    if (index < 0) return;
    savePresetToSlot(index);
  });
  presets.addEventListener("click", event => {
    const button = event.target.closest("[data-demo-recall]");
    if (!button || button.disabled) return;
    selectedSlot = Number(button.dataset.demoRecall);
    const saved = getSlots()[selectedSlot];
    if (!saved) return;
    view = { pan: saved.pan, tilt: saved.tilt, zoom: saved.zoom };
    draw();
    updatePresets();
    presets.querySelector(`[data-demo-recall="${selectedSlot}"]`)?.focus();
  });
  scene.querySelector("img").addEventListener("load", () => {
    if (!presetEditor) updatePresets();
  });

  function resetFields(names) {
    for (const name of names) {
      const control = controls[name];
      if (!control) continue;
      if (control.type === "checkbox") control.checked = control.defaultChecked;
      else control.value = control.defaultValue;
    }
    draw();
  }

  for (const control of [...Object.values(controls), hdrControl, rollControl, element("mirror-h"), element("mirror-v"), element("retouch")]) {
    control?.addEventListener("input", draw);
    control?.addEventListener("change", draw);
  }
  element("reset-image")?.addEventListener("click", () => {
    if (hdrControl) hdrControl.checked = false;
    formatPicker.refresh();
    resetFields(autoFields);
  });
  element("reset-color")?.addEventListener("click", () => resetFields(colorFields));
  const retouchIntensity = element("retouch-intensity");
  retouchIntensity?.addEventListener("input", () => {
    element("retouch-intensity-value").value = `${retouchIntensity.value}%`;
    draw();
  });
  const gestures = element("gestures");
  if (gestures) {
    const updateGestures = () => {
      element("gesture-actions").disabled = !gestures.checked;
      syncToolbarMirror();
    };
    gestures.addEventListener("change", updateGestures);
    updateGestures();
  }
  const resetDialog = element("reset-dialog");
  element("factory-reset").addEventListener("click", () => resetDialog.showModal());
  resetDialog.querySelector("form").addEventListener("submit", event => {
    if (event.submitter?.value === "reset") {
      restoreCamera({ values: defaults, view: center, mode: "manual" });
    }
  });

  profileSave?.addEventListener("click", startProfileSave);
  profiles?.addEventListener("click", event => {
    const button = event.target.closest("[data-demo-profile]");
    if (!button) return;
    const list = getProfiles();
    const index = Number(button.dataset.demoProfile);
    if (!list[index]) return;
    applyProfileEntry(list[index]);
  });

  switchCamera();
  return translation => {
    if (translation) strings = translation;
    for (const sync of syncSelects) sync();
    updateMicrophone();
    updateToolbarChoices();
    overlays.localize();
    formatPicker.refresh();
    setPaused(root.hasAttribute("data-paused"));
    draw();
    updateModeOptions();
    updatePresets();
    updateProfiles();
  };
}
