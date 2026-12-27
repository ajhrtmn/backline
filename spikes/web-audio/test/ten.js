for (const f of document.querySelectorAll("input[type=range]")) { f.value = 0.01; f.oninput(); }
await spike.ready();
await spike.long(10);
return "ten minutes done";
