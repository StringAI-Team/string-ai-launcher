import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { invoke } from '@tauri-apps/api/core'
import ResourcesView from '../components/ResourcesView.vue'
import AppSelect from '../components/AppSelect.vue'
import { i18n } from '../i18n'
import type { ResourceSummary } from '../bridge'
import english from '../i18n/locales/resources.en.json'
import chinese from '../i18n/locales/resources.zh-CN.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
const native = vi.mocked(invoke)
enableAutoUnmount(afterEach)
const base: ResourceSummary = { id: 'local-mcp', groupId: 'local-mcp', name: 'filesystem', client: 'Codex', kind: 'mcp', category: 'general', source: 'local', path: '.codex/config.toml', enabled: true, installed: true, content: 'stdio\nnpx', description: '', version: '', author: '', bytes: 10 }
const stringMcp: ResourceSummary = { ...base, id: 'string-mcp', groupId: 'string-image', name: 'stringai_image', source: 'string', installed: false, enabled: false, category: 'image', content: 'HTTP\nhttps://mcp.string.ink/mcp' }
const claudeMcp: ResourceSummary = { ...stringMcp, id: 'claude-mcp', name: 'stringai-image', client: 'Claude CLI', path: '.claude.json' }
const skill: ResourceSummary = { ...base, id: 'review', kind: 'skills', name: 'code-review', category: 'development', content: '# Review\n<script>alert(1)</script>', description: 'Review changes', path: '.codex/skills/review/SKILL.md' }
const prompt: ResourceSummary = { ...base, id: 'prompt', kind: 'prompts', name: 'writing', client: 'Claude CLI', content: 'Write clearly', path: '.claude/commands/writing.md' }
const options = { attachTo: document.body, global: { plugins: [i18n], stubs: { teleport: true } } }

beforeEach(() => {
  Object.defineProperty(window, '__TAURI_INTERNALS__', { value: {}, configurable: true })
  i18n.global.locale.value = 'en'
  native.mockReset()
  native.mockImplementation(async command => {
    if (command === 'list_resources') return [base, stringMcp, skill, prompt]
    throw new Error(String(command))
  })
})

describe('resource manager', () => {
  it.each(['en', 'zh-CN'] as const)('omits redundant built-in MCP copy in %s', async locale => {
    i18n.global.locale.value = locale
    native.mockImplementation(async command => command === 'list_resources' ? [stringMcp] : { keys: [] })
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    expect(wrapper.find('.resource-detail h2').text()).toBe('stringai-image')
    expect(wrapper.find('.resource-detail .description').exists()).toBe(false)
    expect(wrapper.find('.resource-content').text()).toContain('https://mcp.string.ink/mcp')
    await wrapper.find('.resource-install .btn-secondary').trigger('click')
    await flushPromises()
    expect(wrapper.find('.credential-notice').text()).toBe(locale === 'en'
      ? 'Backups may contain API keys; keep them private.'
      : '备份可能包含密钥，请勿分享。')
  })

  it.each(['local', 'string'] as const)('preserves the actual description of a %s skill', async source => {
    native.mockResolvedValue([{ ...skill, source }])
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    await wrapper.findAll('.resource-tabs button')[1].trigger('click')
    expect(wrapper.find('.resource-detail .description').text()).toBe(skill.description)
  })

  it('groups resources by type with counts and displays escaped details', async () => {
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(2)
    expect(wrapper.find('.resource-detail h2').text()).toBe('filesystem')
    await wrapper.findAll('.resource-tabs button')[1].trigger('click')
    expect(wrapper.findAll('.resource-row')).toHaveLength(1)
    expect(wrapper.find('.resource-content').text()).toContain('<script>alert(1)</script>')
    expect(wrapper.find('.resource-content script').exists()).toBe(false)
    await wrapper.findAll('.resource-tabs button')[2].trigger('click')
    expect(wrapper.find('.resource-detail').text()).toContain('Write clearly')
  })

  it('filters by source, category, client and search while updating selected details', async () => {
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    wrapper.findAllComponents(AppSelect)[2].vm.$emit('update:modelValue', 'string')
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(1)
    expect(wrapper.find('.resource-detail h2').text()).toBe('stringai-image')
    await wrapper.find('input[type=search]').setValue('missing')
    expect(wrapper.text()).toContain('No matching resources')
    expect(wrapper.find('.resource-detail').exists()).toBe(false)
    await wrapper.find('input[type=search]').setValue('')
    wrapper.findAllComponents(AppSelect)[1].vm.$emit('update:modelValue', 'general')
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(0)
  })

  it('waits for native success, prevents duplicate toggles and retains state on failure', async () => {
    let reject: (e: unknown) => void = () => {}
    native.mockImplementation(async command => {
      if (command === 'list_resources') return [base]
      return await new Promise((_, failure) => { reject = failure })
    })
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    await wrapper.find('.resource-list [role=switch]').trigger('click')
    expect(wrapper.find('.resource-list [role=switch]').attributes('aria-checked')).toBe('true')
    expect(wrapper.find('.resource-list [role=switch]').attributes('disabled')).toBeDefined()
    expect(native).toHaveBeenCalledWith('set_resource_enabled', { id: base.id, enabled: false })
    reject({ code: 'RESOURCE_CONFLICT' })
    await flushPromises()
    expect(wrapper.find('[role=alert]').text()).toContain('Nothing was overwritten')
    expect(wrapper.find('.resource-list [role=switch]').attributes('aria-checked')).toBe('true')
    native.mockResolvedValue({ ...base, enabled: false })
    await wrapper.find('.resource-list [role=switch]').trigger('click')
    await flushPromises()
    expect(wrapper.find('.resource-list [role=switch]').attributes('aria-checked')).toBe('false')
    expect(wrapper.find('[role=status]').text()).toContain('Restart the client')
  })

  it('adds String MCP using only the selected ordinary key ID', async () => {
    const key = { id: 7, name: 'Image key', masked_key: 'sk-...1234', purpose: 'api', status: 'active', is_hidden: false, auto_managed: false }
    native.mockImplementation(async command => {
      if (command === 'list_resources') return [stringMcp]
      if (command === 'get_keys') return { keys: [key, { ...key, id: 8, purpose: 'launcher' }, { ...key, id: 9, is_hidden: true }, { ...key, id: 10, status: 'revoked' }] }
      if (command === 'install_string_mcp') return { ...stringMcp, installed: true, enabled: true }
      throw new Error(String(command))
    })
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    await wrapper.find('.resource-install .btn-secondary').trigger('click')
    await flushPromises()
    const select = wrapper.find('.resource-detail').findComponent(AppSelect)
    expect(select.props('options')).toEqual([{ value: '7', label: 'Image key · sk-...1234' }])
    expect(wrapper.find('.install-submit').attributes('disabled')).toBeDefined()
    select.vm.$emit('update:modelValue', '7')
    await flushPromises()
    await wrapper.find('.install-submit').trigger('click')
    await flushPromises()
    expect(native).toHaveBeenCalledWith('install_string_mcp', { client: 'Codex', keyId: 7 })
    expect(wrapper.find('.resource-detail [role=switch]').attributes('aria-checked')).toBe('true')
    expect(wrapper.find('.resource-install').text()).toContain('Change key')
  })

  it('offers the main-site action when no ordinary keys exist', async () => {
    native.mockImplementation(async command => command === 'list_resources' ? [stringMcp] : { keys: [] })
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    await wrapper.find('.resource-install .btn-secondary').trigger('click')
    await flushPromises()
    expect(wrapper.find('.resource-install').text()).toContain('Create a key on website')
    expect(wrapper.find('.install-submit').attributes('disabled')).toBeDefined()
  })

  it('clears stale resource state when refresh fails and supports both locales', async () => {
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    native.mockRejectedValue(new Error('read error'))
    await wrapper.find('[aria-label=Refresh]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[role=switch]')).toHaveLength(0)
    expect(wrapper.find('[role=alert]').text()).toContain('Could not read')
    expect(Object.keys(english).sort()).toEqual(Object.keys(chinese).sort())
    expect(Object.keys(english.categories).sort()).toEqual(Object.keys(chinese.categories).sort())
  })

  it('merges String MCP aliases and counts one resource while retaining both add targets', async () => {
    native.mockResolvedValue([stringMcp, claudeMcp])
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(1)
    expect(wrapper.find('.resource-tabs small').text()).toBe('1')
    expect(wrapper.find('.resource-pick strong').text()).toBe('stringai-image')
    expect(wrapper.findAll('.resource-client')).toHaveLength(2)
    expect(wrapper.findAll('.resource-content')).toHaveLength(1)
    expect(wrapper.find('.resource-detail').text()).toContain('Add to Codex')
    expect(wrapper.find('.resource-detail').text()).toContain('Add to Claude CLI')
    for (const query of ['stringai_image', 'stringai-image', '.claude.json', 'Codex']) {
      await wrapper.find('input[type=search]').setValue(query)
      expect(wrapper.findAll('.resource-row')).toHaveLength(1)
      expect(wrapper.findAll('.resource-client')).toHaveLength(2)
    }
    await wrapper.find('input[type=search]').setValue('')
    wrapper.findAllComponents(AppSelect)[0].vm.$emit('update:modelValue', 'Claude CLI')
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(1)
    expect(wrapper.findAll('.resource-client')).toHaveLength(2)
  })

  it('installs only the chosen client and preserves the other client state and key selection', async () => {
    let finish: (item: ResourceSummary) => void = () => {}
    native.mockImplementation(async command => {
      if (command === 'list_resources') return [stringMcp, claudeMcp]
      if (command === 'get_keys') return { keys: [{ id: 7, name: 'Image key', masked_key: 'sk-...1234', purpose: 'api', status: 'active' }] }
      if (command === 'install_string_mcp') return new Promise(resolve => { finish = resolve })
      throw new Error(String(command))
    })
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    const codex = wrapper.find('.resource-client[aria-label="Codex"]')
    const claude = wrapper.find('.resource-client[aria-label="Claude CLI"]')
    await codex.find('.btn-secondary').trigger('click')
    await claude.find('.btn-secondary').trigger('click')
    await flushPromises()
    claude.findComponent(AppSelect).vm.$emit('update:modelValue', '7')
    await flushPromises()
    expect(codex.find('.install-submit').attributes('disabled')).toBeDefined()
    await claude.find('.install-submit').trigger('click')
    expect(native).toHaveBeenCalledWith('install_string_mcp', { client: 'Claude CLI', keyId: 7 })
    expect(codex.findComponent(AppSelect).props('disabled')).toBe(true)
    expect(wrapper.find('.resource-pick').attributes('disabled')).toBeDefined()
    finish({ ...claudeMcp, installed: true, enabled: true })
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(1)
    expect(claude.find('[role=switch]').attributes('aria-checked')).toBe('true')
    expect(codex.find('[role=switch]').exists()).toBe(false)
    expect(codex.findComponent(AppSelect).props('modelValue')).toBeNull()
    expect(wrapper.find('.resource-uninstalled').text()).toBe('1/2 enabled')
  })

  it('toggles only the requested client and retains both states on a failed update', async () => {
    native.mockResolvedValue([{ ...stringMcp, installed: true, enabled: true }, { ...claudeMcp, installed: true, enabled: true }])
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    expect(wrapper.find('.resource-list [role=switch]').exists()).toBe(false)
    native.mockRejectedValue({ code: 'RESOURCE_CONFLICT' })
    const claudeSwitch = wrapper.find('.resource-client[aria-label="Claude CLI"] [role=switch]')
    await claudeSwitch.trigger('click')
    await flushPromises()
    expect(wrapper.findAll('.resource-detail [aria-checked=true]')).toHaveLength(2)
    expect(wrapper.find('[role=alert]').text()).toContain('Nothing was overwritten')
    native.mockResolvedValue({ ...claudeMcp, installed: true, enabled: false })
    await claudeSwitch.trigger('click')
    await flushPromises()
    expect(native).toHaveBeenLastCalledWith('set_resource_enabled', { id: 'claude-mcp', enabled: false })
    expect(claudeSwitch.attributes('aria-checked')).toBe('false')
    expect(wrapper.find('.resource-client[aria-label="Codex"] [role=switch]').attributes('aria-checked')).toBe('true')
  })

  it('uses native identities instead of merging matching redacted connection summaries', async () => {
    native.mockResolvedValue([base, { ...base, id: 'different', groupId: 'different', client: 'Claude CLI' }])
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(2)
    native.mockResolvedValue([base, { ...base, id: 'same', client: 'Claude CLI' }])
    await wrapper.find('[aria-label=Refresh]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('.resource-row')).toHaveLength(1)
    expect(wrapper.findAll('.resource-client')).toHaveLength(2)
  })

  it('keeps same-name skills and prompts as separate definitions', async () => {
    native.mockResolvedValue([skill, { ...skill, id: 'claude-skill', client: 'Claude CLI' }, prompt, { ...prompt, id: 'codex-prompt', client: 'Codex' }])
    const wrapper = mount(ResourcesView, options)
    await flushPromises()
    for (const index of [1, 2]) {
      await wrapper.findAll('.resource-tabs button')[index].trigger('click')
      expect(wrapper.findAll('.resource-row')).toHaveLength(2)
    }
  })
})
