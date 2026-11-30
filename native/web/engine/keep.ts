/**
 * The engine builds kept on this device, one a channel, so offline games play with no connection.
 *
 * Every file is kept in Cache Storage under the URL it is served at, and builds are served under
 * their commit and recipe (engine/pointer.mjs), so a new build downloads beside the one kept and
 * never mixes with it. A build is kept once every file of it is here: only then is its pointer
 * (`<channel>/engine.json`) put beside the files, which the page's service worker (sw.js) answers
 * with when the network does not, and the files no channel needs any more go. The service worker
 * also keeps the files a game fetches as it plays.
 *
 * A build comes down only when the player asks for it (the Offline versions screen), a file at a
 * time: a kept build stays what its channel plays until the player downloads the next one.
 */
import { CHANNELS, buildOf, type EngineInfo } from './channels.js'

/** The Cache Storage cache the builds are kept in; sw.js reads it by this name. */
export const ENGINE_CACHE = 'isorun-engine'
/** The caches sw.js keeps the app's own files in, one a version. */
const APP_CACHE_PREFIX = 'isorun-app-'
/** How long the service worker's install is waited for after a download. */
const APP_WAIT_MS = 10_000

/** A download that stopped short, and why, in the player's words. */
class Stopped extends Error {}

export class EngineKeeper {
  private readonly progressOf = new Map<string, number>()
  private readonly errorOf = new Map<string, string>()
  private readonly running = new Map<string, { info: EngineInfo; done: Promise<void> }>()

  /**
   * @param playable the builds the page may play from the network now (each channel's published
   * one): a sweep leaves their files, which the service worker kept as a game fetched them.
   */
  constructor(
    private readonly base: string,
    private readonly playable: () => EngineInfo[],
  ) {}

  /** Whether this browser can keep builds: Cache Storage is there on a secure page only. */
  static canKeep(): boolean {
    return typeof caches !== 'undefined'
  }

  /** The download of a channel under way, in percent. */
  progress(channel: string): number | null {
    return this.progressOf.get(channel) ?? null
  }

  /** Why a channel's last download stopped short. */
  error(channel: string): string | null {
    return this.errorOf.get(channel) ?? null
  }

  /** The pointer of the build kept for a channel. */
  async kept(channel: string): Promise<EngineInfo | null> {
    const cache = await this.cache()
    const hit = cache && (await cache.match(this.pointerUrl(channel)))
    return hit ? ((await hit.json()) as EngineInfo) : null
  }

  /** Bring `info`'s build down for its channel, unless it is kept already; one run a channel at a time. */
  keep(info: EngineInfo): Promise<void> {
    const running = this.running.get(info.channel)
    if (running) return running.done
    const done = this.run(info)
      .catch((e: unknown) => {
        this.errorOf.set(info.channel, e instanceof Stopped ? e.message : 'this browser would not keep it')
      })
      .finally(() => {
        this.running.delete(info.channel)
        this.progressOf.delete(info.channel)
      })
    this.running.set(info.channel, { info, done })
    return done
  }

  private async run(info: EngineInfo) {
    const cache = await this.cache()
    if (!cache) throw new Stopped('this page cannot keep files (it is not a secure page)')
    this.errorOf.delete(info.channel)
    const kept = await this.kept(info.channel)
    if (!kept || buildOf(kept) !== buildOf(info)) {
      await this.download(cache, info)
      await cache.put(this.pointerUrl(info.channel), new Response(JSON.stringify(info), { headers: { 'Content-Type': 'application/json' } }))
    }
    await this.sweep()
  }

  /** Every file of a build into the cache, a file at a time; throws where it stopped short. */
  private async download(cache: Cache, info: EngineInfo) {
    const total = info.files.reduce((n, [, size]) => n + size, 0) || 1
    let done = 0
    const missing: [string, number][] = []
    for (const [path, size] of info.files) {
      if (await cache.match(this.url(path))) done += size
      else missing.push([path, size])
    }
    const report = () => this.progressOf.set(info.channel, Math.min(99, Math.floor((done / total) * 100)))
    report()
    for (const [path, size] of missing) {
      let res: Response
      try {
        res = await fetch(this.url(path))
      } catch {
        throw new Stopped('the connection went')
      }
      if (!res.ok || !res.body) throw new Stopped(`the server has no ${path.split('/').pop()} (${res.status})`)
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
        throw new Stopped('the connection went')
      }
      if (got !== size) throw new Stopped(`${path.split('/').pop()} came cut off`)
      const type = res.headers.get('Content-Type')
      try {
        await cache.put(this.url(path), new Response(new Blob(chunks as BlobPart[]), type ? { headers: { 'Content-Type': type } } : undefined))
      } catch {
        throw new Stopped('no room for it on this device')
      }
    }
  }

  /**
   * Drop the files of every build no channel needs: not kept for a channel, not coming down, not
   * playable from the network now.
   */
  async sweep() {
    const cache = await this.cache()
    if (!cache) return
    const needed = [...this.playable(), ...[...this.running.values()].map((r) => r.info)]
    for (const channel of CHANNELS) {
      const kept = await this.kept(channel)
      if (kept) needed.push(kept)
    }
    const keep = [
      { under: this.url('builds/'), names: new Set(needed.map(buildOf)) },
      { under: this.url('gamedata/'), names: new Set(needed.map((i) => i.gamedata)) },
    ]
    for (const req of await cache.keys()) {
      for (const { under, names } of keep) {
        if (req.url.startsWith(under) && !names.has(req.url.slice(under.length).split('/')[0])) await cache.delete(req)
      }
    }
  }

  /**
   * Whether the service worker has kept the app itself: without it the page does not open with no
   * connection. `wait` gives a first install the time to finish.
   */
  async appKept(wait: boolean): Promise<boolean> {
    if (!EngineKeeper.canKeep()) return false
    // its install keeps the app's files before it takes the page
    const installed = wait ? navigator.serviceWorker?.ready : undefined
    if (installed) await Promise.race([installed, new Promise((resolve) => setTimeout(resolve, APP_WAIT_MS))])
    for (const name of await caches.keys()) {
      if (name.startsWith(APP_CACHE_PREFIX) && (await (await caches.open(name)).match('/'))) return true
    }
    return false
  }

  private async cache(): Promise<Cache | null> {
    return EngineKeeper.canKeep() ? caches.open(ENGINE_CACHE) : null
  }

  private pointerUrl(channel: string) {
    return this.url(`${channel}/engine.json`)
  }

  private url(path: string) {
    return new URL(path, this.base).href
  }
}
