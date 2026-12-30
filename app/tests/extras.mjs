// Auto next, the sleep timer and closing to the tray. Loopback feed of two
// looping three-second videos, temporary profile.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const exe = fileURLToPath(new URL("../src-tauri/target/release/tokora-m0.exe", import.meta.url));
const DEBUG_PORT = 9335;

// The page plays whichever video is in view, as a feed does.
const page = `<!doctype html><title>feed</title>
<style>body{margin:0}#feed{height:100vh;overflow:auto;scroll-snap-type:y mandatory}
article{height:100vh;scroll-snap-align:start}video{width:100%;height:100%}</style>
<div id="feed"><article><video id="a" muted loop></video></article><article><video id="b" muted loop></video></article></div>
<script>
(async () => {
// A three-second recording of a canvas: a video with a picture and an end.
const canvas = document.createElement("canvas");
const g = canvas.getContext("2d");
const painting = setInterval(() => g.fillRect(0, 0, Math.random() * 100, 50), 50);
const recorder = new MediaRecorder(canvas.captureStream(20), { mimeType: "video/webm" });
const chunks = [];
recorder.ondataavailable = (event) => chunks.push(event.data);
recorder.start();
await new Promise((done) => setTimeout(done, 3000));
await new Promise((done) => { recorder.onstop = done; recorder.stop(); });
clearInterval(painting);
const source = URL.createObjectURL(new Blob(chunks, { type: "video/webm" }));
// A recording has no length until it has been sought to its end.
for (const video of [a, b]) {
  video.src = source;
  await new Promise((done) => (video.onloadedmetadata = done));
  video.currentTime = 1e9;
  await new Promise((done) => (video.onseeked = done));
  video.currentTime = 0;
  await new Promise((done) => (video.onseeked = done));
}
new IntersectionObserver((entries) => {
  for (const { target, isIntersecting } of entries)
    isIntersecting ? target.play().catch(() => {}) : target.pause();
}, { threshold: 0.6 }).observe(a);
new IntersectionObserver(([entry]) => entry.isIntersecting ? b.play().catch(() => {}) : b.pause(),
  { threshold: 0.6 }).observe(b);
})();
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
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception.description);
  return result.result.value;
}
const remote = (expression) => evaluate((url) => url.startsWith(origin), expression);
const invoke = (suffix) => (command, args = {}) =>
  evaluate((url) => url.endsWith(suffix), `window.__TAURI_INTERNALS__.invoke("${command}", ${JSON.stringify(args)})`);
const shell = invoke("tauri.localhost/");
const settings = invoke("settings.html");
const save = (values) => settings("save_settings", { settings: { shortcuts: {}, ...values } });
const state = () => remote(`[a.paused ? "-" : "a", b.paused ? "-" : "b"].join("")`);
const toFirst = async () => {
  await remote(`document.getElementById("feed").scrollTo(0, 0)`);
  await sleep(1000);
};

const win32 = (body) =>
  execFileSync("powershell", ["-NoProfile", "-Command", `
    Add-Type -Name W -Namespace N -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c); [DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h); [DllImport("user32.dll")] public static extern bool PostMessage(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l);'
    ${body}`]).toString().trim();

const seen = {};
try {
  await sleep(10000);
  const handle = win32(`(Get-Process -Id ${app.pid}).MainWindowHandle`);
  await shell("open_settings");
  await sleep(3000);

  await toFirst();
  await sleep(4500);
  seen.offStays = await state();
  await save({ autoNext: true });
  await toFirst();
  await sleep(4500);
  seen.onMoves = await state();
  await remote("location.reload()");
  await sleep(9000);
  seen.stillOnAfterReload = await remote("window.__tokoraFeed.autoNext");

  // Watching in Picture-in-Picture with the app minimized.
  await toFirst();
  await shell("toggle_pip");
  await sleep(500);
  win32(`[N.W]::ShowWindow([IntPtr]${handle}, 6) | Out-Null`);
  await sleep(4500);
  seen.pipMoves = await remote(`document.pictureInPictureElement?.id ?? "none"`);
  win32(`[N.W]::ShowWindow([IntPtr]${handle}, 9) | Out-Null`);
  await sleep(1000);
  await shell("toggle_pip");
  await save({ autoNext: false, closeToTray: true });

  await toFirst();
  await settings("set_sleep_timer", { minutes: 0.05 });
  seen.timeLeft = (await settings("get_sleep_timer")) > 0;
  await sleep(5000);
  seen.timerPaused = await state();
  seen.timerDone = await settings("get_sleep_timer");
  await settings("set_sleep_timer", { minutes: 0.05 });
  await settings("set_sleep_timer", { minutes: 0 });
  await remote("a.play()");
  await sleep(4500);
  seen.cancelled = await state();

  // The X button: the app stays, hidden and quiet.
  win32(`[N.W]::PostMessage([IntPtr]${handle}, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null`);
  await sleep(3000);
  seen.alive = app.exitCode === null;
  seen.visible = win32(`[N.W]::IsWindowVisible([IntPtr]${handle})`);
  seen.hiddenPlays = await state();
} catch (error) {
  console.table(seen);
  throw error;
} finally {
  app.kill();
  server.close();
  await sleep(3000);
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}

console.log(log.trim());
console.table(seen);
const expected = {
  offStays: "a-",
  onMoves: "-b",
  stillOnAfterReload: true,
  pipMoves: "b",
  timeLeft: true,
  timerPaused: "--",
  timerDone: 0,
  cancelled: "a-",
  alive: true,
  visible: "False",
  hiddenPlays: "--",
};
const wrong = Object.keys(expected).filter((key) => seen[key] !== expected[key]);
console.log(wrong.length ? `FAIL: ${wrong.join(", ")}` : "PASS");
process.exit(wrong.length ? 1 : 0);
