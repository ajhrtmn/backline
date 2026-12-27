// Begins a take and leaves in the middle of it: the next page looks for it.
await spike.ready();
document.getElementById("take").click(); await sleep(5000);
return "left while recording";
