import { describe, expect, it } from 'vitest'
import { intersectRect, placeTour } from '../tourPosition'

describe('anchored tour placement', () => {
  it.each([
    [{ left: 24, top: 110, right: 540, bottom: 360 }, { width: 980, height: 680 }, 'right'],
    [{ left: 420, top: 110, right: 940, bottom: 360 }, { width: 980, height: 680 }, 'left'],
    [{ left: 110, top: 60, right: 610, bottom: 260 }, { width: 720, height: 560 }, 'below'],
    [{ left: 110, top: 300, right: 610, bottom: 500 }, { width: 720, height: 560 }, 'above'],
  ] as const)('fits beside the visible target without overlap (%j)', (target, viewport, side) => {
    const result = placeTour(target, viewport, 220)
    expect(result.left).toBeGreaterThanOrEqual(16)
    expect(result.left + result.width).toBeLessThanOrEqual(viewport.width - 16)
    expect(result.top).toBeGreaterThanOrEqual(16)
    const height = Math.min(220, result.maxHeight)
    expect(result.top + height).toBeLessThanOrEqual(viewport.height - 16)
    if (side === 'right') expect(result.left).toBeGreaterThan(target.right)
    if (side === 'left') expect(result.left + result.width).toBeLessThan(target.left)
    if (side === 'below') expect(result.top).toBeGreaterThan(target.bottom)
    if (side === 'above') expect(result.top + height).toBeLessThan(target.top)
  })

  it('clips scroll targets and handles missing targets without invalid geometry', () => {
    expect(intersectRect({ left: 10, top: -60, right: 500, bottom: 400 }, { left: 20, top: 20, right: 480, bottom: 240 })).toEqual({ left: 20, top: 20, right: 480, bottom: 240 })
    expect(intersectRect({ left: 0, top: -100, right: 500, bottom: -20 }, { left: 0, top: 0, right: 500, bottom: 300 })).toBeNull()
    expect(placeTour(null, { width: 720, height: 560 }, 250)).toEqual({ left: 200, top: 155, width: 320, maxHeight: 528 })
  })
})
