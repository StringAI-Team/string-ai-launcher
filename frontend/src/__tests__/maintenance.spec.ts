import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import MainView from '../components/MainView.vue'
import { i18n } from '../i18n'
import { errorText, onEvent, offEvents } from '../bridge'
import en from '../i18n/locales/maintenance.en.json'
import zh from '../i18n/locales/maintenance.zh-CN.json'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
const native = vi.mocked(invoke)
const options = { props: { installMsg: 'Old progress' }, global: { plugins: [i18n], stubs: { teleport: true } } }
enableAutoUnmount(afterEach)
beforeEach(() => {
  Object.defineProperty(window, '__TAURI_INTERNALS__', { value: {}, configurable: true })
  localStorage.clear()
  i18n.global.locale.value = 'en'
  native.mockReset()
})

describe('installer maintenance', () => {
  it.each(['en', 'zh-CN'] as const)('keeps all uninstall entry styles and placement consistent (%s)', async locale => {
    i18n.global.locale.value = locale
    const base = { installed: true, kind: 'desktop', configured: true, enabled: true, status: 'stable' }
    native.mockImplementation(async command => {
      if (command === 'get_clients') return [
        { ...base, id: 'codex_desktop', name: 'Codex Desktop', uninstallable: true, uninstallHelp: true, uninstallHelpKind: 'system' },
        { ...base, id: 'workbuddy_cn', name: 'WorkBuddyCN', uninstallHelp: true, uninstallHelpKind: 'system' },
        { ...base, id: 'claude_desktop', name: 'Claude Desktop', configured: false, enabled: false, uninstallHelp: true, uninstallHelpKind: 'guide' },
        { ...base, id: 'claude_code', name: 'Claude CLI', installed: false, uninstallHelp: false },
      ]
      if (command === 'plan_tool_uninstall') return { id: 'uninstall-plan', removePaths: ['package:fixture'], preservePaths: ['fixture/config'], steps: [] }
      return {}
    })
    const wrapper = mount(MainView, options)
    await flushPromises()
    const entries = wrapper.findAll('.uninstall-entry')
    expect(entries).toHaveLength(3)
    expect(entries.map(entry => entry.text())).toEqual(locale === 'en'
      ? ['Uninstall', 'Uninstall in system settings', 'Uninstall guide']
      : ['卸载', '前往系统卸载', '卸载指南'])
    for (const entry of entries) {
      expect(entry.classes()).toEqual(entries[0].classes())
      expect(entry.element.parentElement?.className).toBe('action-maintenance')
      expect(entry.element.parentElement?.nextElementSibling).toBeNull()
      expect(entry.find('svg').classes()).toContain('lucide-trash2-icon')
      expect(entry.classes()).not.toContain('btn-danger-soft')
    }
    await entries[0].trigger('click')
    await flushPromises()
    expect(native).toHaveBeenCalledWith('plan_tool_uninstall', { toolId: 'codex_desktop' })
    expect(wrapper.find('.install-modal .modal-foot .btn-danger-soft').exists()).toBe(true)
    expect(native.mock.calls.some(([command]) => command === 'run_tool_uninstall')).toBe(false)
    await wrapper.get('.install-modal .modal-foot .btn-ghost').trigger('click')
    await flushPromises()
    expect(native).toHaveBeenCalledWith('cancel_tool_action', { planId: 'uninstall-plan' })
  })

  it.each([false, true])('offers restart only with native support (%s)', async canRestart => {
    native.mockResolvedValue([{ id: canRestart ? 'codex_desktop' : 'codex', name: 'Client', installed: true, configured: true, running: true, canRestart, kind: canRestart ? 'desktop' : 'cli', enabled: true }])
    const wrapper = mount(MainView, options)
    await flushPromises()
    expect(wrapper.find(`.action-tools button[title="${i18n.global.t('main.confirmRestart')}"]`).exists()).toBe(canRestart)
  })

  it('has matching translated errors', () => {
    expect(Object.keys(en.errors)).toEqual(Object.keys(zh.errors))
    for (const code of Object.keys(en.errors)) expect(errorText({ code, message: 'technical detail' })).not.toContain('technical detail')
  })

  it.each([
    ['INSTALL_ADMIN_REQUIRED', '0x80073D28'],
    ['INSTALL_CLI_VERIFY_FAILED', 'before replacing the current version'],
    ['INSTALL_CLI_VERIFY_TIMEOUT', 'current version was not replaced'],
  ])('keeps %s visible without retrying and opens help only on click', async (code, expected) => {
    let finish!: (reason: unknown) => void
    native.mockImplementation(async command => {
      if (command === 'get_clients') return [{ id: 'codex_desktop', name: 'Codex Desktop', kind: 'desktop', installed: false, enabled: true, installable: true }]
      if (command === 'plan_tool_action') return { id: 'once', steps: [], downloadSize: 1 }
      if (command === 'run_tool_action') return new Promise((_, reject) => { finish = reject })
      return {}
    })
    const wrapper = mount(MainView, options)
    await flushPromises()
    await wrapper.get('[data-tour-action=install]').trigger('click')
    await flushPromises()
    await wrapper.get('.install-modal .btn-primary').trigger('click')
    await wrapper.get('.install-modal .btn-primary').trigger('click')
    expect(native.mock.calls.filter(([cmd]) => cmd === 'run_tool_action')).toHaveLength(1)
    expect(wrapper.get('.install-progress').text()).not.toContain('Old progress')
    finish({ code, message: 'technical detail' })
    await flushPromises()
    expect(wrapper.get('.install-modal [role=alert]').text()).toContain(expected)
    expect(wrapper.find('.install-modal .btn-primary').exists()).toBe(false)
    expect(native.mock.calls.some(([cmd]) => cmd === 'open_client_help')).toBe(false)
    await wrapper.get('.install-modal .btn-secondary').trigger('click')
    expect(native).toHaveBeenCalledWith('open_client_help', { clientId: 'codex_desktop', topic: 'install' })
    expect(native.mock.calls.filter(([cmd]) => cmd === 'run_tool_action')).toHaveLength(1)
  })

  it.each(['workbuddy_cn', 'claude_code', 'claude_desktop'])('offers honest maintenance help for %s without direct deletion', async id => {
    native.mockResolvedValue([{ id, name: id, installed: true, kind: id === 'claude_code' ? 'cli' : 'desktop', status: 'disabled', enabled: false, uninstallable: false, uninstallHelp: true, uninstallHelpKind: id === 'claude_code' ? 'guide' : 'system' }])
    const wrapper = mount(MainView, options)
    await flushPromises()
    const help = wrapper.get('.action-maintenance .uninstall-entry')
    expect(help.text()).toBe(id === 'claude_code' ? 'Uninstall guide' : 'Uninstall in system settings')
    expect(help.classes()).toContain('btn-secondary')
    await help.trigger('click')
    expect(native).toHaveBeenCalledWith('open_client_help', { clientId: id, topic: 'uninstall' })
    expect(native.mock.calls.some(([cmd]) => cmd === 'run_tool_uninstall')).toBe(false)
    if (id === 'claude_desktop') {
      expect(wrapper.find('[data-tour-action=configure]').exists()).toBe(false)
      expect(wrapper.find('[data-tour-action=open]').exists()).toBe(true)
      expect(wrapper.text()).toContain('Configuration guide')
    }
  })

  it('disposing view progress preserves other subscribers', async () => {
    const first = vi.fn(), second = vi.fn()
    vi.mocked(listen).mockResolvedValueOnce(first).mockResolvedValueOnce(second)
    const dispose = onEvent('test-install-progress', () => {})
    onEvent('test-install-progress', () => {})
    dispose()
    await flushPromises()
    expect(first).toHaveBeenCalledTimes(1)
    expect(second).not.toHaveBeenCalled()
    offEvents('test-install-progress')
    await flushPromises()
    expect(second).toHaveBeenCalledTimes(1)
  })
})
