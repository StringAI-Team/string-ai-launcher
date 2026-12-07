import { afterAll, describe, expect, it } from 'vitest'

const sources = import.meta.glob('../components/MainView.vue', { eager: true, query: '?raw', import: 'default' }) as Record<string, string>
const style = document.createElement('style')
style.textContent = sources['../components/MainView.vue'].match(/<style scoped>([\s\S]*?)<\/style>/)![1]
document.head.append(style)
const rules = Array.from(style.sheet!.cssRules)
const rule = (selector: string) => (rules.find((rule) => (rule as CSSStyleRule).selectorText === selector) as CSSStyleRule).style
afterAll(() => style.remove())

describe('setup dialog layout', () => {
  it('leaves space on both sides of the website toolbar', () => {
    const spacing = rule('.setup-key-actions')
    expect(spacing.getPropertyValue('margin')).toBe('16px 0')
  })

  it('does not paint a second guide border on the actual controls', () => {
    expect(rules.some((rule) => (rule as CSSStyleRule).selectorText === '[data-guide-target="true"]')).toBe(false)
  })

  it('leaves breathing room inside the connection highlight without shifting when the guide closes', () => {
    const connection = rule('.setup-modal .setup-connection')
    expect(connection.getPropertyValue('padding')).toBe('16px')
    expect(connection.getPropertyValue('border-top')).toBe('0')
    expect(rule('.modal.setup-modal').getPropertyValue('width')).toBe('min(520px, 100%)')
  })

  it('insets scrollable key options so their keyboard focus rings are not clipped', () => {
    const list = rule('.setup-key-list')
    expect(list.padding).toBe('6px')
    expect(list.getPropertyValue('border-radius')).toBe('var(--radius-control)')
    expect(list.getPropertyValue('overflow-y')).toBe('auto')
  })

  it('keeps each key row tall enough for its saved badge when the list scrolls', () => {
    expect(rule('.setup-key-option').getPropertyValue('flex-shrink')).toBe('0')
    expect(rule('.setup-key-option').getPropertyValue('height')).toBe('')
  })
})
