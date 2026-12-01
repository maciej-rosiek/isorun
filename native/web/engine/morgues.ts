import { fileKeys, profileOwns } from './channels.js'

/**
 * The morgue files a profile's games left on this device. Crawl writes one
 * as a game ends (end.cc, `morgue-<name>-<date>-<time>.txt`) into the
 * `morgue/` directory under its save directory (initfile.cc `reset_paths`),
 * and IDBFS keeps every file under its full path in the slot's database, so
 * they read without an engine.
 */
export interface DeviceMorgue {
  /** `morgue-Kai-20261025-153000.txt` */
  file: string
  text: string
}

const MORGUE_FILE = /\/morgue\/morgue-[^/]+-\d{8}-\d{6}\.txt$/

/** Every morgue of `profile`'s, in every slot it has played in, read whole. */
export async function profileMorgues(profile: string, idb: IDBFactory = indexedDB): Promise<DeviceMorgue[]> {
  const dbs = (await idb.databases()).map((d) => d.name ?? '').filter(profileOwns(profile))
  const found = await Promise.all(
    dbs.map(async (db) => {
      const paths = ((await fileKeys(idb, db)) ?? []).filter((k) => k.startsWith(db + '/morgue/') && MORGUE_FILE.test(k))
      const read = await Promise.all(paths.map(async (path) => ({ file: path.slice(path.lastIndexOf('/') + 1), text: await readSaveFile(db, path, idb) })))
      return read.filter((m): m is DeviceMorgue => m.text !== null)
    }),
  )
  return found.flat()
}

/**
 * A file in a save database, as text. Null when the database or the file is
 * not there, or cannot be read: a database is never opened before it is
 * known to exist, since opening one that is not would make it.
 */
export async function readSaveFile(db: string, path: string, idb: IDBFactory = indexedDB): Promise<string | null> {
  if (!(await idb.databases()).some((d) => d.name === db)) return null
  return new Promise((resolve) => {
    const req = idb.open(db)
    req.onerror = () => resolve(null)
    req.onsuccess = () => {
      const d = req.result
      if (!d.objectStoreNames.contains('FILE_DATA')) {
        d.close()
        return resolve(null)
      }
      const get = d.transaction('FILE_DATA').objectStore('FILE_DATA').get(path)
      get.onsuccess = () => {
        d.close()
        // IDBFS keeps a file as { timestamp, mode, contents }, its bytes a typed array (MEMFS's own: an Int8Array)
        const contents = (get.result as { contents?: unknown } | undefined)?.contents
        resolve(ArrayBuffer.isView(contents) ? new TextDecoder().decode(contents) : null)
      }
      get.onerror = () => {
        d.close()
        resolve(null)
      }
    }
  })
}

/** The morgue a game on this device names as it ends (client::engine `game_ended` `dump`: its path less `.txt`). */
export function readDump(dump: string, idb: IDBFactory = indexedDB): Promise<string | null> {
  const at = dump.indexOf('/morgue/')
  return at > 0 ? readSaveFile(dump.slice(0, at), dump + '.txt', idb) : Promise.resolve(null)
}
