// Writes the app's files into the build's sw.js (in place of its `const SHELL = null`): every
// file the page needs to start and play, as the paths it asks for, and their version, a hash of
// their contents. The page itself is kept as `/`; the Steam art (only the documents link it),
// `_headers` and sw.js itself are not kept.
//
//   node native/web/shell.mjs <out dir>
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { join, relative, sep } from 'node:path'

const out = process.argv[2]
const SKIP = new Set(['sw.js', '_headers', 'index.html'])

function walk(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    return statSync(path).isDirectory() ? walk(path) : [path]
  })
}

const files = walk(out)
  .map((path) => relative(out, path).split(sep).join('/'))
  .filter((path) => !SKIP.has(path) && !path.startsWith('steam/'))
  .sort()
const hash = createHash('sha256')
for (const path of ['index.html', ...files]) hash.update(path).update(readFileSync(join(out, path)))
const shell = { version: hash.digest('hex').slice(0, 12), files: ['/', ...files.map((f) => `/${f}`)] }

const sw = join(out, 'sw.js')
const template = readFileSync(sw, 'utf8')
if (!template.includes('const SHELL = null')) throw new Error(`${sw} has no SHELL to fill`)
writeFileSync(sw, template.replace('const SHELL = null', `const SHELL = ${JSON.stringify(shell)}`))
console.log(`sw.js keeps ${shell.files.length} files (version ${shell.version})`)
