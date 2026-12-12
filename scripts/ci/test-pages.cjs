// Exercise the staged demo and the embedded remote without a web server or a real camera.
const assert = require("node:assert/strict");
const path = require("node:path");
const { after, before, test } = require("node:test");
const { chromium } = require("playwright-core");

let browser;
before(async () => { browser = await chromium.launch({ channel: "chrome" }); });
after(async () => { await browser?.close(); });

async function newPage(t, width) {
  const page = await browser.newPage({ viewport: { width, height: 900 }, reducedMotion: "reduce", hasTouch: true });
  const errors = [];
  t.after(async () => {
    await page.close();
    assert.deepEqual(errors, []);
  });
  page.setDefaultTimeout(4000);
  page.on("pageerror", error => errors.push(error.message));
  return page;
}

async function openDemo(t, width = 1366, lang = "en") {
  const page = await newPage(t, width);
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.hostname !== "demo.test") return route.abort();
    return route.fulfill({ path: path.join(__dirname, "../../dist/pages", path.basename(url.pathname) || "index.html") });
  });
  await page.goto(`https://demo.test/?lang=${lang}`);
  return page;
}

async function openRemote(t) {
  const page = await newPage(t, 320);
  const snapshot = {
    model: "Link2", capabilities: { has_physical_gimbal: true }, device_info: {},
    video_mode: "Normal", zoom: 100, ev_compensation: 0, extend_functions: [], gestures: [],
    brightness: 45, contrast: 50, saturation: 64, sharpness: 23,
    preset_flags: { slot_mask: 1, current_slot: 0, max_slots: 6 },
  };
  await page.route("**/*", route => {
    switch (route.request().url()) {
      case "https://remote.test/":
        return route.fulfill({ path: path.join(__dirname, "../../crates/open-360-link-server/src/remote.html") });
      case "https://remote.test/api/state":
        return route.fulfill({ json: snapshot });
      default:
        return route.abort();
    }
  });
  let connection;
  await page.routeWebSocket("**/ws", socket => {
    connection = socket;
    socket.send(JSON.stringify(snapshot));
  });
  await page.addInitScript(() => {
    window.commands = [];
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (message) {
      window.commands.push(JSON.parse(message));
      send.call(this, message);
    };
  });
  await page.goto("https://remote.test/");
  await page.waitForSelector("#ws-dot.online");
  await page.waitForSelector(".dpad-container");
  return { page, connection, snapshot };
}

test("remote arrows stop after dragging outside, keyboard focus loss and touch release", async t => {
  const { page, connection } = await openRemote(t);
  const left = page.locator('[title="Pan Left"]');
  await left.hover();
  await page.mouse.down();
  await page.mouse.move(10, 10);
  await page.mouse.up();
  const commands = () => page.evaluate(() => window.commands.splice(0));
  const movement = { type: "ptz", pan_speed: 7, pan_dir: -1, tilt_speed: 0, tilt_dir: 0 };
  const stop = { type: "ptz", stop: true };
  assert.deepEqual(await commands(), [movement, stop]);
  await left.focus();
  await page.keyboard.down("Space");
  await page.keyboard.down("Space");
  await page.keyboard.press("Tab");
  await page.keyboard.up("Space");
  assert.deepEqual(await commands(), [movement, stop]);
  await left.tap();
  assert.deepEqual(await commands(), [movement, stop]);
  await left.focus();
  await page.keyboard.down("Enter");
  await page.keyboard.press("Escape");
  await page.keyboard.up("Enter");
  assert.deepEqual(await commands(), [movement, stop]);
  await left.hover();
  await page.mouse.down();
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await page.mouse.up();
  assert.deepEqual(await commands(), [movement, stop]);
  await connection.close();
  await page.waitForSelector('[title="Pan Left"]:disabled');
});

test("the remote fits narrow screens, names controls and only recalls occupied presets", async t => {
  const { page, connection, snapshot } = await openRemote(t);
  for (const width of [320, 390, 768, 1366]) {
    await page.setViewportSize({ width, height: 900 });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
  }
  assert.deepEqual(await page.locator("input, select").evaluateAll(fields =>
    fields.filter(field => !field.labels?.length || !field.labels[0].textContent.trim()).map(field => field.id)
  ), []);
  const recall = page.getByRole("button", { name: "Recall slot 1" });
  assert.ok(await recall.isDisabled());
  await page.getByRole("button", { name: "Save slot 1" }).click();
  assert.deepEqual(await page.evaluate(() => window.commands), [{ type: "preset", action: "save", index: 1 }]);
  connection.send(JSON.stringify({ ...snapshot, preset_flags: { slot_mask: 3, current_slot: 1, max_slots: 6 } }));
  await recall.click();
  page.once("dialog", dialog => dialog.dismiss());
  await page.getByRole("button", { name: "Save slot 1" }).click();
  assert.deepEqual(await page.evaluate(() => window.commands.at(-1)), { type: "preset", action: "recall", index: 1 });
});

test("the remote adjusts individual color values and restores the camera value on error", async t => {
  const { page, connection, snapshot } = await openRemote(t);
  const saturation = page.getByRole("slider", { name: /Saturation/ });
  const sharpness = page.getByRole("slider", { name: /Sharpness/ });
  assert.ok(await saturation.isVisible());
  assert.equal(await saturation.inputValue(), "64");
  await saturation.press("ArrowRight");
  await sharpness.press("ArrowLeft");
  assert.deepEqual(await page.evaluate(() => window.commands), [
    { type: "image", saturation: 65 },
    { type: "image", sharpness: 22 },
  ]);
  connection.send(JSON.stringify({ error: "Sharpness unavailable", state: { ...snapshot, saturation: 65 } }));
  await page.getByRole("alert").waitFor();
  assert.equal(await saturation.inputValue(), "65");
  assert.equal(await sharpness.inputValue(), "23");
});

test("the mode bar and the active shot reflect the selected camera", async t => {
  const page = await openDemo(t);
  const modes = () => page.locator("[data-demo-mode]:visible").allTextContents()
    .then(labels => labels.map(label => label.trim()));
  assert.deepEqual(await modes(), ["Manual", "Tracking", "Whiteboard", "Desk view"]);
  await page.click("#demo-save");
  await page.click("#demo-zoom-in");
  const shot = page.locator("[data-demo-recall]").first();
  assert.equal(await shot.getAttribute("aria-pressed"), "false");
  await shot.click();
  assert.equal(await page.textContent("#demo-zoom-value"), "1.0x");
  await page.click("#demo-exclusion");
  await page.selectOption("#demo-camera", "link2c");
  assert.deepEqual(await modes(), ["Manual", "Auto frame", "Whiteboard", "Desk view"]);
  assert.ok(await page.isHidden("#demo-exclusion-area"));
  assert.ok(await page.isHidden("#demo-save"));
  await page.selectOption("#demo-camera", "link");
  assert.deepEqual(await modes(), ["Manual", "Tracking", "Whiteboard", "Overhead", "Desk view"]);
  await page.selectOption("#demo-camera", "link2");
  assert.ok(await shot.isVisible());
});

test("pause and compact mode preserve keyboard navigation across languages", async t => {
  const page = await openDemo(t, 390);
  await page.click("#demo-pause");
  assert.equal(await page.getAttribute("#demo-pause", "aria-label"), "Resume preview");
  await page.click('a[lang="ru"]');
  assert.equal(await page.getAttribute("#demo-pause", "aria-label"), "Возобновить предпросмотр");
  await page.click("#demo-resume");
  assert.ok(await page.isVisible("#demo-pause:focus"));
  await page.click("#demo-compact");
  assert.ok(await page.isVisible("#demo-expand:focus"));
  await page.click('[data-toolbar-tab="mode"]');
  await page.keyboard.press("Escape");
  assert.ok(await page.isHidden("#demo-toolbar-panel"));
  await page.keyboard.press("Escape");
  assert.ok(await page.isVisible("#demo-compact:focus"));
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390);
  for (const width of [320, 768, 1024, 1366]) {
    await page.setViewportSize({ width, height: 900 });
    assert.ok(await page.locator(".demo-tabs span").evaluateAll(tabs =>
      tabs.every(tab => tab.scrollWidth <= tab.clientWidth)
    ), `Russian tab text overflows at ${width}px`);
  }
});

test("device settings stay with each camera and reset requires confirmation", async t => {
  const page = await openDemo(t);
  await page.click('.demo-tabs [data-text="device"]');
  await page.click("#demo-mirror-h");
  await page.click("#demo-low-resolution");
  assert.equal(await page.inputValue("#demo-format"), "640:360");
  await page.selectOption("#demo-camera", "link");
  assert.equal(await page.isChecked("#demo-mirror-h"), false);
  assert.ok(await page.isDisabled("#demo-format-360"));
  await page.selectOption("#demo-camera", "link2");
  assert.equal(await page.inputValue("#demo-format"), "640:360");
  await page.click("#demo-factory-reset");
  await page.keyboard.press("Escape");
  assert.ok(await page.isChecked("#demo-mirror-h"));
  await page.click("#demo-factory-reset");
  await page.click("#demo-reset-confirm");
  assert.equal(await page.isChecked("#demo-mirror-h"), false);
  assert.equal(await page.inputValue("#demo-format"), "1920:1080");
  assert.ok(await page.isDisabled("#demo-format-360"));
});

test("blocked storage warns that changes will be lost on reload", async t => {
  const page = await openDemo(t);
  await page.evaluate(() => {
    Storage.prototype.setItem = () => { throw new DOMException("Storage full", "QuotaExceededError"); };
  });
  await page.click("#demo-save");
  assert.ok(await page.isHidden(".demo-preset-note"));
  assert.ok(await page.isVisible("#demo-preset-warning"));
  await page.selectOption("#demo-camera", "link");
  assert.ok(await page.isHidden("#demo-preset-warning"));
  await page.selectOption("#demo-camera", "link2");
  assert.ok(await page.isVisible("[data-demo-recall]"));
  assert.ok(await page.isVisible("#demo-preset-warning"));
  await page.click('.demo-tabs [data-text="image"]');
  await page.click("#demo-profile-save");
  await page.keyboard.type("Desk");
  await page.keyboard.press("Enter");
  assert.ok(await page.isVisible("#demo-profile-warning"));
  await page.reload();
  assert.ok(await page.isHidden("[data-demo-recall]"));
});

test("saved profiles survive reload and deleting requires an explicit choice", async t => {
  const page = await openDemo(t, 820);
  const openImage = () => page.click('.demo-tabs [data-text="image"]');
  await openImage();
  await page.click("#demo-auto-focus");
  await page.click("#demo-profile-save");
  await page.keyboard.type("Desk");
  await page.keyboard.press("Enter");
  await page.reload();
  await openImage();
  await page.getByRole("button", { name: "Desk", exact: true }).click();
  assert.equal(await page.isChecked("#demo-auto-focus"), false);
  await page.click("[data-profile-menu-trigger]");
  await page.click(".demo-profile-menu button:first-child");
  await page.keyboard.type("A".repeat(64));
  await page.keyboard.press("Enter");
  await page.click("[data-profile-menu-trigger]");
  await page.click(".demo-profile-menu button:last-child");
  assert.equal(await page.locator("#demo-profile-editor :focus").innerText(), "Cancel");
  await page.keyboard.press("Enter");
  assert.equal(await page.textContent("[data-demo-profile]"), "A".repeat(64));
  assert.ok(await page.locator(".demo-inspector").evaluate(node => node.scrollWidth <= node.clientWidth));
});
