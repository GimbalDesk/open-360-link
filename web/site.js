const russian = {
  title: "Open 360 Link — управление камерой",
  description: "Open 360 Link — лёгкая замена Insta360 Link Controller с открытым исходным кодом. Попробуйте управление камерой в браузере.",
  navigation: "Навигация по сайту",
  language: "Язык",
  intro: "Лёгкая замена официального приложения с открытым кодом. Управляйте веб-камерой, сохраняйте ракурсы и настраивайте фокус и экспозицию.",
  download: "Скачать последнюю версию",
  demo: "Интерактивное демо",
  simulation: "Камера в режиме симуляции",
  demoViews: "Области демо",
  demoPosition: "Прокрутить демо по горизонтали",
  preview: "Изображение",
  controls: "Настройки",
  canvas: "Управление камерой в Open 360 Link",
  loading: "Загружаем управление камерой…",
  failed: "Не удалось запустить демо. Обновите страницу в браузере с поддержкой WebGL.",
  demoHelp: "Перетаскивайте изображение для поворота камеры, прокручивайте для зума или сохраните ракурс.",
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
  failed: "The demo could not start. Reload the page in a browser with WebGL enabled.",
  githubStars: "Stars",
  light: "Light",
  dark: "Dark",
};
const labels = document.querySelectorAll("[data-label]");
const copy = document.querySelectorAll("[data-text]");
for (const element of labels) english[element.dataset.label] = element.getAttribute("aria-label");
for (const element of copy) english[element.dataset.text] = element.textContent;

const demoStatus = document.getElementById("demo-status");
const root = document.documentElement;
const themeToggle = document.getElementById("theme-toggle");
const languageLinks = document.querySelectorAll(".languages a");
const repoLink = document.querySelector(".source");
const repoStars = repoLink.querySelector(".repo-stars");
const languages = { en: english, ru: russian };
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
const sceneWidth = 1280;
const sceneHeight = 720;
let demo;
let demoFailed = false;
let themeTransition;
let starCount;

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
  if (demoFailed) demoStatus.textContent = translation.failed;
  demo?.set_language(language);
  updateThemeButton();
  updateRepoStars();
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

function applyTheme(theme) {
  root.dataset.theme = theme;
  const light = theme === "light";
  document.querySelector('meta[name="theme-color"]').content = light ? "#f1f4f5" : "#141b1e";
  updateThemeButton();
  demo?.set_site_theme(light);
}

function waitForDemoPaint(previousFrame) {
  return new Promise(resolve => {
    let frame;
    const timeout = setTimeout(() => finish(false), 120);
    function finish(painted) {
      clearTimeout(timeout);
      cancelAnimationFrame(frame);
      resolve(painted);
    }
    function check() {
      frame = demo.frame_number() === previousFrame
        ? requestAnimationFrame(check)
        : requestAnimationFrame(() => finish(true));
    }
    frame = requestAnimationFrame(check);
  });
}

themeToggle.addEventListener("click", event => {
  if (themeTransition) return;
  const next = root.dataset.theme === "light" ? "dark" : "light";
  if (!document.startViewTransition || reducedMotion.matches || document.hidden) {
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

  // Hold the old view until the new canvas is painted alongside the new page.
  const withDemo = Boolean(demo);
  if (withDemo) root.style.setProperty("--wave-play", "paused");
  let previousFrame;
  const transition = document.startViewTransition(() => {
    if (withDemo) previousFrame = demo.frame_number();
    applyTheme(next);
  });
  themeTransition = transition;
  transition.ready.then(async () => {
    if (!withDemo) return;
    const painted = await waitForDemoPaint(previousFrame);
    if (themeTransition !== transition) return;
    if (painted) root.style.removeProperty("--wave-play");
    else transition.skipTransition();
  }).catch(() => transition.skipTransition());
  const finished = () => {
    root.style.removeProperty("--wave-play");
    themeTransition = undefined;
  };
  transition.finished.then(finished, finished);
});

async function loadScene(src) {
  try {
    const image = new Image();
    image.src = src;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = sceneWidth;
    canvas.height = sceneHeight;
    const context = canvas.getContext("2d");
    context.drawImage(image, 0, 0, sceneWidth, sceneHeight);
    return new Uint8Array(context.getImageData(0, 0, sceneWidth, sceneHeight).data.buffer);
  } catch {
    return null;
  }
}

async function startDemo() {
  demoStatus.hidden = false;
  try {
    const loading = import("./demo/demo.js").then(async module => {
      await module.default();
      return module;
    });
    const [module, day, night] = await Promise.all([
      loading, loadScene("./demo-scene.jpg"), loadScene("./demo-scene-night.jpg"),
    ]);
    const fallback = day ?? night ?? new Uint8Array();
    await module.start(
      document.getElementById("demo-canvas"), root.lang, root.dataset.theme === "light",
      sceneWidth, sceneHeight, day ?? fallback, night ?? fallback,
    );
    demo = module;
    demo.set_language(root.lang);
    demo.set_site_theme(root.dataset.theme === "light");
    demoStatus.hidden = true;
  } catch (error) {
    console.error("Open 360 Link demo", error);
    demoFailed = true;
    demoStatus.textContent = languages[root.lang].failed;
  }
}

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

const demoScroll = document.getElementById("demo-scroll");
const demoPosition = document.getElementById("demo-position");
const scrollDistance = () => demoScroll.scrollWidth - demoScroll.clientWidth;
demoPosition.addEventListener("input", () => {
  demoScroll.scrollLeft = scrollDistance() * demoPosition.valueAsNumber / 100;
});
demoScroll.addEventListener("scroll", () => {
  demoPosition.value = 100 * demoScroll.scrollLeft / Math.max(scrollDistance(), 1);
});
for (const button of document.querySelectorAll("[data-demo-side]")) {
  button.addEventListener("click", () => {
    demoScroll.scrollLeft = button.dataset.demoSide === "controls" ? scrollDistance() : 0;
  });
}

applyLanguage(chooseLanguage());
applyTheme(root.dataset.theme);
themeToggle.hidden = false;
startDemo();
loadRepoStars();
