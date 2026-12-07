import type { ClientStatus, KeySelectSummary } from './bridge'

export function isAvailableKey(key: KeySelectSummary): boolean {
  return key.id > 0 && key.status === 'active' && !key.is_hidden && key.purpose !== 'webchat'
}

export function isKeyCompatible(key: KeySelectSummary, clientID: string): boolean {
  return isAvailableKey(key) && ['codex', 'codex_desktop', 'workbuddy_cn', 'claude_code'].includes(clientID)
}

// Older installs have only redacted previews, not an authoritative saved ID.
export function matchingConfiguredKey(keys: KeySelectSummary[], client: ClientStatus): KeySelectSummary | null {
  if (!client.configured || client.foreignURL || client.conflict) return null
  if (client.configuredKeyId) return keys.find((key) => key.id === client.configuredKeyId) ?? null
  const preview = client.keyPreview?.split('...')
  if (preview?.length !== 2 || preview.some((part) => part.length < 4)) return null
  const matches = keys.filter((key) => {
    const parts = key.masked_key?.split('...')
    return parts?.length === 2 && parts.every((part) => part.length >= 4)
      && (parts[0].startsWith(preview[0]) || preview[0].startsWith(parts[0]))
      && (parts[1].endsWith(preview[1]) || preview[1].endsWith(parts[1]))
  })
  return matches.length === 1 ? matches[0] : null
}
