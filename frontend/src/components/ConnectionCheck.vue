<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Play, RefreshCcw } from 'lucide-vue-next'
import { bridge, errorText, isCommandError } from '../bridge'
import AppSelect from './AppSelect.vue'
const props = defineProps<{ clientId: string }>()
const emit = defineEmits<{ (e: 'passed'): void; (e: 'reset'): void; (e: 'failed'): void; (e: 'busy', value: boolean): void }>()
const { t, te } = useI18n()
const models = ref<string[]>([])
const modelOptions = computed(() => models.value.map((id) => ({ value: id, label: id })))
const model = ref('')
const loading = ref(false)
const testing = ref(false)
const error = ref('')
const result = ref<{ model: string; latencyMs: number } | null>(null)
function message(e: unknown) {
  if (isCommandError(e) && e.code === 'CONNECTION_BUSY') return t('experience.connection.busy')
  const key = isCommandError(e) ? `experience.connection.errors.${e.code}` : ''
  return key && te(key) ? t(key) : errorText(e)
}
async function load() {
  if (loading.value || testing.value) return
  emit('reset')
  loading.value = true
  error.value = ''
  result.value = null
  models.value = []
  model.value = ''
  try { models.value = await bridge().GetConnectionModels(props.clientId); model.value = models.value[0] ?? '' }
  catch (e) { error.value = message(e); emit('failed') }
  finally { loading.value = false }
}
async function test() {
  if (loading.value || testing.value || !models.value.includes(model.value)) return
  emit('reset')
  emit('busy', true)
  testing.value = true
  error.value = ''
  result.value = null
  try { result.value = await bridge().TestConnection(props.clientId, model.value); emit('passed') }
  catch (e) { error.value = message(e); emit('failed') }
  finally { testing.value = false; emit('busy', false) }
}
onMounted(load)
</script>
<template>
  <section class="connection-check">
    <h3>{{ t('experience.connection.title') }}</h3>
    <p>{{ t('experience.connection.cost') }}</p>
    <div class="connection-controls" :aria-busy="loading || testing">
      <AppSelect v-model="model" class="model-select" :options="modelOptions" :disabled="loading || testing" :label="t('experience.connection.model')" :placeholder="loading ? t('common.loading') : t('experience.connection.model')" @update:model-value="result = null; error = ''; emit('reset')" />
      <button class="btn-ghost sm" :disabled="loading || testing" :aria-label="t('common.refresh')" :title="t('common.refresh')" @click="load"><RefreshCcw :size="14" /></button>
      <button class="btn-primary sm" :disabled="!model || loading || testing" @click="test"><Play :size="14" />{{ testing ? t('common.loading') : t('experience.connection.send') }}</button>
    </div>
    <p v-if="testing" role="status">{{ t('experience.connection.testing') }}</p>
    <p v-if="error" class="check-error" role="alert">{{ error }}</p>
    <p v-if="result" class="check-success" role="status">{{ t('experience.connection.success', result) }}</p>
  </section>
</template>
<style scoped>
.connection-check { padding: 14px 0; border-top: 1px solid var(--border); margin-top: 14px; }
h3 { font-size: 14px; margin: 0 0 8px; }
p { font-size: 12px; color: var(--text-secondary); line-height: 1.6; overflow-wrap: anywhere; }
.connection-controls { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-top: 12px; }
.model-select { flex: 1 1 180px; width: 180px; }
button { display: inline-flex; align-items: center; gap: 6px; }
.check-error { color: var(--danger); }
.check-success { color: var(--success); }
</style>
