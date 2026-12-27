// The big Stop while recording: does the take end, and is it told?
for (const f of document.querySelectorAll("input[type=range]")) { f.value = 0.01; f.oninput(); }
await spike.ready();
const by = (id) => document.getElementById(id);
by("take").click(); await sleep(3000);
by("play").click(); await sleep(1500);
return `Take: ${spike.lines.get("Take") ?? "NOTHING"}; the button says ${by("take").textContent}`;
