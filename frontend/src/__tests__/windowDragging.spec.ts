import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, shallowMount } from '@vue/test-utils'
import AppShell from '../components/AppShell.vue'
import { i18n } from '../i18n'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
enableAutoUnmount(afterEach)

const mountShell = () => shallowMount(AppShell, {
  props: { guest: true, installMsg: '' },
  global: { plugins: [i18n] },
})

describe('window dragging', () => {
  it('makes the brand background, logo and name native drag targets', () => {
    const wrapper = mountShell()
    for (const selector of ['.side-brand', '.side-brand-icon', '.side-brand-name']) {
      expect(wrapper.get(selector).attributes()).toHaveProperty('data-tauri-drag-region')
    }
    expect(wrapper.get('.side-brand-icon').attributes('draggable')).toBe('false')
  })

  it('keeps navigation and account controls outside drag regions', async () => {
    const wrapper = mountShell()
    await flushPromises()
    for (const control of wrapper.findAll('button, input, select, a')) {
      expect(control.element.closest('[data-tauri-drag-region]')).toBeNull()
    }
    await wrapper.get('.account-action').trigger('click')
    expect(wrapper.emitted('login')).toHaveLength(1)
    await wrapper.get('.resource-nav').trigger('click')
    expect(wrapper.find('resources-view-stub').exists()).toBe(true)
  })
})
