import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import OnboardingTour from '../components/OnboardingTour.vue'

const rect = (left: number, top: number, right: number, bottom: number) =>
  ({ left, top, right, bottom, x: left, y: top, width: right - left, height: bottom - top, toJSON() {} })

afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks() })

describe('tour highlight clipping', () => {
  it.each([false, true])('respects the actual scroll boundary (fixed modal: %s)', async (fixed) => {
    const page = document.createElement('main')
    page.style.overflow = 'hidden'
    const mask = document.createElement('div')
    mask.style.position = fixed ? 'fixed' : 'static'
    const modal = document.createElement('div')
    modal.style.overflowY = 'auto'
    const controls = document.createElement('div')
    controls.id = 'connection-controls'
    page.append(mask)
    mask.append(modal)
    modal.append(controls)
    document.body.append(page)
    vi.spyOn(page, 'getBoundingClientRect').mockReturnValue(rect(250, 0, 980, 680))
    vi.spyOn(mask, 'getBoundingClientRect').mockReturnValue(rect(0, 0, 980, 680))
    vi.spyOn(modal, 'getBoundingClientRect').mockReturnValue(rect(40, 60, 580, 600))
    vi.spyOn(controls, 'getBoundingClientRect').mockReturnValue(rect(60, 40, 540, 100))

    const wrapper = mount(OnboardingTour, {
      props: { targetSelector: '#connection-controls', fallbackSelector: '#missing', label: 'Tutorial' },
      global: { stubs: { teleport: true } },
    })
    await flushPromises()
    const focus = wrapper.get('.tour-focus').element as HTMLElement
    expect(focus.style.left).toBe(fixed ? '56px' : '246px')
    expect(focus.style.width).toBe(fixed ? '488px' : '298px')
    expect(focus.style.top).toBe('56px')
    expect(focus.style.height).toBe('48px')
    wrapper.unmount()
  })
})
