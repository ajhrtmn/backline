// A first answer, then five stalls made on purpose: does the count find them?
for (const f of document.querySelectorAll("input[type=range]")) { f.value = 0.01; f.oninput(); }
const from = performance.now();
document.getElementById("play").click();
while (!spike.lines.has("First answer")) {
  await sleep(100);
  if (performance.now() - from > 30000 || spike.events.some((e) => /rror/.test(e))) return `no first answer; the page says: ${document.getElementById("now").textContent}`;
}
const first = ((performance.now() - from) / 1000).toFixed(1);
const out = [`first answer after ${first} s`];
for (const ms of [0, 40, 120]) {
  const a = { ...spike.last(), d: spike.dropped() };
  for (let i = 0; i < 5; i++) { if (ms) spike.stall(ms); await sleep(1300); }
  const b = { ...spike.last(), d: spike.dropped() };
  out.push(`5 stalls of ${ms} ms: ${b.gaps - a.gaps} gaps, ${(b.lost - a.lost).toFixed(0)} ms lost, ${b.late - a.late} late, longest ${b.longest}; browser ${b.d ? `${b.d.events - a.d.events} events, ${(b.d.ms - a.d.ms).toFixed(0)} ms` : "doesn't count"}`);
}
return out.join("\n");
