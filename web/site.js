import { initializeDemo } from "./demo.js";

const russian = {
  title: "Open 360 Link — управление камерой",
  description: "Open 360 Link — лёгкая замена Insta360 Link Controller с открытым исходным кодом. Попробуйте управление камерой в браузере.",
  navigation: "Навигация по сайту",
  language: "Язык",
  intro: "Лёгкая замена официального приложения с открытым кодом. Управляйте веб-камерой, сохраняйте ракурсы и настраивайте фокус и экспозицию.",
  download: "Скачать последнюю версию",
  demo: "Интерактивное демо",
  simulation: "Камера в режиме симуляции",
  fullController: "Полный интерфейс Open 360 Link",
  controllerViews: "Области интерфейса",
  controllerPreview: "Изображение",
  controllerControls: "Настройки",
  runController: "Запустить полное демо",
  backToPreview: "Вернуться к предпросмотру",
  loadingController: "Загружаем полное демо…",
  controllerFailed: "Не удалось запустить полное демо. Предпросмотр доступен, запуск можно повторить.",
  preview: "Демонстрация",
  paused: "Предпросмотр приостановлен",
  demoHelp: "Перетащите для поворота · Прокрутите для зума",
  demoHelpTouch: "Смахните в сторону для поворота",
  compact: "Компактный режим",
  resume: "Возобновить предпросмотр",
  pause: "Приостановить предпросмотр",
  format: "Формат предпросмотра",
  framingMode: "Режим кадрирования",
  manual: "Вручную",
  tracking: "Слежение",
  whiteboard: "Доска",
  desk: "Стол",
  autoFrame: "Автокадрирование",
  smartWhiteboard: "Умная доска",
  overhead: "Сверху",
  more: "Ещё",
  screenshot: "Сохранить снимок",
  record: "Записать видео",
  selectCamera: "Выбрать камеру",
  cameraLink2: "Insta360 Link 2 · Демо",
  cameraLink: "Insta360 Link · Демо",
  cameraLink2C: "Insta360 Link 2C · Демо",
  cameraSettings: "Настройки камеры",
  framing: "Кадр",
  image: "Изображение",
  device: "Камера",
  presets: "Позиции",
  addPreset: "Добавить",
  managePresets: "Управление позициями",
  deletePreset: "Удалить позицию",
  presetNote: "Сохранено на этом устройстве для выбранной камеры.",
  noGimbal: "У этой камеры нет моторизованного подвеса.",
  ptz: "Наведение и зум",
  crop: "Кадрирование и зум",
  resetView: "Сброс",
  joystick: "Поворот и наклон клавишами со стрелками",
  tiltUp: "Наклонить вверх",
  panLeft: "Повернуть влево",
  panRight: "Повернуть вправо",
  tiltDown: "Наклонить вниз",
  zoom: "Зум",
  zoomIn: "Приблизить",
  zoomOut: "Отдалить",
  trackingSpeed: "Скорость слежения",
  slow: "Низкая",
  normal: "Обычная",
  quick: "Высокая",
  exclusion: "Зона без слежения",
  set: "Настроить",
  done: "Готово",
  profiles: "Профили",
  saveProfile: "Сохранить профиль",
  imageAdjustments: "Настройки",
  allAuto: "Всё авто",
  autoExposure: "Автоэкспозиция",
  exposure: "Компенсация экспозиции",
  shutter: "Выдержка",
  autoFocus: "Автофокус",
  focus: "Фокус",
  autoWb: "Автобаланс белого",
  temperature: "Температура",
  moreAdjustments: "Дополнительные настройки",
  fewerAdjustments: "Скрыть дополнительные настройки",
  color: "Цвет",
  resetSliders: "Сбросить ползунки",
  brightness: "Яркость",
  contrast: "Контраст",
  saturation: "Насыщенность",
  sharpness: "Резкость",
  cameraFilter: "Фильтр камеры",
  none: "Нет",
  warm: "Тёплый",
  cool: "Холодный",
  mono: "Чёрно-белый",
  previewEffects: "Эффекты предпросмотра",
  effectsNote: "Действует в предпросмотре и на снимках.",
  retouch: "Ретушь кожи",
  intensity: "Интенсивность",
  gestures: "Управление жестами",
  palm: "Слежение по жесту ладонью",
  gestureV: "Режим доски по жесту V",
  gestureL: "Зум по жесту L",
  audio: "Звук",
  voiceFocus: "Усиление голоса",
  voiceSuppression: "Подавление голоса",
  musicBalance: "Баланс музыки",
  orientation: "Ориентация",
  mirrorH: "Отразить по горизонтали",
  mirrorV: "Отразить по вертикали",
  smartAdjustment: "Умная подстройка",
  levelHorizon: "Выравнивание горизонта",
  videoFormats: "Видеоформаты",
  portrait: "Вертикальное видео и 60 кадр/с",
  allow360: "Разрешить 360p",
  deviceInformation: "Информация об устройстве",
  firmware: "Версия прошивки",
  serial: "Серийный номер",
  factoryReset: "Сброс к заводским настройкам",
  appSettings: "Настройки приложения",
  settings: "Настройки",
  general: "Основные",
  controls: "Управление",
  logs: "Журналы камеры",
  about: "О приложении",
  appearance: "Оформление",
  system: "Системное",
  connectLogs: "Подключите камеру Link, чтобы получить её журналы.",
  presetName: "Позиция {n}",
  profileName: "Профиль {n}",
  comparisonHeading: "Сравнение на Mac",
  metric: "Показатель",
  installerSize: "Размер установщика",
  openInstaller: "4,35 МиБ",
  officialInstaller: "736,73 МиБ",
  installedSize: "Размер приложения",
  openInstalled: "9,81 МиБ",
  officialInstalled: "1 191,29 МиБ",
  firstFrame30: "Время до первого кадра",
  format30: "1080p · 30 кадр/с",
  openStartup30: "1,30 с",
  officialStartup30: "5,06 с",
  firstFrame60: "Время до первого кадра",
  format60: "1080p · 60 кадр/с",
  openStartup60: "1,19 с",
  officialStartup60: "4,34 с",
  networkAccess: "Доступ к сети",
  openNetwork: "Приложение запускается и показывает видео по USB без интернета. Дополнительный сервер управления по умолчанию слушает localhost.",
  officialNetwork: "На нашем Mac официальное приложение при запуске пыталось связаться с серверами Insta360. Когда серверы были недоступны, запуск зависал и окно управления с видео не открывалось.",
  telemetry: "Диагностика и телеметрия",
  openTelemetry: "Телеметрии нет. Диагностика остаётся на устройстве.",
  officialTelemetry: "В сборке для Mac есть AppLog для событий вроде нажатий на панели и Crashpad для отчётов о сбоях. Журналы можно отправить в поддержку вручную.",
  comparisonDetails: "Методика и источники",
  benchmarkNote: "По размеру сравнили опубликованный DMG Open 360 Link 1.1.0 для Apple Silicon и универсальный PKG Insta360 Link Controller 2.2.5 (сборка 25). Время до первого кадра — медиана четырёх запусков для каждого режима. Замеры проводили на Apple Silicon с первой Insta360 Link и более ранней сборкой Open 360 Link.",
  benchmarkSource: "Методика измерений",
  measuredRelease: "Релиз Open 360 Link 1.1.0",
  networkNote: "Зависание при запуске наблюдали на одном Mac. Остальные сведения о сети получены из исходного кода, содержимого установщика для Mac и документации Insta360. В документации описаны онлайн-обновления и управление с телефона по локальной сети Wi-Fi. Фоновая отправка данных и содержимое запросов остаются непроверенными.",
  openSource: "Код приложения и сервера",
  officialUpdates: "Обновления приложения Insta360",
  officialFirmware: "Обновления прошивки",
  officialRemote: "Управление с телефона",
  officialLogs: "Отправка журналов в поддержку",
  officialPackage: "Проверенный установщик Insta360 (.pkg)",
  githubFooter: "GimbalDesk на GitHub",
  githubStars: "Звёзды",
  guide: "Инструкция по установке",
  light: "Светлая",
  dark: "Тёмная",
};

const english = {
  title: document.title,
  description: document.querySelector('meta[name="description"]').content,
  githubStars: "Stars",
  runController: "Run full controller",
  backToPreview: "Back to preview",
  loadingController: "Loading the full controller…",
  controllerFailed: "The full controller could not start. You can keep using the preview or try again.",
  light: "Light",
  dark: "Dark",
};
const labels = document.querySelectorAll("[data-label]");
const copy = document.querySelectorAll("[data-text]");
for (const element of labels) english[element.dataset.label] = element.getAttribute("aria-label");
for (const element of copy) english[element.dataset.text] = element.textContent;

const root = document.documentElement;
const themeToggle = document.getElementById("theme-toggle");
const languageLinks = document.querySelectorAll(".languages a");
const repoLink = document.querySelector(".source");
const repoStars = repoLink.querySelector(".repo-stars");
const demoTheme = document.getElementById("demo-theme");
const nightScene = document.getElementById("demo-night-scene");
const quickPreview = document.getElementById("camera-demo");
const controllerRegion = document.getElementById("demo-controller");
const controllerViewport = document.getElementById("demo-controller-scroll");
const controllerLaunch = document.getElementById("demo-launch");
const controllerStatus = document.getElementById("demo-launch-status");
const languages = { en: english, ru: russian };
const systemTheme = matchMedia("(prefers-color-scheme: dark)");
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
const updateDemo = initializeDemo();
let themeTransition;
let starCount;
let controller;
let controllerStatusKey;
let controllerLoader;
let controllerLoadAttempts = 0;

function chooseLanguage() {
  const override = new URLSearchParams(location.search).get("lang");
  if (Object.hasOwn(languages, override)) return override;

  const preferred = navigator.languages.length ? navigator.languages : [navigator.language];
  for (const locale of preferred) {
    const language = locale.toLowerCase().split("-")[0];
    if (Object.hasOwn(languages, language)) return language;
  }
  return "en";
}

function applyLanguage(language) {
  const translation = languages[language];
  root.lang = language;
  document.title = translation.title;
  document.querySelector('meta[name="description"]').content = translation.description;
  for (const element of labels) element.setAttribute("aria-label", translation[element.dataset.label]);
  for (const element of copy) element.textContent = translation[element.dataset.text];
  for (const link of languageLinks) {
    if (link.lang === language) link.setAttribute("aria-current", "true");
    else link.removeAttribute("aria-current");
  }
  updateDemo(translation);
  updateThemeButton();
  updateRepoStars();
  updateControllerLabels();
  if (controller) {
    controller.set_language(language);
    controllerViewport.querySelector("canvas").setAttribute("aria-label", translation.fullController);
  }
}

function updateControllerLabels() {
  const translation = languages[root.lang];
  controllerLaunch.textContent = translation[controller ? "backToPreview" : "runController"];
  controllerLaunch.setAttribute("aria-expanded", String(Boolean(controller)));
  controllerStatus.textContent = controllerStatusKey ? translation[controllerStatusKey] : "";
}

controllerLaunch.addEventListener("click", async () => {
  if (controller) {
    try {
      controller.stop();
    } finally {
      controller = undefined;
      controllerRegion.inert = true;
      controllerRegion.hidden = true;
      controllerViewport.replaceChildren();
      quickPreview.hidden = false;
      updateControllerLabels();
    }
    return;
  }

  controllerLaunch.disabled = true;
  controllerStatusKey = "loadingController";
  updateControllerLabels();

  const canvas = document.createElement("canvas");
  canvas.className = "demo-controller-canvas";
  canvas.draggable = false;
  controllerViewport.replaceChildren(canvas);
  controllerRegion.hidden = false;
  try {
    // A failed module fetch is cached under its URL for the life of this page.
    controllerLoader ??= await import(`./live-controller.js?attempt=${++controllerLoadAttempts}`);
    controller = await controllerLoader.startController(canvas, root, nightScene);
    controller.set_language(root.lang);
    controller.set_site_theme(root.dataset.theme === "light");
    canvas.setAttribute("aria-label", languages[root.lang].fullController);
    controllerRegion.inert = false;
    quickPreview.hidden = true;
    controllerStatusKey = undefined;
    canvas.focus({ preventScroll: true });
  } catch (error) {
    console.error("Could not start the full Open 360 Link controller", error);
    controllerRegion.hidden = true;
    controllerViewport.replaceChildren();
    controllerStatusKey = "controllerFailed";
  } finally {
    controllerLaunch.disabled = false;
    updateControllerLabels();
    if (!controller) controllerLaunch.focus({ preventScroll: true });
  }
});

for (const button of controllerRegion.querySelectorAll("[data-controller-side]")) {
  button.addEventListener("click", () => {
    controllerViewport.scrollLeft = button.dataset.controllerSide === "controls" ? controllerViewport.scrollWidth : 0;
  });
}

function updateRepoStars() {
  if (starCount === undefined) return;
  const count = starCount.toLocaleString(root.lang);
  repoStars.querySelector(".star-count").textContent = count;
  repoLink.setAttribute("aria-label", `GitHub · ${languages[root.lang].githubStars} ${count}`);
}

async function loadRepoStars() {
  try {
    const { pathname } = new URL(repoLink.href);
    const response = await fetch(`https://api.github.com/repos${pathname}`, {
      referrerPolicy: "no-referrer",
    });
    if (!response.ok) return;
    const { stargazers_count: count } = await response.json();
    if (!Number.isSafeInteger(count) || count < 0) return;

    starCount = count;
    updateRepoStars();
    repoLink.querySelector(".source-arrow").hidden = true;
    repoStars.hidden = false;
  } catch {
    // Keep the repository link usable when GitHub is unreachable.
  }
}

function updateThemeButton() {
  const translation = languages[root.lang];
  const light = root.dataset.theme === "light";
  const label = translation[root.dataset.theme];
  themeToggle.querySelector(".theme-icon").textContent = light ? "☀︎" : "☾";
  themeToggle.querySelector(".theme-text").textContent = label;
  themeToggle.setAttribute("aria-label", label);
  themeToggle.title = label;
}

function applyTheme(preference) {
  demoTheme.querySelector(`[value="${preference}"]`).checked = true;
  const theme = preference === "system" ? (systemTheme.matches ? "dark" : "light") : preference;
  root.dataset.theme = theme;
  const light = theme === "light";
  nightScene.media = light ? "not all" : "all";
  controller?.set_site_theme(light);
  document.querySelector('meta[name="theme-color"]').content = light ? "#f1f4f5" : "#141b1e";
  updateThemeButton();
}

demoTheme.addEventListener("change", event => applyTheme(event.target.value));
systemTheme.addEventListener("change", () => {
  if (demoTheme.querySelector('[value="system"]').checked) applyTheme("system");
});

themeToggle.addEventListener("click", event => {
  if (themeTransition) return;
  const next = root.dataset.theme === "light" ? "dark" : "light";
  if (controller || !document.startViewTransition || reducedMotion.matches || document.hidden) {
    applyTheme(next);
    return;
  }

  const button = themeToggle.getBoundingClientRect();
  const x = event.detail ? event.clientX : button.left + button.width / 2;
  const y = event.detail ? event.clientY : button.top + button.height / 2;
  const radius = Math.ceil(Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y)));
  const diagonal = Math.hypot(innerWidth, innerHeight);
  // Percentages are relative to the snapshot size, including on high-DPI displays.
  root.style.setProperty("--wave-origin", `${100 * x / innerWidth}% ${100 * y / innerHeight}%`);
  root.style.setProperty("--wave-radius", `${100 * Math.SQRT2 * radius / diagonal}%`);

  const transition = document.startViewTransition(() => applyTheme(next));
  themeTransition = transition;
  transition.ready.catch(() => transition.skipTransition());
  const finished = () => { themeTransition = undefined; };
  transition.finished.then(finished, finished);
});

for (const link of languageLinks) {
  link.addEventListener("click", event => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    const url = new URL(location.href);
    url.searchParams.set("lang", link.lang);
    history.replaceState(null, "", url);
    applyLanguage(link.lang);
  });
}

applyLanguage(chooseLanguage());
applyTheme("system");
themeToggle.hidden = false;
controllerLaunch.hidden = false;
loadRepoStars();
