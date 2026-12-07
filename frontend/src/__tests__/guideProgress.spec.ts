import { afterEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import SetupGuide from '../components/SetupGuide.vue'
import { i18n } from '../i18n'

enableAutoUnmount(afterEach)
describe('anchored guide progress', () => {
  it.each(['en', 'zh-CN'] as const)('tracks operation state without duplicating controls in %s', async (locale) => {
    i18n.global.locale.value = locale
    const wrapper = mount(SetupGuide, { props: { step: 1, page: 1, guest: false, busy: false, failed: false, completed: false, description: 'experience.guide.location.client', targetSelector: '#target', fallbackSelector: '#fallback' }, global: { plugins: [i18n], stubs: { teleport: true } } })
    expect(wrapper.findAll('.steps .complete')).toHaveLength(1)
    expect(wrapper.find('[aria-current=step]').attributes('data-status')).toBe('current')
    expect(wrapper.find('select, input, [role=radiogroup], [aria-modal=true]').exists()).toBe(false)
    expect(wrapper.find('.guide-locate').exists()).toBe(false)
    await wrapper.find('.guide-next').trigger('click')
    expect(wrapper.emitted('next')).toHaveLength(1)
    await wrapper.setProps({ step: 2, page: 2, busy: true, description: 'experience.guide.location.working' })
    expect(wrapper.find('[aria-current=step]').attributes('data-status')).toBe('running')
    expect(wrapper.find('header button').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('.guide-next').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('.guide-back').attributes('disabled')).toBeUndefined()
    await wrapper.setProps({ page: 0 })
    expect(wrapper.find('.guide-back').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[aria-current=step]').attributes('data-status')).toBe('complete')
    expect(wrapper.findAll('.steps .complete')).toHaveLength(2)
    await wrapper.setProps({ page: 2 })
    await wrapper.setProps({ busy: false, failed: true })
    expect(wrapper.find('[aria-current=step]').attributes('data-status')).toBe('failed')
    await wrapper.setProps({ step: 3, page: 3, failed: false, completed: true, description: 'experience.guide.location.done' })
    expect(wrapper.findAll('.steps .complete')).toHaveLength(4)
    await wrapper.find('.guide-finish').trigger('click')
    expect(wrapper.emitted('close')).toHaveLength(1)
    wrapper.unmount()
  })
})
