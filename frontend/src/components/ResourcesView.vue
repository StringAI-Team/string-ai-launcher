<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Archive, Blocks, FileText, RefreshCcw, Search, Sparkles } from 'lucide-vue-next'
import { bridge, type ResourceSummary } from '../bridge'
import { groupResources, type ResourceGroup } from '../resourceGroups'
import AppSelect from './AppSelect.vue'
import ResourceDetails from './ResourceDetails.vue'
import ResourceToggle from './ResourceToggle.vue'
const { t } = useI18n()
const items = ref<ResourceSummary[]>([])
const kind = ref<ResourceSummary['kind']>('mcp')
const query = ref('')
const client = ref('all')
const category = ref('all')
const source = ref('all')
const selectedId = ref('')
const busy = ref(false)
const changing = ref('')
const error = ref('')
const notice = ref('')
const tabs = [{ kind: 'mcp', icon: Blocks }, { kind: 'skills', icon: Sparkles }, { kind: 'prompts', icon: FileText }] as const
const inTab = computed(() => items.value.filter(item => item.kind === kind.value))
const grouped = computed(() => groupResources(items.value))
const clients = computed(() => [{ value: 'all', label: t('resources.allClients') }, ...Array.from(new Set(inTab.value.map(item => item.client))).sort().map(value => ({ value, label: value }))])
const categories = computed(() => [{ value: 'all', label: t('resources.allCategories') }, ...Array.from(new Set(inTab.value.map(item => item.category))).sort().map(value => ({ value, label: categoryLabel(value) }))])
const sources = computed(() => [{ value: 'all', label: t('resources.allSources') }, { value: 'string', label: 'String AI' }, { value: 'local', label: t('resources.local') }])
const visible = computed(() => grouped.value.filter(group => group.entries.some(item => item.kind === kind.value && (client.value === 'all' || item.client === client.value)
  && (category.value === 'all' || item.category === category.value)
  && (source.value === 'all' || item.source === source.value)
  && `${item.name} ${group.name} ${item.description} ${item.client} ${item.category} ${item.path}`.toLocaleLowerCase().includes(query.value.trim().toLocaleLowerCase()))))
const selected = computed(() => visible.value.find(item => item.id === selectedId.value) ?? null)
const locked = computed(() => busy.value || !!changing.value)
function categoryLabel(value: string) { return ['general', 'image'].includes(value) ? t(`resources.categories.${value}`) : value }
function clientLabel(group: ResourceGroup) { return [...new Set(group.entries.map(item => item.client))].join(' / ') }
function showError(e: unknown) { error.value = t((e as { code?: string })?.code === 'RESOURCE_CONFLICT' ? 'resources.conflict' : 'resources.error') }
watch(kind, () => { client.value = 'all'; category.value = 'all'; source.value = 'all' })
watch(visible, value => { if (!value.some(item => item.id === selectedId.value)) selectedId.value = value[0]?.id ?? '' })
async function load() {
  if (locked.value) return
  busy.value = true; error.value = ''
  try { items.value = await bridge().ListResources() }
  catch (e) { items.value = []; showError(e) }
  finally { busy.value = false }
}
async function backup() {
  if (locked.value) return
  busy.value = true; error.value = ''; notice.value = ''
  try { notice.value = t('resources.backupSaved', { path: await bridge().BackupResources() }) }
  catch (e) { showError(e) }
  finally { busy.value = false }
}
function replace(item: ResourceSummary) {
  items.value = items.value.map(existing => existing.id === item.id ? item : existing)
  notice.value = t('resources.restart')
}
async function toggle(item: ResourceSummary) {
  if (locked.value || !item.installed) return
  changing.value = item.id; error.value = ''; notice.value = ''
  try { replace(await bridge().SetResourceEnabled(item.id, !item.enabled)) }
  catch (e) { showError(e) }
  finally { changing.value = '' }
}
onMounted(load)
</script>
<template>
  <section class="resources">
    <header class="resource-heading"><h1>{{ t('experience.resources.title') }}</h1><div class="resource-actions">
      <button class="btn-ghost sm" :disabled="locked || !items.some(item => item.installed)" :title="t('resources.backup')" :aria-label="t('resources.backup')" @click="backup"><Archive :size="17" /></button>
      <button class="btn-ghost sm" :disabled="locked" :title="t('common.refresh')" :aria-label="t('common.refresh')" @click="load"><RefreshCcw :size="17" /></button>
    </div></header>
    <nav class="resource-tabs" :aria-label="t('resources.types')"><button v-for="tab in tabs" :key="tab.kind" :aria-pressed="kind === tab.kind" :disabled="!!changing" @click="kind = tab.kind"><component :is="tab.icon" :size="17" /><span>{{ t(`resources.${tab.kind}`) }}</span><small>{{ grouped.filter(group => group.entries[0].kind === tab.kind).length }}</small></button></nav>
    <div class="resource-filters">
      <label class="resource-search"><Search :size="16" /><input v-model="query" type="search" :placeholder="t('resources.search')" :aria-label="t('resources.search')" :disabled="!!changing" /></label>
      <AppSelect v-model="client" :options="clients" :label="t('resources.client')" :disabled="!!changing" />
      <AppSelect v-model="category" :options="categories" :label="t('resources.category')" :disabled="!!changing" />
      <AppSelect v-model="source" :options="sources" :label="t('resources.source')" :disabled="!!changing" />
    </div>
    <p v-if="error" role="alert" class="resource-error">{{ error }}</p><p v-if="notice" role="status" class="resource-notice">{{ notice }}</p>
    <p v-if="busy && !items.length" role="status" class="resource-empty">{{ t('common.loading') }}</p>
    <div v-else class="resource-workspace">
      <div class="resource-list" :aria-label="t('resources.list')">
        <p v-if="!visible.length" class="resource-empty">{{ t(query || client !== 'all' || category !== 'all' || source !== 'all' ? 'resources.noResults' : 'resources.empty') }}</p>
        <article v-for="group in visible" :key="group.id" class="resource-row" :class="{ selected: selectedId === group.id }">
          <button class="resource-pick" :aria-pressed="selectedId === group.id" :disabled="!!changing" @click="selectedId = group.id"><strong>{{ group.name }}</strong><span>{{ clientLabel(group) }}<span class="resource-separator">/</span>{{ categoryLabel(group.entries[0].category) }}</span><small v-if="group.entries[0].source === 'string'" class="resource-badge">String AI</small></button>
          <ResourceToggle v-if="group.entries.length === 1 && group.entries[0].installed" :enabled="group.entries[0].enabled" :disabled="locked" :busy="changing === group.entries[0].id" :name="group.name" @toggle="toggle(group.entries[0])" /><span v-else-if="!group.entries.some(item => item.installed)" class="resource-uninstalled">{{ t('resources.notAdded') }}</span><span v-else class="resource-uninstalled">{{ t('resources.enabledClients', { count: group.entries.filter(item => item.installed && item.enabled).length, total: group.entries.length }) }}</span>
        </article>
      </div>
      <ResourceDetails v-if="selected" :key="selected.id" :group="selected" :disabled="locked" :category-label="categoryLabel(selected.entries[0].category)" @toggle="toggle" @updated="replace" @busy="changing = $event" />
      <div v-else class="resource-detail-empty"><Blocks :size="28" /><p>{{ t('resources.selectItem') }}</p></div>
    </div>
  </section>
</template>
<style scoped>
.resources { display:flex; flex-direction:column; height:100%; min-height:0; padding:24px; overflow:auto; }
.resource-heading, .resource-actions { display:flex; align-items:center; justify-content:space-between; gap:12px; }
h1 { font:600 19px var(--font-sans); margin:0; }
.resource-tabs { display:flex; gap:24px; border-bottom:1px solid var(--border); margin-top:24px; }
.resource-tabs button { display:flex; align-items:center; gap:8px; border:0; border-bottom:2px solid transparent; border-radius:0; background:transparent; color:var(--text-secondary); padding:12px 0; font-size:14px; }
.resource-tabs button[aria-pressed=true] { color:var(--text); border-bottom-color:var(--accent); }
.resource-tabs small { color:var(--text-faint); font-size:11px; }
.resource-filters { display:grid; grid-template-columns:minmax(160px,1.5fr) repeat(3,minmax(110px,1fr)); gap:10px; padding:18px 0; }
.resource-search { display:flex; gap:8px; align-items:center; min-width:0; padding:0 10px; background:var(--surface); border:1px solid var(--border); border-radius:6px; color:var(--text-secondary); }
.resource-search input { width:100%; min-width:0; border:0; background:transparent; color:var(--text); padding:10px 0; font:13px var(--font-sans); }
.resource-search:focus-within { outline:2px solid var(--accent-soft); outline-offset:2px; }
.resource-search input:focus { outline:none; }
.resource-workspace { display:grid; grid-template-columns:minmax(230px,0.85fr) minmax(0,1.4fr); flex:1; min-height:260px; border-top:1px solid var(--border); }
.resource-list { overflow:auto; padding:12px 16px 12px 0; border-right:1px solid var(--border); }
.resource-row { display:flex; align-items:center; gap:12px; border-radius:6px; margin-bottom:4px; padding:0 12px; }
.resource-row.selected { background:var(--accent-softer); box-shadow:inset 2px 0 var(--accent); }
.resource-row:hover { background:var(--surface-soft); }
.resource-pick { min-width:0; flex:1; text-align:left; border:0; padding:13px 0; background:transparent; color:var(--text); }
.resource-pick strong { display:block; font-size:13px; overflow-wrap:anywhere; line-height:1.5; }
.resource-pick > span { display:block; color:var(--text-secondary); font-size:11px; margin-top:4px; overflow-wrap:anywhere; }
.resource-separator { margin:0 6px; color:var(--text-faint); }
.resource-badge { display:inline-block; margin-top:7px; color:var(--success); font-size:10px; }
.resource-uninstalled { color:var(--text-faint); font-size:11px; flex-shrink:0; }
.resource-empty, .resource-detail-empty { color:var(--text-secondary); font-size:13px; text-align:center; padding:36px 16px; }
.resource-detail-empty { align-self:center; }
.resource-error, .resource-notice { padding:10px 12px; margin:0 0 14px; border-radius:6px; font-size:12px; line-height:1.6; overflow-wrap:anywhere; }
.resource-error { background:var(--danger-soft); color:var(--danger); }.resource-notice { background:var(--success-soft); color:var(--success); }
@media (max-width:1050px) { .resource-filters { grid-template-columns:repeat(3,minmax(0,1fr)); }.resource-search { grid-column:1/-1; }.resource-workspace { grid-template-columns:minmax(185px,0.85fr) minmax(0,1.2fr); }.resources { padding:20px; } }
@media (max-width:760px) { .resource-workspace { display:flex; flex-direction:column; }.resource-list { max-height:240px; flex-shrink:0; border-right:0; border-bottom:1px solid var(--border); padding-right:0; }.resource-tabs { gap:20px; } }
</style>
