import { afterAll, describe, expect, it } from 'vitest'

const sources = import.meta.glob('../components/HomeView.vue', { eager: true, query: '?raw', import: 'default' }) as Record<string, string>
const style = document.createElement('style')
style.textContent = sources['../components/HomeView.vue'].match(/<style scoped>([\s\S]*?)<\/style>/)![1]
document.head.append(style)
const rules = Array.from(style.sheet!.cssRules)
const rule = (selector: string) => (rules.find((rule) => (rule as CSSStyleRule).selectorText === selector) as CSSStyleRule).style
afterAll(() => style.remove())

describe('account layout', () => {
  it('lets account metrics move below the identity when content needs more space', () => {
    expect(rule('.profile-panel').display).toBe('flex')
    expect(rule('.profile-panel').getPropertyValue('flex-wrap')).toBe('wrap')
    expect(rule('.profile-main').getPropertyValue('flex')).toBe('1 1 220px')
  })

  it('contains key counts without clipping', () => {
    expect(rule('.overview-metrics').getPropertyValue('min-width')).toBe('0')
    expect(rule('.overview-metrics').getPropertyValue('max-width')).toBe('100%')
    expect(rule('.overview-metrics').getPropertyValue('grid-template-columns')).toBe('minmax(0, 1fr)')
    expect(rule('.overview-metrics').getPropertyValue('flex')).toBe('0 1 360px')
    expect(rule('.overview-metrics').getPropertyValue('width')).toBe('360px')
    expect(rule('.metric-card').getPropertyValue('min-width')).toBe('0')
    expect(rule('.metric-value').getPropertyValue('overflow-wrap')).toBe('anywhere')
    expect(rule('.metric-value').getPropertyValue('overflow')).not.toBe('hidden')
    expect(rule('.metric-value').getPropertyValue('text-overflow')).not.toBe('ellipsis')
  })

  it('reflows key actions using the list width rather than the window width', () => {
    expect(rule('.keys-section').getPropertyValue('container-type')).toBe('inline-size')
    expect(rule('.key-row').getPropertyValue('grid-template-columns')).toBe('minmax(0, 0.7fr) minmax(0, 1fr) auto')
    expect(rule('.key-mid').getPropertyValue('min-width')).toBe('0')
    expect(rule('.key-row-actions').getPropertyValue('flex-wrap')).toBe('wrap')
    expect(rule('.key-configure-button').getPropertyValue('max-width')).toBe('100%')
    expect(sources['../components/HomeView.vue']).toContain('@container (max-width: 560px)')
  })
})
