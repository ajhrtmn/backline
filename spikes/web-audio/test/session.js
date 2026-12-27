// Stands in for an iPhone: the microphone is refused while the page has said
// it only plays. (Chrome with its pretend microphone.)
let type = "auto";
const kinds = [];
Object.defineProperty(navigator, "audioSession", { value: { get type() { return type; }, set type(v) { type = v; kinds.push(v); } } });
const real = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
navigator.mediaDevices.getUserMedia = async (o) => {
  if (type === "playback") throw new DOMException("AudioSession category is not compatible with audio capture.", "InvalidStateError");
  return real(o);
};
for (const f of document.querySelectorAll("input[type=range]")) { f.value = 0.01; f.oninput(); }
await spike.ready();
const by = (id) => document.getElementById(id);
by("trip").click();
for (let i = 0; i < 120 && !spike.lines.has("Round trip 1") && !spike.lines.has("Round trip"); i++) await sleep(100);
await sleep(300);
by("take").click(); await sleep(4000); by("take").click(); await sleep(1500);
return [spike.lines.get("Round trip 1") ?? spike.lines.get("Round trip"), spike.lines.get("Take") ?? spike.lines.get("Record"), kinds.join(" > ")].join("\n");
