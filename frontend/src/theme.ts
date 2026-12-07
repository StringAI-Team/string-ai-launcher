export type AppTheme = 'system' | 'light' | 'dark'

const STORAGE_KEY = 'stringai.theme'

export function isAppTheme(v: string): v is AppTheme {
  return v === 'system' || v === 'light' || v === 'dark'
}

export function readStoredTheme(): AppTheme | null {
  try {
    const v = localStorage.getItem(STORAGE_KEY)
    if (v && isAppTheme(v)) return v
  } catch {
    // ignore
  }
  return null
}

export function writeStoredTheme(theme: AppTheme) {
  try {
    localStorage.setItem(STORAGE_KEY, theme)
  } catch {
    // ignore
  }
}

/** 把 theme 应用到 <html data-theme="...">；system 时移除属性，交给 CSS media */
export function applyTheme(theme: AppTheme) {
  const root = document.documentElement
  if (theme === 'system') {
    root.removeAttribute('data-theme')
  } else {
    root.setAttribute('data-theme', theme)
  }
  writeStoredTheme(theme)
}

export function initThemeFromStorage() {
  const t = readStoredTheme() || 'system'
  applyTheme(t)
  return t
}
