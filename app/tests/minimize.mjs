// Minimizing must pause playing media and restoring must resume it, without
// starting media that was already paused. Uses a loopback page, not TikTok.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const exe = fileURLToPath(new URL("../src-tauri/target/release/tokora-m0.exe", import.meta.url));

// Two videos fed by a canvas: one playing, one paused by the "user".
const page = `<!doctype html><title>media</title><video id="a" muted></video><video id="b" muted></video><script>
const canvas = document.createElement("canvas");
const g = canvas.getContext("2d");
setInterval(() => g.fillRect(0, 0, Math.random() * 100, 50), 100);
(async () => {
  for (const v of [a, b]) { v.srcObject = canvas.captureStream(10); await v.play(); }
  b.pause();
  setInterval(() => fetch("/state?a=" + !a.paused + "&b=" + !b.paused), 250);
})();
</script>`;

let state;
const server = createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  if (url.pathname === "/state") state = `a=${url.searchParams.get("a")} b=${url.searchParams.get("b")}`;
  res.setHeader("content-type", "text/html");
  res.end(url.pathname === "/" ? page : "");
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));

const profile = mkdtempSync(join(tmpdir(), "tokora-test-"));
const app = spawn(exe, [], {
  env: {
    ...process.env,
    LOCALAPPDATA: profile,
    TOKORA_M0_TEST_URL: `http://127.0.0.1:${server.address().port}/`,
  },
});

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// 6 = minimize, 9 = restore. The window of this test's own app is looked up once,
// while visible: Process.MainWindowHandle is unreliable for a minimized window.
let handle;
const win32 = (body) =>
  execFileSync("powershell", ["-NoProfile", "-Command", `
    Add-Type -Name W -Namespace N -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c);'
    ${body}`]).toString().trim();
const show = (command) => {
  handle ||= win32(`(Get-Process -Id ${app.pid}).MainWindowHandle`);
  win32(`[N.W]::ShowWindow([IntPtr]${handle}, ${command}) | Out-Null`);
};

const seen = {};
await sleep(8000);
seen.before = state;
show(6);
await sleep(3000);
seen.minimized = state;
show(9);
await sleep(3000);
seen.restored = state;

app.kill();
server.close();
await sleep(2000);
rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });

console.table(seen);
const ok =
  seen.before === "a=true b=false" &&
  seen.minimized === "a=false b=false" &&
  seen.restored === "a=true b=false";
console.log(ok ? "PASS" : "FAIL");
process.exit(ok ? 0 : 1);
