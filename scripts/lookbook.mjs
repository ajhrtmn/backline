// The look book: docs/lookbook/lookbook.html with fresh pictures, as a PDF,
// and the pictures the README shows.
//
//   scripts/showcase.sh /tmp/shots            the app's pictures (Linux, WSL)
//   node scripts/lookbook.mjs /tmp/shots      this (any system with Chrome or Edge)
//
// CHROME names the browser if it isn't found. No packages: it talks to the
// browser itself, over its own debugging protocol.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const book = join(root, "docs", "lookbook");
const from = process.argv[2];
const WIDE = 1900; // pixels a picture is kept at: sharp in the PDF, and small
const known = [
  process.env.CHROME,
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
];
const chrome = known.find((p) => p && existsSync(p));
if (!chrome) throw new Error("no Chrome or Edge found: say where with CHROME=<path>");

const html = await readFile(join(book, "lookbook.html"), "utf8");
const wanted = [...new Set([...html.matchAll(/shots\/([\w-]+)\.jpg/g)].map((m) => m[1]))];
const { color } = JSON.parse(await readFile(join(root, "design", "tokens.json"), "utf8"));
const tokens = Object.entries(color).map(([k, v]) => `--${k}:${v};`).join("");
const work = await mkdtemp(join(tmpdir(), "lookbook-"));
const browser = spawn(chrome, [
  "--headless=new", "--remote-debugging-port=0", `--user-data-dir=${join(work, "profile")}`,
  "--no-first-run", "--disable-extensions", "--allow-file-access-from-files", "about:blank",
], { stdio: ["ignore", "ignore", "pipe"] });

/** One tab: call(method, params) and once(event). */
async function tab(port) {
  const made = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" });
  const ws = new WebSocket((await made.json()).webSocketDebuggerUrl);
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  let id = 0;
  const calls = new Map(), events = new Map();
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) {
      const [ok, no] = calls.get(m.id);
      calls.delete(m.id);
      m.error ? no(new Error(m.error.message)) : ok(m.result);
    } else if (events.has(m.method)) events.get(m.method)(m.params);
  };
  return {
    call: (method, params = {}) => new Promise((ok, no) => {
      calls.set(++id, [ok, no]);
      ws.send(JSON.stringify({ id, method, params }));
    }),
    once: (event) => new Promise((ok) => events.set(event, ok)),
    close: () => ws.close(),
  };
}

try {
  const port = await new Promise((ok, no) => {
    let said = "";
    browser.stderr.on("data", (d) => {
      said += d;
      const m = said.match(/ws:\/\/127\.0\.0\.1:(\d+)\//);
      if (m) ok(m[1]);
    });
    browser.on("exit", () => no(new Error(`the browser ended: ${said}`)));
  });
  const t = await tab(port);
  await t.call("Page.enable");
  const run = async (expression) => {
    const r = await t.call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? "it failed");
    return r.result.value;
  };

  if (from) {
    await mkdir(join(book, "shots"), { recursive: true });
    for (const name of wanted) {
      const png = (await readFile(join(from, `${name}.png`))).toString("base64");
      const jpeg = await run(`(async () => {
        const image = new Image();
        image.src = "data:image/png;base64,${png}";
        await image.decode();
        const k = Math.min(1, ${WIDE} / image.width);
        const canvas = Object.assign(document.createElement("canvas"),
          { width: Math.round(image.width * k), height: Math.round(image.height * k) });
        const c = canvas.getContext("2d");
        c.imageSmoothingQuality = "high";
        c.drawImage(image, 0, 0, canvas.width, canvas.height);
        return canvas.toDataURL("image/jpeg", 0.86).split(",")[1];
      })()`);
      await writeFile(join(book, "shots", `${name}.jpg`), Buffer.from(jpeg, "base64"));
    }
    console.log(`${wanted.length} pictures`);
  }

  // With the colours in it, beside the original so that what it points at is found.
  const made = join(book, ".lookbook.made.html");
  await writeFile(made, html.replace("/* TOKENS */", `:root{${tokens}--soft:#C3CAC7;}`));
  try {
    await t.call("Emulation.setDeviceMetricsOverride", { width: 1600, height: 900, deviceScaleFactor: 1, mobile: false });
    const loaded = t.once("Page.loadEventFired");
    await t.call("Page.navigate", { url: pathToFileURL(made).href });
    await loaded;
    await run("document.fonts.ready.then(() => true)");
    const wrong = await run(`(() => {
      const out = [...document.images].filter((i) => !i.naturalWidth).map((i) => "missing: " + i.getAttribute("src"));
      document.querySelectorAll("section").forEach((s, n) => {
        const box = s.getBoundingClientRect();
        s.querySelectorAll("h1,h2,h3,p,figcaption,a,strong,.links span").forEach((e) => {
          const r = e.getBoundingClientRect();
          if (r.bottom > box.bottom - 20 || r.right > box.right - 20) out.push("page " + (n + 1) + " runs over: " + e.textContent.slice(0, 50));
        });
      });
      return out;
    })()`);
    if (wrong.length) throw new Error(wrong.join("\n"));
    const pdf = await t.call("Page.printToPDF", {
      printBackground: true, preferCSSPageSize: true, displayHeaderFooter: false,
      generateTaggedPDF: true, generateDocumentOutline: true,
    });
    await writeFile(join(book, "Backline-look-book.pdf"), Buffer.from(pdf.data, "base64"));
    for (const [page, name] of [[1, "cover"], [2, "life-of-a-song"], [12, "built-for"]]) {
      const y = (page - 1) * 900;
      const shot = await t.call("Page.captureScreenshot", {
        format: "jpeg", quality: 90, captureBeyondViewport: true,
        clip: { x: 0, y, width: 1600, height: 900, scale: 1 },
      });
      await writeFile(join(book, `${name}.jpg`), Buffer.from(shot.data, "base64"));
    }
    if (process.env.PAGES) {
      const pages = await run('document.querySelectorAll("section").length');
      for (let k = 0; k < pages; k++) {
        const shot = await t.call("Page.captureScreenshot", {
          format: "jpeg", quality: 80, captureBeyondViewport: true,
          clip: { x: 0, y: k * 900, width: 1600, height: 900, scale: 0.75 },
        });
        await writeFile(join(process.env.PAGES, `page-${String(k + 1).padStart(2, "0")}.jpg`), Buffer.from(shot.data, "base64"));
      }
    }
  } finally {
    await rm(made, { force: true });
  }
  console.log("docs/lookbook/Backline-look-book.pdf");
  t.close();
} finally {
  const ended = new Promise((ok) => browser.once("exit", ok));
  browser.kill();
  await ended;
  await rm(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
