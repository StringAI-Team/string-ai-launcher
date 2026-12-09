import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { invoke } from '@tauri-apps/api/core'
import HomeView from '../components/HomeView.vue'
import ConnectionCheck from '../components/ConnectionCheck.vue'
import ClientAvailability from '../components/ClientAvailability.vue'
import KeyActions from '../components/KeyActions.vue'
import MainView from '../components/MainView.vue'
import SettingsSheet from '../components/SettingsSheet.vue'
import { accountName } from '../accountName'
import { i18n } from '../i18n'
import { errorText, type ClientStatus } from '../bridge'
import { resolveSiteConfirmation, siteConfirmation } from '../siteNavigation'
import english from '../i18n/locales/experience.en.json'
import chinese from '../i18n/locales/experience.zh-CN.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
const mockInvoke = vi.mocked(invoke)
const options = { attachTo: document.body, global: { plugins: [i18n], stubs: { teleport: true } } }
enableAutoUnmount(afterEach)
const key = { id: 9, name: 'Development', status: 'active', masked_key: 'sk-...1234', is_hidden: false }
const client = { id: 'codex', name: 'Codex CLI', enabled: true, installed: true } as ClientStatus

beforeEach(() => {
  resolveSiteConfirmation(false)
  Object.defineProperty(window, '__TAURI_INTERNALS__', { value: {}, configurable: true })
  localStorage.clear()
  i18n.global.locale.value = 'en'
  mockInvoke.mockReset()
})

describe('launcher experience', () => {
  it('does not show a default-route warning when selected-key clients are available', () => {
    const clients = [{
      id: 'claude_code',
      name: 'Claude CLI',
      installed: true,
      enabled: true,
      status: 'stable',
    }, {
      id: 'codex_desktop',
      name: 'Codex Desktop',
      installed: true,
      enabled: true,
      status: 'stable',
    }] as ClientStatus[]
    const wrapper = mount(ClientAvailability, { ...options, props: { clients } })

    expect(wrapper.find('[role=status]').exists()).toBe(false)
  })
  it('offers website key management only and requires confirmation before opening', async () => {
    mockInvoke.mockResolvedValue(undefined)
    const wrapper = mount(KeyActions, { ...options, props: { empty: true } })
    expect(wrapper.text()).toContain('Create a key on website')
    expect(wrapper.text()).not.toContain('Create default key')
    expect(wrapper.find('[role=status]').text()).toContain('return and refresh')
    await wrapper.findAll('button')[0].trigger('click')
    expect(siteConfirmation.value).toBe('keys')
    expect(mockInvoke).not.toHaveBeenCalled()
    resolveSiteConfirmation(false)
    await flushPromises()
    expect(mockInvoke).not.toHaveBeenCalled()
    await wrapper.findAll('button')[0].trigger('click')
    resolveSiteConfirmation(true)
    await flushPromises()
    expect(mockInvoke).toHaveBeenCalledTimes(1)
    expect(mockInvoke).toHaveBeenCalledWith('open_key_management_page')
    await wrapper.find('.btn-ghost').trigger('click')
    expect(wrapper.emitted('refresh')).toHaveLength(1)
    wrapper.unmount()
  })

  it('manual refresh synchronizes account and active-key count', async () => {
    let name = 'First user'
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_profile') return { user: { username: name, email: 'test@example.invalid' }, routing: {} }
      if (command === 'get_keys') return { keys: [key, { ...key, id: 10, status: 'revoked' }] }
      throw new Error(String(command))
    })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    expect(wrapper.text()).toContain('First user')
    expect(wrapper.find('.metric-value').text()).toBe('1')
    name = 'Updated user'
    await wrapper.find('[aria-label="Refresh account and available keys"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Updated user')
    expect(mockInvoke.mock.calls.filter(([command]) => command === 'get_keys')).toHaveLength(2)
    wrapper.unmount()
  })

  it.each(['en', 'zh-CN'])('explains output exhaustion without claiming key rejection (%s)', async (locale) => {
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_connection_models') return ['model-a']
      throw { code: 'CONNECTION_OUTPUT_LIMIT', message: 'internal details' }
    })
    const previous = i18n.global.locale.value
    i18n.global.locale.value = locale as 'en' | 'zh-CN'
    const wrapper = mount(ConnectionCheck, { ...options, props: { clientId: 'codex' } })
    await flushPromises()
    await wrapper.find('.btn-primary').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain(i18n.global.t('experience.connection.errors.CONNECTION_OUTPUT_LIMIT'))
    expect(wrapper.text()).not.toContain('internal details')
    expect(wrapper.emitted('passed')).toBeUndefined()
    expect(mockInvoke.mock.calls.filter(([command]) => command === 'test_connection')).toHaveLength(1)
    wrapper.unmount()
    i18n.global.locale.value = previous
  })

  it('model discovery is not presented as a successful connection', async () => {
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_connection_models') return ['model-a']
      throw { code: 'CONNECTION_AUTH', message: 'redacted' }
    })
    const wrapper = mount(ConnectionCheck, { ...options, props: { clientId: 'codex' } })
    await flushPromises()
    expect(wrapper.find('.check-success').exists()).toBe(false)
    await wrapper.find('.btn-primary').trigger('click')
    await flushPromises()
    expect(mockInvoke).toHaveBeenCalledWith('test_connection', { clientId: 'codex', model: 'model-a' })
    expect(wrapper.text()).toContain('The key was rejected')
    expect(wrapper.emitted('passed')).toBeUndefined()
    wrapper.unmount()
  })

  it('omits service accounting and routing metadata from the account view', async () => {
    mockInvoke.mockImplementation(async (command) => command === 'get_keys'
      ? { keys: [{ ...key, group: { name: 'private-routing', platform: 'private-platform' } }] }
      : { user: { username: 'Tester', balance: '9876543', email: 'test@example.invalid' }, routing: {} })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    expect(wrapper.text()).not.toContain('9876543')
    expect(wrapper.text()).not.toContain('private-routing')
    expect(wrapper.text()).not.toContain('private-platform')
    expect(wrapper.findAll('.metric-value')).toHaveLength(1)
  })

  it('keeps key toolbar styling separate from individual key actions', async () => {
    mockInvoke.mockImplementation(async (command) => command === 'get_keys'
      ? { keys: [key] }
      : { user: { username: 'Tester', email: 'test@example.invalid' }, routing: {} })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    expect(wrapper.find('.keys-section > .keys-toolbar').exists()).toBe(true)
    expect(wrapper.find('.key-row .key-row-actions').exists()).toBe(true)
    expect(wrapper.find('.key-row .key-actions').exists()).toBe(false)
    expect(wrapper.find('.keys-section h2').text()).toBe(i18n.global.t('home.myKeys'))
    expect(wrapper.text()).not.toContain(i18n.global.t('home.keysTitle'))
    expect(wrapper.text()).not.toContain(i18n.global.t('home.keysHint'))
    wrapper.unmount()
  })

  it.each(['zh-CN', 'en'] as const)('shows the String username and separate email in %s without the overview label', async (locale) => {
    i18n.global.locale.value = locale
    mockInvoke.mockImplementation(async (command) => command === 'get_keys'
      ? { keys: [] }
      : { user: { username: 'String Tester', email: 'test@example.invalid' }, routing: {} })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    expect(wrapper.find('.profile-name').text()).toBe('String Tester')
    expect(wrapper.find('.profile-email').text()).toBe('test@example.invalid')
    expect(wrapper.find('.profile-meta .panel-eyebrow').exists()).toBe(false)
    wrapper.unmount()
  })

  it('shows the email local part when the account has no username', async () => {
    mockInvoke.mockImplementation(async (command) => command === 'get_keys'
      ? { keys: [] }
      : { user: { username: ' ', email: 'test@example.invalid' }, routing: {} })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    expect(wrapper.find('.profile-name').text()).toBe('test')
    expect(wrapper.find('.profile-name').attributes('title')).toBe('test')
    expect(wrapper.find('.profile-email').text()).toBe('test@example.invalid')
    wrapper.unmount()
  })

  it('uses the themed select and disables it when no models are available', async () => {
    mockInvoke.mockResolvedValue([])
    const wrapper = mount(ConnectionCheck, { ...options, props: { clientId: 'codex' } })
    await flushPromises()
    expect(wrapper.find('[role=combobox]').classes()).toContain('select-trigger')
    expect(wrapper.find('[role=combobox]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('.btn-primary').attributes('disabled')).toBeDefined()
    mockInvoke.mockResolvedValue(['model-a', 'model-b'])
    await wrapper.find('.btn-ghost').trigger('click')
    await flushPromises()
    expect(wrapper.find('[role=combobox]').attributes('disabled')).toBeUndefined()
    await wrapper.find('[role=combobox]').trigger('click')
    expect(Array.from(document.querySelectorAll('[role=option]')).map((option) => option.textContent)).toEqual(['model-a', 'model-b'])
    ;(Array.from(document.querySelectorAll('[role=option]')).find(option => option.textContent?.includes('model-b')) as HTMLElement).click()
    await flushPromises()
    expect(wrapper.find('[role=combobox]').text()).toBe('model-b')
    expect(wrapper.emitted('passed')).toBeUndefined()
    expect(wrapper.emitted('reset')).toBeDefined()
    wrapper.unmount()
  })

  it('original configuration screen performs binding, explicit hi test, then launch', async () => {
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_clients') return [client]
      if (command === 'get_client') return client
      if (command === 'get_keys') return { keys: [key] }
      if (command === 'get_connection_models') return ['model-a']
      if (command === 'test_connection') return { model: 'model-a', latencyMs: 11 }
      return {}
    })
    const wrapper = mount(MainView, { ...options, props: { installMsg: '' } })
    await flushPromises()
    await wrapper.find('[data-tour-action=configure]').trigger('click')
    await flushPromises()
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(mockInvoke).toHaveBeenCalledWith('one_click_setup_with_key_id', { clientId: 'codex', keyId: 9 })
    expect(mockInvoke.mock.calls.some(([command]) => command === 'test_connection')).toBe(false)
    await wrapper.find('.connection-check .btn-primary').trigger('click')
    await flushPromises()
    const open = wrapper.findAll('button').find((button) => button.text() === 'Open Codex CLI')!
    await open.trigger('click')
    await flushPromises()
    expect(mockInvoke).toHaveBeenCalledWith('open_client', { clientId: 'codex' })
    expect(wrapper.find('.guide-cue').text()).toContain('launch was requested')
    expect(wrapper.findAll('.steps .complete')).toHaveLength(4)
    await wrapper.find('.guide-finish').trigger('click')
    expect(wrapper.find('.setup-guide').exists()).toBe(false)
    wrapper.unmount()
  })

  it('uses the same menu for settings language and persists the selection', async () => {
    const wrapper = mount(SettingsSheet, { ...options, props: { open: true } })
    await wrapper.find('[role=combobox]').trigger('click')
    const chinese = Array.from(document.querySelectorAll<HTMLElement>('[role=option]')).find((option) => option.textContent === '简体中文')!
    chinese.click()
    await flushPromises()
    expect(i18n.global.locale.value).toBe('zh-CN')
    expect(localStorage.getItem('stringai.locale')).toBe('zh-CN')
    expect(wrapper.find('[role=combobox]').text()).toBe('简体中文')
    await wrapper.find('[role=combobox]').trigger('click')
    await wrapper.setProps({ open: false })
    expect(document.querySelector('[role=listbox]')).toBeNull()
    wrapper.unmount()
  })

  it('keeps client selection disabled while loading or empty and binds the selected ID', async () => {
    let clients: ClientStatus[] = []
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_profile') return { user: { username: 'Tester', email: 'test@example.invalid' }, routing: {} }
      if (command === 'get_keys') return { keys: [key] }
      if (command === 'get_clients') return clients
      if (command === 'get_connection_models') return []
      return {}
    })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    await wrapper.find('.key-configure-button').trigger('click')
    await flushPromises()
    expect(wrapper.find('[role=combobox]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('.modal-foot .btn-primary').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[role=status]').text()).toBe(i18n.global.t('experience.selection.noClients'))
    await wrapper.find('.modal-x').trigger('click')
    clients = [client, { ...client, id: 'codex_desktop', name: 'Codex Desktop' }]
    await wrapper.find('.key-configure-button').trigger('click')
    await flushPromises()
    expect(wrapper.find('.modal-foot .btn-primary').attributes('disabled')).toBeDefined()
    await wrapper.find('[role=combobox]').trigger('click')
    ;(Array.from(document.querySelectorAll('[role=option]')).find(option => option.textContent?.includes('ChatGPT Desktop')) as HTMLElement).click()
    await flushPromises()
    expect(wrapper.find('[role=combobox]').text()).toBe('ChatGPT Desktop')
    await wrapper.find('.modal-foot .btn-primary').trigger('click')
    await flushPromises()
    expect(mockInvoke).toHaveBeenCalledWith('one_click_setup_with_key_id', { clientId: 'codex_desktop', keyId: 9 })
    expect(mockInvoke.mock.calls.some(([command]) => command === 'test_connection')).toBe(false)
    wrapper.unmount()
  })

  it('reports client discovery failure instead of opening a placeholder-only dropdown', async () => {
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_profile') return { user: { username: 'Tester', email: 'test@example.invalid' }, routing: {} }
      if (command === 'get_keys') return { keys: [key] }
      throw new Error('Client discovery failed')
    })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    await wrapper.find('.key-configure-button').trigger('click')
    await flushPromises()
    expect(wrapper.find('.modal .notice.error').text()).toContain('Client discovery failed')
    expect(wrapper.find('[role=combobox]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('.modal-foot .btn-primary').attributes('disabled')).toBeDefined()
    wrapper.unmount()
  })

  it('does not offer a stale client while discovery is pending', async () => {
    let finish!: (clients: ClientStatus[]) => void
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_profile') return { user: { username: 'Tester', email: 'test@example.invalid' }, routing: {} }
      if (command === 'get_keys') return { keys: [key] }
      if (command === 'get_clients') return new Promise<ClientStatus[]>((resolve) => { finish = resolve })
      throw new Error(String(command))
    })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    await wrapper.find('.key-configure-button').trigger('click')
    expect(wrapper.find('[role=combobox]').text()).toBe(i18n.global.t('common.loading'))
    expect(wrapper.find('[role=combobox]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('.modal-foot .btn-primary').attributes('disabled')).toBeDefined()
    finish([client])
    await flushPromises()
    expect(wrapper.find('[role=combobox]').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('.modal-foot .btn-primary').attributes('disabled')).toBeDefined()
    wrapper.unmount()
  })

  it('all new localization keys exist in both supported languages', () => {
    const keys = (value: object, prefix = ''): string[] => Object.entries(value).flatMap(([key, item]) =>
      typeof item === 'object' ? keys(item, `${prefix}${key}.`) : [`${prefix}${key}`])
    expect(keys(chinese).sort()).toEqual(keys(english).sort())
  })

  it.each([
    [{ username: '  String User  ', email: 'test@example.invalid' }, 'String User'],
    [{ username: '', email: 'test+dev@example.invalid' }, 'test+dev'],
    [{ username: null, email: ' tester@example.invalid ' }, 'tester'],
    [{ email: 'test@example.invalid' }, 'test'],
    [{ username: ' ', email: '' }, ''],
    [null, ''],
  ])('derives the display name without modifying the profile: %j', (user, expected) => {
    expect(accountName(user)).toBe(expected)
  })

  it('renders native availability errors in the selected language', () => {
    const error = { code: 'CATALOG_UNAVAILABLE', message: 'client configuration unavailable' }
    expect(errorText(error)).toContain('New configuration is paused')
    i18n.global.locale.value = 'zh-CN'
    expect(errorText(error)).toContain('已暂停新的配置操作')
  })

  it('website opening failure remains actionable and never creates a key', async () => {
    mockInvoke.mockRejectedValue(new Error('Browser unavailable'))
    const wrapper = mount(KeyActions, options)
    await wrapper.findAll('button')[0].trigger('click')
    resolveSiteConfirmation(true)
    await flushPromises()
    expect(wrapper.find('[role=alert]').exists()).toBe(true)
    expect(wrapper.find('[role=alert]').text()).toContain('Browser unavailable')
    expect(mockInvoke.mock.calls.map(([command]) => command)).toEqual(['open_key_management_page'])
    expect(wrapper.emitted('refresh')).toBeUndefined()
    expect(wrapper.findAll('button')[0].attributes('disabled')).toBeUndefined()
    wrapper.unmount()
  })

  it('failed account refresh keeps the identity but does not show stale keys as available', async () => {
    let fail = false
    mockInvoke.mockImplementation(async (command) => {
      if (fail) throw new Error('Network unavailable')
      if (command === 'get_profile') return { user: { username: 'Tester', email: 'test@example.invalid' }, routing: {} }
      if (command === 'get_keys') return { keys: [key] }
      throw new Error(String(command))
    })
    const wrapper = mount(HomeView, { ...options, props: { active: true } })
    await flushPromises()
    fail = true
    await wrapper.find('[aria-label="Refresh account and available keys"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Tester')
    expect(wrapper.find('.metric-value').text()).toBe('-')
    expect(wrapper.find('[role=alert]').text()).toContain('Network unavailable')
    wrapper.unmount()
  })

  it('offers installation on the original client card when no client is installed', async () => {
    const missing = { ...client, installed: false, installable: true }
    mockInvoke.mockImplementation(async (command) => command === 'get_clients' ? [missing] : { id: 'plan-1', steps: [] })
    const wrapper = mount(MainView, { ...options, props: { installMsg: '' } })
    await flushPromises()
    await wrapper.find('[data-tour-action=install]').trigger('click')
    await flushPromises()
    expect(mockInvoke).toHaveBeenCalledWith('plan_tool_action', { toolId: client.id })
    expect(wrapper.find('.install-modal').exists()).toBe(true)
    wrapper.unmount()
  })

  it('does not advance or send a probe when configuration fails', async () => {
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_clients') return [client]
      if (command === 'get_client') return client
      if (command === 'get_keys') return { keys: [key] }
      throw new Error('Configuration failed')
    })
    const wrapper = mount(MainView, { ...options, props: { installMsg: '' } })
    await flushPromises()
    await wrapper.find('[data-tour-action=configure]').trigger('click')
    await flushPromises()
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(wrapper.find('.connection-check').exists()).toBe(false)
    expect(wrapper.emitted('configured')).toBeUndefined()
    expect(wrapper.find('.setup-modal').text()).toContain('Configuration failed')
    wrapper.unmount()
  })

  it('disables repeat probes while a real request is pending', async () => {
    let finish!: (value: unknown) => void
    mockInvoke.mockImplementation(async (command) => {
      if (command === 'get_connection_models') return ['model-a']
      return new Promise((resolve) => { finish = resolve })
    })
    const wrapper = mount(ConnectionCheck, { ...options, props: { clientId: 'codex' } })
    await flushPromises()
    await wrapper.find('.btn-primary').trigger('click')
    expect(wrapper.find('.btn-primary').attributes('disabled')).toBeDefined()
    await wrapper.find('.btn-primary').trigger('click')
    expect(mockInvoke.mock.calls.filter(([command]) => command === 'test_connection')).toHaveLength(1)
    finish({ model: 'model-a', latencyMs: 3 })
    await flushPromises()
    expect(wrapper.emitted('passed')).toHaveLength(1)
    expect(wrapper.emitted('busy')).toEqual([[true], [false]])
    wrapper.unmount()
  })
})
