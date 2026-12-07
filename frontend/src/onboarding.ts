const prefix = 'stringai.launcher.wizard.'

export function guidePreference(name: 'seen' | 'resume' | 'completed'): boolean {
  try { return localStorage.getItem(prefix + name) === 'true' }
  catch { return false }
}

export function setGuidePreference(name: 'seen' | 'resume' | 'completed', enabled: boolean) {
  try {
    if (enabled) localStorage.setItem(prefix + name, 'true')
    else localStorage.removeItem(prefix + name)
  } catch {
    // Unavailable preference storage must not block configuration or launch.
  }
}
