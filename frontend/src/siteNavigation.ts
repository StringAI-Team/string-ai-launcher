import { shallowRef } from 'vue'

export type SiteDestination = 'login' | 'keys'
export const siteConfirmation = shallowRef<SiteDestination | null>(null)
let resolvePending: ((confirmed: boolean) => void) | null = null

export function confirmMainSite(destination: SiteDestination): Promise<boolean> {
  if (resolvePending) return Promise.resolve(false)
  siteConfirmation.value = destination
  return new Promise((resolve) => { resolvePending = resolve })
}

export function resolveSiteConfirmation(confirmed: boolean) {
  const resolve = resolvePending
  resolvePending = null
  siteConfirmation.value = null
  resolve?.(confirmed)
}
