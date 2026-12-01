/**
 * The offline engine for the native app's web build: what `client::engine` (engine.rs, `web`)
 * calls through `globalThis.isorunEngine`. The engine is the WebAssembly crawl of engine/dist,
 * run in a Web Worker by ./engine/worker.ts (bundled beside this as engine-worker.js), with the
 * saves in IndexedDB: the save folders, notes and rc files the TypeScript client kept, so the saves
 * it made on this origin play on.
 *
 * The engine base is `/engine/` on the page's origin (the dev server and the Worker serve
 * engine/dist there), or the page's `?engine=<url>`.
 *
 * Each channel (stable, trunk) plays the build kept on this device for it, or, online, the one
 * published, from the network. A build is kept only when the player downloads it (`download`), and
 * a newer one published is offered as an update beside it (channels.ts `channelView`).
 */
import { CHANNELS, RC_PATH, channelView, type ChannelView, type EngineInfo } from './engine/channels.js'
import { EngineKeeper } from './engine/keep.js'
import { profileMorgues, readDump } from './engine/morgues.js'
import { browserSaveBook } from './engine/saves.js'
import type { FromWorker, ToWorker } from './engine/worker.js'

const base = new URL(new URLSearchParams(location.search).get('engine') ?? '/engine/', location.href).href
const saves = browserSaveBook()

/** The service worker that keeps the page and the engine on this device (sw.js); browsers allow one only on a secure page. */
function registerWorker() {
  if (!('serviceWorker' in navigator) || !isSecureContext) return
  navigator.serviceWorker.register(`./sw.js?base=${encodeURIComponent(base)}`).catch((e: unknown) => console.warn('no service worker:', e))
}
registerWorker()

/**
 * Whether this browser can run the engine: it waits for the player in a JSPI suspension
 * (`WebAssembly.Suspending`, Chrome and Edge 137+). It needs no SharedArrayBuffer (no threads), so
 * no cross-origin isolation.
 */
const jspi = typeof (WebAssembly as unknown as { Suspending?: unknown }).Suspending === 'function'

/** Each channel's engine.json as served now (with no connection, sw.js answers with the kept one), and the one kept. */
const published = new Map<string, EngineInfo | null>()
const kept = new Map<string, EngineInfo | null>()
let appKept = false
const keeper = new EngineKeeper(base, () => [...published.values()].filter((i): i is EngineInfo => !!i))

/** A channel's engine.json; null when it is not published (404), or there is neither a connection nor a kept one. */
async function pointer(channel: string): Promise<EngineInfo | null> {
  try {
    const res = await fetch(new URL(`${channel}/engine.json`, base), { cache: 'no-cache' })
    if (!res.ok || !(res.headers.get('content-type') ?? '').includes('json')) return null
    return (await res.json()) as EngineInfo
  } catch {
    return null
  }
}

/** Read every channel's pointers again: what is published, and what this device keeps. */
async function refresh(waitForApp = false) {
  if (!jspi) return
  await Promise.all(
    CHANNELS.map(async (c) => {
      const [p, k] = await Promise.all([pointer(c), keeper.kept(c).catch(() => null)])
      published.set(c, p)
      kept.set(c, k)
    }),
  )
  appKept = await keeper.appKept(waitForApp).catch(() => false)
}

const loaded = refresh().then(() => keeper.sweep().catch(() => {}))

/** Every channel this page plays or can download, as JSON for engine.rs (`ChannelView[]`). */
function channels(): string {
  const views = CHANNELS.map((channel) =>
    channelView({
      channel,
      published: published.get(channel) ?? null,
      kept: kept.get(channel) ?? null,
      appKept,
      progress: keeper.progress(channel),
      error: keeper.error(channel),
      downloadable: EngineKeeper.canKeep(),
    }),
  ).filter((v): v is ChannelView => !!v)
  return JSON.stringify(views)
}

/** Keep a channel's published build on this device, and play it from then on; `onProgress` is called as it comes down. */
async function download(channel: string, onProgress: () => void) {
  const info = published.get(channel)
  if (!info) return
  const tick = setInterval(onProgress, 250)
  try {
    await keeper.keep(info)
    kept.set(channel, await keeper.kept(channel).catch(() => null))
    appKept = await keeper.appKept(true).catch(() => false)
  } finally {
    clearInterval(tick)
    onProgress()
  }
}

interface Handle {
  control(json: string): void
  keys(text: string): void
  terminate(): void
  /** Let a stop's save finish (the `*checkpoint` line), or a few seconds pass, then terminate. */
  retire(): void
}

/** How long a retired engine is given to save. */
const RETIRE_MS = 3000

function launch(
  build: string,
  saveDir: string,
  argsJson: string,
  rc: string,
  onOutput: (t: string) => void,
  onExit: (c: number) => void,
  onError: (m: string) => void,
): Handle {
  const args = JSON.parse(argsJson) as string[]
  if (rc) args.push('-rc', RC_PATH)
  const worker = new Worker(new URL('./engine-worker.js', import.meta.url), { type: 'module' })
  const post = (m: ToWorker) => worker.postMessage(m)
  let retired = false
  let done = false
  const terminate = () => {
    done = true
    worker.terminate()
  }
  worker.onmessage = (e: MessageEvent<FromWorker>) => {
    const m = e.data
    if (m.type === 'output') {
      if (retired) {
        if (m.text.includes('*{"msg":"checkpoint"')) terminate()
      } else onOutput(m.text)
    } else if (m.type === 'exit') {
      terminate()
      if (!retired) onExit(m.code)
    } else {
      terminate()
      if (!retired) onError(m.message)
    }
  }
  worker.onerror = (e) => {
    terminate()
    if (!retired) onError(e.message || 'the offline engine failed to load')
  }
  post({ type: 'start', base: new URL(`builds/${build}/`, base).href, saveDir, args, files: rc ? { [RC_PATH]: rc } : undefined })
  return {
    control: (json) => post({ type: 'control', json }),
    keys: (text) => post({ type: 'keys', text }),
    terminate,
    retire: () => {
      if (done) return
      retired = true
      post({ type: 'control', json: JSON.stringify({ msg: 'checkpoint' }) })
      setTimeout(terminate, RETIRE_MS)
    },
  }
}

const isorunEngine = {
  base: () => base,
  loaded: () => loaded,
  channels,
  refresh: () => refresh(),
  download,
  saveInfo: (dir: string) => saves.info(dir).catch(() => null),
  noteSave: (dir: string, fields: string) => saves.note(dir, JSON.parse(fields) as Record<string, unknown>),
  /** every morgue an offline profile's games left on this device, as JSON `[{file, text}]` */
  morgues: (profile: string) => profileMorgues(profile).then((m) => JSON.stringify(m), () => '[]'),
  /** the morgue a game's end named (`game_ended` `dump`), or null */
  readDump: (dump: string) => readDump(dump).catch(() => null),
  launch,
}

;(globalThis as unknown as { isorunEngine: typeof isorunEngine }).isorunEngine = isorunEngine
