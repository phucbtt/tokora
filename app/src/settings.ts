import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface Settings {
  shortcuts: Record<string, string>;
  pipWheel: boolean;
  pipHotkeys: boolean;
  onMinimize: "pause" | "play";
  language: "system" | "vi" | "en";
  autoNext: boolean;
  closeToTray: boolean;
}

const texts = {
  en: {
    title: "Settings",
    watching: "Watching",
    autoNext: "Move to the next video when one has played through",
    sleep: "Pause after",
    sleepOff: "Never",
    sleep15: "15 minutes",
    sleep30: "30 minutes",
    sleep60: "60 minutes",
    sleepLeft: "Time left: ",
    tray: "Tray",
    closeToTray: "Closing the window hides it in the tray",
    trayHint: "Click the tray icon to open the app again. To quit, use its menu.",
    language: "Language",
    system: "Same as Windows",
    shortcuts: "Shortcuts",
    shortcutsHint:
      "Click a box, then press the keys. Use Ctrl or Alt, or a function key. Esc cancels, Backspace removes the shortcut.",
    fullscreen: "Fullscreen",
    standard: "Standard mode",
    compact: "Compact mode",
    floating: "Floating mode",
    pip: "Picture-in-Picture",
    settings: "Open settings",
    next: "Next video (while Picture-in-Picture is open)",
    previous: "Previous video (while Picture-in-Picture is open)",
    pipWheel: "Change video with the mouse wheel over the small window",
    pipHotkeys: "Next and previous shortcuts work from other applications",
    resetPip: "Forget the small window's size and position",
    minimize: "When the app is minimized",
    pause: "Pause the video",
    play: "Keep playing",
    minimizeHint: "While Picture-in-Picture is open the video always keeps playing.",
    defaults: "Restore defaults",
    none: "None",
    press: "Press keys…",
    saved: "Saved.",
    forgotten: "Done. The next small window uses the default place.",
    duplicate: "Those keys already belong to: ",
    reserved: "Those keys are needed for editing or closing windows.",
    invalid: "That key cannot be used. Add Ctrl or Alt, or use a function key.",
    failed: "Not saved: ",
  },
  vi: {
    title: "Cài đặt",
    watching: "Khi xem",
    autoNext: "Tự chuyển sang video tiếp khi xem hết",
    sleep: "Hẹn giờ dừng",
    sleepOff: "Không hẹn",
    sleep15: "15 phút",
    sleep30: "30 phút",
    sleep60: "60 phút",
    sleepLeft: "Còn lại: ",
    tray: "Khay hệ thống",
    closeToTray: "Đóng cửa sổ thì ẩn xuống khay",
    trayHint: "Bấm biểu tượng ở khay để mở lại. Muốn thoát hẳn thì dùng menu của biểu tượng.",
    language: "Ngôn ngữ",
    system: "Theo Windows",
    shortcuts: "Phím tắt",
    shortcutsHint:
      "Bấm vào ô rồi nhấn tổ hợp phím. Cần có Ctrl hoặc Alt, hoặc là phím F. Esc để hủy, Backspace để bỏ phím tắt.",
    fullscreen: "Toàn màn hình",
    standard: "Chế độ chuẩn",
    compact: "Chế độ thu gọn",
    floating: "Chế độ nổi",
    pip: "Bật/tắt Picture-in-Picture",
    settings: "Mở cài đặt",
    next: "Video tiếp (khi đang mở Picture-in-Picture)",
    previous: "Video trước (khi đang mở Picture-in-Picture)",
    pipWheel: "Lăn chuột trên ô nhỏ để chuyển video",
    pipHotkeys: "Phím video tiếp/trước dùng được khi đang ở phần mềm khác",
    resetPip: "Quên cỡ và vị trí ô nhỏ",
    minimize: "Khi thu nhỏ app",
    pause: "Dừng video",
    play: "Vẫn phát tiếp",
    minimizeHint: "Đang mở Picture-in-Picture thì video luôn phát tiếp.",
    defaults: "Khôi phục mặc định",
    none: "Không có",
    press: "Nhấn phím…",
    saved: "Đã lưu.",
    forgotten: "Xong. Ô nhỏ mở lần sau sẽ ở vị trí mặc định.",
    duplicate: "Tổ hợp này đang dùng cho: ",
    reserved: "Tổ hợp này cần cho việc soạn thảo hoặc đóng cửa sổ.",
    invalid: "Không dùng được phím này. Hãy thêm Ctrl hoặc Alt, hoặc dùng phím F.",
    failed: "Chưa lưu được: ",
  },
};

const systemLanguage = navigator.language.startsWith("vi") ? "vi" : "en";
let text = texts[systemLanguage];
type TextKey = keyof typeof text;

let shown = "";

/** Puts every label on the page into the chosen language. */
function translate() {
  const lang = settings.language === "system" ? systemLanguage : settings.language;
  if (lang === shown) return;
  shown = lang;
  text = texts[lang];
  document.documentElement.lang = lang;
  document.title = `TOKORA M0 — ${text.title}`;
  void getCurrentWindow().setTitle(document.title);
  for (const element of document.querySelectorAll<HTMLElement>("[data-i18n]")) {
    element.textContent = text[element.dataset.i18n as TextKey];
  }
}

const ACTIONS = ["fullscreen", "standard", "compact", "floating", "pip", "settings", "next", "previous"];
const byId = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const wheel = byId<HTMLInputElement>("pipWheel");
const hotkeys = byId<HTMLInputElement>("pipHotkeys");
const autoNext = byId<HTMLInputElement>("autoNext");
const closeToTray = byId<HTMLInputElement>("closeToTray");
const sleep = byId<HTMLSelectElement>("sleep");
const language = byId<HTMLSelectElement>("language");
const minimize = [...document.querySelectorAll<HTMLInputElement>("input[name=onMinimize]")];

let settings: Settings;
let recording: string | null = null;

function status(message: string, error = false) {
  const element = byId("status");
  element.textContent = message;
  element.classList.toggle("error", error);
  if (error) element.scrollIntoView({ block: "nearest" });
}

function render() {
  translate();
  language.value = settings.language;
  autoNext.checked = settings.autoNext;
  closeToTray.checked = settings.closeToTray;
  for (const button of document.querySelectorAll<HTMLButtonElement>(".keys")) {
    const action = button.dataset.action!;
    button.classList.toggle("recording", action === recording);
    button.textContent = action === recording ? text.press : settings.shortcuts[action] || text.none;
  }
  wheel.checked = settings.pipWheel;
  hotkeys.checked = settings.pipHotkeys;
  for (const radio of minimize) radio.checked = radio.value === settings.onMinimize;
}

async function save(next: Settings) {
  try {
    await invoke("save_settings", { settings: next, systemLanguage });
    settings = next;
    render(); // first, so that the message is in the new language
    status(text.saved);
  } catch (error) {
    const [code, , other] = String(error).split(":");
    const message =
      code === "duplicate"
        ? text.duplicate + text[other as TextKey]
        : code === "reserved" || code === "invalid"
          ? text[code]
          : text.failed + String(error);
    status(message, true);
  }
  render();
}

/** The name the app stores for a physical key, or null for a key it cannot use. */
function keyName(code: string): string | null {
  const match = /^(?:Key([A-Z])|Digit([0-9])|Arrow(Up|Down|Left|Right)|(F\d{1,2}|PageUp|PageDown|Home|End|Insert|Comma|Period))$/.exec(code);
  return match ? (match[1] ?? match[2] ?? match[3] ?? match[4]) : null;
}

for (const action of ACTIONS) {
  const row = document.createElement("div");
  row.className = "row";
  const label = document.createElement("span");
  label.id = `label-${action}`;
  label.dataset.i18n = action;
  const button = document.createElement("button");
  button.className = "keys";
  button.dataset.action = action;
  button.setAttribute("aria-describedby", label.id);
  button.addEventListener("click", () => {
    recording = action;
    status("");
    render();
  });
  button.addEventListener("blur", () => {
    if (recording !== action) return;
    recording = null;
    render();
  });
  row.append(label, button);
  byId("shortcuts").append(row);
}

addEventListener("keydown", (event) => {
  if (!recording) return;
  if (event.key === "Tab") return; // moving on cancels, through blur
  event.preventDefault();
  if (["Control", "Alt", "Shift", "Meta"].includes(event.key)) return;
  const action = recording;
  const plain = !event.ctrlKey && !event.altKey && !event.shiftKey;
  let keys: string;
  if (event.key === "Escape") {
    recording = null;
    return render();
  } else if (event.key === "Backspace" && plain) {
    keys = "";
  } else {
    const name = keyName(event.code);
    if (!name) return status(text.invalid, true);
    keys = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift", name]
      .filter(Boolean)
      .join("+");
  }
  recording = null;
  void save({ ...settings, shortcuts: { ...settings.shortcuts, [action]: keys } });
});

language.addEventListener("change", () =>
  void save({ ...settings, language: language.value as Settings["language"] }),
);
autoNext.addEventListener("change", () => void save({ ...settings, autoNext: autoNext.checked }));
closeToTray.addEventListener("change", () =>
  void save({ ...settings, closeToTray: closeToTray.checked }),
);

// The timer is not a saved setting, and the tray menu can change it too.
async function showTimeLeft() {
  const seconds = await invoke<number>("get_sleep_timer");
  const left = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  byId("sleepLeft").textContent = seconds ? text.sleepLeft + left : "";
  if (!seconds && document.activeElement !== sleep) sleep.value = "0";
}
sleep.addEventListener("change", async () => {
  await invoke("set_sleep_timer", { minutes: Number(sleep.value) });
  sleep.blur();
  await showTimeLeft();
});
setInterval(() => void showTimeLeft(), 1000);

wheel.addEventListener("change", () => void save({ ...settings, pipWheel: wheel.checked }));
hotkeys.addEventListener("change", () => void save({ ...settings, pipHotkeys: hotkeys.checked }));
for (const radio of minimize) {
  radio.addEventListener("change", () =>
    void save({ ...settings, onMinimize: radio.value as Settings["onMinimize"] }),
  );
}
byId("resetPip").addEventListener("click", async () => {
  await invoke("reset_pip_placement");
  status(text.forgotten);
});
byId("defaults").addEventListener("click", () => {
  // The app fills every missing value with its default.
  void save({
    shortcuts: {},
    pipWheel: true,
    pipHotkeys: true,
    onMinimize: "pause",
    language: "system",
    autoNext: false,
    closeToTray: false,
  }).then(load);
});

async function load() {
  settings = await invoke<Settings>("get_settings");
  render();
}
void load();
