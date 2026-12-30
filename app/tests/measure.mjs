// Memory of the whole process tree with a blank loopback page instead of TikTok,
// so that only the app's own overhead is compared.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { fileURLToPath } from "node:url";

const exe = fileURLToPath(new URL("../src-tauri/target/release/tokora-m0.exe", import.meta.url));
const server = createServer((_, res) => res.end("<!doctype html><title>blank</title>"));
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));

const script = (root) => `
$all = Get-CimInstance Win32_Process
$ids = @(${root}); $i = 0
while ($i -lt $ids.Count) { $ids += @($all | Where-Object { $_.ParentProcessId -eq $ids[$i] } | ForEach-Object ProcessId); $i++ }
$m = Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess }
"{0} {1}" -f $ids.Count, [int](($m | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB)`;

const samples = [];
for (let run = 0; run < 3; run++) {
  const app = spawn(exe, [], {
    env: { ...process.env, TOKORA_M0_TEST_URL: `http://127.0.0.1:${server.address().port}/` },
  });
  await new Promise((r) => setTimeout(r, 12000));
  const [processes, mb] = execFileSync("powershell", ["-NoProfile", "-Command", script(app.pid)])
    .toString().trim().split(" ").map(Number);
  samples.push({ processes, mb });
  app.kill();
  await new Promise((r) => setTimeout(r, 4000));
}
server.close();
console.table(samples);
