import type { ResourceSummary } from './bridge'

export interface ResourceGroup {
  id: string
  name: string
  entries: ResourceSummary[]
}

export function groupResources(items: ResourceSummary[]): ResourceGroup[] {
  const groups = new Map<string, ResourceGroup>()
  for (const item of items) {
    const id = item.kind === 'mcp' ? item.groupId : item.id
    const group = groups.get(id)
    if (group) group.entries.push(item)
    else groups.set(id, {
      id,
      name: id === 'string-image' ? 'stringai-image' : item.name,
      entries: [item],
    })
  }
  return Array.from(groups.values())
}
