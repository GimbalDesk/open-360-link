// Use the browser's top layer for dismissal and focus return, including inside the scrolling inspector.
export function bindPopup(button, popup, { above = false, prepare } = {}) {
  const active = '[aria-pressed="true"]';
  const itemsIn = container => Array.from(container.querySelectorAll("button:enabled, input:enabled"))
    .filter(item => item.offsetWidth);
  const workspace = button.closest(".demo-workspace");
  const position = () => {
    const rect = button.getBoundingClientRect();
    if (!rect.width || rect.bottom < 0 || rect.top > innerHeight) {
      popup.hidePopover();
      return;
    }
    const bounds = workspace.getBoundingClientRect();
    const left = Math.max(6, bounds.left + 4);
    const right = Math.min(innerWidth - 6, bounds.right - 4);
    popup.style.maxWidth = `${right - left}px`;
    const up = above || (innerHeight - rect.bottom < popup.scrollHeight + 8 && rect.top > innerHeight - rect.bottom);
    const space = up ? rect.top : innerHeight - rect.bottom;
    popup.style.maxHeight = `${Math.max(0, space - 10)}px`;
    popup.style.left = `${Math.max(left, Math.min(rect.left, right - popup.offsetWidth))}px`;
    popup.style.top = up ? "auto" : `${rect.bottom + 5}px`;
    popup.style.bottom = up ? `${innerHeight - rect.top + 5}px` : "auto";
  };
  popup.addEventListener("beforetoggle", event => {
    const open = event.newState === "open";
    button.setAttribute("aria-expanded", String(open));
    if (open) prepare?.();
    else {
      popup.removeAttribute("data-placed");
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", position, true);
    }
  });
  popup.addEventListener("toggle", () => {
    if (!popup.matches(":popover-open")) return;
    if (above && button.getBoundingClientRect().top < popup.scrollHeight + 12) {
      button.scrollIntoView({ block: "end", behavior: "instant" });
    }
    position();
    if (!popup.matches(":popover-open")) return;
    popup.setAttribute("data-placed", "");
    window.addEventListener("resize", position);
    window.addEventListener("scroll", position, true);
    const first = popup.querySelector(active) ?? itemsIn(popup)[0];
    first?.focus({ preventScroll: true });
  });
  popup.addEventListener("focusout", event => {
    if (event.relatedTarget && !popup.contains(event.relatedTarget) && event.relatedTarget !== button) {
      popup.hidePopover();
    }
  });
  button.addEventListener("keydown", event => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      popup.showPopover({ source: button });
    }
  });
  popup.addEventListener("keydown", event => {
    const column = event.target.closest('.demo-format-columns [role="group"]');
    if (column && ["ArrowLeft", "ArrowRight"].includes(event.key)) {
      event.preventDefault();
      const next = event.key === "ArrowLeft" ? column.previousElementSibling : column.nextElementSibling;
      next?.querySelector(active)?.focus();
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const items = itemsIn(column ?? popup);
    const index = items.indexOf(event.target);
    const step = event.key === "ArrowUp" ? -1 : 1;
    const target = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1
      : (index + step + items.length) % items.length;
    items[target]?.focus();
  });
}

export function choice(label, selected, apply) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = label;
  button.setAttribute("aria-pressed", String(selected));
  button.addEventListener("click", apply);
  return button;
}

// Keep native values for profiles and camera snapshots, but draw the menu in the app palette.
export function styleSelect(select) {
  const trigger = document.createElement("button");
  trigger.type = "button";
  const menu = document.createElement("div");
  menu.className = "demo-popup";
  menu.id = select.id + "-menu";
  menu.popover = "auto";
  menu.setAttribute("role", "dialog");
  trigger.setAttribute("aria-haspopup", "dialog");
  trigger.setAttribute("popovertarget", menu.id);
  select.hidden = true;
  select.after(trigger, menu);
  const sync = () => {
    const name = select.getAttribute("aria-label");
    const label = select.selectedOptions[0]?.textContent ?? "";
    if (trigger.textContent !== label) trigger.textContent = label;
    trigger.setAttribute("aria-label", `${name} · ${label}`);
    menu.setAttribute("aria-label", name);
  };
  select.addEventListener("change", sync);
  bindPopup(trigger, menu, {
    prepare() {
      menu.style.minWidth = `${trigger.offsetWidth}px`;
      menu.replaceChildren(...Array.from(select.options, option => choice(option.textContent, option.selected, () => {
        menu.hidePopover();
        if (option.selected) return;
        select.value = option.value;
        select.dispatchEvent(new Event("change", { bubbles: true }));
      })));
    },
  });
  return sync;
}

// Representative camera modes. The original Link also advertises padded portrait frames.
const sizes = [
  { ratio: "16:9", width: 3840, height: 2160, label: "4K" },
  { ratio: "16:9", width: 1920, height: 1080, label: "1080p" },
  { ratio: "16:9", width: 1280, height: 720, label: "720p" },
  { ratio: "16:9", width: 640, height: 360, label: "360p" },
  { ratio: "9:16", width: 1088, height: 1920, label: "1088×1920", padded: true },
  { ratio: "9:16", width: 1080, height: 1920, label: "1080p" },
  { ratio: "9:16", width: 736, height: 1280, label: "736×1280", padded: true },
  { ratio: "4:3", width: 1920, height: 1440, label: "1440p" },
  { ratio: "4:3", width: 1280, height: 960, label: "960p" },
];
const fullHD = sizes.find(size => size.height === 1080);
const low = sizes.find(size => size.height === 360);
const shortEdge = size => size.padded ? size.height * 9 / 16 : Math.min(size.width, size.height);

export function createFormatPicker(root, element, text) {
  const button = element("format");
  const menu = element("format-menu");
  const lock = element("format-lock");
  const hint = element("lock-hint");
  const showLock = element("show-lock");
  const menuLock = element("menu-lock");
  const portrait = element("portrait");
  const lowResolution = element("low-resolution");
  const hdr = element("hdr");
  const original = () => root.dataset.camera === "link";
  const limited = () => original() && hdr.checked;
  let size = fullHD;
  let fps = 60;
  let locked = false;

  function available(candidate) {
    if (candidate === low) return !original() && lowResolution.checked;
    if (candidate.width === 3840) return !limited();
    if (candidate.ratio === "9:16" && !portrait.checked) return false;
    return !candidate.padded || original();
  }

  function rates() {
    if (size === low) return [30];
    if (size.width === 3840 || limited() || !portrait.checked) return [30, 25, 24];
    return [60, 50, 30, 25, 24];
  }

  function renderChoices() {
    const catalog = sizes.filter(available);
    const ratios = [...new Set(catalog.map(item => item.ratio))];
    function column(id, options, current, label, apply) {
      const group = element(id);
      group.replaceChildren(...options.map(option => choice(label(option), option === current, () => {
        if (option === current) return;
        apply(option);
        refresh();
        renderChoices();
        group.querySelector('[aria-pressed="true"]').focus({ preventScroll: true });
      })));
    }
    column("ratios", ratios, size.ratio, String, ratio => {
      // As in the controller, rotate to the closest short edge, preferring exact dimensions.
      const distance = item => Math.abs(shortEdge(item) - Math.min(size.width, size.height));
      size = catalog.filter(item => item.ratio === ratio)
        .sort((a, b) => distance(a) - distance(b) || a.width - b.width)[0];
    });
    column("resolutions", catalog.filter(item => item.ratio === size.ratio), size, item => item.label, item => {
      size = item;
    });
    column("rates", rates(), fps, String, rate => { fps = rate; });
    element("format-hdr").hidden = !limited();
  }

  function updateLock() {
    const paused = root.hasAttribute("data-paused");
    const inactive = locked && paused;
    const status = inactive ? text("lockInactive", "Lock inactive")
      : locked ? text("formatLocked", "Format locked") : text("formatUnlocked", "Format unlocked");
    lock.hidden = !showLock.checked;
    lock.setAttribute("aria-pressed", String(locked));
    element("menu-lock-row").hidden = showLock.checked;
    element("menu-lock-inactive").hidden = !inactive;
    menuLock.checked = locked;
    element("diagnostic-lock").textContent = status;
    element("nominal-format").textContent = paused ? text("paused", "Preview paused") : element("format-summary").textContent;
    const format = text("formatDescription", "{width} × {height} at {fps} fps", { ...size, fps });
    const action = showLock.checked ? text("pickFormat", "Click to choose a format.")
      : text("pickFormatLock", "Click to change the format or lock setting.");
    button.title = `${format}\n${status}\n${action}`;
    element("lock-status").textContent = locked && !inactive ? `${status} · ${format}` : status;
    element("lock-action").textContent = inactive ? text("disableLock", "Click to turn off locking.")
      : locked ? text("unlockAction", "Click to unlock and let other apps change the format.")
      : paused ? text("lockOnResume", "Click to lock {format} when preview starts.", { format })
      : text("lockAction", "Click to lock {format} during preview.", { format });
    element("lock-detail").textContent = inactive
      ? text("lockResume", "Locking will resume with preview.")
      : locked ? text("lockRelease", "Pausing preview or quitting releases the lock.")
      : text("lockHint", "On macOS, locking stops other apps from changing resolution or frame rate.");
    menuLock.parentElement.title = Array.from(hint.children, line => line.textContent).join("\n");
  }

  function refresh() {
    if (!available(size)) size = fullHD;
    fps = rates().reduce((best, rate) => Math.abs(rate - fps) <= Math.abs(best - fps) ? rate : best);
    const vertical = size.height > size.width;
    const compact = vertical ? `${size.width}×${size.height}` : size.label;
    button.textContent = `${compact} ${fps}fps`;
    button.toggleAttribute("data-vertical", vertical);
    element("format-summary").textContent = `${size.width} × ${size.height} · ${fps} ${text("fps", "fps")}`;
    element("frame").style.setProperty("--demo-aspect", `${size.width} / ${size.height}`);
    element("level").disabled = size.width === 3840;
    element("tb-hdr").disabled = hdr.disabled = original() && !hdr.checked && (size.width === 3840 || fps > 30);
    hdr.parentElement.title = original() ? text("hdrFormat", "Choose a format below 4K at 30 fps or lower for HDR.") : "";
    updateLock();
  }

  bindPopup(button, menu, { above: true, prepare: renderChoices });
  lock.addEventListener("click", () => {
    locked = !locked;
    updateLock();
    hint.hidden = false;
  });
  lock.addEventListener("focus", () => { hint.hidden = false; });
  lock.addEventListener("blur", () => { hint.hidden = true; });
  lock.addEventListener("mouseenter", () => { hint.hidden = false; });
  lock.addEventListener("mouseleave", () => { hint.hidden = true; });
  showLock.addEventListener("change", updateLock);
  menuLock.addEventListener("change", () => {
    locked = menuLock.checked;
    updateLock();
  });
  portrait.addEventListener("change", () => {
    if (!portrait.checked && (size.ratio === "9:16" || fps > 30)) {
      size = fullHD;
      fps = 30;
    }
    refresh();
  });
  lowResolution.addEventListener("change", () => {
    size = lowResolution.checked ? low : fullHD;
    fps = 30;
    refresh();
  });
  hdr.addEventListener("change", refresh);
  return {
    refresh,
    updateLock,
    snapshot: () => ({ size, fps, locked }),
    restore(saved) {
      size = saved?.size ?? fullHD;
      fps = saved?.fps ?? 60;
      locked = saved?.locked ?? false;
      refresh();
    },
  };
}
