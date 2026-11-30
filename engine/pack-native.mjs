// Packs a native engine folder (engine/native.sh's) for the desktop apps to
// download: the folder as one .tar.gz, and the pointer beside it that names
// it (the app's client/src/engine/native/store.rs reads both). The
// isorun-engine-native workflow publishes them on the prerelease
// engine-<channel>.
//
//   node engine/pack-native.mjs <engine dir> <channel> <target> <out dir>
//   node engine/pack-native.mjs --recipe
//
// Writes into <out dir>:
//   crawl-<channel>-<target>-<build>.tar.gz   the engine folder, its
//                                            engine.json naming the channel
//                                            and the build
//   engine-<target>.json                      {channel, build, version, commit,
//                                            gamedata, target, archive, size,
//                                            sha256, date}
//
// A build is crawl's commit (12 digits) and the recipe: what of engine/ goes
// into a native binary (recipe.mjs, and native.sh), so new patches are a new
// build of the same commit. --recipe prints the recipe alone (the workflow
// compares it with the live pointer before it builds).

import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { recipe } from './recipe.mjs'

const ENGINE = import.meta.dirname

export function nativeRecipe() {
  return createHash('sha256').update(recipe()).update('\0').update(readFileSync(join(ENGINE, 'native.sh'))).digest('hex').slice(0, 16)
}

if (process.argv[2] === '--recipe') {
  console.log(nativeRecipe())
  process.exit(0)
}

const [dir, channel, target, out] = process.argv.slice(2)
if (!out) {
  console.error('usage: node engine/pack-native.mjs <engine dir> <channel> <target> <out dir>')
  process.exit(1)
}

const info = JSON.parse(readFileSync(join(dir, 'engine.json'), 'utf8'))
const commit = info.commit
const build = `${commit.slice(0, 12)}-${nativeRecipe()}`
writeFileSync(join(dir, 'engine.json'), JSON.stringify({ ...info, channel, build, target }) + '\n')

mkdirSync(out, { recursive: true })
const archive = `crawl-${channel}-${target}-${build}.tar.gz`
const path = resolve(out, archive)
const tar = spawnSync('tar', ['--sort=name', '--owner=0', '--group=0', '--numeric-owner', '-czf', path, '-C', dir, '.'], { stdio: 'inherit' })
if (tar.status !== 0) process.exit(tar.status ?? 1)

const bytes = readFileSync(path)
const pointer = {
  channel,
  build,
  version: info.version,
  commit,
  gamedata: info.gamedata ?? commit,
  target,
  archive,
  size: statSync(path).size,
  sha256: createHash('sha256').update(bytes).digest('hex'),
  date: new Date().toISOString(),
}
writeFileSync(join(out, `engine-${target}.json`), JSON.stringify(pointer) + '\n')
console.log(`${channel} ${info.version} (${target}): ${archive}, ${pointer.size} bytes`)
