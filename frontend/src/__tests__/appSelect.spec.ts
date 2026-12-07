import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import AppSelect from '../components/AppSelect.vue'

const options = [
  { value: 'codex', label: 'Codex CLI' },
  { value: 'claude', label: 'Claude CLI' },
  { value: 'workbuddy', label: 'WorkBuddy CN' },
]
const wrappers: ReturnType<typeof mount>[] = []
function render(props = {}) {
  const wrapper = mount(AppSelect, { attachTo: document.body, props: { modelValue: null, options, label: 'Client', placeholder: 'Choose client', ...props } })
  wrappers.push(wrapper)
  return wrapper
}
afterEach(() => {
  wrappers.splice(0).forEach((wrapper) => wrapper.unmount())
  vi.restoreAllMocks()
})

describe('shared themed select', () => {
  it('keeps every launcher dropdown on the shared themed component', () => {
    const sources = import.meta.glob('../components/*.vue', { eager: true, query: '?raw', import: 'default' }) as Record<string, string>
    for (const [file, source] of Object.entries(sources)) {
      expect(source, file).not.toMatch(/<select\b/i)
      if (file.endsWith('/AppSelect.vue')) continue
      expect(source, file).not.toMatch(/role="(?:combobox|listbox)"/)
    }
    for (const name of ['HomeView', 'ConnectionCheck', 'SettingsSheet']) {
      expect(sources[`../components/${name}.vue`]).toContain('<AppSelect')
    }
  })

  it('renders an accessible menu without a native popup or placeholder option', async () => {
    const wrapper = render({ modelValue: 'claude' })
    const trigger = wrapper.get('[role=combobox]')
    await trigger.trigger('click')
    const list = document.querySelector('[role=listbox]')!
    expect(trigger.attributes('aria-controls')).toBe(list.id)
    expect(list.parentElement).toBe(document.body)
    expect(list.querySelectorAll('[role=option]')).toHaveLength(3)
    expect(list.querySelector('[aria-selected=true]')?.textContent).toBe('Claude CLI')
    expect(document.querySelector('select')).toBeNull()
    ;(list.querySelectorAll('[role=option]')[0] as HTMLElement).click()
    await flushPromises()
    expect(wrapper.emitted('update:modelValue')).toEqual([['codex']])
    expect(document.querySelector('[role=listbox]')).toBeNull()
    expect(document.activeElement).toBe(trigger.element)
  })

  it.each([{ options: [] }, { disabled: true }])('does not open unavailable selections: %j', async (props) => {
    const wrapper = render(props)
    expect(wrapper.get('button').attributes('disabled')).toBeDefined()
    await wrapper.get('button').trigger('click')
    await wrapper.get('button').trigger('keydown', { key: 'ArrowDown' })
    expect(document.querySelector('[role=listbox]')).toBeNull()
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
  })

  it('supports arrows, Home, End and Enter without moving focus out of a parent dialog', async () => {
    const wrapper = render()
    const trigger = wrapper.get('button')
    ;(trigger.element as HTMLButtonElement).focus()
    await trigger.trigger('keydown', { key: 'ArrowDown' })
    await trigger.trigger('keydown', { key: 'End' })
    expect(document.querySelector('[data-active=true]')?.textContent).toBe('WorkBuddy CN')
    await trigger.trigger('keydown', { key: 'ArrowDown' })
    expect(document.querySelector('[data-active=true]')?.textContent).toBe('Codex CLI')
    await trigger.trigger('keydown', { key: 'ArrowUp' })
    await trigger.trigger('keydown', { key: 'Home' })
    await trigger.trigger('keydown', { key: 'ArrowDown' })
    expect(document.activeElement).toBe(trigger.element)
    await trigger.trigger('keydown', { key: 'Enter' })
    expect(wrapper.emitted('update:modelValue')).toEqual([['claude']])
  })

  it('Escape dismisses only the menu and leaves the parent dialog open', async () => {
    const wrapper = render()
    const parentKeydown = vi.fn()
    wrapper.element.addEventListener('keydown', parentKeydown)
    await wrapper.get('button').trigger('click')
    await wrapper.get('button').trigger('keydown', { key: 'Escape' })
    expect(document.querySelector('[role=listbox]')).toBeNull()
    expect(parentKeydown).not.toHaveBeenCalled()
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
    await wrapper.get('button').trigger('keydown', { key: 'Escape' })
    expect(parentKeydown).toHaveBeenCalledOnce()
  })

  it('closes on Tab or an outside click without selecting the active option', async () => {
    const wrapper = render()
    await wrapper.get('button').trigger('click')
    await wrapper.get('button').trigger('keydown', { key: 'Tab' })
    expect(document.querySelector('[role=listbox]')).toBeNull()
    await wrapper.get('button').trigger('click')
    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    await flushPromises()
    expect(document.querySelector('[role=listbox]')).toBeNull()
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
  })

  it('supports type-ahead and Space to select', async () => {
    const wrapper = render()
    await wrapper.get('button').trigger('keydown', { key: 'w' })
    expect(document.querySelector('[data-active=true]')?.textContent).toBe('WorkBuddy CN')
    await wrapper.get('button').trigger('keydown', { key: ' ' })
    expect(wrapper.emitted('update:modelValue')).toEqual([['workbuddy']])
  })

  it('does not invalidate a connection when reselecting the current model', async () => {
    const wrapper = render({ modelValue: 'codex' })
    await wrapper.get('button').trigger('click')
    await wrapper.get('button').trigger('keydown', { key: 'Enter' })
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
  })

  it('closes an open menu when options empty or testing disables the control', async () => {
    const wrapper = render()
    await wrapper.get('button').trigger('click')
    await wrapper.setProps({ disabled: true })
    expect(document.querySelector('[role=listbox]')).toBeNull()
    await wrapper.setProps({ disabled: false })
    await wrapper.get('button').trigger('click')
    await wrapper.setProps({ options: [] })
    expect(document.querySelector('[role=listbox]')).toBeNull()
  })

  it('opens upwards near the viewport edge and removes the popup on unmount', async () => {
    const wrapper = render()
    vi.spyOn(wrapper.get('button').element, 'getBoundingClientRect').mockReturnValue({
      top: window.innerHeight - 60, bottom: window.innerHeight - 20, left: 20, right: 320, width: 300, height: 40, x: 20, y: window.innerHeight - 60, toJSON: () => ({}),
    })
    await wrapper.get('button').trigger('click')
    const menu = document.querySelector<HTMLElement>('[role=listbox]')!
    expect(menu.style.bottom).toBe('66px')
    expect(menu.style.top).toBe('')
    expect(menu.style.width).toBe('300px')
    wrapper.unmount()
    expect(document.querySelector('[role=listbox]')).toBeNull()
    wrappers.splice(wrappers.indexOf(wrapper), 1)
  })
})
