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
  tracking: "tracking",
  "auto-frame": "autoFrame",
  whiteboard: "whiteboard",
  "smart-whiteboard": "smartWhiteboard",
  overhead: "overhead",
  desk: "desk",
};

function loadPresets(camera) {
  const count = cameraSpecs[camera]?.slots ?? 6;
  if (!count) return [];
  try {
    const saved = JSON.parse(localStorage.getItem(`${storageKey}.${camera}`));
    if (Array.isArray(saved)) {
      return Array.from({ length: count }, (_, index) => {
        const view = saved[index];
        return view && Math.abs(view.pan) <= 1 && Math.abs(view.tilt) <= 1
          && view.zoom >= 1 && view.zoom <= 4 && Object.keys(center).every(key => Number.isFinite(view[key]))
          ? view : null;
      });
    }
  } catch {
    // Web storage can be disabled or cleared.
  }
  return Array(count).fill(null);
}

function loadProfiles(camera) {
  try {
    const saved = JSON.parse(localStorage.getItem(`${profilesStorageKey}.${camera}`));
    if (Array.isArray(saved)) {
      return saved.filter(entry => Array.isArray(entry) && entry.length === profileFields.length).slice(0, 5);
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

export function initializeDemo() {
  const root = document.getElementById("camera-demo");
  const element = name => document.getElementById(`demo-${name}`);
  const frame = element("frame");
  const scene = element("scene");
  const joystick = element("joystick");
  const cropBox = element("crop-box");
  const cropRect = element("crop-rect");
  const camera = element("camera");
  const modes = Array.from(root.querySelectorAll("[data-demo-mode]"));
  const modeSelect = element("mode");
  const modePicker = element("mode-picker");
  const save = element("save");
  const presets = element("presets");
  const profileSave = element("profile-save");
  const profiles = element("profiles");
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
  let strings = {};
  let view = { ...center };
  let mode = "manual";
  let pointer;
  let stick;
  let cropDrag;
  let selectedSlot;
  let activeToolbarTab = null;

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
    const tbAe = element("tb-ae");
    if (tbAe && hdrControl) tbAe.disabled = hdrControl.checked;
    for (const name of ["brightness", "contrast", "saturation"]) {
      const target = element(`tb-${name}`);
      if (target && controls[name]) target.value = controls[name].value;
    }
  }

  function draw() {
    setFraming(scene.style, view);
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

  function aim(pan, tilt) {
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
      const btn = document.createElement("button");
      btn.type = "button";
      btn.setAttribute("aria-pressed", String(m === mode));
      btn.textContent = strings[modeTextKey[m]] ?? m;
      btn.addEventListener("click", () => {
        setMode(m);
        setToolbarTab(null);
      });
      container.append(btn);
    }
  }

  function updateModeOptions() {
    const currentSpec = spec();
    for (const button of modes) {
      const visible = currentSpec.wideButtons.includes(button.dataset.demoMode);
      button.hidden = !visible;
    }
    const extraInWide = currentSpec.modes.filter(m => !currentSpec.wideButtons.includes(m));
    if (modeSelect) {
      for (const option of modeSelect.options) {
        const supported = currentSpec.modes.includes(option.value);
        option.hidden = option.disabled = !supported;
      }
    }
    if (modePicker) {
      // On Link 1, all 5 modes are direct buttons in wide layout (no extra items unless narrow).
      modePicker.dataset.hasExtra = String(extraInWide.length > 0);
    }
    updateToolbarModes();
  }

  function setMode(value) {
    if (!spec().modes.includes(value)) value = "manual";
    mode = value;
    root.dataset.mode = mode;
    if (modeSelect) modeSelect.value = mode;
    for (const button of modes) button.setAttribute("aria-pressed", String(button.dataset.demoMode === value));
    updateToolbarModes();
    syncToolbarMirror();
  }

  function setPaused(paused) {
    root.toggleAttribute("data-paused", paused);
    element("pause").setAttribute("aria-pressed", String(paused));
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
    else syncToolbarMirror();
  }

  function updatePresets() {
    const slots = getSlots();
    const label = strings.presetName ?? "Position {n}";
    const image = scene.querySelector("img");
    presets.replaceChildren();
    for (const [index, saved] of slots.entries()) {
      if (!saved) continue;
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.demoRecall = String(index);
      button.setAttribute("aria-pressed", String(index === selectedSlot));
      const thumbnail = document.createElement("span");
      thumbnail.className = "demo-preset-preview";
      thumbnail.setAttribute("aria-hidden", "true");
      const photo = document.createElement("img");
      photo.alt = "";
      if (image.currentSrc) photo.src = image.currentSrc;
      setFraming(photo.style, saved);
      thumbnail.append(photo);
      const caption = document.createElement("span");
      caption.textContent = label.replace("{n}", String(index + 1));
      button.append(thumbnail, caption);
      presets.append(button);
    }
    save.disabled = !slots.length || slots.every(Boolean) || !spec().gimbal;
    const remove = element("preset-delete");
    if (remove) remove.disabled = selectedSlot === undefined;
  }

  function storeSlots() {
    try {
      localStorage.setItem(`${storageKey}.${camera.value}`, JSON.stringify(getSlots()));
    } catch {
      // The in-memory slots still work in this page.
    }
  }

  function storeProfiles() {
    try {
      localStorage.setItem(`${profilesStorageKey}.${camera.value}`, JSON.stringify(getProfiles()));
    } catch {
      // The in-memory profiles still work in this page.
    }
  }

  function switchCamera() {
    root.dataset.camera = camera.value;
    selectedSlot = undefined;
    view = { ...center };
    if (element("serial")) element("serial").textContent = spec().serial;
    if (colorDetails) colorDetails.open = camera.value === "link";
    if (camera.value === "link" && element("mirror-v")) element("mirror-v").checked = false;
    updateModeOptions();
    setMode("manual");
    draw();
    updatePresets();
    updateProfiles();
  }

  function updateProfiles() {
    if (!profiles) return;
    const list = getProfiles();
    const label = strings.profileName ?? "Profile {n}";
    profiles.replaceChildren();
    for (const [index] of list.entries()) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.demoProfile = String(index);
      button.textContent = label.replace("{n}", String(index + 1));
      profiles.append(button);
    }
    profileSave.disabled = list.length >= 5;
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
    if (document.activeElement !== frame || event.ctrlKey || !event.deltaY
      || root.hasAttribute("data-paused")) return;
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
  for (const name of ["brightness", "contrast", "saturation"]) {
    element(`tb-${name}`)?.addEventListener("input", event => {
      if (!controls[name]) return;
      controls[name].value = event.target.value;
      draw();
    });
  }
  document.addEventListener("keydown", event => {
    if (event.key !== "Escape" || !root.hasAttribute("data-compact")) return;
    if (activeToolbarTab) setToolbarTab(null);
    else setCompact(false);
  });

  camera.addEventListener("change", switchCamera);
  const format = element("format");
  const portrait = element("portrait");
  const lowResolution = element("low-resolution");
  const lowFormat = element("format-360");
  const standardFormat = "1920:1080:30";

  function updateAspectRatio() {
    const [width, height] = format.value.split(":").map(Number);
    if (width > 0 && height > 0) frame.style.setProperty("--demo-aspect", `${width} / ${height}`);
    const level = element("level");
    if (level) level.disabled = width >= 3840;
  }

  function updateAvailableFormats(keepCurrent = false) {
    const selected = format.selectedOptions[0];
    for (const name of ["format-portrait", "format-60", "format-720-60", "format-360"]) {
      const option = element(name);
      if (!option) continue;
      const allowed = name === "format-360" ? lowResolution?.checked : portrait?.checked;
      option.hidden = option.disabled = !allowed && !(keepCurrent && option === selected);
    }
    if (!selected || selected.disabled) format.value = standardFormat;
    updateAspectRatio();
  }

  format.addEventListener("change", updateAspectRatio);
  portrait?.addEventListener("change", () => updateAvailableFormats());
  lowResolution?.addEventListener("change", () => {
    if (lowFormat) format.value = lowResolution.checked ? lowFormat.value : standardFormat;
    updateAvailableFormats();
  });
  // The simulator starts at 1080p60 before device compatibility settings are changed.
  updateAvailableFormats(true);
  for (const button of modes) {
    button.addEventListener("click", () => setMode(button.dataset.demoMode));
  }
  modeSelect?.addEventListener("change", event => {
    if (event.target.value) setMode(event.target.value);
  });
  element("pause").addEventListener("click", () => setPaused(!root.hasAttribute("data-paused")));
  element("resume")?.addEventListener("click", () => setPaused(false));
  element("compact").addEventListener("click", () => setCompact(!root.hasAttribute("data-compact")));
  element("expand")?.addEventListener("click", () => setCompact(false));
  element("settings")?.addEventListener("click", () => element("settings-dialog").showModal());
  element("exclusion")?.addEventListener("click", event => {
    const active = root.toggleAttribute("data-exclusion");
    element("exclusion-area").hidden = !active;
    event.currentTarget.setAttribute("aria-pressed", String(active));
  });

  save.addEventListener("click", () => {
    const slots = getSlots();
    const index = slots.findIndex(slot => !slot);
    if (index < 0) return;
    slots[index] = { ...view };
    selectedSlot = index;
    storeSlots();
    updatePresets();
  });
  presets.addEventListener("click", event => {
    const button = event.target.closest("[data-demo-recall]");
    if (!button) return;
    selectedSlot = Number(button.dataset.demoRecall);
    view = { ...getSlots()[selectedSlot] };
    draw();
    updatePresets();
    presets.querySelector(`[data-demo-recall="${selectedSlot}"]`)?.focus();
  });
  element("preset-delete")?.addEventListener("click", () => {
    if (selectedSlot === undefined) return;
    getSlots()[selectedSlot] = null;
    selectedSlot = undefined;
    storeSlots();
    updatePresets();
    const menu = element("preset-menu");
    if (menu) menu.open = false;
  });
  scene.querySelector("img").addEventListener("load", updatePresets);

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
  element("factory-reset")?.addEventListener("click", () => {
    view = { ...center };
    if (hdrControl) hdrControl.checked = false;
    if (rollControl) rollControl.value = "0";
    for (const id of ["mirror-h", "mirror-v", "smart", "level", "retouch", "denoise", "tap-track"]) {
      const el = element(id);
      if (el) el.checked = el.defaultChecked;
    }
    if (gestures) {
      gestures.checked = true;
      for (const id of ["palm", "gesture-v", "gesture-l"]) {
        const el = element(id);
        if (el) el.checked = true;
      }
      element("gesture-actions").disabled = false;
    }
    resetFields(profileFields);
    setMode("manual");
  });

  profileSave?.addEventListener("click", () => {
    const list = getProfiles();
    if (list.length >= 5) return;
    list.push(profileFields.map(name => {
      const control = controls[name];
      return control?.type === "checkbox" ? control.checked : control?.value;
    }));
    storeProfiles();
    updateProfiles();
  });
  profiles?.addEventListener("click", event => {
    const button = event.target.closest("[data-demo-profile]");
    if (!button) return;
    const list = getProfiles();
    const index = Number(button.dataset.demoProfile);
    if (!list[index]) return;
    for (const [field, value] of profileFields.entries()) {
      const control = controls[value];
      if (!control) continue;
      if (control.type === "checkbox") control.checked = list[index][field];
      else control.value = list[index][field];
    }
    draw();
  });

  switchCamera();
  return translation => {
    if (translation) strings = translation;
    draw();
    updateModeOptions();
    updatePresets();
    updateProfiles();
  };
}
