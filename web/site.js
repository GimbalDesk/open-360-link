import { initializeDemo } from "./demo.js";

const russian = {
  title: "Open 360 Link — управление камерой",
  description: "Open 360 Link — лёгкая замена Insta360 Link Controller с открытым исходным кодом. Попробуйте управление камерой в браузере.",
  navigation: "Навигация по сайту",
  language: "Язык",
  headline: "Управление Insta360 Link",
  intro: "Выберите ракурс, настройте фокус и экспозицию и сохраните настройки к следующему звонку. Open 360 Link — бесплатное приложение с открытым кодом. Оно работает по USB без интернета.",
  installFor: "Установка на macOS, Windows и Linux",
  brewInstall: "Установка через Homebrew на macOS",
  brewHint: "Выполните команду в Терминале, чтобы установить приложение в папку «Программы».",
  brewRecording: "Для записи видео в MP4 отдельно установите FFmpeg.",
  brewSwitch: "Переход с прежней формулы ↗",
  macBlocked: "Если macOS блокирует запуск",
  macWarning: "Приложение пока не прошло проверку Apple. Если при первом запуске macOS не удаётся проверить Open 360 Link, продолжайте только в том случае, если доверяете источнику загрузки.",
  macDismiss: "Нажмите «Готово», чтобы сохранить приложение.",
  macSettings: "Откройте «Системные настройки» → «Конфиденциальность и безопасность». В разделе «Безопасность» нажмите «Подтвердить вход» рядом с Open 360 Link.",
  macConfirm: "Подтвердите открытие приложения. При необходимости введите пароль или используйте Touch ID.",
  macScreenshots: "Все три шага на снимках экрана ↗",
  appleGuide: "Инструкция Apple по безопасности ↗",
  download: "Скачать последнюю версию",
  demo: "Интерактивное демо",
  simulation: "Симулятор без доступа к камере",
  captureHint: "Снимки и запись видео доступны в приложении для компьютера.",
  preview: "Демонстрация",
  paused: "Предпросмотр приостановлен",
  demoHelp: "Перетащите для поворота · Прокрутите для зума",
  demoHelpTouch: "Смахните в сторону для поворота",
  compact: "Компактный режим",
  microphone: "Микрофон для записи",
  recording: "Запись",
  useMic: "Использовать микрофон для новых записей",
  micOn: "Микрофон включён для записи.",
  micOff: "Микрофон выключен.",
  rescan: "Найти заново",
  adjustBoard: "Настроить вручную",
  corner: "Угол доски {n}. Передвигайте мышью или стрелками.",
  exit: "Выйти",
  trackAreas: "Зоны без слежения",
  zone: "Зона {n}",
  clearAll: "Очистить всё",
  fullWindow: "Полное окно",
  modePrefix: "Режим",
  gimbal: "Подвес",
  centerGimbal: "Вернуть подвес в центр",
  adjustZoom: "Настроить зум",
  gesturesShort: "Жесты",
  compactGestures: "Управление жестами",
  compactPalm: "Ладонь · Слежение",
  compactV: "Жест V · Доска",
  compactL: "Жест L · Зум",
  flipH: "Отразить по горизонтали",
  flipV: "Отразить по вертикали",
  fast: "Высокая",
  resume: "Возобновить предпросмотр",
  pause: "Приостановить предпросмотр",
  format: "Формат предпросмотра",
  ratio: "Пропорции",
  resolution: "Разрешение",
  frameRate: "Частота кадров",
  fps: "кадр/с",
  hdrLimits: "HDR ограничивает разрешение и частоту кадров.",
  hdrFormat: "Для HDR выберите разрешение ниже 4K и частоту до 30 кадров/с.",
  previewToolbar: "Панель предпросмотра",
  showFormatLock: "Показывать кнопку блокировки формата",
  moveLock: "Если скрыть кнопку, блокировка останется в меню формата. Её состояние не изменится.",
  lockFormat: "Закрепить формат видео",
  formatUnlocked: "Формат не закреплён",
  formatLocked: "Формат закреплён",
  lockInactive: "Блокировка неактивна",
  formatDescription: "{width} × {height}, {fps} кадр/с",
  pickFormat: "Нажмите, чтобы выбрать формат.",
  pickFormatLock: "Нажмите, чтобы изменить формат или блокировку.",
  disableLock: "Нажмите, чтобы отключить блокировку.",
  unlockAction: "Нажмите, чтобы снять блокировку и разрешить другим приложениям менять формат.",
  lockOnResume: "Нажмите, чтобы закрепить {format} при запуске предпросмотра.",
  lockAction: "Нажмите, чтобы закрепить {format} на время предпросмотра.",
  lockRelease: "При паузе предпросмотра или выходе из приложения блокировка снимается.",
  lockHint: "В macOS блокировка не даёт другим приложениям менять разрешение и частоту кадров.",
  lockResume: "Блокировка возобновится вместе с предпросмотром.",
  framingMode: "Режим кадрирования",
  manual: "Вручную",
  tracking: "Слежение",
  aiTracking: "Слежение",
  deskView: "Стол",
  whiteboard: "Доска",
  desk: "Стол",
  autoFrame: "Автокадрирование",
  autoFrameShort: "Автокадр",
  smartWhiteboard: "Умная доска",
  overhead: "Сверху",
  more: "Ещё",
  trackGroup: "Следить за группой",
  deskAngle: "Настроить наклон к столу",
  deskTilt: "Наклон в режиме «Стол»",
  pitch: "Наклон",
  colorFilter: "Цветовой фильтр",
  rememberStartup: "Запоминать настройки запуска",
  lockVertical: "Фиксировать вертикальный кадр",
  palmFrame: "Кадрирование по жесту ладонью",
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
  storageWarning: "Браузер не смог сохранить изменения. При перезагрузке страницы они исчезнут.",
  presetName: "Позиция {n}",
  presetNameHint: "Название позиции",
  renamePresetHeading: "Переименовать позицию {n}",
  deletePresetConfirm: "Удалить «{name}»?",
  presetsFull: "Сохранено {n} из {total}",
  saveToSlot: "Сохранить в ячейку {n}",
  optionsFor: "Действия с «{name}»",
  recallPreset: "Вернуться к позиции «{name}»",
  rename: "Переименовать",
  delete: "Удалить",
  save: "Сохранить",
  cancel: "Отмена",
  noGimbal: "У этой камеры нет моторизованного подвеса.",
  ptz: "Наведение и зум",
  crop: "Кадрирование и зум",
  cropBox: "Перемещать область кадра клавишами со стрелками",
  fullFrame: "Полный кадр",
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
  tapTrack: "Слежение по касанию камеры",
  set: "Настроить",
  done: "Готово",
  profiles: "Профили",
  saveProfile: "Сохранить профиль",
  profileName: "Профиль {n}",
  profileNameHint: "Название профиля",
  applyProfile: "Применить «{name}»",
  manageProfile: "Действия с «{name}»",
  deleteProfileConfirm: "Удалить «{name}»?",
  enterProfileName: "Введите название профиля.",
  duplicateProfileName: "Профиль с таким названием уже есть.",
  hdrExposureConflict: "Выключите HDR, чтобы применить этот профиль экспозиции.",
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
  antiFlicker: "Подавление мерцания",
  auto: "Авто",
  hz50: "50 Гц",
  hz60: "60 Гц",
  off: "Выкл",
  cameraFilter: "Фильтр камеры",
  none: "Нет",
  filterNeon: "Неон",
  filterVintage1: "Винтаж 1",
  filterVintage2: "Винтаж 2",
  filterDaylight: "Дневной свет",
  filterClear: "Чистый",
  filterPortrait: "Портрет",
  warm: "Тёплый",
  cool: "Холодный",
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
  noiseReduction: "Шумоподавление",
  orientation: "Ориентация",
  mirrorH: "Отразить по горизонтали",
  mirrorV: "Отразить по вертикали",
  smartAdjustment: "Умная подстройка",
  levelHorizon: "Выравнивание горизонта",
  horizonAngle: "Наклон горизонта",
  videoFormats: "Видеоформаты",
  portrait: "Вертикальное видео и 60 кадр/с",
  allow360: "Разрешить 360p",
  deviceInformation: "Информация об устройстве",
  firmware: "Версия прошивки",
  serial: "Серийный номер",
  factoryReset: "Сброс к заводским настройкам",
  resetHeading: "Сбросить настройки камеры в демо?",
  resetNote: "Настройки кадра, изображения и камеры вернутся к исходным. Сохранённые позиции и профили останутся.",
  resetConfirm: "Сбросить",
  appSettings: "Настройки приложения",
  settings: "Настройки",
  general: "Основные",
  controls: "Управление",
  logs: "Журналы камеры",
  about: "О приложении",
  appearance: "Оформление",
  system: "Системное",
  shortcuts: "Сочетания клавиш камеры",
  shortcutHint: "Сначала переведите фокус на нужный элемент управления.",
  navigateFormat: "Перемещение по меню формата",
  selectOption: "Выбрать вариант",
  closeMenu: "Закрыть меню",
  diagnostics: "Диагностика предпросмотра",
  nominalFormat: "Номинальный формат",
  incomingRate: "Частота входящих кадров",
  retries: "Попытки переподключения",
  skipped: "Пропуски в предпросмотре",
  formatLock: "Блокировка формата",
  usbLogs: "Перезапустить камеру в режиме USB-журналов",
  camera: "Камера",
  model: "Модель",
  connectLogs: "Откройте приложение на компьютере и подключите Link по USB, чтобы получить журналы камеры.",
  comparisonHeading: "Сравнение на Mac",
  metric: "Показатель",
  installerSize: "Размер установщика",
  openInstaller: "4,36 МиБ",
  officialInstaller: "736,73 МиБ",
  installedSize: "Размер приложения",
  openInstalled: "9,80 МиБ",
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
  benchmarkNote: "По размеру сравнили опубликованный DMG Open 360 Link 1.2.0 для Apple Silicon и универсальный PKG Insta360 Link Controller 2.2.5 (сборка 25). Время до первого кадра — медиана четырёх запусков для каждого режима. Замеры проводили на Apple Silicon с первой Insta360 Link и более ранней сборкой Open 360 Link.",
  benchmarkSource: "Методика измерений",
  measuredRelease: "Релиз Open 360 Link 1.2.0",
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
  autoFrame: "Auto Framing",
  aiTracking: "AI Tracking",
  smartWhiteboard: "Smart Whiteboard",
  deskView: "DeskView",
  title: document.title,
  description: document.querySelector('meta[name="description"]').content,
  githubStars: "Stars",
  light: "Light",
  dark: "Dark",
  deletePreset: "Delete preset",
  presetName: "Preset {n}",
  presetNameHint: "Preset name",
  renamePresetHeading: "Rename preset {n}",
  deletePresetConfirm: "Delete {name}?",
  presetsFull: "{n} of {total} saved",
  saveToSlot: "Save to slot {n}",
  optionsFor: "Options for {name}",
  recallPreset: "Recall {name}",
  rename: "Rename",
  delete: "Delete",
  save: "Save",
  cancel: "Cancel",
  profileName: "Profile {n}",
  profileNameHint: "Profile name",
  applyProfile: "Apply {name}",
  manageProfile: "Manage {name}",
  deleteProfileConfirm: "Delete “{name}”?",
  enterProfileName: "Enter a profile name.",
  duplicateProfileName: "A profile already has this name.",
  hdrExposureConflict: "Turn off HDR to recall this exposure profile.",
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
const demoWorkspace = document.getElementById("camera-demo");
const demoTheme = document.getElementById("demo-theme");
const nightAvif = document.getElementById("demo-night-avif");
const dayAvif = document.getElementById("demo-day-avif");
const nightScene = document.getElementById("demo-night-scene");
const languages = { en: english, ru: russian };
const systemTheme = matchMedia("(prefers-color-scheme: dark)");
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
const updateDemo = initializeDemo();
let pageThemePreference = "system";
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
  document.querySelector('[data-text="appleGuide"]').href =
    `https://support.apple.com/${language === "ru" ? "ru-ru" : "en-us"}/102445`;
  for (const button of demoWorkspace.querySelectorAll(".demo-icon-button:not([aria-describedby])")) {
    button.title = button.disabled ? translation.captureHint : button.getAttribute("aria-label");
  }
  for (const link of languageLinks) {
    if (link.lang === language) link.setAttribute("aria-current", "true");
    else link.removeAttribute("aria-current");
  }
  updateDemo(translation);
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

function applyPageTheme(preference) {
  pageThemePreference = preference;
  const theme = preference === "system" ? (systemTheme.matches ? "dark" : "light") : preference;
  root.dataset.theme = theme;
  const light = theme === "light";
  if (nightAvif) nightAvif.media = light ? "not all" : "all";
  if (dayAvif) dayAvif.media = light ? "all" : "not all";
  nightScene.media = light ? "not all" : "all";
  document.querySelector('meta[name="theme-color"]').content = light ? "#f1f4f5" : "#141b1e";
  updateThemeButton();
}

function applyAppTheme(preference) {
  demoTheme.querySelector(`[value="${preference}"]`).checked = true;
  if (preference === "system") delete demoWorkspace.dataset.theme;
  else demoWorkspace.dataset.theme = preference;
}

demoTheme.addEventListener("change", event => applyAppTheme(event.target.value));
systemTheme.addEventListener("change", () => {
  if (pageThemePreference === "system") applyPageTheme("system");
});

themeToggle.addEventListener("click", event => {
  if (themeTransition) return;
  const next = root.dataset.theme === "light" ? "dark" : "light";
  if (!document.startViewTransition || reducedMotion.matches || document.hidden) {
    applyPageTheme(next);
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

  const transition = document.startViewTransition(() => applyPageTheme(next));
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
applyPageTheme("system");
applyAppTheme("system");
themeToggle.hidden = false;
loadRepoStars();
