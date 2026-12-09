// Keeps Isorun on this device: the page and the app's files, so it opens with no connection, and
// the offline engine (engine/keep.ts), so it plays with none.
//
// The app's files are listed by the build (shell.mjs), which writes them in below in place of
// `null`; a page served straight from native/web keeps nothing of the app. They are kept at
// install, all or none, in a cache named after their version. A page load goes to the network
// first, so a new deploy is what the next load gets, and to the kept page when the network does
// not answer in a few seconds. The app's files are answered from the cache.
//
// Requests for an engine build or its gamedata are answered from the engine cache, and what had
// to be fetched is kept: builds are served under their commit and recipe, so a file kept is never
// stale. A channel's pointer (`<base><channel>/engine.json`) goes to the network, and with none
// to the pointer keep.ts wrote once every file of its build was here. Every other request goes to
// the network untouched.
//
// Registered as sw.js?base=<engine base> (engine-bridge.ts).

const SHELL = null

const ENGINE_CACHE = 'isorun-engine' // engine/keep.ts ENGINE_CACHE
const base = new URL(new URL(self.location.href).searchParams.get('base') || '/engine/', self.location.origin)
const kept = ['builds/', 'gamedata/'].map((p) => new URL(p, base).href)
// the redrawn tiles for games online, kept under their pack's id (/hd/<id>/, engine/hd/online.py)
const keptPack = new URL('/hd/', self.location.origin).href
const POINTER = /\/(stable|trunk)\/engine\.json$/

const APP = 'isorun-app-'
const appCache = SHELL && APP + SHELL.version
const appFiles = new Set(SHELL ? SHELL.files.map((f) => new URL(f, self.location.origin).href) : [])
/** How long a page load waits for the network before the kept page stands in. */
const PAGE_WAIT_MS = 4000

/** Keep this version of the app, unless it is kept already. addAll keeps every file or none, so a kept page means a whole app. */
async function keepApp() {
  if (!appCache) return
  const cache = await caches.open(appCache)
  if (await cache.match('/')) return
  await cache.addAll(SHELL.files.map((f) => new Request(f, { cache: 'no-cache' })))
}

/**
 * Drop the app's older versions, but the newest of them: a page opened before this deploy may
 * still ask for a module of its own, and with no connection this version may not be whole yet.
 */
async function pruneApps() {
  if (!appCache) return
  const older = (await caches.keys()).filter((k) => k.startsWith(APP) && k !== appCache)
  await Promise.all(older.slice(0, -1).map((k) => caches.delete(k)))
}

/** The kept page: this version's, else the last one kept. */
async function keptPage() {
  const own = appCache && (await (await caches.open(appCache)).match('/'))
  if (own) return own
  for (const k of (await caches.keys()).filter((k) => k.startsWith(APP)).reverse()) {
    const hit = await (await caches.open(k)).match('/')
    if (hit) return hit
  }
  return undefined
}

/** Whether a page load of `url` is the app's: anything but the Worker's own pages. */
function isApp(url) {
  return url.origin === self.location.origin && url.pathname !== '/stats' && !url.pathname.startsWith('/api/')
}

async function page(req) {
  const network = fetch(req)
  const late = new Promise((resolve) => setTimeout(resolve, PAGE_WAIT_MS))
  try {
    const res = await Promise.race([network, late])
    if (res && res.status < 500) return res
  } catch {
    // no connection
  }
  return (await keptPage()) ?? network
}

async function pointer(req) {
  try {
    const res = await fetch(req)
    if (res.ok) return res
  } catch {
    // no connection: the pointer of the build kept whole
  }
  const hit = await (await caches.open(ENGINE_CACHE)).match(req.url.split('?')[0])
  return hit ?? Response.error()
}

async function engineFile(e) {
  const cache = await caches.open(ENGINE_CACHE)
  const hit = await cache.match(e.request.url)
  if (hit) return hit
  const res = await fetch(e.request)
  // whole files only: a range, an error or an opaque answer is passed on and not kept
  if (res.status === 200 && res.type !== 'opaque') e.waitUntil(cache.put(e.request.url, res.clone()).catch(() => {}))
  return res
}

// without a connection the app is not kept, and the engine still is
self.addEventListener('install', (e) => e.waitUntil(keepApp().catch(() => {}).then(() => self.skipWaiting())))
self.addEventListener('activate', (e) => e.waitUntil(Promise.all([self.clients.claim(), pruneApps()])))

self.addEventListener('fetch', (e) => {
  const req = e.request
  if (req.method !== 'GET') return
  const url = new URL(req.url)
  if (req.mode === 'navigate' && isApp(url)) {
    e.respondWith(page(req))
    // an install that failed (no connection, a file that would not come) tries again with this load
    e.waitUntil(keepApp().catch(() => {}))
    return
  }
  if (appFiles.has(url.origin + url.pathname) || (appCache && url.origin === self.location.origin && url.pathname.startsWith('/pkg-'))) {
    // an older page's module is found in its version's cache
    e.respondWith(caches.match(url.origin + url.pathname).then((hit) => hit || fetch(req)))
    return
  }
  if (req.url.startsWith(base.href) && POINTER.test(url.pathname)) {
    e.respondWith(pointer(req))
    return
  }
  if (kept.some((p) => req.url.startsWith(p)) || (req.url.startsWith(keptPack) && url.pathname.split('/').length > 3)) e.respondWith(engineFile(e))
})
