import { invoke } from "@tauri-apps/api/core";

const labels = {
  en: {
    back: "Back",
    forward: "Forward",
    reload: "Reload",
    home: "TikTok home",
    standard: "Standard mode",
    compact: "Compact mode",
    floating: "Floating mode",
    pip: "Picture-in-Picture",
    settings: "Settings",
    fullscreen: "Fullscreen",
  },
  vi: {
    back: "Quay lại",
    forward: "Tiến",
    reload: "Tải lại",
    home: "Trang chủ TikTok",
    standard: "Chế độ chuẩn",
    compact: "Chế độ thu gọn",
    floating: "Chế độ nổi",
    pip: "Video thu nhỏ (Picture-in-Picture)",
    settings: "Cài đặt",
    fullscreen: "Toàn màn hình",
  },
};

const systemLanguage = navigator.language.startsWith("vi") ? "vi" : "en";

// Tooltips follow the language and carry the current shortcut; the app calls
// this after a change of settings.
async function refreshShortcuts() {
  const { shortcuts, language } = await invoke<{
    shortcuts: Record<string, string>;
    language: "system" | "vi" | "en";
  }>("get_settings");
  const lang = language === "system" ? systemLanguage : language;
  document.documentElement.lang = lang;
  for (const button of document.querySelectorAll<HTMLButtonElement>("button")) {
    const key = button.dataset.i18n!;
    const text = labels[lang][key as keyof typeof labels.en];
    const keys = shortcuts[key] ?? button.dataset.keys;
    button.setAttribute("aria-label", text);
    button.title = keys ? `${text} (${keys})` : text;
  }
}
Object.assign(window, { refreshShortcuts });
void refreshShortcuts();

document.querySelector("nav")!.addEventListener("click", (event) => {
  const button = (event.target as HTMLElement).closest("button");
  if (!button) return;
  if (button.dataset.nav) void invoke("navigate", { action: button.dataset.nav });
  else if (button.dataset.mode) void invoke("set_mode", { mode: button.dataset.mode });
  else if (button.id === "pip") void invoke("toggle_pip");
  else if (button.id === "settings") void invoke("open_settings");
  else void invoke("toggle_fullscreen");
});

// Positive control for M0-T08: the trusted shell must be allowed to call ping.
void invoke("ping", { from: "shell" });
