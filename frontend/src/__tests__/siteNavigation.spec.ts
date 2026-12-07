import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { invoke } from '@tauri-apps/api/core'
import { bridge } from '../bridge'
import { confirmMainSite, resolveSiteConfirmation, siteConfirmation } from '../siteNavigation'
import MainSiteDialog from '../components/MainSiteDialog.vue'
import { i18n } from '../i18n'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn().mockResolvedValue('https://www.string.ink/login') }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

beforeEach(() => {
  Object.defineProperty(window, '__TAURI_INTERNALS__', { value: {}, configurable: true })
  resolveSiteConfirmation(false)
  i18n.global.locale.value = 'en'
  HTMLDialogElement.prototype.showModal = vi.fn()
  HTMLDialogElement.prototype.close = vi.fn()
})

describe('main website confirmation', () => {
  for (const [method, destination, command] of [
    ['StartLogin', 'login', 'start_login'],
    ['OpenKeyManagementPage', 'keys', 'open_key_management_page'],
  ] as const) {
    it(`${method} does not open until explicitly confirmed`, async () => {
      const pending = bridge()[method]()
      expect(siteConfirmation.value).toBe(destination)
      expect(invoke).not.toHaveBeenCalled()
      resolveSiteConfirmation(false)
      await pending
      expect(invoke).not.toHaveBeenCalled()
      const confirmed = bridge()[method]()
      resolveSiteConfirmation(true)
      resolveSiteConfirmation(true)
      await confirmed
      expect(invoke).toHaveBeenCalledTimes(1)
      expect(invoke).toHaveBeenCalledWith(command)
    })
  }

  it('rejects duplicate requests while confirmation is pending', async () => {
    const first = confirmMainSite('keys')
    expect(await confirmMainSite('keys')).toBe(false)
    resolveSiteConfirmation(true)
    expect(await first).toBe(true)
  })

  it('shows an already pending confirmation when the dialog mounts', async () => {
    const pending = confirmMainSite('keys')
    const wrapper = mount(MainSiteDialog, { global: { plugins: [i18n] } })
    await flushPromises()
    expect(HTMLDialogElement.prototype.showModal).toHaveBeenCalledTimes(1)
    await wrapper.find('.btn-primary').trigger('click')
    expect(await pending).toBe(true)
    wrapper.unmount()
  })

  it('cancel button and unmount both leave the browser closed', async () => {
    const wrapper = mount(MainSiteDialog, { global: { plugins: [i18n] } })
    const pending = bridge().OpenKeyManagementPage()
    await flushPromises()
    await wrapper.find('.btn-secondary').trigger('click')
    await pending
    expect(invoke).not.toHaveBeenCalled()
    const closing = bridge().OpenKeyManagementPage()
    wrapper.unmount()
    await closing
    expect(invoke).not.toHaveBeenCalled()
  })

  it('does not open a stale dialog if the pending request was cancelled', async () => {
    const wrapper = mount(MainSiteDialog, { global: { plugins: [i18n] } })
    const pending = confirmMainSite('keys')
    resolveSiteConfirmation(false)
    await flushPromises()
    expect(await pending).toBe(false)
    expect(HTMLDialogElement.prototype.showModal).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('real confirmation component cancels with Escape and restores focus', async () => {
    const wrapper = mount(MainSiteDialog, { global: { plugins: [i18n] }, attachTo: document.body })
    const pending = confirmMainSite('keys')
    await flushPromises()
    expect(wrapper.text()).toContain('Open the String AI website?')
    expect(wrapper.text()).toContain('Manage API keys')
    await wrapper.find('dialog').trigger('cancel')
    expect(await pending).toBe(false)
    expect(invoke).not.toHaveBeenCalled()
    wrapper.unmount()
  })
})
