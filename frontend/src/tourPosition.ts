export interface TourRect { left: number; top: number; right: number; bottom: number }

export function placeTour(target: TourRect | null, viewport: { width: number; height: number }, height: number) {
  const margin = 16
  const gap = 16
  const width = Math.min(320, viewport.width - margin * 2)
  const maxHeight = viewport.height - margin * 2
  const wantedHeight = Math.min(height, maxHeight)
  const clampX = (left: number) => Math.max(margin, Math.min(left, viewport.width - width - margin))
  const clampY = (top: number) => Math.max(margin, Math.min(top, viewport.height - wantedHeight - margin))
  if (!target) return { left: clampX((viewport.width - width) / 2), top: clampY((viewport.height - wantedHeight) / 2), width, maxHeight }
  if (target.right + gap + width <= viewport.width - margin) {
    return { left: target.right + gap, top: clampY(target.top), width, maxHeight }
  }
  if (target.left - gap - width >= margin) {
    return { left: target.left - gap - width, top: clampY(target.top), width, maxHeight }
  }
  const below = viewport.height - margin - target.bottom - gap
  const above = target.top - gap - margin
  const left = clampX((target.left + target.right - width) / 2)
  if (below >= wantedHeight || below >= above) {
    return { left, top: target.bottom + gap, width, maxHeight: Math.max(0, below) }
  }
  return { left, top: Math.max(margin, target.top - gap - wantedHeight), width, maxHeight: Math.max(0, above) }
}

export function intersectRect(rect: TourRect, clip: TourRect): TourRect | null {
  const result = { left: Math.max(rect.left, clip.left), top: Math.max(rect.top, clip.top), right: Math.min(rect.right, clip.right), bottom: Math.min(rect.bottom, clip.bottom) }
  return result.right > result.left && result.bottom > result.top ? result : null
}
