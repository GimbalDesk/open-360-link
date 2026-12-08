const clamp = (value, min, max) => Math.min(max, Math.max(min, value));
const center = { pan: 0, tilt: 0, zoom: 1 };

export function initializeDemo() {
  const frame = document.getElementById("demo-frame");
  const scene = document.getElementById("demo-scene");
  const zoom = document.getElementById("demo-zoom");
  const exposure = document.getElementById("demo-exposure");
  const focus = document.getElementById("demo-focus");
  const zoomValue = document.getElementById("demo-zoom-value");
  const exposureValue = document.getElementById("demo-exposure-value");
  const focusValue = document.getElementById("demo-focus-value");
  const recall = document.getElementById("demo-recall");
  let view = { ...center };
  let savedView;
  let drag;

  // Crop at 1× so the simulated camera can pan and tilt even before zooming.
  const sceneScale = () => view.zoom / 0.73;
  const travel = () => (sceneScale() - 1) / 2;

  function render() {
    scene.style.setProperty("--pan", `${-view.pan * travel() * 100}%`);
    scene.style.setProperty("--tilt", `${-view.tilt * travel() * 100}%`);
    scene.style.setProperty("--zoom", sceneScale());
    scene.style.setProperty("--brightness", 2 ** (exposure.valueAsNumber / 2));
    scene.style.setProperty("--blur", `${(100 - focus.valueAsNumber) / 18}px`);

    const locale = document.documentElement.lang;
    zoom.value = view.zoom;
    zoomValue.value = `${view.zoom.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 })}×`;
    exposureValue.value = `${exposure.valueAsNumber.toLocaleString(locale, { maximumFractionDigits: 1, signDisplay: "exceptZero" })} EV`;
    focusValue.value = `${focus.value}%`;
  }

  function aim(pan, tilt) {
    view.pan = clamp(pan, -1, 1);
    view.tilt = clamp(tilt, -1, 1);
    render();
  }

  function setZoom(value) {
    view.zoom = clamp(value, Number(zoom.min), Number(zoom.max));
    render();
  }

  for (const button of document.querySelectorAll(".demo-dpad [data-pan], .demo-dpad [data-tilt]")) {
    button.addEventListener("click", () => {
      aim(view.pan + 0.2 * (button.dataset.pan ?? 0), view.tilt + 0.2 * (button.dataset.tilt ?? 0));
    });
  }
  document.getElementById("demo-center").addEventListener("click", () => {
    view = { ...center };
    render();
  });
  document.getElementById("demo-save").addEventListener("click", () => {
    savedView = { ...view };
    recall.disabled = false;
    document.querySelector("#demo-saved span").hidden = false;
  });
  recall.addEventListener("click", () => {
    view = { ...savedView };
    render();
  });

  zoom.addEventListener("input", () => setZoom(zoom.valueAsNumber));
  exposure.addEventListener("input", render);
  focus.addEventListener("input", render);
  document.getElementById("demo-reset-image").addEventListener("click", () => {
    exposure.value = exposure.defaultValue;
    focus.value = focus.defaultValue;
    render();
  });

  frame.addEventListener("pointerdown", event => {
    if (!event.isPrimary || event.button !== 0) return;
    frame.focus({ preventScroll: true });
    frame.setPointerCapture(event.pointerId);
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY };
  });
  frame.addEventListener("pointermove", event => {
    if (drag?.id !== event.pointerId) return;
    aim(
      view.pan - (event.clientX - drag.x) / (frame.clientWidth * travel()),
      view.tilt - (event.clientY - drag.y) / (frame.clientHeight * travel()),
    );
    drag.x = event.clientX;
    drag.y = event.clientY;
  });
  frame.addEventListener("lostpointercapture", event => {
    if (drag?.id === event.pointerId) drag = undefined;
  });
  frame.addEventListener("wheel", event => {
    if (document.activeElement !== frame || event.ctrlKey || !event.deltaY) return;
    event.preventDefault();
    let delta = event.deltaY;
    if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) delta *= 16;
    if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) delta *= frame.clientHeight;
    setZoom(view.zoom * Math.exp(-delta / 700));
  }, { passive: false });

  const keyboardAim = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  frame.addEventListener("keydown", event => {
    if (!Object.hasOwn(keyboardAim, event.key)) return;
    event.preventDefault();
    const [pan, tilt] = keyboardAim[event.key];
    aim(view.pan + 0.2 * pan, view.tilt + 0.2 * tilt);
  });

  frame.tabIndex = 0;
  for (const fieldset of document.querySelectorAll(".demo-controls fieldset")) {
    fieldset.disabled = false;
  }
  return render;
}
