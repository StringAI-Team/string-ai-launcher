<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ResourceSummary } from '../bridge'
import type { ResourceGroup } from '../resourceGroups'
import ResourceClient from './ResourceClient.vue'

const props = defineProps<{ group: ResourceGroup; disabled: boolean; categoryLabel: string }>()
const emit = defineEmits<{ toggle: [item: ResourceSummary]; updated: [item: ResourceSummary]; busy: [id: string] }>()
const { t } = useI18n()
const item = computed(() => props.group.entries[0])
const contents = computed(() => {
  const byContent = new Map<string, string[]>()
  for (const entry of props.group.entries) {
    if (!entry.content) continue
    const clients = byContent.get(entry.content) ?? []
    if (!clients.includes(entry.client)) clients.push(entry.client)
    byContent.set(entry.content, clients)
  }
  return Array.from(byContent, ([content, clients]) => ({ content, clients }))
})
</script>

<template>
  <section class="resource-detail" :aria-label="group.name">
    <header><h2>{{ group.name }}</h2><p>{{ categoryLabel }}<span v-if="item.source === 'string'" class="source-badge">String AI</span></p></header>
    <p v-if="item.description" class="description">{{ item.description }}</p>
    <dl v-if="item.version || item.author">
      <template v-if="item.version"><dt>{{ t('resources.version') }}</dt><dd>{{ item.version }}</dd></template>
      <template v-if="item.author"><dt>{{ t('resources.author') }}</dt><dd>{{ item.author }}</dd></template>
    </dl>
    <div class="resource-clients">
      <ResourceClient v-for="entry in group.entries" :key="entry.id" :item="entry" :disabled="disabled" @toggle="emit('toggle', entry)" @updated="emit('updated', $event)" @busy="emit('busy', $event ? entry.id : '')" />
    </div>
    <template v-for="detail in contents" :key="detail.content">
      <h3>{{ t(item.kind === 'mcp' ? 'resources.connection' : 'resources.content') }}<span v-if="contents.length > 1"> · {{ detail.clients.join(' / ') }}</span></h3>
      <pre class="resource-content">{{ detail.content }}</pre>
    </template>
  </section>
</template>

<style scoped>
.resource-detail { min-width:0; padding:24px 0 24px 24px; overflow:auto; }
h2 { margin:0; font:600 17px var(--font-sans); overflow-wrap:anywhere; line-height:1.5; }
header p { color:var(--text-secondary); font-size:12px; margin:6px 0 0; overflow-wrap:anywhere; }.source-badge { display:inline-block; margin-left:10px; color:var(--success); }
.description { font-size:13px; line-height:1.7; color:var(--text-secondary); overflow-wrap:anywhere; margin:18px 0; }
dl { display:grid; grid-template-columns:72px minmax(0,1fr); gap:10px 12px; font-size:12px; margin:20px 0; }dt { color:var(--text-faint); }dd { margin:0; overflow-wrap:anywhere; color:var(--text-secondary); }
.resource-clients { margin-top:20px; border-bottom:1px solid var(--border); }
h3 { font:600 12px var(--font-sans); margin:22px 0 12px; color:var(--text-secondary); }
.resource-content { margin:0; padding:16px; border:1px solid var(--border); border-radius:6px; background:var(--surface); color:var(--text-secondary); font:12px/1.8 var(--font-mono); white-space:pre-wrap; overflow-wrap:anywhere; overflow:auto; max-height:440px; }
@media (max-width:760px) { .resource-detail { overflow:visible; padding:22px 0; } }
</style>
