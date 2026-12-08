const clamp = (value, min, max) => Math.min(max, Math.max(min, value));
const center = { pan: 0, tilt: 0, zoom: 1 };
const arrows = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
const colorFields = ["brightness", "contrast", "saturation", "sharpness"];
const autoFields = ["auto-exposure", "auto-focus", "auto-wb", "exposure", "focus", "temperature", "iso", "shutter"];
const profileFields = [...autoFields, ...colorFields, "filter"];
const storageKey = "open-360-link.web-presets";

function loadPresets(camera) {
  try {
    const saved = JSON.parse(localStorage.getItem(`${storageKey}.${camera}`));
    if (Array.isArray(saved)) {
      return Array.from({ length: 10 }, (_, index) => {
        const view = saved[index];
        return view && Math.abs(view.pan) <= 1 && Math.abs(view.tilt) <= 1
          && view.zoom >= 1 && view.zoom <= 4 && Object.keys(center).every(key => Number.isFinite(view[key]))
          ? view : null;
      });
    }
  } catch {
    // Web storage can be disabled or cleared.
  }
  return Array(10).fill(null);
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
  const camera = element("camera");
  const modes = Array.from(root.querySelectorAll("[data-demo-mode]"));
  const save = element("save");
  const presets = element("presets");
  const profileSave = element("profile-save");
  const profiles = element("profiles");
  const controls = Object.fromEntries(profileFields.map(name => [name, element(name)]));
  const cameraPresets = new Map();
  const savedProfiles = [];
  let strings = {};
  let view = { ...center };
  let mode = "manual";
  let pointer;
  let stick;
  let selectedSlot;

  const getSlots = () => {
    if (!cameraPresets.has(camera.value)) cameraPresets.set(camera.value, loadPresets(camera.value));
    return cameraPresets.get(camera.value);
  };
  const measure = (name, fallback = 0) => controls[name]?.valueAsNumber ?? fallback;
  const enabled = name => controls[name]?.checked ?? true;
  const number = (value, signDisplay = "auto") => value.toLocaleString(document.documentElement.lang, {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
    signDisplay,
  });

  // At 1× the photo still has a margin to simulate the gimbal's range of motion.
  const sceneScale = zoom => zoom / 0.73;
  const travel = zoom => (sceneScale(zoom) - 1) / 2;

  function setFraming(style, { pan, tilt, zoom }) {
    style.setProperty("--pan", `${-pan * travel(zoom) * 100}%`);
    style.setProperty("--tilt", `${-tilt * travel(zoom) * 100}%`);
    style.setProperty("--zoom", sceneScale(zoom));
  }

  function draw() {
    setFraming(scene.style, view);
    element("zoom-value").value = `${number(view.zoom)}x`;
    element("zoom-in").disabled = view.zoom >= 4;
    element("zoom-out").disabled = view.zoom <= 1;
    const exposure = measure("exposure");
    const focus = measure("focus", 100);
    element("exposure-value").value = `${number(exposure, "always")} EV`;
    element("focus-value").value = `${focus}%`;
    const iso = measure("iso", 100);
    const shutter = measure("shutter", 60);
    const brightness = measure("brightness", 50);
    const ev = enabled("auto-exposure") ? exposure : Math.log2((iso / 100) * (60 / shutter));
    const temperature = measure("temperature", 6500);
    const warm = enabled("auto-wb") ? 0 : (temperature - 6500) / 9000;
    const outputs = { temperature: `${temperature}K`, iso, shutter: `1/${shutter} s` };
    for (const name of colorFields) outputs[name] = `${measure(name, 50)}%`;
    for (const [name, value] of Object.entries(outputs)) {
      const output = element(`${name}-value`);
      if (output) output.value = value;
    }
    const balance = Math.abs(warm);
    const contrast = Math.max(0, measure("contrast", 50) / 50);
    const saturation = Math.max(0, measure("saturation", 50) / 50);
    const blur = enabled("auto-focus") ? 0 : (100 - focus) / 18;
    scene.style.setProperty("--brightness", (0.5 + brightness / 100) * 2 ** (ev / 2));
    scene.style.setProperty("--contrast", contrast);
    scene.style.setProperty("--saturation", saturation);
    scene.style.setProperty("--blur", `${blur}px`);
    scene.style.setProperty("--sepia", balance);
    scene.style.setProperty("--hue", warm < 0 ? "155deg" : "0deg");
    scene.style.setProperty("--mirror-x", element("mirror-h")?.checked ? -1 : 1);
    scene.style.setProperty("--mirror-y", element("mirror-v")?.checked ? -1 : 1);
    if (controls.filter) root.dataset.filter = controls.filter.value;
  }

  function aim(pan, tilt) {
    view.pan = clamp(pan, -1, 1);
    view.tilt = clamp(tilt, -1, 1);
    setFraming(scene.style, view);
  }

  function nudge(pan, tilt) {
    aim(view.pan + 0.2 * pan, view.tilt + 0.2 * tilt);
  }

  function zoomTo(zoom) {
    view.zoom = clamp(zoom, 1, 4);
    draw();
  }

  function setMode(value) {
    mode = value;
    root.dataset.mode = mode;
    const picker = element("mode");
    if (picker) picker.value = mode;
    const more = element("more");
    if (more) more.value = Array.from(more.options).some(option => option.value === mode) ? mode : "";
    for (const button of modes) button.setAttribute("aria-pressed", String(button.dataset.demoMode === value));
  }

  function setPaused(paused) {
    root.toggleAttribute("data-paused", paused);
    element("pause").setAttribute("aria-pressed", String(paused));
  }

  function setCompact(compact) {
    root.toggleAttribute("data-compact", compact);
    element("compact").setAttribute("aria-pressed", String(compact));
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
    save.disabled = slots.every(Boolean) || camera.value === "link2c";
    const count = element("preset-count");
    if (count) count.hidden = !slots.some(Boolean);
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

  function switchCamera() {
    root.dataset.camera = camera.value;
    selectedSlot = undefined;
    view = { ...center };
    setMode("manual");
    draw();
    updatePresets();
  }

  function updateProfiles() {
    if (!profiles) return;
    const label = strings.profileName ?? "Profile {n}";
    profiles.replaceChildren();
    for (const [index] of savedProfiles.entries()) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.demoProfile = String(index);
      button.textContent = label.replace("{n}", String(index + 1));
      profiles.append(button);
    }
    profileSave.disabled = savedProfiles.length >= 5;
  }

  root.querySelectorAll("[data-demo-enable]").forEach(control => {
    control.disabled = false;
  });
  frame.tabIndex = 0;
  joystick.tabIndex = 0;
  initializeInspectorScrollbar(root);

  frame.addEventListener("pointerdown", event => {
    if (!event.isPrimary || event.button !== 0 || event.target.closest("button")
      || root.hasAttribute("data-paused")) return;
    frame.focus({ preventScroll: true });
    frame.setPointerCapture(event.pointerId);
    pointer = { id: event.pointerId, x: event.clientX, y: event.clientY };
  });
  frame.addEventListener("pointermove", event => {
    if (pointer?.id !== event.pointerId) return;
    aim(
      view.pan - (event.clientX - pointer.x) / (frame.clientWidth * travel(view.zoom)),
      view.tilt - (event.clientY - pointer.y) / (frame.clientHeight * travel(view.zoom)),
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

  for (const target of [frame, joystick]) {
    target.addEventListener("keydown", event => {
      if (!Object.hasOwn(arrows, event.key)) return;
      event.preventDefault();
      nudge(...arrows[event.key]);
    });
  }
  for (const button of joystick.querySelectorAll("[data-pan], [data-tilt]")) {
    button.addEventListener("click", () => nudge(Number(button.dataset.pan ?? 0), Number(button.dataset.tilt ?? 0)));
  }
  element("center").addEventListener("click", () => {
    view = { ...center };
    draw();
  });
  element("zoom-in").addEventListener("click", () => zoomTo(Math.round((view.zoom + 0.1) * 10) / 10));
  element("zoom-out").addEventListener("click", () => zoomTo(Math.round((view.zoom - 0.1) * 10) / 10));

  camera.addEventListener("change", switchCamera);
  const format = element("format");
  const portrait = element("portrait");
  const lowResolution = element("low-resolution");
  const lowFormat = element("format-360");
  const standardFormat = "1920:1080:30";

  function updateAspectRatio() {
    const [width, height] = format.value.split(":").map(Number);
    if (width > 0 && height > 0) frame.style.setProperty("--demo-aspect", `${width} / ${height}`);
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
  for (const name of ["mode", "more"]) {
    element(name)?.addEventListener("change", event => {
      if (event.target.value) setMode(event.target.value);
    });
  }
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

  for (const control of [...Object.values(controls), element("mirror-h"), element("mirror-v")]) {
    control?.addEventListener("input", draw);
  }
  element("reset-image")?.addEventListener("click", () => resetFields(autoFields));
  element("reset-color")?.addEventListener("click", () => resetFields(colorFields));
  const retouchIntensity = element("retouch-intensity");
  retouchIntensity?.addEventListener("input", () => {
    element("retouch-intensity-value").value = `${retouchIntensity.value}%`;
  });
  const gestures = element("gestures");
  if (gestures) {
    const updateGestures = () => { element("gesture-actions").disabled = !gestures.checked; };
    gestures.addEventListener("change", updateGestures);
    updateGestures();
  }

  profileSave?.addEventListener("click", () => {
    savedProfiles.push(profileFields.map(name => {
      const control = controls[name];
      return control?.type === "checkbox" ? control.checked : control?.value;
    }));
    updateProfiles();
  });
  profiles?.addEventListener("click", event => {
    const button = event.target.closest("[data-demo-profile]");
    if (!button) return;
    const index = Number(button.dataset.demoProfile);
    for (const [field, value] of profileFields.entries()) {
      const control = controls[value];
      if (!control) continue;
      if (control.type === "checkbox") control.checked = savedProfiles[index][field];
      else control.value = savedProfiles[index][field];
    }
    draw();
  });

  root.dataset.camera = camera.value;
  setMode(mode);
  return translation => {
    if (translation) strings = translation;
    draw();
    updatePresets();
    updateProfiles();
  };
}
