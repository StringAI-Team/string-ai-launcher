import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { applyTheme, initThemeFromStorage, readStoredTheme } from '../theme'

beforeEach(() => {
  localStorage.clear()
  document.documentElement.removeAttribute('data-theme')
})

afterEach(() => {
  localStorage.clear()
  document.documentElement.removeAttribute('data-theme')
})

describe('theme preference', () => {
  it('defaults to the live system media query without pinning a theme', () => {
    expect(initThemeFromStorage()).toBe('system')
    expect(document.documentElement.hasAttribute('data-theme')).toBe(false)
  })

  it.each(['light', 'dark'] as const)('preserves the explicit %s override until system is selected', (theme) => {
    applyTheme(theme)
    expect(initThemeFromStorage()).toBe(theme)
    expect(document.documentElement.dataset.theme).toBe(theme)
    applyTheme('system')
    expect(readStoredTheme()).toBe('system')
    expect(document.documentElement.hasAttribute('data-theme')).toBe(false)
  })

  it('ignores invalid stored values', () => {
    localStorage.setItem('stringai.theme', 'invalid')
    expect(initThemeFromStorage()).toBe('system')
    expect(document.documentElement.hasAttribute('data-theme')).toBe(false)
  })
})
