// The build puts the version and the files of the frontend here.
const VERSION = "__VERSION__";
const FILES = __FILES__;
const SHELL = `shell-${VERSION}`;
const DATA = "data";

self.addEventListener("install", (event) => {
  const files = ["/", "/theme.js", "/manifest.webmanifest", "/icon.svg", ...FILES];
  event.waitUntil(
    caches
      .open(SHELL)
      .then((cache) => cache.addAll(files))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  const old = (name) => name !== SHELL && name !== DATA;
  event.waitUntil(
    caches
      .keys()
      .then((names) => Promise.all(names.filter(old).map((name) => caches.delete(name))))
      .then(() => self.clients.claim()),
  );
});

/** Uses the network, and the last saved answer without one. */
async function fresh(request, cacheName, key) {
  const cache = await caches.open(cacheName);
  try {
    const response = await fetch(request);
    if (response.ok) await cache.put(key, response.clone());
    // The person lost the access, so the old copy must not stay on the device.
    else if ([403, 404].includes(response.status)) await cache.delete(key);
    return response;
  } catch (error) {
    const saved = await cache.match(key);
    if (saved) return saved;
    throw error;
  }
}

/** The content of an image never changes. */
async function kept(request) {
  const cache = await caches.open(DATA);
  const saved = await cache.match(request);
  if (saved) return saved;
  const response = await fetch(request);
  if (response.ok) await cache.put(request, response.clone());
  return response;
}

const boards = /^\/api\/(me|boards(\/\d+(\/access)?)?|inbox|labels|teams|people|due|cards(\/\d+)?)$/;

self.addEventListener("fetch", (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== location.origin) return;
  if (boards.test(url.pathname)) event.respondWith(fresh(request, DATA, request.url));
  else if (/^\/api\/images\/\d+$/.test(url.pathname)) event.respondWith(kept(request));
  else if (url.pathname.startsWith("/assets/") || url.pathname === "/theme.js")
    event.respondWith(caches.match(request).then((saved) => saved ?? fetch(request)));
  else if (request.mode === "navigate" && !/^\/(api|auth|oauth|t|mcp|privacy|\.well-known)(\/|$)/.test(url.pathname))
    event.respondWith(fresh(request, SHELL, "/"));
});
