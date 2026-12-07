import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import MainView from '../components/MainView.vue'
import AppShell from '../components/AppShell.vue'
import OnboardingTour from '../components/OnboardingTour.vue'
import { guidePreference, setGuidePreference } from '../onboarding'
import { i18n } from '../i18n'
import { resolveSiteConfirmation, siteConfirmation } from '../siteNavigation'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
const call = vi.mocked(invoke)
const options = { attachTo: document.body, props: { installMsg: '' }, global: { plugins: [i18n], stubs: { teleport: true } } }
enableAutoUnmount(afterEach)
const client = { id: 'codex', name: 'Codex CLI', installed: true, enabled: true, status: 'stable' }
const key = { id: 9, name: 'Test key', status: 'active', is_hidden: false, masked_key: 'sk-...1234' }
let current = { ...client }

beforeEach(() => {
  resolveSiteConfirmation(false)
  Object.defineProperty(window, '__TAURI_INTERNALS__', { value: {}, configurable: true })
  localStorage.clear()
  i18n.global.locale.value = 'en'
  current = { ...client }
  call.mockReset()
  vi.mocked(listen).mockResolvedValue(() => {})
  call.mockImplementation(async (command) => {
    if (command === 'get_clients') return [current]
    if (command === 'get_client') return current
    if (command === 'get_keys') return { keys: [key] }
    if (command === 'get_snapshot') return { tool_catalog: {}, config_templates: {}, install_catalog: {} }
    if (command === 'get_connection_models') return ['first', 'second']
    if (command === 'test_connection') return { model: 'first', latencyMs: 10 }
    return {}
  })
})
afterEach(() => vi.restoreAllMocks())

async function chooseClient(wrapper: ReturnType<typeof mount>) {
  await flushPromises()
  await wrapper.find('[data-tour-action=configure]').trigger('click')
  await flushPromises()
}
async function configure(wrapper: ReturnType<typeof mount>) {
  await chooseClient(wrapper)
  await wrapper.find('.setup-key-option').trigger('click')
  await flushPromises()
}

describe('tutorial on the original configuration screen', () => {
  it('invalidates pending native saves on unmount without advancing the guide', async () => {
    let finish!: (value: unknown) => void
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => command === 'one_click_setup_with_key_id'
      ? new Promise(resolve => { finish = resolve }) : base(command, args))
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    wrapper.unmount()
    expect(call).toHaveBeenCalledWith('cancel_client_setup', { clientId: 'codex' })
    finish({ configuredKeyId: 9, keyPreview: 'masked' })
    await flushPromises()
    expect(guidePreference('completed')).toBe(false)
    expect(call.mock.calls.some(([command]) => command === 'open_client' || command === 'test_connection')).toBe(false)
  })

  it('refreshes only the selected client and preserves the key list', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    const wrapper = mount(MainView, options)
    try {
      await chooseClient(wrapper)
      const scans = call.mock.calls.filter(([command]) => command === 'get_clients').length
      const keys = call.mock.calls.filter(([command]) => command === 'get_keys').length
      const probes = call.mock.calls.filter(([command]) => command === 'get_client').length
      await vi.advanceTimersByTimeAsync(2000)
      await flushPromises()
      expect(call.mock.calls.filter(([command]) => command === 'get_client')).toHaveLength(probes + 1)
      expect(call.mock.calls.filter(([command]) => command === 'get_clients')).toHaveLength(scans)
      expect(call.mock.calls.filter(([command]) => command === 'get_keys')).toHaveLength(keys)
      expect(wrapper.find('.setup-key-option').text()).toContain('Test key')
      await wrapper.find('.setup-modal .modal-x').trigger('click')
      expect(call.mock.calls.some(([command]) => command === 'cancel_client_setup')).toBe(false)
      await vi.advanceTimersByTimeAsync(2000)
      expect(call.mock.calls.filter(([command]) => command === 'get_client')).toHaveLength(probes + 1)
    } finally {
      wrapper.unmount()
      vi.useRealTimers()
    }
  })

  it.each(['en', 'zh-CN'] as const)('keeps a failed catalog fetch unconfigured and translates the error (%s)', async (locale) => {
    i18n.global.locale.value = locale
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'one_click_setup_with_key_id') throw { code: 'CONNECTION_NO_MODELS', message: 'connection check failed: CONNECTION_NO_MODELS' }
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await configure(wrapper)
    expect(wrapper.find('.setup-open').exists()).toBe(false)
    expect(wrapper.find('.setup-retry').exists()).toBe(true)
    expect(wrapper.find('.setup-modal .notice.error').text()).toBe(i18n.global.t('experience.connection.errors.CONNECTION_NO_MODELS'))
    expect(call.mock.calls.some(([command]) => command === 'launch_client' || command === 'test_connection')).toBe(false)
  })

  it('shows keys before client inspection finishes but prevents saving until inspection passes', async () => {
    let finish!: (value: typeof client) => void
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => command === 'get_client'
      ? new Promise<typeof client>((resolve) => { finish = resolve })
      : base(command, args))
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.find('.setup-key-option').text()).toContain('Test key')
    expect(wrapper.find('.setup-key-loading').exists()).toBe(false)
    expect(wrapper.find('.setup-modal [role=alert]').exists()).toBe(false)
    expect(wrapper.find('.setup-confirm').exists()).toBe(false)
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('.setup-key-list')
    expect(wrapper.find('.guide-cue').text()).toContain('highlighted list')
    window.dispatchEvent(new Event('focus'))
    await flushPromises()
    expect(call.mock.calls.filter(([command]) => command === 'get_keys')).toHaveLength(1)
    expect(call.mock.calls.filter(([command]) => command === 'get_clients')).toHaveLength(1)
    expect(call).toHaveBeenCalledWith('get_client', { clientId: 'codex' })
    await wrapper.find('.setup-key-option').trigger('click')
    expect(wrapper.find('.setup-save-status').exists()).toBe(true)
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id')).toBe(false)
    finish(client)
    await flushPromises()
    expect(wrapper.find('.setup-save-status').exists()).toBe(false)
    expect(call).toHaveBeenCalledWith('one_click_setup_with_key_id', { clientId: 'codex', keyId: 9 })
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('.setup-open')
  })

  it('keeps the loading highlight until keys arrive even when client inspection is fast', async () => {
    let finish!: (value: { keys: typeof key[] }) => void
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => command === 'get_keys'
      ? new Promise<{ keys: typeof key[] }>((resolve) => { finish = resolve })
      : base(command, args))
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('.setup-key-loading')
    finish({ keys: [key] })
    await flushPromises()
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('.setup-key-list')
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id')).toBe(false)
  })

  it('only saves the last explicit choice after a slow inspection and cancels it on close', async () => {
    let finish!: (value: typeof client) => void
    const other = { ...key, id: 10, name: 'Replacement' }
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_keys') return { keys: [key, other] }
      if (command === 'get_client') return new Promise<typeof client>((resolve) => { finish = resolve })
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    await wrapper.findAll('.setup-key-option')[0].trigger('click')
    await wrapper.findAll('.setup-key-option')[1].trigger('click')
    finish(client)
    await flushPromises()
    expect(call.mock.calls.filter(([c]) => c === 'one_click_setup_with_key_id')).toEqual([
      ['one_click_setup_with_key_id', { clientId: 'codex', keyId: 10 }],
    ])
    await wrapper.find('.setup-change-key').trigger('click')
    await flushPromises()
    await wrapper.find('.setup-key-option').trigger('click')
    await wrapper.find('.setup-modal .modal-x').trigger('click')
    finish(client)
    await flushPromises()
    expect(call.mock.calls.filter(([c]) => c === 'one_click_setup_with_key_id')).toHaveLength(1)
    expect(wrapper.find('.setup-modal').exists()).toBe(false)
  })

  it.each(['pending', 'failed'])('can open while the optional model catalog is %s', async (outcome) => {
    let finish!: (value: string[]) => void
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_connection_models') {
        if (outcome === 'failed') throw new Error('Models unavailable')
        return new Promise<string[]>((resolve) => { finish = resolve })
      }
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await configure(wrapper)
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    await wrapper.find('.setup-open').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('open_client', { clientId: 'codex' })
    expect(call.mock.calls.some(([c]) => c === 'test_connection')).toBe(false)
    if (outcome === 'pending') { finish(['first']); await flushPromises() }
  })

  it.each(['restart', 'existing'])('asks before replacing a running desktop session: %s', async (action) => {
    const desktop = { ...client, id: 'codex_desktop', configured: true, canRestart: true, running: true }
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => command === 'get_clients' ? [desktop] : base(command, args))
    const wrapper = mount(MainView, options)
    await flushPromises()
    await wrapper.find('[data-tour-action=open]').trigger('click')
    expect(wrapper.find('.modal .hint').text()).toContain('may still use the previous key')
    expect(call.mock.calls.some(([c]) => c === 'open_client' || c === 'restart_client')).toBe(false)
    await wrapper.find(`.modal-foot .${action === 'restart' ? 'btn-primary' : 'btn-ghost'}`).trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith(action === 'restart' ? 'restart_client' : 'open_client', { clientId: 'codex_desktop' })
    expect(call.mock.calls.some(([c]) => c === 'test_connection' || c === 'one_click_setup_with_key_id')).toBe(false)
  })

  it('blocks saving after inspection failure and recovers only after a successful retry', async () => {
    let fail = true
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_client' && fail) throw new Error('Inspection failed')
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.find('.setup-key-option').exists()).toBe(true)
    expect(wrapper.find('.setup-modal').text()).toContain('Inspection failed')
    await wrapper.find('.setup-key-option').trigger('click')
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id')).toBe(false)
    fail = false
    await wrapper.find('.key-actions .btn-ghost').trigger('click')
    await flushPromises()
    expect(wrapper.find('.setup-modal').text()).not.toContain('Inspection failed')
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
  })

  it('discards late key and inspection responses after closing and reopening the same client', async () => {
    let finishKeys!: (value: { keys: typeof key[] }) => void
    let finishClient!: (value: typeof client) => void
    let keyRequests = 0
    let clientRequests = 0
    const replacement = { ...key, id: 10, name: 'Fresh key' }
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_keys') {
        if (++keyRequests === 1) return new Promise<{ keys: typeof key[] }>((resolve) => { finishKeys = resolve })
        return { keys: [replacement] }
      }
      if (command === 'get_client' && ++clientRequests === 1) return new Promise<typeof client>((resolve) => { finishClient = resolve })
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    await wrapper.find('.setup-modal .modal-x').trigger('click')
    await chooseClient(wrapper)
    finishKeys({ keys: [key] })
    finishClient({ ...client, enabled: false })
    await flushPromises()
    expect(wrapper.findAll('.setup-key-option')).toHaveLength(1)
    expect(wrapper.find('.setup-key-option').text()).toContain('Fresh key')
    expect(wrapper.find('.setup-key-option').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('.setup-key-loading').exists()).toBe(false)
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('one_click_setup_with_key_id', { clientId: 'codex', keyId: 10 })
  })

  it('guides users without keys to the website and refreshes on return without creating keys', async () => {
    let keys: typeof key[] = []
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => command === 'get_keys' ? { keys } : base(command, args))
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.find('.key-actions').text()).toContain('Create a key on website')
    expect(wrapper.find('.setup-open').exists()).toBe(false)
    await wrapper.find('.key-actions .btn-secondary').trigger('click')
    expect(siteConfirmation.value).toBe('keys')
    expect(call.mock.calls.some(([command]) => command === 'open_key_management_page')).toBe(false)
    resolveSiteConfirmation(true)
    await flushPromises()
    expect(call).toHaveBeenCalledWith('open_key_management_page')
    keys = [key]
    window.dispatchEvent(new Event('focus'))
    await flushPromises()
    expect(wrapper.find('.setup-key-option').text()).toContain('Test key')
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id')).toBe(false)
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('one_click_setup_with_key_id', { clientId: 'codex', keyId: 9 })
    expect(call.mock.calls.some(([command]) => ['ensure_key', 'rotate_key', 'one_click_setup'].includes(String(command)))).toBe(false)
    wrapper.unmount()
  })

  it('does not mistake a failed key request for an empty website key list', async () => {
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_keys') throw new Error('Keys unavailable')
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.find('.setup-modal').text()).toContain('Keys unavailable')
    expect(wrapper.find('.key-actions .empty-hint').exists()).toBe(false)
    expect(wrapper.find('.setup-open').exists()).toBe(false)
    expect(siteConfirmation.value).toBeNull()
    wrapper.unmount()
  })

  it('saves a clicked key and opens once without requiring a connection test', async () => {
    const wrapper = mount(MainView, options)
    await flushPromises()
    expect(wrapper.find('.wizard-mask').exists()).toBe(false)
    expect(wrapper.find('[data-tour-action=configure]').attributes('data-guide-target')).toBe('true')
    await chooseClient(wrapper)
    expect(wrapper.find('.setup-guide').exists()).toBe(true)
    expect(wrapper.find('.setup-modal .setup-guide').exists()).toBe(false)
    expect(wrapper.findAll('.setup-modal')).toHaveLength(1)
    expect(wrapper.find('.setup-key-list').attributes('data-guide-target')).toBe('true')
    const toolbar = wrapper.find('.setup-modal > .setup-key-actions')
    expect(toolbar.classes()).toContain('key-actions')
    expect(toolbar.element.previousElementSibling?.classList.contains('setup-key-field')).toBe(true)
    expect(toolbar.element.nextElementSibling?.classList.contains('hint')).toBe(true)
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('one_click_setup_with_key_id', { clientId: 'codex', keyId: 9 })
    expect(call.mock.calls.some(([c]) => c === 'test_connection')).toBe(false)
    expect(wrapper.find('.setup-modal > .setup-connection').classes()).toContain('connection-check')
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('.guide-page-title').text()).toBe('Open client')
    expect(wrapper.getComponent({ name: 'SetupGuide' }).props('targetSelector')).toBe('.setup-open')
    expect(wrapper.findAll('.steps .complete')).toHaveLength(3)
    expect(wrapper.find('.setup-open').attributes('data-guide-target')).toBe('true')
    expect(wrapper.find('.guide-page-title').text()).toBe('Open client')
    await wrapper.find('.setup-open').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('open_client', { clientId: 'codex' })
    expect(call.mock.calls.some(([command]) => command === 'test_connection')).toBe(false)
    expect(guidePreference('completed')).toBe(true)
    expect(wrapper.find('.setup-open').text()).toBe('Codex CLI: launch requested')
    expect(wrapper.findAll('.steps .complete')).toHaveLength(4)
    await wrapper.find('.setup-open').trigger('click')
    expect(call.mock.calls.filter(([c]) => c === 'open_client')).toHaveLength(1)
    wrapper.unmount()
  })

  it('keeps the same setup flow available without the tutorial', async () => {
    setGuidePreference('seen', true)
    const wrapper = mount(MainView, options)
    await configure(wrapper)
    expect(wrapper.find('.setup-guide').exists()).toBe(false)
    await wrapper.find('.setup-open').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('open_client', { clientId: 'codex' })
    expect(guidePreference('completed')).toBe(false)
    wrapper.unmount()
  })

  it('keeps the saved marker separate from an unsaved choice, including on failure', async () => {
    const other = { ...key, id: 10, name: 'Other key' }
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_clients') return [{ ...client, configured: true, configuredKeyId: 9, keyPreview: 'sk-t...1234' }]
      if (command === 'get_client') return { ...client, configured: true, configuredKeyId: 9, keyPreview: 'sk-t...1234' }
      if (command === 'get_keys') return { keys: [key, other] }
      if (command === 'one_click_setup_with_key_id') throw new Error('Write failed')
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.find('.setup-key-option.saved').text()).toContain('Test key')
    expect(wrapper.find('.setup-key-option.selected').exists()).toBe(false)
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('.setup-key-list')
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id')).toBe(false)
    expect(wrapper.find('.current-key-tag').text()).toBe('Currently saved')
    await wrapper.findAll('.setup-key-option')[1].trigger('click')
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('.setup-key-list')
    expect(wrapper.find('.setup-key-option.saved').text()).toContain('Test key')
    expect(wrapper.find('.setup-key-option.selected').text()).toContain('Other key')
    expect(wrapper.find('.setup-current-key').text()).toContain('Test key')
    await flushPromises()
    expect(wrapper.find('.setup-key-option.saved').text()).toContain('Test key')
    expect(wrapper.find('.setup-retry').exists()).toBe(true)
    expect(call).toHaveBeenCalledWith('one_click_setup_with_key_id', { clientId: 'codex', keyId: 10 })
  })

  it('shows the newly saved ID when reopening and does not create or test keys automatically', async () => {
    let saved = 9
    const keys = [key, { ...key, id: 10, name: 'Replacement' }]
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args: any) => {
      if (command === 'get_clients') return [{ ...client, configured: true, configuredKeyId: saved, keyPreview: 'sk-t...1234' }]
      if (command === 'get_client') return { ...client, configured: true, configuredKeyId: saved, keyPreview: 'sk-t...1234' }
      if (command === 'get_keys') return { keys }
      if (command === 'one_click_setup_with_key_id') { saved = args.keyId; return { configuredKeyId: saved, keyPreview: 'sk-t...1234' } }
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    await wrapper.findAll('.setup-key-option')[1].trigger('click')
    await flushPromises()
    await wrapper.find('.setup-modal .modal-x').trigger('click')
    await chooseClient(wrapper)
    expect(wrapper.find('.setup-key-option.saved').text()).toContain('Replacement')
    expect(wrapper.find('.setup-key-option.selected').exists()).toBe(false)
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('.setup-key-list')
    expect(call.mock.calls.some(([command]) => command === 'test_connection')).toBe(false)
  })

  it.each(['zh-CN', 'en'] as const)('keeps legacy key identity honest without implementation footnotes in %s', async (locale) => {
    i18n.global.locale.value = locale
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_clients') return [{ ...client, configured: true, keyPreview: 'sk-test...1234' }]
      if (command === 'get_client') return { ...client, configured: true, keyPreview: 'sk-test...1234' }
      if (command === 'get_keys') return { keys: [{ ...key, masked_key: 'sk-test...1234' }] }
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.find('.current-key-tag').text()).toBe(locale === 'en' ? 'Unconfirmed' : '待确认')
    expect(wrapper.find('.setup-current-key small').exists()).toBe(false)
    expect(wrapper.find('.setup-key-hint').exists()).toBe(false)
    expect(wrapper.find('.setup-modal').text()).not.toMatch(/预览|preview/i)
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(wrapper.find('.setup-success .hint').exists()).toBe(false)
    expect(wrapper.find('.setup-success').text()).not.toMatch(/预览|preview/i)
    expect(wrapper.find('.setup-field .setup-label').text()).toBe(locale === 'en' ? 'Configured key' : '已配置密钥')
  })

  it('shows launch progress, prevents repeat launches and only completes after success', async () => {
    const wrapper = mount(MainView, options)
    await configure(wrapper)
    await wrapper.find('.connection-check .btn-primary').trigger('click')
    await flushPromises()
    let finish!: () => void
    call.mockImplementationOnce(() => new Promise<void>((resolve) => { finish = resolve }))
    await wrapper.find('.setup-open').trigger('click')
    expect(wrapper.find('.setup-open').text()).toContain(i18n.global.t('common.loading'))
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeDefined()
    expect(guidePreference('completed')).toBe(false)
    await wrapper.find('.setup-open').trigger('click')
    expect(call.mock.calls.filter(([command]) => command === 'open_client')).toHaveLength(1)
    finish()
    await flushPromises()
    expect(wrapper.find('.setup-open').text()).toBe('Codex CLI: launch requested')
    expect(guidePreference('completed')).toBe(true)
  })

  it('browses tutorial pages without saving an unselected key or closing setup', async () => {
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    await wrapper.find('.guide-back').trigger('click')
    const callsBefore = call.mock.calls.length
    expect(wrapper.find('.setup-key-option.selected').exists()).toBe(false)
    expect(wrapper.find('.setup-modal').exists()).toBe(true)
    expect(wrapper.find('.guide-page-count').text()).toBe('2 / 4')
    await wrapper.find('.guide-back').trigger('click')
    expect(wrapper.find('.guide-page-count').text()).toBe('1 / 4')
    expect(wrapper.find('.guide-back').attributes('disabled')).toBeDefined()
    await wrapper.find('.guide-next').trigger('click')
    await wrapper.find('.guide-next').trigger('click')
    expect(wrapper.find('.guide-page-count').text()).toBe('3 / 4')
    expect(wrapper.find('.setup-key-option.selected').exists()).toBe(false)
    expect(wrapper.find('.setup-modal').exists()).toBe(true)
    expect(call.mock.calls).toHaveLength(callsBefore)
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await flushPromises()
    expect(wrapper.find('.setup-guide').exists()).toBe(false)
    expect(wrapper.find('.setup-modal').exists()).toBe(true)
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id')).toBe(false)
  })

  it('lets a guest read every page and end the tutorial without authorizing or configuring', async () => {
    const wrapper = mount(MainView, { ...options, props: { installMsg: '', guest: true } })
    await flushPromises()
    const callsBefore = call.mock.calls.length
    for (let page = 1; page < 4; page++) {
      await wrapper.find('.guide-next').trigger('click')
      expect(wrapper.find('.guide-page-count').text()).toBe(`${page + 1} / 4`)
      expect(wrapper.find('.progress-summary').text()).toBe('0 of 4 steps complete')
      expect(wrapper.findAll('.steps .complete')).toHaveLength(0)
    }
    expect(wrapper.find('.guide-cue').text()).toContain('as soon as the key is saved')
    expect(wrapper.find('.guide-locate').exists()).toBe(false)
    expect(wrapper.find('.setup-modal').exists()).toBe(false)
    await wrapper.find('.guide-finish').trigger('click')
    expect(wrapper.find('.setup-guide').exists()).toBe(false)
    expect(guidePreference('completed')).toBe(false)
    expect(wrapper.emitted('login')).toBeUndefined()
    expect(call.mock.calls).toHaveLength(callsBefore)
  })

  it('allows next before setup and points to a real prerequisite instead of inventing success', async () => {
    const wrapper = mount(MainView, options)
    await flushPromises()
    await wrapper.find('.guide-next').trigger('click')
    expect(wrapper.find('.guide-page-title').text()).toBe('Bind key')
    expect(wrapper.find('.guide-cue').text()).toContain('click Configure')
    expect(wrapper.find('.progress-summary').text()).toBe('1 of 4 steps complete')
    await wrapper.find('.guide-next').trigger('click')
    expect(wrapper.find('.guide-page-title').text()).toBe('Start')
    expect(wrapper.find('.guide-cue').text()).toContain('as soon as the key is saved')
    expect(wrapper.find('.setup-modal').exists()).toBe(false)
    expect(call.mock.calls.map(([command]) => command)).toEqual(['get_clients'])
    await chooseClient(wrapper)
    expect(wrapper.find('.guide-page-count').text()).toBe('3 / 4')
    expect(wrapper.find('.guide-cue').text()).toContain('highlighted list')
  })

  it('does not lose a passed test or write another key while reviewing earlier pages', async () => {
    const wrapper = mount(MainView, options)
    await configure(wrapper)
    await wrapper.find('.connection-check .btn-primary').trigger('click')
    await flushPromises()
    const callsBefore = call.mock.calls.length
    await wrapper.find('.guide-back').trigger('click')
    expect(wrapper.find('.guide-cue').text()).toContain('Your key is saved')
    expect(wrapper.find('.setup-connection').exists()).toBe(true)
    expect(wrapper.find('.setup-key-list').exists()).toBe(false)
    await wrapper.find('.guide-back').trigger('click')
    await wrapper.find('.guide-next').trigger('click')
    await wrapper.find('.guide-next').trigger('click')
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('.guide-cue').text()).toContain('A connection test is not required')
    expect(wrapper.find('.progress-summary').text()).toBe('3 of 4 steps complete')
    await wrapper.find('.guide-finish').trigger('click')
    expect(guidePreference('completed')).toBe(false)
    expect(wrapper.find('.setup-connection').exists()).toBe(true)
    expect(call.mock.calls).toHaveLength(callsBefore)
  })

  it('removes the teleported guide while its page or settings overlay is active elsewhere', async () => {
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.find('.tour-layer').exists()).toBe(true)
    await wrapper.setProps({ active: false })
    expect(wrapper.find('.tour-layer').exists()).toBe(false)
    expect(wrapper.find('.modal-mask').classes()).not.toContain('guide-active')
    await wrapper.setProps({ active: true })
    expect(wrapper.find('.tour-layer').exists()).toBe(true)
    expect(wrapper.find('.setup-key-option').exists()).toBe(true)
  })

  it('supports dismissal, manual restart and continuation after authorization', async () => {
    const wrapper = mount(AppShell, { ...options, props: { installMsg: '', guest: true } })
    await flushPromises()
    expect(wrapper.find('.progress-summary').text()).toBe('0 of 4 steps complete')
    const selector = wrapper.findComponent(OnboardingTour).props('targetSelector')
    expect(selector).toBe('[data-tour-action="login"]')
    expect(wrapper.find(selector).classes()).toContain('account-action')
    expect(wrapper.find('.setup-guide .guide-login').exists()).toBe(false)
    await wrapper.find(selector).trigger('click')
    expect(wrapper.emitted('login')).toHaveLength(1)
    expect(guidePreference('resume')).toBe(true)
    wrapper.unmount()
    const authorized = mount(MainView, options)
    await flushPromises()
    expect(authorized.find('.steps .current .step-name').text()).toBe('Choose client')
    expect(guidePreference('resume')).toBe(false)
    await authorized.find('.setup-guide header button').trigger('click')
    expect(authorized.find('.setup-guide').exists()).toBe(false)
    await authorized.find('.page-actions .guide-button').trigger('click')
    expect(authorized.find('.setup-guide').exists()).toBe(true)
    expect(authorized.find('.page-actions .refresh-button').exists()).toBe(true)
    authorized.unmount()
  })

  it('clears guest tutorial continuation on dismissal and restores it on manual restart', async () => {
    const wrapper = mount(AppShell, { ...options, props: { installMsg: '', guest: true } })
    await flushPromises()
    await wrapper.find('.setup-guide header button').trigger('click')
    expect(guidePreference('resume')).toBe(false)
    await wrapper.find('.page-actions .guide-button').trigger('click')
    expect(guidePreference('resume')).toBe(true)
    expect(wrapper.findComponent(OnboardingTour).props('targetSelector')).toBe('[data-tour-action="login"]')
    expect(wrapper.find('.guide-login').exists()).toBe(false)
    expect(wrapper.emitted('login')).toBeUndefined()
  })

  it.each(['success', 'cancel', 'plan-failure', 'install-failure'])('keeps the tutorial in the real page after install %s', async (outcome) => {
    current.installed = false
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_clients') return [{ ...current, installable: true }]
      if (command === 'plan_tool_action') {
        if (outcome === 'plan-failure') throw new Error('Planning failed')
        return { id: 'plan-1', steps: [], downloadSize: 0 }
      }
      if (command === 'run_tool_action') {
        if (outcome === 'install-failure') throw new Error('Installation failed')
        current.installed = true
        return undefined
      }
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await flushPromises()
    await wrapper.find('[data-tour-action=install]').trigger('click')
    await flushPromises()
    if (outcome !== 'plan-failure') {
      await wrapper.find(outcome === 'cancel' ? '.install-modal .modal-foot .btn-ghost' : '.install-modal .modal-foot .btn-primary').trigger('click')
      await flushPromises()
    }
    if (outcome === 'install-failure') {
      expect(wrapper.find('.install-modal [role=alert]').text()).toContain('Installation failed')
      await wrapper.find('.install-modal .modal-foot .btn-ghost').trigger('click')
      await flushPromises()
    }
    expect(wrapper.find('.setup-guide').exists()).toBe(true)
    expect(wrapper.find('.install-modal').exists()).toBe(false)
    if (outcome === 'success') expect(wrapper.find('[data-tour-action=configure]').attributes('data-guide-target')).toBe('true')
    if (outcome === 'cancel') expect(call).toHaveBeenCalledWith('cancel_tool_action', { planId: 'plan-1' })
    wrapper.unmount()
  })

  it('only advances after configuration resolves and prevents duplicate writes', async () => {
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    let finish!: (value: unknown) => void
    call.mockImplementationOnce(() => new Promise((resolve) => { finish = resolve }))
    await wrapper.find('.setup-key-option').trigger('click')
    expect(wrapper.find('.steps .current').attributes('data-status')).toBe('running')
    expect(wrapper.findAll('.steps .complete')).toHaveLength(2)
    expect(wrapper.find('.setup-key-option').attributes('disabled')).toBeDefined()
    await wrapper.find('.setup-key-option').trigger('click')
    await wrapper.find('.setup-modal .modal-x').trigger('click')
    expect(call.mock.calls.filter(([c]) => c === 'one_click_setup_with_key_id')).toHaveLength(1)
    expect(wrapper.find('.setup-modal').exists()).toBe(true)
    finish({})
    await flushPromises()
    expect(wrapper.findAll('.steps .complete')).toHaveLength(3)
    wrapper.unmount()
  })

  it('keeps a failed configuration at the binding step without testing', async () => {
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    call.mockRejectedValueOnce(new Error('Configuration failed'))
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(wrapper.find('.setup-modal').text()).toContain('Configuration failed')
    expect(wrapper.find('.steps .current').attributes('data-status')).toBe('failed')
    expect(wrapper.find('.connection-check').exists()).toBe(false)
    expect(wrapper.find('.setup-open').exists()).toBe(false)
    await wrapper.find('.setup-retry').trigger('click')
    await flushPromises()
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    wrapper.unmount()
  })

  it('clears stale keys and keeps recovery controls after a refresh failure', async () => {
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_keys') throw new Error('Network unavailable')
      return base(command, args)
    })
    await wrapper.find('.key-actions .btn-ghost').trigger('click')
    await flushPromises()
    expect(wrapper.find('.setup-key-option').exists()).toBe(false)
    expect(wrapper.find('.setup-open').exists()).toBe(false)
    expect(wrapper.find('.key-actions').exists()).toBe(true)
    expect(wrapper.find('.setup-modal').text()).toContain('Network unavailable')
    wrapper.unmount()
  })

  it('accepts ordinary WorkBuddy keys without a routing gate but excludes hidden and inactive keys', async () => {
    current.id = 'workbuddy_cn'
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => command === 'get_keys' ? { keys: [key, { ...key, id: 2, is_hidden: true }, { ...key, id: 3, status: 'revoked' }] } : base(command, args))
    const wrapper = mount(MainView, options)
    await chooseClient(wrapper)
    expect(wrapper.findAll('.setup-key-option')).toHaveLength(1)
    expect(wrapper.find('.setup-key-option').attributes('disabled')).toBeUndefined()
    expect(call.mock.calls.some(([command]) => command === 'one_click_setup_with_key_id')).toBe(false)
    expect(wrapper.find('.key-actions').exists()).toBe(true)
    wrapper.unmount()
  })

  it('keeps opening available after a failed test, model change or key replacement and reports launch failure', async () => {
    const wrapper = mount(MainView, options)
    await configure(wrapper)
    call.mockRejectedValueOnce({ code: 'CONNECTION_AUTH', message: 'Rejected' })
    await wrapper.find('.connection-check .btn-primary').trigger('click')
    await flushPromises()
    expect(wrapper.find('.connection-check [role=alert]').exists()).toBe(true)
    expect(wrapper.find('.steps .current').attributes('data-status')).toBe('current')
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    await wrapper.find('.connection-check .btn-primary').trigger('click')
    await flushPromises()
    await wrapper.find('[role=combobox]').trigger('click')
    ;(Array.from(document.querySelectorAll<HTMLElement>('[role=option]')).find((option) => option.textContent === 'second')!).click()
    await flushPromises()
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    await wrapper.find('.connection-check .btn-primary').trigger('click')
    await flushPromises()
    call.mockRejectedValueOnce(new Error('Launch failed'))
    await wrapper.find('.setup-open').trigger('click')
    await flushPromises()
    expect(guidePreference('completed')).toBe(false)
    expect(wrapper.find('.setup-modal').text()).toContain('Launch failed')
    await wrapper.find('.setup-modal .modal-foot .btn-ghost').trigger('click')
    await flushPromises()
    expect(wrapper.find('.connection-check').exists()).toBe(false)
    expect(wrapper.find('.setup-open').exists()).toBe(false)
    await wrapper.find('.setup-key-option').trigger('click')
    await flushPromises()
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    wrapper.unmount()
  })

  it('requires an explicit restart but no test for running desktop clients', async () => {
    current.id = 'codex_desktop'
    const base = call.getMockImplementation()!
    call.mockImplementation(async (command, args) => {
      if (command === 'get_clients') return [{ ...current, canRestart: true }]
      if (command === 'get_client') return { ...current, canRestart: true }
      if (command === 'one_click_setup_with_key_id') return { restartRequired: true }
      return base(command, args)
    })
    const wrapper = mount(MainView, options)
    await configure(wrapper)
    expect(wrapper.find('.setup-modal').text()).toContain('Save your work first')
    expect(call.mock.calls.some(([c]) => c === 'restart_client')).toBe(false)
    expect(wrapper.find('.setup-open').attributes('disabled')).toBeUndefined()
    await wrapper.find('.setup-open').trigger('click')
    await flushPromises()
    expect(call).toHaveBeenCalledWith('restart_client', { clientId: 'codex_desktop' })
    expect(call.mock.calls.some(([c]) => c === 'open_client')).toBe(false)
    expect(call.mock.calls.some(([c]) => c === 'test_connection')).toBe(false)
    wrapper.unmount()
  })

  it('refreshes native availability without disabling existing-key adapters on default catalog failure', async () => {
    current.enabled = false
    const wrapper = mount(MainView, options)
    await flushPromises()
    expect(wrapper.find('[data-tour-action=configure]').attributes('disabled')).toBeDefined()
    current.enabled = true
    await wrapper.find('.refresh-button').trigger('click')
    await flushPromises()
    expect(call.mock.calls.map(([c]) => c)).toEqual(['get_clients', 'get_snapshot', 'get_clients'])
    expect(wrapper.find('[data-tour-action=configure]').attributes('disabled')).toBeUndefined()
    call.mockResolvedValueOnce({ tool_catalog: {} })
    await wrapper.find('.refresh-button').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-tour-action=configure]').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('.steps .current').attributes('data-status')).toBe('failed')
    expect(wrapper.find('[role=alert]').text()).toContain('could not be refreshed')
    wrapper.unmount()
  })

  it('keeps guest refresh local and survives unavailable preference storage', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('Denied') })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('Denied') })
    vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(() => { throw new Error('Denied') })
    expect(() => setGuidePreference('completed', true)).not.toThrow()
    const wrapper = mount(MainView, { ...options, props: { installMsg: '', guest: true } })
    await flushPromises()
    await wrapper.find('.refresh-button').trigger('click')
    await flushPromises()
    expect(call.mock.calls.map(([c]) => c)).toEqual(['get_clients', 'get_clients'])
    expect(wrapper.find('.setup-guide').exists()).toBe(true)
    wrapper.unmount()
  })

  it('keeps keyboard focus in the original setup dialog and returns it to the client card', async () => {
    setGuidePreference('seen', true)
    const wrapper = mount(MainView, { ...options, attachTo: document.body })
    await flushPromises()
    const opener = wrapper.find('[data-tour-action=configure]')
    ;(opener.element as HTMLButtonElement).focus()
    await chooseClient(wrapper)
    const dialog = wrapper.find('.setup-modal')
    expect(document.activeElement).toBe(dialog.element)
    await dialog.trigger('keydown', { key: 'Tab' })
    expect(document.activeElement).toBe(wrapper.find('.setup-modal .modal-x').element)
    await wrapper.find('.setup-modal .modal-x').trigger('keydown', { key: 'Tab', shiftKey: true })
    expect(document.activeElement).toBe(wrapper.find('.setup-modal .modal-foot .btn-ghost').element)
    await dialog.trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(wrapper.find('.setup-modal').exists()).toBe(false)
    expect(document.activeElement).toBe(opener.element)
    wrapper.unmount()
  })
})
