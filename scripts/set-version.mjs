import fs from 'node:fs'
import path from 'node:path'
import process from 'node:process'

const root = path.resolve(import.meta.dirname, '..')
const version = process.argv[2]
const semver = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/

if (!version || !semver.test(version)) {
  console.error('Usage: npm run release:version -- <semver>')
  process.exit(1)
}

function updateJSON(relativePath, mutate) {
  const file = path.join(root, relativePath)
  const value = JSON.parse(fs.readFileSync(file, 'utf8'))
  mutate(value)
  fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`)
}

// Validate both Cargo entries before changing any version, including on retries.
function cargoUpdate(file, pattern) {
  const filename = path.join(root, file)
  const text = fs.readFileSync(filename, 'utf8')
  if (!pattern.test(text)) throw new Error(`${file} launcher package version was not found`)
  return () => fs.writeFileSync(filename, text.replace(pattern, `$1"${version}"`))
}

const writeManifest = cargoUpdate('src-tauri/Cargo.toml', /^(\[package\][^[]*?\r?\nversion\s*=\s*)"[^"]+"/m)
const writeLock = cargoUpdate('src-tauri/Cargo.lock', /^(\[\[package\]\]\r?\nname = "string-ai-launcher"\r?\nversion = )"[^"]+"/m)

for (const file of ['package.json', 'frontend/package.json']) {
  updateJSON(file, (value) => { value.version = version })
}

for (const file of ['package-lock.json', 'frontend/package-lock.json']) {
  updateJSON(file, (value) => {
    value.version = version
    if (value.packages?.['']) value.packages[''].version = version
  })
}

writeManifest()
writeLock()

updateJSON('src-tauri/tauri.conf.json', (value) => { value.version = version })

const discovered = [
  JSON.parse(fs.readFileSync(path.join(root, 'package.json'))).version,
  JSON.parse(fs.readFileSync(path.join(root, 'frontend/package.json'))).version,
  JSON.parse(fs.readFileSync(path.join(root, 'src-tauri/tauri.conf.json'))).version,
  /\[package\][\s\S]*?\r?\nversion\s*=\s*"([^"]+)"/.exec(fs.readFileSync(path.join(root, 'src-tauri/Cargo.toml'), 'utf8'))?.[1]
]
if (discovered.some((value) => value !== version)) throw new Error('version synchronization failed')
console.log(`String AI Launcher version set to ${version}`)
