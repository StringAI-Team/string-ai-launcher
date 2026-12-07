import type { ClientStatus } from './bridge'
import { i18n } from './i18n'

const order: Record<string, number> = {
  codex_desktop: 0,
  workbuddy_cn: 1,
  claude_desktop: 2,
  codex: 4,
  claude_code: 5,
}

export function isDesktopClient(client: ClientStatus): boolean {
  return client.kind === 'desktop' || client.id === 'claude_desktop'
    || client.id === 'codex_desktop' || client.id === 'workbuddy_cn'
}

export function orderedClients(clients: readonly ClientStatus[]): ClientStatus[] {
  const rank = (client: ClientStatus) => order[client.id] ?? (isDesktopClient(client) ? 3 : 6)
  return [...clients].sort((a, b) => rank(a) - rank(b))
}

export function clientName(client: ClientStatus): string {
  return client.id === 'codex_desktop' ? i18n.global.t('experience.clients.chatgptDesktop') : client.name
}

export function clientDescription(client: ClientStatus): string {
  const key = `experience.clients.descriptions.${client.id}`
  return i18n.global.te(key) ? i18n.global.t(key) : ''
}

export function preferredGuideClient(clients: readonly ClientStatus[]) {
  for (const client of orderedClients(clients)) {
    if (client.status === 'coming_soon' || client.conflict) continue
    if (client.installed && client.enabled) return { client, action: 'configure' as const }
    if (!client.installed && client.installable) return { client, action: 'install' as const }
    if (!client.installed && client.website) return { client, action: 'download' as const }
  }
  return null
}
