// Only for trying shared memory: a page may share memory between its threads
// only if its answers carry two headers, which GitHub Pages can't send. This
// adds them, when the address says so. It keeps nothing.
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));
self.addEventListener("fetch", (e) => {
  if (new URL(e.request.url).origin !== location.origin) return;
  e.respondWith((async () => {
    const r = await fetch(e.request);
    if (r.status === 0) return r;
    const headers = new Headers(r.headers);
    headers.set("Cross-Origin-Embedder-Policy", "require-corp");
    headers.set("Cross-Origin-Resource-Policy", "same-origin");
    if (new URL(e.request.url).searchParams.get("way") === "shared") {
      headers.set("Cross-Origin-Opener-Policy", "same-origin");
    } else if (e.request.mode === "navigate") headers.delete("Cross-Origin-Embedder-Policy");
    return new Response(r.body, { status: r.status, statusText: r.statusText, headers });
  })());
});
