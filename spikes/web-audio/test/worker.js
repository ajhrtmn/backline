// The headers shared memory needs, for the page after this one.
await navigator.serviceWorker.register("sw.js");
await navigator.serviceWorker.ready;
return "ready for shared memory";
