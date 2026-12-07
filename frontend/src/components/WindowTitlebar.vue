<script lang="ts" setup>
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isTauri } from '../bridge'

const { t } = useI18n()
const maximised = ref<boolean>(false)
const usesNativeTitlebar = /Windows|Macintosh|Mac OS X/.test(navigator.userAgent)
const appWindow = isTauri() ? getCurrentWindow() : null

async function refreshWindowState() {
  try {
    maximised.value = await appWindow?.isMaximized() ?? false
  } catch {
    maximised.value = false
  }
}

async function minimise() {
  await appWindow?.minimize()
}

async function quit() {
  await appWindow?.close()
}

async function toggleMaximise() {
  await appWindow?.toggleMaximize()
  window.setTimeout(refreshWindowState, 80)
}

function onResize() {
  refreshWindowState()
}

onMounted(() => {
  refreshWindowState()
  window.addEventListener('resize', onResize)
})

onBeforeUnmount(() => window.removeEventListener('resize', onResize))
</script>

<template>
  <header v-if="!usesNativeTitlebar" class="window-titlebar" data-testid="window-titlebar" data-tauri-drag-region @dblclick="toggleMaximise">
    <div class="window-title">
      <svg width="15" height="15" viewBox="0 0 40 40" fill="none" aria-hidden="true">
        <path d="M20 3 34.5 11.4v17.2L20 37 5.5 28.6V11.4L20 3Z" stroke="currentColor" stroke-width="3" stroke-linejoin="round"/>
        <path d="M13.5 14 20 20.5 26.5 14M20 20.5V28" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
      </svg>
      <span>String AI Launcher</span>
    </div>
    <div class="window-actions" @dblclick.stop>
      <button type="button" :title="t('titlebar.minimize')" :aria-label="t('titlebar.minimize')" @click="minimise">
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1 5.5h8"/></svg>
      </button>
      <button
        type="button"
        :title="maximised ? t('titlebar.restore') : t('titlebar.maximize')"
        :aria-label="maximised ? t('titlebar.restore') : t('titlebar.maximize')"
        @click="toggleMaximise"
      >
        <svg v-if="!maximised" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x="1.5" y="1.5" width="7" height="7"/></svg>
        <svg v-else width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M3 3V1.5h5.5V7H7"/>
          <rect x="1.5" y="3" width="5.5" height="5.5"/>
        </svg>
      </button>
      <button type="button" class="close" :title="t('titlebar.close')" :aria-label="t('titlebar.close')" @click="quit">
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="m1.5 1.5 7 7m0-7-7 7"/></svg>
      </button>
    </div>
  </header>
</template>

<style scoped>
.window-titlebar {
  height: 36px;
  flex: 0 0 36px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  background: color-mix(in srgb, var(--surface-raised) 96%, transparent);
  border-bottom: 1px solid var(--border);
  user-select: none;
  backdrop-filter: blur(18px);
}

.window-title {
  display: flex;
  align-items: center;
  gap: 7px;
  padding-left: 13px;
  color: var(--accent);
  font-size: 12px;
  font-weight: 600;
}

.window-title span {
  color: var(--text-secondary);
}

.window-actions {
  align-self: stretch;
  display: flex;
}

.window-actions button {
  width: 46px;
  height: 100%;
  display: grid;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--text-secondary);
  cursor: default;
}

.window-actions button:hover {
  background: var(--surface-soft);
  color: var(--text);
}

.window-actions button.close:hover {
  background: #b42318;
  color: #fff;
}

.window-actions svg {
  fill: none;
  stroke: currentColor;
  stroke-width: 1.1;
  shape-rendering: crispEdges;
}
</style>
