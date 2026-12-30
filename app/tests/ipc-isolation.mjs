// M0-T07/T08: run the built app against a controlled loopback page and check
// that the remote webview can call no command while the trusted shell can.
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";

const exe = fileURLToPath(
  new URL(`../src-tauri/target/${process.argv[2] ?? "release"}/tokora-m0.exe`, import.meta.url),
);
if (!existsSync(exe)) {
  console.error(`Missing ${exe}; build the app first.`);
  process.exit(2);
}

const page = `<!doctype html><meta charset="utf-8"><title>IPC test</title><p>IPC test<script>
const calls = [
  ["ping", { from: "remote" }],
  ["navigate", { action: "home" }],
  ["set_mode", { mode: "floating" }],
  ["toggle_fullscreen", {}],
  ["toggle_pip", {}],
  ["open_settings", {}],
  ["get_settings", {}],
  ["save_settings", { settings: {} }],
  ["reset_pip_placement", {}],
  ["set_sleep_timer", { minutes: 1 }],
  ["get_sleep_timer", {}],
  ["no_such_command", {}],
  ["plugin:window|set_title", { label: "main", value: "owned" }],
  ["plugin:webview|webview_close", { label: "shell" }],
  ["plugin:app|version", {}],
  ["plugin:path|resolve_directory", { directory: 1 }],
  ["plugin:event|emit", { event: "x", payload: null }],
];
const timeout = () => new Promise((_, no) => setTimeout(() => no("timeout"), 4000));
(async () => {
  const invoke = window.__TAURI_INTERNALS__?.invoke;
  const results = [];
  for (const [cmd, args] of calls) {
    try {
      if (!invoke) throw "no IPC bridge";
      await Promise.race([invoke(cmd, args), timeout()]);
      results.push({ cmd, allowed: true });
    } catch (error) {
      results.push({ cmd, allowed: false, error: String(error) });
    }
  }
  await fetch("/report", { method: "POST", body: JSON.stringify(results) });
  location.href = "tokora-test://blocked-scheme";
})();
</script>`;

let report;
const server = createServer((req, res) => {
  if (req.url === "/report") {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => {
      report = JSON.parse(body);
      res.end();
    });
    return;
  }
  res.setHeader("content-type", "text/html");
  res.end(page);
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));

let log = "";
const app = spawn(exe, [], {
  env: { ...process.env, TOKORA_M0_TEST_URL: `http://127.0.0.1:${server.address().port}/` },
});
app.stdout.on("data", (chunk) => (log += chunk));
app.stderr.on("data", (chunk) => (log += chunk));

const done = () => report && log.includes("webview=shell") && log.includes("[nav] blocked");
for (let waited = 0; waited < 30000 && !done() && app.exitCode === null; waited += 250) {
  await new Promise((r) => setTimeout(r, 250));
}
app.kill();
server.close();

console.log(log.trim());
console.table(report ?? []);
const checks = {
  "shell ping allowed": log.includes("[ipc] ping allowed webview=shell"),
  "remote page ran all calls": report?.length === 17,
  "every remote call denied": !!report && report.every((r) => !r.allowed && r.error !== "timeout"),
  "remote never reached ping": !log.includes("webview=tiktok"),
  "custom scheme blocked": log.includes("[nav] blocked in app: tokora-test"),
};
console.table(checks);
process.exit(Object.values(checks).every(Boolean) ? 0 : 1);
