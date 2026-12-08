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
  preview: "Изображение с камеры",
  cameraSettings: "Настройки камеры",
  framing: "Кадрирование",
  image: "Изображение",
  ptz: "Поворот, наклон и зум",
  tiltUp: "Наклонить вверх",
  tiltDown: "Наклонить вниз",
  panLeft: "Повернуть влево",
  panRight: "Повернуть вправо",
  resetView: "Сбросить кадрирование",
  zoom: "Зум",
  savedPosition: "Сохранённый ракурс",
  save: "Сохранить ракурс",
  recall: "Вернуть ракурс",
  positionSaved: "Ракурс сохранён.",
  imageAdjustments: "Настройки изображения",
  exposure: "Экспозиция",
  focus: "Фокус",
  resetImage: "Сбросить настройки",
  demoHelp: "Перетаскивайте изображение или используйте клавиши со стрелками. Для зума прокручивайте колесо, когда изображение в фокусе.",
  demoHelpTouch: "Смахивайте влево или вправо для поворота камеры. Для кадрирования и зума используйте настройки.",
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
const nightScene = document.getElementById("demo-night-scene");
const languages = { en: english, ru: russian };
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
const updateDemo = initializeDemo();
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
  updateDemo();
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
  nightScene.media = light ? "not all" : "all";
  document.querySelector('meta[name="theme-color"]').content = light ? "#f1f4f5" : "#141b1e";
  updateThemeButton();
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
applyTheme(root.dataset.theme);
themeToggle.hidden = false;
loadRepoStars();
