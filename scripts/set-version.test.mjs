import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'

const manifests = ['package.json', 'frontend/package.json', 'package-lock.json',
  'frontend/package-lock.json', 'src-tauri/tauri.conf.json']
const files = [...manifests, 'src-tauri/Cargo.toml', 'src-tauri/Cargo.lock']
const version = '8.0.0-staging.12'

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'launcher-version-'))
  t.after(() => fs.rmSync(root, { recursive: true, force: true }))
  for (const file of [...files, 'scripts/set-version.mjs']) {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true })
    fs.copyFileSync(path.resolve(import.meta.dirname, '..', file), path.join(root, file))
  }
  const read = file => fs.readFileSync(path.join(root, file), 'utf8')
  const run = () => spawnSync(process.execPath, ['scripts/set-version.mjs', version], { cwd: root, encoding: 'utf8' })
  return { root, read, run }
}

test('synchronizes all versions and permits identical retries', t => {
  const { read, run } = fixture(t)
  const first = run()
  assert.equal(first.status, 0, first.stderr)
  for (const file of manifests) {
    const data = JSON.parse(read(file))
    assert.equal(data.version, version)
    if (file.endsWith('package-lock.json')) assert.equal(data.packages[''].version, version)
  }
  for (const file of ['src-tauri/Cargo.toml', 'src-tauri/Cargo.lock']) {
    assert.ok(read(file).replaceAll('\r\n', '\n').includes(`name = "string-ai-launcher"\nversion = "${version}"`))
  }
  const before = files.map(read)
  const retry = run()
  assert.equal(retry.status, 0, retry.stderr)
  assert.deepEqual(files.map(read), before)
})

test('a missing launcher entry in Cargo.lock stops before changing manifests', t => {
  const { root, read, run } = fixture(t)
  fs.writeFileSync(path.join(root, 'src-tauri/Cargo.lock'), '[[package]]\nname = "other"\nversion = "1.0.0"\n')
  const before = files.map(read)
  const result = run()
  assert.notEqual(result.status, 0)
  assert.match(result.stderr, /Cargo\.lock/)
  assert.deepEqual(files.map(read), before)
})
