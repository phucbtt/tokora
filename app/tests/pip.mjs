// Picture-in-Picture: the toolbar command opens it, the video keeps playing
// while the app is minimized, the window follows the next video, and the command
// closes it again. Uses a loopback page and a temporary profile, not TikTok.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const exe = fileURLToPath(new URL("../src-tauri/target/release/tokora-m0.exe", import.meta.url));
const DEBUG_PORT = 9333;

// Video "a" plays; "b" starts when the test asks, like the next item in a feed.
const page = `<!doctype html><title>pip</title><style>body{margin:0}#feed{height:100vh;overflow:auto;scroll-snap-type:y mandatory}
article{height:100vh;scroll-snap-align:start}video{width:100%;height:100%}
article{position:relative}.layer{position:absolute;inset:0}</style>
<div id="feed"><article><video id="a"></video><div class="layer"></div></article><article><video id="b"></video><div class="layer"></div></article></div><script>
const start = (v) => {
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = v === a ? [360, 640] : [640, 360];
  const g = canvas.getContext("2d");
  setInterval(() => g.fillRect(0, 0, Math.random() * 100, 50), 100);
  v.srcObject = canvas.captureStream(10);
  return v.play();
};
window.next = async () => { a.pause(); await b.play(); };
start(a);
start(b).then(() => b.pause());
</script>`;

const server = createServer((_, res) => {
  res.setHeader("content-type", "text/html");
  res.end(page);
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
const origin = `http://127.0.0.1:${server.address().port}/`;

const profile = mkdtempSync(join(tmpdir(), "tokora-test-"));
const chosen = { x: 200, y: 150, width: 320, height: 480 };
mkdirSync(join(profile, "TOKORA-M0", "state"), { recursive: true });
writeFileSync(join(profile, "TOKORA-M0", "state", "pip.json"), JSON.stringify(chosen));
const app = spawn(exe, [], {
  env: {
    ...process.env,
    LOCALAPPDATA: profile,
    TOKORA_M0_TEST_URL: origin,
    // Debugging port for this test run only; the app never opens one itself.
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${DEBUG_PORT}`,
  },
});
let log = "";
app.stdout.on("data", (chunk) => (log += chunk));
app.stderr.on("data", (chunk) => (log += chunk));

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Evaluates an expression in the page whose URL passes the filter. */
async function evaluate(filter, expression) {
  const targets = await (await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`)).json();
  const target = targets.find((t) => t.type === "page" && filter(t.url));
  if (!target) throw new Error("page not found: " + targets.map((t) => t.url).join(", "));
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((ok, no) => ((socket.onopen = ok), (socket.onerror = no)));
  const reply = new Promise((ok) => (socket.onmessage = (m) => ok(JSON.parse(m.data))));
  const params = { expression, awaitPromise: true, returnByValue: true };
  socket.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params }));
  const { result } = await reply;
  socket.close();
  return result.result.value;
}
const remote = (expression) => evaluate((url) => url === origin, expression);
const toggle = () =>
  evaluate((url) => url.endsWith("tauri.localhost/"), 'window.__TAURI_INTERNALS__.invoke("toggle_pip")');
const state = () =>
  remote(`[document.pictureInPictureElement?.id ?? "none", !a.paused, !b.paused].join(" ")`);

const size = () =>
  remote(`document.pictureInPictureElement.requestPictureInPicture().then((w) => w.width + "x" + w.height)`);

let handle;
const win32 = (body) =>
  execFileSync("powershell", ["-NoProfile", "-Command", `
    Add-Type -Name W -Namespace N -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c);'
    ${body}`]).toString().trim();
// 6 = minimize, 9 = restore.
const show = (command) => {
  handle ||= win32(`(Get-Process -Id ${app.pid}).MainWindowHandle`);
  win32(`[N.W]::ShowWindow([IntPtr]${handle}, ${command}) | Out-Null`);
};

const wheel = (delta) =>
  execFileSync("powershell", ["-NoProfile", "-Command", `
    Add-Type -Name M -Namespace N -UsingNamespace System.Drawing -ReferencedAssemblies System.Drawing -MemberDefinition '[DllImport("user32.dll")] public static extern bool GetCursorPos(out Point p); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, System.UIntPtr e);'
    $before = New-Object System.Drawing.Point
    [N.M]::GetCursorPos([ref]$before) | Out-Null
    [N.M]::SetCursorPos(${chosen.x + chosen.width / 2}, ${chosen.y + chosen.height / 2}) | Out-Null
    Start-Sleep -Milliseconds 200
    [N.M]::mouse_event(0x800, 0, 0, ${delta}, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 200
    [N.M]::SetCursorPos($before.X, $before.Y) | Out-Null`]);

// Ctrl+Alt+PageDown (0x22) or PageUp (0x21), as typed in any application.
const hotkey = (key) =>
  execFileSync("powershell", ["-NoProfile", "-Command", `
    Add-Type -Name K -Namespace N -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, System.UIntPtr e);'
    foreach ($k in 0x11, 0x12, ${key}) { [N.K]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }
    foreach ($k in ${key}, 0x12, 0x11) { [N.K]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }`]);

const seen = {};
try {
  await sleep(8000);
  await toggle();
  await sleep(1500);
  seen.opened = await state();
  seen.sizePortrait = await size();
  show(6);
  await sleep(3000);
  seen.minimized = await state();
  await remote("next()");
  await sleep(1500);
  seen.nextVideo = await state();
  seen.sizeLandscape = await size();
  // A real wheel turn over the small window. The pointer is put back afterwards.
  wheel(120);
  await sleep(1500);
  seen.wheelUp = await state();
  wheel(-120);
  await sleep(1500);
  seen.wheelDown = await state();
  hotkey(0x21);
  await sleep(1500);
  seen.keyPrevious = await state();
  hotkey(0x22);
  await sleep(1500);
  seen.keyNext = await state();
  // The handlers behind the Previous and Next buttons of the small window.
  await remote("window.__tokoraPip.step(false)");
  await sleep(1000);
  seen.previousButton = await state();
  await remote("window.__tokoraPip.step(true)");
  await sleep(1000);
  seen.nextButton = await state();
  await evaluate((url) => url.includes("tauri.localhost"), 'window.__TAURI_INTERNALS__.invoke("open_settings")');
  await sleep(3000);
  await evaluate((url) => url.endsWith("settings.html"), `window.__TAURI_INTERNALS__.invoke("save_settings",
    { settings: { shortcuts: { previous: "Ctrl+Alt+Home" }, pipWheel: false } })`);
  await sleep(500);
  wheel(120);
  await sleep(1500);
  seen.wheelTurnedOff = await state();
  hotkey(0x24); // Home
  await sleep(1500);
  seen.newHotkey = await state();
  hotkey(0x22); // PageDown, no longer assigned to anything
  await sleep(1500);
  seen.removedHotkey = await state();
  show(9);
  await sleep(2000);
  await toggle();
  await sleep(1500);
  seen.closed = await state();
} finally {
  app.kill();
  server.close();
  await sleep(2000);
  rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}

console.log(log.trim());
console.table(seen);
const ok =
  seen.opened === "a true false" &&
  seen.minimized === "a true false" &&
  seen.nextVideo === "b false true" &&
  seen.wheelUp === "a true false" &&
  seen.wheelDown === "b false true" &&
  seen.keyPrevious === "a true false" &&
  seen.keyNext === "b false true" &&
  seen.wheelTurnedOff === "b false true" &&
  seen.newHotkey === "a true false" &&
  seen.removedHotkey === "a true false" &&
  seen.previousButton === "a true false" &&
  seen.nextButton === "b false true" &&
  seen.closed === "none true false" &&
  seen.sizePortrait === seen.sizeLandscape;
console.log(ok ? "PASS" : "FAIL");
process.exit(ok ? 0 : 1);
