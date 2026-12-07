const PRODUCTION_ORIGIN = 'https://www.string.ink'

export function resolveAvatarURL(value?: string): string {
  const raw = value?.trim()
  if (!raw) return ''
  try {
    return new URL(raw, PRODUCTION_ORIGIN).toString()
  } catch {
    return ''
  }
}
