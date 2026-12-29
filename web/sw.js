// Keeps a copy of the page on the phone, so opening the icon without a connection shows our own
// message instead of a browser error. The Mac's version is always tried first.
const COPY = "page-2";
const WAIT_MS = 4000;
let offlineUntil = 0;

self.addEventListener("install", event => {
  self.skipWaiting();
  event.waitUntil(keepCopy());
});
self.addEventListener("activate", event => {
  event.waitUntil(Promise.all([self.clients.claim(), removeOldCopies()]));
});

self.addEventListener("fetch", event => {
  const { request } = event;
  const { origin, pathname, search } = new URL(request.url);
  // alive.txt is how the page checks for the Mac, so it must never come from the copy.
  if (request.method !== "GET" || origin !== location.origin || pathname === "/alive.txt") return;
  // The page never uses these, and what follows the "?" may be private.
  if (search) return;
  event.respondWith(load(request));
});

async function keepCopy() {
  const files = await (await fetch("files.json")).json();
  const cache = await caches.open(COPY);
  await cache.addAll(["/", ...files.filter(file => file !== "alive.txt")]);
}

async function removeOldCopies() {
  const old = (await caches.keys()).filter(name => name !== COPY);
  await Promise.all(old.map(name => caches.delete(name)));
}

async function load(request) {
  const cache = await caches.open(COPY);
  // After one failure, don't wait for each of the page's other files too.
  if (Date.now() < offlineUntil) {
    const copy = await cache.match(request);
    if (copy) return copy;
  }
  try {
    const response = await fetch(request, { signal: AbortSignal.timeout(WAIT_MS) });
    // Tailscale answers with an error by itself when the helper isn't running.
    if (response.status >= 500) throw new Error(`Status ${response.status}`);
    if (response.ok) await cache.put(request, response.clone());
    return response;
  } catch (error) {
    offlineUntil = Date.now() + 10000;
    const copy = await cache.match(request);
    if (copy) return copy;
    throw error;
  }
}
