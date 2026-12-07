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

for (const file of ['package.json', 'frontend/package.json']) {
  updateJSON(file, (value) => { value.version = version })
}

for (const file of ['package-lock.json', 'frontend/package-lock.json']) {
  updateJSON(file, (value) => {
    value.version = version
    if (value.packages?.['']) value.packages[''].version = version
  })
}

const cargoTomlPath = path.join(root, 'src-tauri/Cargo.toml')
const cargoToml = fs.readFileSync(cargoTomlPath, 'utf8')
const updatedCargoToml = cargoToml.replace(
  /(\[package\][\s\S]*?\r?\nversion\s*=\s*)"[^"]+"/,
  `$1"${version}"`
)
if (updatedCargoToml === cargoToml) throw new Error('Cargo.toml package version was not found')
fs.writeFileSync(cargoTomlPath, updatedCargoToml)

const cargoLockPath = path.join(root, 'src-tauri/Cargo.lock')
const cargoLock = fs.readFileSync(cargoLockPath, 'utf8')
const updatedCargoLock = cargoLock.replace(
  /(\[\[package\]\]\r?\nname = "string-ai-launcher"\r?\nversion = )"[^"]+"/,
  `$1"${version}"`
)
if (updatedCargoLock === cargoLock) throw new Error('Cargo.lock launcher package version was not found')
fs.writeFileSync(cargoLockPath, updatedCargoLock)

updateJSON('src-tauri/tauri.conf.json', (value) => { value.version = version })

const discovered = [
  JSON.parse(fs.readFileSync(path.join(root, 'package.json'))).version,
  JSON.parse(fs.readFileSync(path.join(root, 'frontend/package.json'))).version,
  JSON.parse(fs.readFileSync(path.join(root, 'src-tauri/tauri.conf.json'))).version,
  /\[package\][\s\S]*?\r?\nversion\s*=\s*"([^"]+)"/.exec(fs.readFileSync(cargoTomlPath, 'utf8'))?.[1]
]
if (discovered.some((value) => value !== version)) throw new Error('version synchronization failed')
console.log(`String AI Launcher version set to ${version}`)
