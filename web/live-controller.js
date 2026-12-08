let controllerModule;
let moduleLoadAttempts = 0;

async function loadController() {
  controllerModule ??= await import(`./demo/controller.js?attempt=${++moduleLoadAttempts}`);
  await controllerModule.default();
  return controllerModule;
}

// The shared egui controller uses RGBA camera frames. Decode the same photos
// already used by the quick preview, without shipping a second copy.
async function pixels(source, width, height) {
  try {
    const image = new Image();
    image.src = source;
    await image.decode();
    const surface = document.createElement("canvas");
    surface.width = width;
    surface.height = height;
    const context = surface.getContext("2d");
    context.drawImage(image, 0, 0, width, height);
    return new Uint8Array(context.getImageData(0, 0, width, height).data.buffer);
  } catch {
    return null;
  }
}

export async function startController(canvas, root, nightScene) {
  const photo = nightScene.parentElement.querySelector("img");
  const width = Number(photo.getAttribute("width"));
  const height = Number(photo.getAttribute("height"));
  const [controller, day, night] = await Promise.all([
    loadController(),
    pixels(photo.src, width, height),
    pixels(nightScene.srcset, width, height),
  ]);
  const fallback = day ?? night ?? new Uint8Array();
  try {
    await controller.start(canvas, root.lang, root.dataset.theme === "light", width, height,
      day ?? fallback, night ?? fallback);
    for (let remaining = 120; !controller.frame_number(); remaining--) {
      if (remaining === 0) throw new Error("The shared controller did not render a frame.");
      await new Promise(resolve => requestAnimationFrame(resolve));
    }
    return controller;
  } catch (error) {
    controller.stop();
    throw error;
  }
}
