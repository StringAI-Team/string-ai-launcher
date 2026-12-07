<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { ExternalLink, RefreshCcw } from 'lucide-vue-next'
import { bridge, errorText } from '../bridge'
defineProps<{ empty?: boolean; disabled?: boolean }>()
const emit = defineEmits<{ (e: 'refresh'): void }>()
const { t } = useI18n()
const busy = ref(false)
const error = ref('')
async function manage() {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await bridge().OpenKeyManagementPage()
  } catch (e) {
    error.value = errorText(e)
  }
  finally { busy.value = false }
}
</script>
<template>
  <div class="key-actions">
    <p v-if="empty" class="empty-hint" role="status">{{ t('experience.keys.empty') }}</p>
    <button class="btn-secondary sm" :disabled="busy || disabled" @click="manage"><ExternalLink :size="14" />{{ t(empty ? 'experience.keys.createOnWebsite' : 'experience.keys.manage') }}</button>
    <button class="btn-ghost sm" :disabled="busy || disabled" :title="t('common.refresh')" :aria-label="t('common.refresh')" @click="emit('refresh')"><RefreshCcw :size="14" /></button>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>
<style scoped>
.key-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 12px; }
button { display: inline-flex; align-items: center; gap: 6px; }
p { width: 100%; color: var(--danger); overflow-wrap: anywhere; font-size: 12px; }
.empty-hint { margin: 0 0 4px; color: var(--text-secondary); line-height: 1.6; }
</style>
