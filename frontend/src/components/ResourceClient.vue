<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { KeyRound, Plus, X } from 'lucide-vue-next'
import { bridge, type KeySelectSummary, type ResourceSummary } from '../bridge'
import ResourceToggle from './ResourceToggle.vue'
import AppSelect from './AppSelect.vue'
import KeyActions from './KeyActions.vue'
const props = defineProps<{ item: ResourceSummary; disabled: boolean }>()
const emit = defineEmits<{ toggle: []; updated: [item: ResourceSummary]; busy: [value: boolean] }>()
const { t } = useI18n()
const configuring = ref(false)
const loading = ref(false)
const installing = ref(false)
const error = ref('')
const keys = ref<KeySelectSummary[]>([])
const keyId = ref<string | null>(null)
const options = computed(() => keys.value.map(key => ({ value: String(key.id), label: `${key.name} · ${key.masked_key}` })))
async function loadKeys() {
  if (loading.value || installing.value || props.disabled) return
  configuring.value = true; loading.value = true; error.value = ''; keys.value = []; keyId.value = null
  try { keys.value = (await bridge().GetKeys()).keys.filter(key => key.id > 0 && key.status === 'active' && key.purpose === 'api' && !key.is_hidden && !key.auto_managed) }
  catch { error.value = t('resources.keysError') }
  finally { loading.value = false }
}
async function install() {
  if (!keyId.value || installing.value || props.disabled) return
  installing.value = true; error.value = ''; emit('busy', true)
  try { emit('updated', await bridge().InstallStringMcp(props.item.client, Number(keyId.value))); configuring.value = false }
  catch (e) { error.value = t((e as { code?: string })?.code === 'RESOURCE_CONFLICT' ? 'resources.conflict' : 'resources.installError') }
  finally { installing.value = false; emit('busy', false) }
}
</script>
<template>
  <section class="resource-client" :aria-label="item.client">
    <div class="client-heading"><div class="client-state"><strong>{{ item.client }}</strong><span :class="{ enabled: item.enabled }">{{ t(!item.installed ? 'resources.notAdded' : item.enabled ? 'resources.enabled' : 'resources.disabled') }}</span></div><ResourceToggle v-if="item.installed" :enabled="item.enabled" :name="`${item.name} (${item.client})`" :disabled="disabled" @toggle="emit('toggle')" /></div>
    <dl><dt>{{ t('resources.path') }}</dt><dd>{{ item.path }}</dd></dl>
    <div v-if="item.kind === 'mcp' && item.source === 'string' && ((item.client === 'Codex' && item.name === 'stringai_image') || (item.client === 'Claude CLI' && item.name === 'stringai-image'))" class="resource-install">
      <button v-if="!configuring" class="btn-secondary sm" :disabled="disabled" @click="loadKeys"><component :is="item.installed ? KeyRound : Plus" :size="15" />{{ t(item.installed ? 'resources.changeKey' : 'resources.addToClient', { client: item.client }) }}</button>
      <template v-else><div class="install-heading"><strong>{{ t('resources.selectKey') }}</strong><button class="btn-ghost sm" :disabled="installing" :aria-label="t('common.close')" @click="configuring = false"><X :size="15" /></button></div>
        <p v-if="loading" role="status">{{ t('common.loading') }}</p><AppSelect v-else-if="keys.length" v-model="keyId" :disabled="disabled || installing" :options="options" :label="t('resources.selectKey')" :placeholder="t('resources.selectKey')" />
        <p v-if="error" class="resource-error" role="alert">{{ error }}</p><KeyActions :empty="!loading && !keys.length && !error" :disabled="disabled || loading || installing" @refresh="loadKeys" />
        <button class="btn-primary sm install-submit" :disabled="disabled || loading || installing || !keyId" @click="install"><Plus :size="15" />{{ t(installing ? 'resources.saving' : 'resources.saveEnable') }}</button><p class="credential-notice">{{ t('resources.localCredential') }}</p>
      </template>
    </div>
  </section>
</template>
<style scoped>
.resource-client { min-width:0; padding:18px 0; border-top:1px solid var(--border); }
.client-heading, .client-state, .install-heading { display:flex; align-items:center; gap:12px; }
.client-heading, .install-heading { justify-content:space-between; }
.client-state { flex-wrap:wrap; min-width:0; font-size:13px; overflow-wrap:anywhere; }
.client-state span { color:var(--text-secondary); font-size:12px; }.client-state .enabled { color:var(--success); }
dl { display:grid; grid-template-columns:60px minmax(0,1fr); gap:10px; margin:12px 0 0; font-size:12px; }
dt { color:var(--text-faint); }dd { margin:0; overflow-wrap:anywhere; color:var(--text-secondary); font:11px/1.6 var(--font-mono); }
.resource-install { margin-top:16px; }.resource-install button { display:inline-flex; align-items:center; justify-content:center; gap:7px; max-width:100%; white-space:normal; }
.install-heading { margin-bottom:12px; font-size:13px; }.install-submit { margin-top:18px; }
.resource-install p { font-size:12px; line-height:1.6; overflow-wrap:anywhere; }
.credential-notice { color:var(--text-secondary); margin:14px 0 0; }.resource-error { color:var(--danger); }
</style>
