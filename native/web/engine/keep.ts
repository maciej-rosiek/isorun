/**
 * The engine build kept on this device, so offline games play with no connection.
 *
 * Every file is kept in Cache Storage under the URL it is served at, and builds are served under
 * their commit and recipe (engine/pointer.mjs), so a new build downloads beside the one kept and
 * never mixes with it. A build is kept once every file of it is here: only then is its pointer
 * (`<channel>/engine.json`) put beside the files, which the page's service worker (sw.js) answers
 * with when the network does not, and the files of every other build go. The service worker also
 * keeps the files a game fetches as it plays.
 *
 * A device starts keeping the engine with its first offline game, and from then on brings each
 * new build down as the page opens, a file at a time.
 */
import { buildOf, type EngineInfo } from './channels.js'

/** The Cache Storage cache the builds are kept in; sw.js reads it by this name. */
export const ENGINE_CACHE = 'isorun-engine'
/** The caches sw.js keeps the app's own files in, one a version. */
const APP_CACHE_PREFIX = 'isorun-app-'
/** How long the service worker's install is waited for. */
const APP_WAIT_MS = 10_000

/** How far the device's copy is: kept whole, coming down (the percent), or none. */
export type KeptState = { kind: 'ready' } | { kind: 'downloading'; percent: number } | { kind: 'none' }

export class EngineKeeper {
  private state: KeptState = { kind: 'none' }
  private running: Promise<void> | null = null

  constructor(
    private readonly base: string,
    private readonly channel: string,
  ) {}

  /** What the page can say about the device's copy, as the app reads it each frame. */
  now(): KeptState {
    return this.state
  }

  /** Whether this device keeps the engine: it has played an offline game here. */
  async keeps(): Promise<boolean> {
    const cache = await this.cache()
    return !!cache && !!(await cache.match(this.pointerUrl()))
  }

  /** Bring `info`'s build down, unless it is here already; one run at a time. */
  keep(info: EngineInfo): Promise<void> {
    return (this.running ??= this.run(info)
      .catch(() => {
        // no cache to keep builds in, or it refused: games play from the network
      })
      .finally(() => {
        this.running = null
      }))
  }

  private async run(info: EngineInfo) {
    const cache = await this.cache()
    if (!cache) return
    const kept = await cache.match(this.pointerUrl())
    const keptInfo = kept ? ((await kept.json()) as EngineInfo) : null
    if (keptInfo && buildOf(keptInfo) === buildOf(info)) {
      this.state = (await this.appKept()) ? { kind: 'ready' } : { kind: 'none' }
      return
    }
    if (!(await this.download(cache, info))) {
      this.state = { kind: 'none' }
      return
    }
    await cache.put(this.pointerUrl(), new Response(JSON.stringify(info), { headers: { 'Content-Type': 'application/json' } }))
    await this.sweep(cache, info)
    this.state = (await this.appKept()) ? { kind: 'ready' } : { kind: 'none' }
  }

  /** Every file of a build into the cache, a file at a time. False if it stopped short: the network went, or a file came cut off. */
  private async download(cache: Cache, info: EngineInfo): Promise<boolean> {
    const total = info.files.reduce((n, [, size]) => n + size, 0) || 1
    let done = 0
    const missing: [string, number][] = []
    for (const [path, size] of info.files) {
      if (await cache.match(this.url(path))) done += size
      else missing.push([path, size])
    }
    const report = () => {
      this.state = { kind: 'downloading', percent: Math.min(99, Math.floor((done / total) * 100)) }
    }
    report()
    for (const [path, size] of missing) {
      let res: Response
      try {
        res = await fetch(this.url(path))
      } catch {
        return false
      }
      if (!res.ok || !res.body) return false
      const reader = res.body.getReader()
      const chunks: Uint8Array[] = []
      let got = 0
      try {
        for (;;) {
          const { done: end, value } = await reader.read()
          if (end) break
          chunks.push(value)
          got += value.byteLength
          done += value.byteLength
          report()
        }
      } catch {
        return false
      }
      if (got !== size) return false
      const type = res.headers.get('Content-Type')
      await cache.put(this.url(path), new Response(new Blob(chunks as BlobPart[]), type ? { headers: { 'Content-Type': type } } : undefined))
    }
    return true
  }

  /** Drop the files of every build but this one. */
  private async sweep(cache: Cache, info: EngineInfo) {
    const keep = new Map([
      [this.url('builds/'), buildOf(info)],
      [this.url('gamedata/'), info.gamedata],
    ])
    for (const req of await cache.keys()) {
      for (const [under, name] of keep) {
        if (req.url.startsWith(under) && req.url.slice(under.length).split('/')[0] !== name) await cache.delete(req)
      }
    }
  }

  /** Whether the service worker has kept the app itself: without it the page does not open offline. */
  private async appKept(): Promise<boolean> {
    // its install keeps the app's files before it takes the page
    const installed = navigator.serviceWorker?.ready
    if (installed) await Promise.race([installed, new Promise((resolve) => setTimeout(resolve, APP_WAIT_MS))])
    for (const name of await caches.keys()) {
      if (name.startsWith(APP_CACHE_PREFIX) && (await (await caches.open(name)).match('/'))) return true
    }
    return false
  }

  private async cache(): Promise<Cache | null> {
    return typeof caches === 'undefined' ? null : caches.open(ENGINE_CACHE)
  }

  private pointerUrl() {
    return this.url(`${this.channel}/engine.json`)
  }

  private url(path: string) {
    return new URL(path, this.base).href
  }
}
