import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { clientName, orderedClients, preferredGuideClient } from '../clientPresentation'
import type { ClientStatus } from '../bridge'
import MainView from '../components/MainView.vue'
import HomeView from '../components/HomeView.vue'
import SetupGuide from '../components/SetupGuide.vue'
import { i18n } from '../i18n'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
enableAutoUnmount(afterEach)
const call = vi.mocked(invoke)
const options = { global: { plugins: [i18n], stubs: { teleport: true } } }
const cli = { id: 'codex', name: 'Codex CLI', kind: 'cli', enabled: true, installed: true, status: 'stable' } as ClientStatus
const desktop = { ...cli, id: 'codex_desktop', name: 'Codex Desktop', kind: 'desktop' }
const buddy = { ...desktop, id: 'workbuddy_cn', name: 'WorkBuddyCN' }
const claude = { ...desktop, id: 'claude_desktop', name: 'Claude Desktop', kind: 'coming_soon', status: 'coming_soon', enabled: false, installed: false }
const claudeCli = { ...cli, id: 'claude_code', name: 'Claude CLI' }
let clients: ClientStatus[]

beforeEach(() => {
  clients = [cli, desktop, buddy, claudeCli, claude]
  localStorage.clear()
  i18n.global.locale.value = 'en'
  Object.defineProperty(window, '__TAURI_INTERNALS__', { value: {}, configurable: true })
  call.mockReset()
  vi.mocked(listen).mockResolvedValue(() => {})
  call.mockImplementation(async (command, args) => {
    if (command === 'get_clients') return clients
    if (command === 'get_client') return clients.find(client => client.id === (args as { clientId: string }).clientId)
    if (command === 'get_profile') return { user: { username: 'Layout test', email: 'test@example.invalid' } }
    if (command === 'get_keys') return { keys: [{ id: 9, name: 'Test key', status: 'active', masked_key: 'sk-...1234', is_hidden: false }] }
    return {}
  })
})
afterEach(() => vi.restoreAllMocks())

describe('desktop-first clients', () => {
  it('sorts a copy, keeps unknown clients, and does not change identifiers', () => {
    const original = [...clients]
    expect(orderedClients(clients).map(client => client.id)).toEqual(['codex_desktop', 'workbuddy_cn', 'claude_desktop', 'codex', 'claude_code'])
    expect(clients).toEqual(original)
    expect(orderedClients([...clients, { ...desktop, id: 'new-app' }, { ...cli, id: 'new-cli' }]).map(client => client.id))
      .toEqual(['codex_desktop', 'workbuddy_cn', 'claude_desktop', 'new-app', 'codex', 'claude_code', 'new-cli'])
  })

  it.each(['en', 'zh-CN'] as const)('localizes the desktop display name and descriptions (%s)', async locale => {
    i18n.global.locale.value = locale
    const wrapper = mount(MainView, { ...options, props: { installMsg: '' } })
    await flushPromises()
    expect(wrapper.findAll('.client-card').map(card => card.attributes('data-client-id'))).toEqual(['codex_desktop', 'workbuddy_cn', 'claude_desktop', 'codex', 'claude_code'])
    expect(wrapper.get('.client-name').text()).toBe(locale === 'en' ? 'ChatGPT Desktop' : 'ChatGPT 桌面端')
    expect(wrapper.findAll('.client-summary')).toHaveLength(5)
    expect(wrapper.text()).not.toContain('experience.clients.')
    expect(clientName(cli)).toBe('Codex CLI')
    expect(wrapper.getComponent(SetupGuide).props('description')).toBe('experience.guide.desktopFirst')
    expect(wrapper.getComponent(SetupGuide).text()).toContain(locale === 'en' ? 'Choose client' : '选择客户端')
    const selector = wrapper.getComponent(SetupGuide).props('targetSelector')
    expect(wrapper.get(selector).element.closest('[data-client-id]')?.getAttribute('data-client-id')).toBe('codex_desktop')
    await wrapper.get('[data-client-id="codex"] [data-tour-action="configure"]').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('get_client', { clientId: 'codex' })
    expect(wrapper.get('.setup-modal h3').text()).toContain('Codex CLI')
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id' || command === 'run_tool_action')).toBe(false)
  })

  it('recommends installing the desktop app before an already-installed CLI without executing it', async () => {
    clients = [cli, { ...desktop, installed: false, installable: true }]
    const wrapper = mount(MainView, { ...options, props: { installMsg: '' } })
    await flushPromises()
    const guide = wrapper.getComponent(SetupGuide)
    expect(guide.props('description')).toBe('experience.guide.installFirst')
    expect(wrapper.get(guide.props('targetSelector')).attributes('data-tour-action')).toBe('install')
    expect(call.mock.calls.map(([command]) => command)).not.toContain('plan_tool_action')
  })

  it('does not recommend coming-soon, conflicting or unavailable installed clients', () => {
    expect(preferredGuideClient([{ ...desktop, enabled: false }, claude, buddy, cli])?.client.id).toBe('workbuddy_cn')
    expect(preferredGuideClient([{ ...desktop, conflict: true }, cli])?.client.id).toBe('codex')
    expect(preferredGuideClient([{ ...desktop, enabled: false }, claude])).toBeNull()
    expect(preferredGuideClient([])).toBeNull()
    expect(preferredGuideClient([{ ...desktop, installed: false, website: 'https://example.invalid/app' }])?.action).toBe('download')
  })

  it('keeps the desktop recommendation and saved key when the catalog arrives CLI-first', async () => {
    clients = [cli, { ...desktop, configured: true, configuredKeyId: 9, keyPreview: 'sk-...1234' }]
    const wrapper = mount(MainView, { ...options, props: { installMsg: '' } })
    await flushPromises()
    const selector = wrapper.getComponent(SetupGuide).props('targetSelector')
    await wrapper.get(selector).trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('get_client', { clientId: 'codex_desktop' })
    expect(wrapper.get('.setup-modal h3').text()).toContain('ChatGPT Desktop')
    expect(wrapper.get('.setup-current-key').text()).toContain('Test key')
    expect(call.mock.calls.map(([command]) => command)).not.toContain('one_click_setup_with_key_id')
  })

  it('uses the same desktop-first names and order in the key import selector', async () => {
    localStorage.setItem('stringai.launcher.wizard.seen', 'true')
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    await wrapper.get('.key-configure-button').trigger('click')
    await flushPromises()
    expect(wrapper.getComponent({ name: 'AppSelect' }).props('options')).toEqual([
      { value: 'codex_desktop', label: 'ChatGPT Desktop' },
      { value: 'workbuddy_cn', label: 'WorkBuddyCN' },
      { value: 'codex', label: 'Codex CLI' },
      { value: 'claude_code', label: 'Claude CLI' },
    ])
  })
})
