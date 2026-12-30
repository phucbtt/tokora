// Settings: changed through the real page, saved to disk and applied to the
// shortcuts, Picture-in-Picture and minimize. Loopback page, temporary profile.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const exe = fileURLToPath(new URL("../src-tauri/target/release/tokora-m0.exe", import.meta.url));
const DEBUG_PORT = 9334;
const screenshot = process.argv[2]; // optional path for a picture of the settings page

const page = `<!doctype html><title>settings</title><video id="a"></video><script>
const canvas = document.createElement("canvas");
const g = canvas.getContext("2d");
setInterval(() => g.fillRect(0, 0, Math.random() * 100, 50), 100);
a.srcObject = canvas.captureStream(10);
a.play();
</script>`;
const server = createServer((_, res) => {
  res.setHeader("content-type", "text/html");
  res.end(page);
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
const origin = `http://127.0.0.1:${server.address().port}/`;

const profile = mkdtempSync(join(tmpdir(), "tokora-test-"));
const app = spawn(exe, [], {
  env: {
    ...process.env,
    LOCALAPPDATA: profile,
    TOKORA_M0_TEST_URL: origin,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${DEBUG_PORT}`,
  },
});
let log = "";
app.stdout.on("data", (chunk) => (log += chunk));
app.stderr.on("data", (chunk) => (log += chunk));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function send(filter, method, params) {
  const targets = await (await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`)).json();
  const target = targets.find((t) => t.type === "page" && filter(t.url));
  if (!target) throw new Error("page not found: " + targets.map((t) => t.url).join(", "));
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((ok, no) => ((socket.onopen = ok), (socket.onerror = no)));
  const reply = new Promise((ok) => (socket.onmessage = (m) => ok(JSON.parse(m.data))));
  socket.send(JSON.stringify({ id: 1, method, params }));
  const { result } = await reply;
  socket.close();
  return result;
}
const isSettings = (url) => url.endsWith("settings.html");
const isShell = (url) => url.includes("tauri.localhost") && !isSettings(url);
const evaluate = async (filter, expression) => {
  const result = await send(filter, "Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception.description);
  return result.result.value;
};
const remote = (expression) => evaluate((url) => url.startsWith(origin), expression);
const shell = (expression) => evaluate(isShell, expression);
const settingsPage = (expression) => evaluate(isSettings, expression);

// Clicks an action's box and presses keys in the settings page.
const bind = async (action, code, modifiers) => {
  await settingsPage(`document.querySelector('[data-action=${action}]').click();
    dispatchEvent(new KeyboardEvent("keydown", ${JSON.stringify({ code, key: code, ...modifiers })}))`);
  await sleep(500);
  return settingsPage(`document.querySelector('[data-action=${action}]').textContent + " | " + document.getElementById("status").className`);
};
const saved = () => JSON.parse(readFileSync(join(profile, "TOKORA-M0", "config", "settings.json"), "utf8"));

const win32 = (body) =>
  execFileSync("powershell", ["-NoProfile", "-Command", `
    Add-Type -Name W -Namespace N -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c); [DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint p); [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, System.UIntPtr e);'
    ${body}`]).toString().trim();
const press = (keys) => `
    foreach ($k in ${keys.join(",")}) { [N.W]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }
    foreach ($k in ${[...keys].reverse().join(",")}) { [N.W]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }`;
let handle;
// WM_CLOSE to this app's window whose title ends in "Settings".
const closeSettings = () =>
  win32(`Add-Type -Name F -Namespace N -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr FindWindowEx(System.IntPtr p, System.IntPtr a, string c, string t); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(System.IntPtr h, System.Text.StringBuilder s, int n); [DllImport("user32.dll")] public static extern bool PostMessage(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l);'
    $h = [IntPtr]::Zero
    while (($h = [N.F]::FindWindowEx([IntPtr]::Zero, $h, [NullString]::Value, [NullString]::Value)) -ne [IntPtr]::Zero) {
      $owner = 0; [N.W]::GetWindowThreadProcessId($h, [ref]$owner) | Out-Null
      if ($owner -ne ${app.pid}) { continue }
      $title = New-Object System.Text.StringBuilder 200; [N.F]::GetWindowText($h, $title, 200) | Out-Null
      if ($title.ToString().EndsWith("Settings")) { [N.F]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; "closed" }
    }`);
const show = (command) => {
  win32(`[N.W]::ShowWindow([IntPtr]${handle}, ${command}) | Out-Null`);
};
// Sends keys to the app's own window only: nothing is typed if it lacks focus.
const typeInApp = (keys) =>
  // Minimizing and restoring the window is what reliably brings it forward.
  win32(`[N.W]::ShowWindow([IntPtr]${handle}, 6) | Out-Null; Start-Sleep -Milliseconds 800
    [N.W]::ShowWindow([IntPtr]${handle}, 9) | Out-Null; Start-Sleep -Milliseconds 800
    # An Alt tap lets this process hand the foreground to another window.
    Add-Type -Name A -Namespace N -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h);'
    [N.W]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [N.W]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    [N.A]::SetForegroundWindow([IntPtr]${handle}) | Out-Null
    Start-Sleep -Milliseconds 500
    $owner = 0; [N.W]::GetWindowThreadProcessId([N.W]::GetForegroundWindow(), [ref]$owner) | Out-Null
    if ($owner -ne ${app.pid}) { "no focus"; exit }
    Add-Type -Name C -Namespace N -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, System.UIntPtr e); [DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, int[] r);'
    # A click in the page, as a user would, gives it the keyboard.
    $r = New-Object int[] 4; [N.C]::GetWindowRect([IntPtr]${handle}, $r) | Out-Null
    [N.C]::SetCursorPos(($r[0] + $r[2]) / 2, ($r[1] + $r[3]) / 2) | Out-Null
    [N.C]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [N.C]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    ${press(keys)}
    "sent"`);

const seen = {};
try {
  await sleep(8000);
  seen.tooltip = await shell(`document.getElementById("pip").title.includes("Ctrl+Shift+P")`);
  handle = win32(`(Get-Process -Id ${app.pid}).MainWindowHandle`);
  await shell('window.__TAURI_INTERNALS__.invoke("open_settings")');
  await sleep(3000);
  seen.rows = await settingsPage('document.querySelectorAll(".keys").length');
  seen.duplicate = await bind("pip", "F11", {});
  seen.plainKey = await bind("pip", "KeyQ", {});
  seen.rebound = await bind("pip", "KeyK", { ctrlKey: true, altKey: true });
  await bind("next", "KeyL", { ctrlKey: true, altKey: true });
  seen.newTooltip = await shell(`document.getElementById("pip").title.includes("Ctrl+Alt+K")`);
  const choose = (language) =>
    settingsPage(`{ const s = document.getElementById("language"); s.value = "${language}"; s.dispatchEvent(new Event("change")); }`);
  await choose("vi");
  await sleep(800);
  seen.vietnamese = await settingsPage(`[document.querySelector("h1"), document.getElementById("label-pip"), document.getElementById("status")].map((e) => e.textContent).join(" / ")`);
  seen.pageVietnamese = await remote("location.search");
  seen.toolbarVietnamese = await shell(`document.getElementById("settings").title`);
  if (screenshot) {
    const { data } = await send(isSettings, "Page.captureScreenshot", { captureBeyondViewport: true });
    writeFileSync(screenshot.replace(/\.png$/, "-vi.png"), Buffer.from(data, "base64"));
  }
  await choose("en");
  await sleep(800);
  seen.english = await settingsPage(`document.querySelector("h1").textContent`);
  seen.pageEnglish = await remote("location.search");
  await settingsPage(`document.querySelector("input[value=play]").click()`);
  await sleep(500);
  seen.file = [saved().shortcuts.pip, saved().shortcuts.next, saved().onMinimize].join(" ");
  if (screenshot) {
    const { data } = await send(isSettings, "Page.captureScreenshot", { captureBeyondViewport: true });
    writeFileSync(screenshot, Buffer.from(data, "base64"));
  }
  // Close it as the X button does, then open it again.
  seen.closed = closeSettings();
  await sleep(1500);
  await shell('window.__TAURI_INTERNALS__.invoke("open_settings")');
  await sleep(2000);
  seen.reopened = await settingsPage(`document.querySelector("[data-action=pip]").textContent`);

  closeSettings();
  await sleep(1500);

  // The new combination, typed for real into the app: Ctrl+Alt+K.
  await remote("window.focus()");
  seen.typed = typeInApp([0x11, 0x12, 0x4b]);
  await sleep(2000);
  seen.pip = await remote(`document.pictureInPictureElement?.id ?? "none"`);
  show(6);
  await sleep(3000);
  await remote("document.pictureInPictureElement && document.exitPictureInPicture().then(() => 1)");
  await sleep(1000);
  // Minimized without Picture-in-Picture: "keep playing" must keep it playing.
  show(9);
  await sleep(1500);
  show(6);
  await sleep(2000);
  seen.playsMinimized = await remote("!a.paused");
  show(9);
  await sleep(1500);

  await shell('window.__TAURI_INTERNALS__.invoke("open_settings")');
  await sleep(2500);
  await settingsPage(`document.getElementById("defaults").click()`);
  await sleep(1000);
  seen.defaults = [saved().shortcuts.pip, saved().shortcuts.next, saved().onMinimize].join(" ");
  show(6);
  await sleep(2000);
  seen.pausesAgain = await remote("a.paused");
} catch (error) {
  console.table(seen);
  throw error;
} finally {
  app.kill();
  server.close();
  await sleep(2000);
  rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}

console.log(log.trim());
console.table(seen);
const expected = {
  tooltip: true,
  closed: "closed",
  reopened: "Ctrl+Alt+K",
  rows: 8,
  duplicate: "Ctrl+Shift+P | error",
  vietnamese: "Cài đặt / Bật/tắt Picture-in-Picture / Đã lưu.",
  toolbarVietnamese: "Cài đặt (Ctrl+Comma)",
  english: "Settings",
  pageVietnamese: "?lang=vi-VN",
  pageEnglish: "?lang=en",
  plainKey: "Ctrl+Shift+P | error",
  rebound: "Ctrl+Alt+K | ",
  newTooltip: true,
  file: "Ctrl+Alt+K Ctrl+Alt+L play",
  typed: "sent",
  pip: "a",
  playsMinimized: true,
  defaults: "Ctrl+Shift+P Ctrl+Alt+PageDown pause",
  pausesAgain: true,
};
const wrong = Object.keys(expected).filter((key) => seen[key] !== expected[key]);
console.log(wrong.length ? `FAIL: ${wrong.join(", ")}` : "PASS");
process.exit(wrong.length ? 1 : 0);
