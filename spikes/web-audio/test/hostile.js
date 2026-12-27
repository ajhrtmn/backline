// Hidden, slept and woken, a take, storage: a minute of what may go wrong.
const by = (id) => document.getElementById(id);
const lines = async (key, ms) => { for (let i = 0; i < ms / 100 && !spike.lines.has(key); i++) await sleep(100); return `${key}: ${spike.lines.get(key) ?? "NOTHING after " + ms + " ms, page says " + by("now").textContent}`; };
for (const f of document.querySelectorAll("input[type=range]")) { f.value = 0.01; f.oninput(); }
await spike.play(true);
await sleep(2000);
console.log("@hide"); await sleep(10000); console.log("@show"); await sleep(1500);
await spike.play(false);
await sleep(6000); // it goes to sleep by itself after 5 s
const slept = spike.events.at(-1);
await spike.play(true); await sleep(2000);
const awake = `${spike.last().gaps} gaps after waking`;
by("take").click(); await sleep(6000);
if (by("take").textContent === "Stop recording") { by("take").click(); await sleep(1500); }
const take = await lines(spike.lines.has("Take") ? "Take" : "Record", 1000);
await spike.fill(256);
return [slept, awake, take].join("\n");
