import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import process from 'node:process'

const args = Object.fromEntries(process.argv.slice(2).map((arg) => {
  const [key, ...rest] = arg.replace(/^--/, '').split('=')
  return [key, rest.join('=')]
}))
const source = args.source ? path.resolve(args.source) : ''
const output = args.output ? path.resolve(args.output) : ''
const version = args.version
const channel = args.channel || 'staging'
const baseURL = (args.baseUrl || '').replace(/\/$/, '')

if (!source || !output || !version || !baseURL) {
  console.error('Usage: npm run release:prepare -- --source=<dir> --output=<dir> --version=<semver> --channel=<stable|staging> --baseUrl=<url>')
  process.exit(1)
}

if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/.test(version)) {
  throw new Error('version must be a SemVer value')
}
if (!['stable', 'staging'].includes(channel)) throw new Error('invalid channel')
const endpoint = new URL(baseURL)
if (endpoint.protocol !== 'https:' || endpoint.username || endpoint.password || endpoint.search || endpoint.hash) {
  throw new Error('baseUrl must be an HTTPS URL without credentials, query or fragment')
}
if (!fs.statSync(source).isDirectory()) throw new Error('source must be a directory')
if (fs.existsSync(output)) throw new Error('output must be a new directory; existing paths are never overwritten')

function walk(directory) {
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const value = path.join(directory, entry.name)
    return entry.isDirectory() ? walk(value) : [value]
  })
}

const files = walk(source)
function find(platform, predicate, label) {
  const matches = files.filter((file) => file.includes(platform) && predicate(path.basename(file)))
  if (matches.length !== 1) throw new Error(`${label}: expected one file, found ${matches.length}`)
  return matches[0]
}

const bundles = [
  { key: 'darwin-aarch64', platform: 'macos-aarch64', suffix: 'aarch64.app.tar.gz', test: (n) => n.endsWith('.app.tar.gz') },
  { key: 'darwin-x86_64', platform: 'macos-x86_64', suffix: 'x64.app.tar.gz', test: (n) => n.endsWith('.app.tar.gz') },
  { key: 'windows-x86_64', platform: 'windows-x86_64', suffix: 'x64-setup.exe', test: (n) => n.endsWith('-setup.exe') }
]
const downloads = [
  { key: 'darwin-aarch64', platform: 'macos-aarch64', suffix: 'aarch64.dmg', test: (n) => n.endsWith('.dmg') },
  { key: 'darwin-x86_64', platform: 'macos-x86_64', suffix: 'x64.dmg', test: (n) => n.endsWith('.dmg') }
]

fs.mkdirSync(output)
const platforms = {}
const checksums = []
const releasePrefix = `${channel}/${version}`

function copyReleaseFile(sourceFile, suffix) {
  const name = `String-AI-Launcher_${version}_${suffix}`
  const destination = path.join(output, name)
  fs.copyFileSync(sourceFile, destination)
  const digest = crypto.createHash('sha256').update(fs.readFileSync(destination)).digest('hex')
  checksums.push(`${digest}  ${name}`)
  return { name, destination, digest }
}

const manualDownloads = {}
for (const item of downloads) {
  const copied = copyReleaseFile(find(item.platform, item.test, item.suffix), item.suffix)
  manualDownloads[item.key] = {
    manual_url: `${baseURL}/${releasePrefix}/${copied.name}`,
    manual_size: fs.statSync(copied.destination).size,
    sha256: copied.digest
  }
}

for (const item of bundles) {
  const bundle = find(item.platform, item.test, item.suffix)
  const signature = `${bundle}.sig`
  if (!fs.existsSync(signature)) throw new Error(`missing signature for ${bundle}`)
  const copied = copyReleaseFile(bundle, item.suffix)
  copyReleaseFile(signature, `${item.suffix}.sig`)
  const manual = item.key === 'windows-x86_64'
    ? { manual_url: `${baseURL}/${releasePrefix}/${copied.name}`, manual_size: fs.statSync(copied.destination).size, sha256: copied.digest }
    : manualDownloads[item.key]
  platforms[item.key] = {
    signature: fs.readFileSync(signature, 'utf8').trim(),
    url: `${baseURL}/${releasePrefix}/${copied.name}`,
    size: fs.statSync(copied.destination).size,
    ...manual
  }
}

fs.writeFileSync(path.join(output, 'SHA256SUMS.txt'), `${checksums.join('\n')}\n`)
fs.writeFileSync(path.join(output, 'latest.json'), `${JSON.stringify({
  version,
  notes: args.notes || '',
  pub_date: new Date().toISOString(),
  platforms
}, null, 2)}\n`)
console.log(`Prepared ${Object.keys(platforms).length} updater targets in ${output}`)
