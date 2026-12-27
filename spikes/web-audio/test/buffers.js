// Every buffer size, 8 s each.
for (const f of document.querySelectorAll("input[type=range]")) { f.value = 0.01; f.oninput(); }
await spike.ready();
await spike.buffers();
return "buffers done";
