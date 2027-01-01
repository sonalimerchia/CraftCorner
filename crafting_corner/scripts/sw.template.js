// Filled in by scripts/build-sw.sh. Each build gets its own cache, so the JS
// loader and .wasm file always come from the same build.
const CACHE = "crafting-corner-__VERSION__";
const ASSETS = __ASSETS__;

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      .then((cache) => cache.addAll(ASSETS.map((url) => new Request(url, { cache: "reload" })))),
  );
  // No skipWaiting(): an update takes over once every open window is closed,
  // so a running app never has its files swapped underneath it.
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      for (const key of await caches.keys()) {
        if (key.startsWith("crafting-corner-") && key !== CACHE) await caches.delete(key);
      }
      await self.clients.claim();
    })(),
  );
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin) return;

  // Client-side routes all share the one HTML document.
  const key = request.mode === "navigate" ? "/" : url.pathname;
  if (!ASSETS.includes(key)) return;

  event.respondWith(
    caches
      .open(CACHE)
      .then((cache) => cache.match(key))
      .then((hit) => hit ?? fetch(request)),
  );
});
