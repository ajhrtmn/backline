// Opens the page in a real Chrome or Firefox (its own empty profile, a window
// in front) and runs scripts in it. No packages.
//   node drive.mjs <browser.exe> <profile folder> <port> [--flag…] <url> <script.js> [<url> <script.js>…]
// Prints what each script returns, then the page's report. In Chrome a script
// can say console.log("@hide") and "@show" to minimise its window.
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
const [exe, profile, port, ...rest] = process.argv.slice(2);
const flags = rest.filter((a) => a.startsWith("--")), pairs = rest.filter((a) => !a.startsWith("--"));
const firefox = /firefox/i.test(exe);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(profile, { recursive: true });
if (firefox) writeFileSync(`${profile}/user.js`, ["media.autoplay.default\", 0", "browser.shell.checkDefaultBrowser\", false", "browser.aboutwelcome.enabled\", false", "datareporting.policy.dataSubmissionEnabled\", false", "browser.startup.homepage_override.mstone\", \"ignore\""].map((p) => `user_pref("${p});`).join("\n"));
const own = spawn(exe, firefox
  ? ["--no-remote", "--profile", profile, `--remote-debugging-port=${port}`, "--width=900", "--height=1000", ...flags]
  : [`--user-data-dir=${profile}`, `--remote-debugging-port=${port}`, "--no-first-run", "--no-default-browser-check", "--autoplay-policy=no-user-gesture-required", "--window-size=900,1000", ...flags, "about:blank"], { stdio: "ignore" });

let ws;
for (let i = 0; i < 100 && !ws; i++) {
  await sleep(200);
  try {
    const at = firefox ? `ws://127.0.0.1:${port}/session` : (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page").webSocketDebuggerUrl;
    const w = new WebSocket(at);
    await new Promise((ok, no) => { w.onopen = ok; w.onerror = no; });
    ws = w;
  } catch { /* not up yet */ }
}
if (!ws) { console.log("the browser didn't answer"); own.kill(); process.exit(1); }
let id = 0;
const waiting = new Map();
const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
ws.onmessage = async ({ data }) => {
  const m = JSON.parse(data);
  if (m.method === "Runtime.exceptionThrown") console.log("EXCEPTION", m.params.exceptionDetails.exception?.description);
  if (m.method === "Log.entryAdded") console.log("LOG", m.params.entry.level, m.params.entry.text);
  const said = m.method === "Runtime.consoleAPICalled" && m.params.args[0]?.value;
  if (said === "@hide" || said === "@show") {
    const { windowId } = await send("Browser.getWindowForTarget");
    await send("Browser.setWindowBounds", { windowId, bounds: { windowState: said === "@hide" ? "minimized" : "normal" } });
  }
  waiting.get(m.id)?.(m.result ?? { failed: m.error, message: m.message });
};

let go, run;
if (firefox) {
  await send("session.new", { capabilities: {} });
  const context = (await send("browsingContext.getTree")).contexts[0].context;
  go = (url) => send("browsingContext.navigate", { context, url, wait: "complete" });
  run = async (expression) => {
    const r = await send("script.evaluate", { expression, target: { context }, awaitPromise: true, userActivation: true });
    return r.type === "success" ? r.result.value : `FAILED ${r.exceptionDetails?.text ?? JSON.stringify(r)}`;
  };
} else {
  for (const d of ["Runtime", "Log", "Page"]) await send(`${d}.enable`);
  go = (url) => send("Page.navigate", { url });
  run = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
    return r.exceptionDetails ? `FAILED ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}` : r.result?.value;
  };
}
for (let i = 0; i < pairs.length; i += 2) {
  await go(pairs[i]);
  for (let k = 0; k < 50 && (await run("typeof self.spike")) !== "object"; k++) await sleep(100);
  console.log(`== ${pairs[i]} ${pairs[i + 1]}`);
  console.log(await run(`(async () => { const sleep = (ms) => new Promise((r) => setTimeout(r, ms)); ${readFileSync(pairs[i + 1], "utf8")} })()`));
  await sleep(200);
  console.log(await run("document.getElementById('report').value"));
}
await Promise.race([send(firefox ? "browser.close" : "Browser.close"), sleep(1500)]);
own.kill();
process.exit(0);
