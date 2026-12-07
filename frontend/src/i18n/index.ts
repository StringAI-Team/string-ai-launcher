import { createI18n } from 'vue-i18n'
import en from './locales/en.json'
import zhCN from './locales/zh-CN.json'
import experienceEN from './locales/experience.en.json'
import experienceZH from './locales/experience.zh-CN.json'
import resourcesEN from './locales/resources.en.json'
import resourcesZH from './locales/resources.zh-CN.json'
import maintenanceEN from './locales/maintenance.en.json'
import maintenanceZH from './locales/maintenance.zh-CN.json'

export type AppLocale = 'zh-CN' | 'en'

export const SUPPORTED_LOCALES: AppLocale[] = ['zh-CN', 'en']

export const LOCALE_NATIVE_NAMES: Record<AppLocale, string> = {
  'zh-CN': '简体中文',
  en: 'English',
}

export function isAppLocale(v: string): v is AppLocale {
  return SUPPORTED_LOCALES.includes(v as AppLocale)
}

const STORAGE_KEY = 'stringai.locale'

export function readStoredLocale(): AppLocale | null {
  try {
    const v = localStorage.getItem(STORAGE_KEY)
    if (v && isAppLocale(v)) return v
  } catch {
    // ignore
  }
  return null
}

export function setAppLocale(locale: AppLocale) {
  i18n.global.locale.value = locale
  try {
    localStorage.setItem(STORAGE_KEY, locale)
  } catch {
    // ignore
  }
}

export function initLocaleFromStorage(): AppLocale {
  const stored = readStoredLocale() || (navigator.language.startsWith('zh') ? 'zh-CN' : 'en')
  setAppLocale(stored)
  return stored
}

export const i18n = createI18n({
  legacy: false,
  locale: 'zh-CN',
  fallbackLocale: 'en',
  messages: {
    en: { ...en, experience: experienceEN, resources: resourcesEN, maintenance: maintenanceEN },
    'zh-CN': { ...zhCN, experience: experienceZH, resources: resourcesZH, maintenance: maintenanceZH },
  },
})
