// A take with the window away in the middle, ended by the big Stop.
await spike.ready();
const by = (id) => document.getElementById(id);
by("take").click(); await sleep(3000);
console.log("@hide"); await sleep(6000); console.log("@show"); await sleep(2500);
by("play").click(); await sleep(1500);
return `Take: ${spike.lines.get("Take") ?? "NOTHING"}`;
