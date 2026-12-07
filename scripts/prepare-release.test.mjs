import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'

const script = path.join(import.meta.dirname, 'prepare-release.mjs')
function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'launcher-release-test-'))
  t.after(() => fs.rmSync(root, { recursive: true, force: true }))
  const source = path.join(root, 'bundles')
  fs.mkdirSync(source)
  for (const platform of ['macos-aarch64', 'macos-x86_64', 'windows-x86_64']) {
    const dir = path.join(source, platform)
    fs.mkdirSync(dir)
    const bundle = platform.startsWith('macos') ? 'Launcher.app.tar.gz' : 'Launcher-setup.exe'
    fs.writeFileSync(path.join(dir, bundle), 'synthetic bundle')
    fs.writeFileSync(path.join(dir, bundle + '.sig'), 'synthetic signature')
    if (platform.startsWith('macos')) fs.writeFileSync(path.join(dir, 'Launcher.dmg'), 'synthetic dmg')
  }
  return { root, source, output: path.join(root, 'release') }
}
function run(f, overrides = {}) {
  const args = { source: f.source, output: f.output, version: '0.2.1', channel: 'staging', baseUrl: 'https://downloads.example.invalid', ...overrides }
  return spawnSync(process.execPath, [script, ...Object.entries(args).filter(([, v]) => v !== undefined).map(([k, v]) => '--' + k + '=' + v)], { cwd: f.root, encoding: 'utf8' })
}

test('missing paths and existing output never delete user files', t => {
  const f = fixture(t)
  const sentinel = path.join(f.root, 'keep.txt')
  fs.writeFileSync(sentinel, 'keep')
  for (const args of [{ output: undefined }, { source: undefined }, { output: f.root }, { output: f.source }]) {
    assert.notEqual(run(f, args).status, 0)
    assert.equal(fs.readFileSync(sentinel, 'utf8'), 'keep')
    assert.ok(fs.existsSync(f.source))
  }
})

test('rejects unsafe metadata before creating output', t => {
  const f = fixture(t)
  for (const args of [{ version: '../escape' }, { channel: 'other' }, { baseUrl: 'http://downloads.example.invalid' }]) {
    assert.notEqual(run(f, args).status, 0)
    assert.equal(fs.existsSync(f.output), false)
  }
})

test('prepares all targets and refuses to overwrite the result', t => {
  const f = fixture(t)
  const result = run(f)
  assert.equal(result.status, 0, result.stderr)
  const manifest = JSON.parse(fs.readFileSync(path.join(f.output, 'latest.json'), 'utf8'))
  assert.deepEqual(Object.keys(manifest.platforms).sort(), ['darwin-aarch64', 'darwin-x86_64', 'windows-x86_64'])
  assert.equal(manifest.version, '0.2.1')
  for (const value of Object.values(manifest.platforms)) {
    assert.ok(value.url.startsWith('https://downloads.example.invalid/staging/0.2.1/'))
    assert.equal(value.signature, 'synthetic signature')
  }
  assert.notEqual(run(f).status, 0)
})
