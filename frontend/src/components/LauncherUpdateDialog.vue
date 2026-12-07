<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, RefreshCw } from 'lucide-vue-next'
import { launcherUpdate } from '../launcherUpdate'
import PixelLoader from './PixelLoader.vue'

const { t } = useI18n()

const sizeLabel = computed(() => {
  const bytes = launcherUpdate.update.value?.downloadSize
  if (!bytes) return t('settingsUi.update.unknownSize')
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
})

const downloadedLabel = computed(() => {
  const bytes = launcherUpdate.progress.value?.downloaded ?? 0
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
})
</script>

<template>
  <div v-if="launcherUpdate.dialogOpen.value && launcherUpdate.update.value" class="update-mask" @click.self="launcherUpdate.closeUpdateDialog">
    <section class="update-dialog" role="dialog" aria-modal="true" :aria-label="t('settingsUi.update.availableTitle')">
      <header>
        <div class="update-icon"><Download :size="20" :stroke-width="1.8" /></div>
        <div>
          <span class="update-eyebrow">{{ t('settingsUi.update.available') }}</span>
          <h2>{{ t('settingsUi.update.availableVersion', { version: launcherUpdate.update.value.version }) }}</h2>
        </div>
      </header>

      <p v-if="launcherUpdate.update.value.notes" class="update-notes">{{ launcherUpdate.update.value.notes }}</p>
      <dl class="update-meta">
        <div><dt>{{ t('settingsUi.update.currentVersion') }}</dt><dd>{{ launcherUpdate.update.value.currentVersion }}</dd></div>
        <div><dt>{{ t('settingsUi.update.size') }}</dt><dd>{{ sizeLabel }}</dd></div>
      </dl>

      <div v-if="launcherUpdate.installing.value || launcherUpdate.installed.value" class="update-progress" aria-live="polite">
        <div class="update-progress-copy">
          <span>{{ launcherUpdate.installed.value ? t('settingsUi.update.ready') : t('settingsUi.update.downloading') }}</span>
          <span v-if="launcherUpdate.progressPercent.value !== null">{{ launcherUpdate.progressPercent.value }}%</span>
          <span v-else-if="launcherUpdate.installing.value">{{ downloadedLabel }}</span>
        </div>
        <div v-if="launcherUpdate.progressPercent.value !== null" class="update-track">
          <span :style="{ width: `${launcherUpdate.progressPercent.value}%` }" />
        </div>
        <PixelLoader v-else-if="launcherUpdate.installing.value" :size="22" :label="t('settingsUi.update.downloading')" />
      </div>

      <p v-if="launcherUpdate.error.value" class="update-error" role="alert">{{ launcherUpdate.error.value }}</p>

      <footer>
        <button v-if="!launcherUpdate.installed.value" type="button" class="btn-secondary" :disabled="launcherUpdate.installing.value" @click="launcherUpdate.closeUpdateDialog">
          {{ t('settingsUi.update.later') }}
        </button>
        <button v-if="launcherUpdate.installed.value" type="button" class="btn-primary" @click="launcherUpdate.restart">
          <RefreshCw :size="16" :stroke-width="1.8" />
          {{ t('settingsUi.update.restart') }}
        </button>
        <button v-else type="button" class="btn-primary" :disabled="launcherUpdate.installing.value" @click="launcherUpdate.installLauncherUpdate">
          <Download :size="16" :stroke-width="1.8" />
          {{ launcherUpdate.error.value ? t('common.retry') : t('settingsUi.update.install') }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.update-mask { position: fixed; inset: 0; z-index: 80; display: grid; place-items: center; padding: 24px; background: rgba(12, 13, 18, .46); backdrop-filter: blur(8px); }
.update-dialog { width: min(460px, 100%); padding: 22px; border: 1px solid var(--border); border-radius: var(--radius-panel); background: var(--surface); box-shadow: var(--shadow-modal); }
.update-dialog header { display: flex; align-items: center; gap: 12px; }
.update-icon { width: 40px; height: 40px; display: grid; place-items: center; flex: 0 0 auto; border-radius: var(--radius-icon); color: var(--accent); background: var(--accent-softer); border: 1px solid var(--border); }
.update-eyebrow { color: var(--accent); font-size: 12px; font-weight: 600; }
.update-dialog h2 { margin: 2px 0 0; font-family: var(--font-display); font-size: 20px; font-weight: 500; }
.update-notes { margin: 18px 0 0; padding: 12px; white-space: pre-wrap; color: var(--text-secondary); background: var(--surface-soft); border-radius: var(--radius-control); }
.update-meta { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin: 16px 0 0; }
.update-meta div { padding: 10px; border: 1px solid var(--border); border-radius: var(--radius-control); }
.update-meta dt { color: var(--text-faint); font-size: 11px; }
.update-meta dd { margin: 3px 0 0; font-family: var(--font-mono); }
.update-progress { min-height: 54px; margin-top: 16px; padding: 12px; background: var(--surface-soft); border-radius: var(--radius-control); }
.update-progress-copy { display: flex; justify-content: space-between; color: var(--text-secondary); font-size: 12px; }
.update-track { height: 5px; margin-top: 9px; overflow: hidden; border-radius: 3px; background: var(--surface-wash); }
.update-track span { display: block; height: 100%; background: var(--accent); transition: width 80ms linear; }
.update-error { color: var(--danger); background: var(--danger-soft); border: 1px solid var(--danger-border); border-radius: var(--radius-control); padding: 10px; }
.update-dialog footer { display: flex; justify-content: flex-end; gap: 8px; margin-top: 20px; }
.update-dialog footer button { min-height: 38px; padding: 0 14px; }
</style>
