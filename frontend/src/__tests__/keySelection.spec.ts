import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { isAvailableKey, isKeyCompatible, matchingConfiguredKey } from '../keySelection'
import type { ClientStatus, KeySelectSummary } from '../bridge'

const key = { id: 9, status: 'active', purpose: 'api', is_hidden: false } as KeySelectSummary

describe('website key import boundary', () => {
  it('rejects hidden, inactive, WebChat and invalid selections', () => {
    for (const change of [{ id: 0 }, { is_hidden: true }, { status: 'revoked' }, { purpose: 'webchat' }]) {
      expect(isAvailableKey({ ...key, ...change })).toBe(false)
      expect(isKeyCompatible({ ...key, ...change }, 'codex')).toBe(false)
    }
  })

  it.each(['codex', 'codex_desktop', 'workbuddy_cn', 'claude_code'])('accepts ordinary keys for %s', (clientID) => {
    expect(isKeyCompatible(key, clientID)).toBe(true)
  })

  it.each(['claude_desktop', 'unknown'])('rejects unsupported client %s', (clientID) => {
    expect(isKeyCompatible(key, clientID)).toBe(false)
  })

  it('prefers the saved ID and never substitutes another key with a matching mask', () => {
    const saved = { ...key, masked_key: 'sk-abc...1234' }
    const client = { configured: true, configuredKeyId: 9, keyPreview: 'sk-a...1234' } as ClientStatus
    expect(matchingConfiguredKey([saved], client)).toEqual(saved)
    expect(matchingConfiguredKey([{ ...saved, id: 10 }], client)).toBeNull()
  })

  it('only matches a legacy preview when it is unique and the configuration is trustworthy', () => {
    const saved = { ...key, masked_key: 'sk-abc...1234' }
    const client = { configured: true, keyPreview: 'sk-a...1234' } as ClientStatus
    expect(matchingConfiguredKey([saved], client)).toEqual(saved)
    expect(matchingConfiguredKey([saved, { ...saved, id: 10 }], client)).toBeNull()
    for (const change of [{ configured: false }, { conflict: true }, { foreignURL: true }, { keyPreview: '****' }, { keyPreview: 'sk-a...4321' }]) {
      expect(matchingConfiguredKey([saved], { ...client, ...change })).toBeNull()
    }
  })

  it('has no creation, rotation, revocation or unselected-key IPC commands', () => {
    const bridge = Object.values(import.meta.glob('../bridge.ts', { eager: true, query: '?raw', import: 'default' }))[0] as string
    const native = readFileSync(resolve(process.cwd(), '../src-tauri/src/lib.rs'), 'utf8')
    expect(bridge).toBeTypeOf('string')
    expect(native).toBeTypeOf('string')
    for (const command of ['ensure_key', 'rotate_key', 'revoke_key', 'one_click_setup', 'one_click_setup_with_key']) {
      expect(bridge).not.toMatch(new RegExp(`["']${command}["']`))
      expect(native).not.toMatch(new RegExp(`async fn ${command}\\(`))
    }
    expect(native).not.toContain('save_launcher_secret')
  })
})
