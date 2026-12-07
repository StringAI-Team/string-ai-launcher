// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../src/i18n'
import AppSelect from '../src/components/AppSelect.vue'
import HomeView from '../src/components/HomeView.vue'

const api = vi.hoisted(() => ({
  GetProfile: vi.fn(),
  GetKeys: vi.fn(),
  GetClients: vi.fn(),
  OneClickSetupWithKeyID: vi.fn(),
  CancelClientSetup: vi.fn(),
}))
vi.mock('../src/bridge', () => ({
  bridge: () => api,
  errorText: (error: unknown) => String(error),
}))

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

const clients = [
  { id: 'codex', name: 'Codex CLI', installed: true, enabled: true },
  { id: 'codex_desktop', name: 'Codex Desktop', installed: true, enabled: true },
]
const result = {
  settingsPath: '/test/config.toml', keyPreview: 'test',
  clientName: 'Codex CLI', restartRequired: false,
}
let wrapper: ReturnType<typeof mount>
function mountView() {
  return mount(HomeView, { props: { active: true }, global: { plugins: [i18n], stubs: { ConnectionCheck: true } } })
}

beforeEach(async () => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  api.GetProfile.mockResolvedValue({ user: { username: 'Tester' } })
  api.GetKeys.mockResolvedValue({ keys: [{ id: 7, name: 'Test key', status: 'active', masked_key: 'test' }] })
  api.GetClients.mockResolvedValue(clients)
  api.CancelClientSetup.mockResolvedValue(undefined)
  wrapper = mountView()
  await flushPromises()
})
afterEach(() => wrapper.unmount())

async function openSetup() {
  await wrapper.get('.key-configure-button').trigger('click')
  await flushPromises()
  wrapper.getComponent(AppSelect).vm.$emit('update:modelValue', 'codex')
  await flushPromises()
}

const confirm = () => wrapper.get('.modal-foot .btn-primary')

describe('HomeView setup cancellation', () => {
  it('does not cancel a merely selected client when no setup is in flight', async () => {
    await openSetup()
    await wrapper.get('.modal-x').trigger('click')
    expect(api.CancelClientSetup).not.toHaveBeenCalled()
  })

  it.each(['resolve', 'reject'])('cancels on unmount and ignores the old request %s in a new window', async (outcome) => {
    const oldRequest = deferred<typeof result>()
    const newRequest = deferred<typeof result>()
    api.OneClickSetupWithKeyID
      .mockReturnValueOnce(oldRequest.promise)
      .mockReturnValueOnce(newRequest.promise)
    await openSetup()
    await confirm().trigger('click')
    await flushPromises()
    expect(confirm().attributes('disabled')).toBeDefined()
    await wrapper.get('.modal-x').trigger('click')
    expect(wrapper.find('[role=dialog]').exists()).toBe(true)
    wrapper.unmount()
    expect(api.CancelClientSetup).toHaveBeenCalledExactlyOnceWith('codex')
    wrapper = mountView()
    await flushPromises()
    await openSetup()
    expect(confirm().attributes('disabled')).toBeUndefined()
    await confirm().trigger('click')
    await flushPromises()
    expect(api.OneClickSetupWithKeyID).toHaveBeenCalledTimes(2)

    if (outcome === 'resolve') oldRequest.resolve(result)
    else oldRequest.reject(new Error('old request failed'))
    await flushPromises()
    expect(confirm().attributes('disabled')).toBeDefined()
    expect(wrapper.find('.setup-success').exists()).toBe(false)
    expect(wrapper.find('.notice.error').exists()).toBe(false)
    newRequest.resolve(result)
    await flushPromises()
    expect(wrapper.find('.setup-success').exists()).toBe(true)
  })

  it('cancels the in-flight client on unmount even if the selection changes programmatically', async () => {
    const pending = deferred<typeof result>()
    const setup = api.OneClickSetupWithKeyID
    setup.mockReturnValue(pending.promise)
    await openSetup()
    await confirm().trigger('click')
    await flushPromises()
    expect(setup.mock.calls[0][0]).toBe('codex')
    expect(wrapper.getComponent(AppSelect).props('disabled')).toBe(true)
    wrapper.getComponent(AppSelect).vm.$emit('update:modelValue', 'codex_desktop')
    await flushPromises()
    wrapper.unmount()
    expect(api.CancelClientSetup).toHaveBeenCalledExactlyOnceWith('codex')
    pending.reject(new Error('SETUP_CANCELLED'))
    await flushPromises()
  })
})
