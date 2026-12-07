<script lang="ts" setup>
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, Languages, RefreshCw } from 'lucide-vue-next'
import { bridge, errorText } from '../bridge'
import { SUPPORTED_LOCALES, LOCALE_NATIVE_NAMES, isAppLocale, setAppLocale } from '../i18n'
import { applyTheme, readStoredTheme, type AppTheme } from '../theme'
import { launcherUpdate } from '../launcherUpdate'
import PixelLoader from './PixelLoader.vue'
import AppSelect from './AppSelect.vue'

const props = defineProps<{ open: boolean }>()
const emit = defineEmits<{
  (e: 'update:open', v: boolean): void
}>()

const { t, locale } = useI18n()
const theme = ref<AppTheme>(readStoredTheme() || 'system')
const themes: AppTheme[] = ['system', 'light', 'dark']
const languageOptions = SUPPORTED_LOCALES.map((code) => ({ value: code, label: LOCALE_NATIVE_NAMES[code] }))
const selectedLocale = computed({
  get: () => locale.value,
  set: (code: string) => { if (isAppLocale(code)) setAppLocale(code) },
})
const launchAtLogin = ref(true)
const launchAtLoginLoading = ref(false)
const launchAtLoginError = ref('')
const updatePreferenceLoading = ref(false)

function applyThemePref(next: AppTheme) {
  theme.value = next
  applyTheme(next)
}

async function loadLaunchAtLogin() {
  launchAtLoginLoading.value = true
  launchAtLoginError.value = ''
  try {
    launchAtLogin.value = await bridge().GetLaunchAtLogin()
  } catch (error) {
    launchAtLoginError.value = errorText(error)
  } finally {
    launchAtLoginLoading.value = false
  }
}

async function toggleLaunchAtLogin() {
  if (launchAtLoginLoading.value) return
  const previous = launchAtLogin.value
  const next = !previous
  launchAtLogin.value = next
  launchAtLoginLoading.value = true
  launchAtLoginError.value = ''
  try {
    await bridge().SetLaunchAtLogin(next)
  } catch (error) {
    launchAtLogin.value = previous
    launchAtLoginError.value = errorText(error)
  } finally {
    launchAtLoginLoading.value = false
  }
}

async function toggleAutoCheckUpdates() {
  if (updatePreferenceLoading.value) return
  updatePreferenceLoading.value = true
  try {
    await launcherUpdate.setAutoCheckUpdates(!launcherUpdate.autoCheck.value)
  } catch (error) {
    launcherUpdate.error.value = errorText(error)
  } finally {
    updatePreferenceLoading.value = false
  }
}

async function checkForUpdates() {
  await launcherUpdate.checkForUpdates(false)
}

watch(() => props.open, (open) => {
  if (open) void loadLaunchAtLogin()
})
</script>

<template>
  <div v-if="open" class="settings-mask" @click.self="emit('update:open', false)">
    <div class="settings-sheet" role="dialog" :aria-label="t('settingsUi.title')" @click.stop>
      <header class="settings-head">
        <h2>{{ t('settingsUi.title') }}</h2>
        <button type="button" class="icon-x" @click="emit('update:open', false)">{{ t('settingsUi.close') }}</button>
      </header>
      <section class="settings-section">
        <h3>{{ t('settingsUi.theme') }}</h3>
        <div class="theme-seg full" role="group">
          <button v-for="mode in themes" :key="mode" type="button" class="theme-seg-btn" :class="{ active: theme === mode }" @click="applyThemePref(mode)">{{ t('theme.' + mode) }}</button>
        </div>
      </section>
      <section class="settings-section">
        <h3>{{ t('settingsUi.startup') }}</h3>
        <button
          type="button"
          class="setting-toggle-row"
          :disabled="launchAtLoginLoading"
          :aria-pressed="launchAtLogin"
          @click="toggleLaunchAtLogin"
        >
          <span class="setting-toggle-copy">
            <strong>{{ t('settingsUi.launchAtLogin') }}</strong>
            <small>{{ t('settingsUi.launchAtLoginHint') }}</small>
          </span>
          <span class="setting-toggle" :class="{ active: launchAtLogin }" aria-hidden="true">
            <span class="setting-toggle-thumb" />
          </span>
        </button>
        <p v-if="launchAtLoginError" class="setting-error" role="alert">{{ launchAtLoginError }}</p>
      </section>
      <section class="settings-section">
        <h3>{{ t('settingsUi.update.title') }}</h3>
        <div class="update-setting-head">
          <div>
            <strong>{{ t('settingsUi.update.currentVersion') }}</strong>
            <small>{{ launcherUpdate.currentVersion.value || '—' }}</small>
          </div>
          <button
            type="button"
            class="settings-update-button"
            :disabled="launcherUpdate.checking.value"
            @click="checkForUpdates"
          >
            <PixelLoader v-if="launcherUpdate.checking.value" :size="15" :label="t('settingsUi.update.checking')" />
            <RefreshCw v-else :size="15" :stroke-width="1.8" aria-hidden="true" />
            {{ launcherUpdate.checking.value ? t('settingsUi.update.checking') : t('settingsUi.update.check') }}
          </button>
        </div>
        <button
          type="button"
          class="setting-toggle-row compact"
          :disabled="updatePreferenceLoading"
          :aria-pressed="launcherUpdate.autoCheck.value"
          @click="toggleAutoCheckUpdates"
        >
          <span class="setting-toggle-copy">
            <strong>{{ t('settingsUi.update.autoCheck') }}</strong>
            <small>{{ t('settingsUi.update.autoCheckHint') }}</small>
          </span>
          <span class="setting-toggle" :class="{ active: launcherUpdate.autoCheck.value }" aria-hidden="true">
            <span class="setting-toggle-thumb" />
          </span>
        </button>
        <button v-if="launcherUpdate.update.value" type="button" class="update-available-row" @click="launcherUpdate.openUpdateDialog">
          <Download :size="16" :stroke-width="1.8" aria-hidden="true" />
          {{ t('settingsUi.update.availableVersion', { version: launcherUpdate.update.value.version }) }}
        </button>
        <p v-else-if="launcherUpdate.noUpdate.value" class="setting-success">{{ t('settingsUi.update.upToDate') }}</p>
        <p v-if="launcherUpdate.error.value" class="setting-error" role="alert">{{ launcherUpdate.error.value }}</p>
      </section>
      <section class="settings-section">
        <h3>{{ t('settingsUi.language') }}</h3>
        <AppSelect v-model="selectedLocale" :options="languageOptions" :label="t('settingsUi.language')">
          <template #leading><Languages class="language-icon" :size="16" :stroke-width="1.8" aria-hidden="true" /></template>
        </AppSelect>
      </section>
    </div>
  </div>
</template>

<style scoped>
.settings-mask {
  position: fixed;
  inset: 0;
  z-index: 60;
  background: rgba(12, 13, 18, 0.42);
  display: grid;
  place-items: center;
  padding: 24px;
  backdrop-filter: blur(8px);
}

.settings-sheet {
  width: min(420px, 100%);
  max-height: min(86vh, 720px);
  overflow: visible;
  padding: 18px;
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  background: var(--surface);
  box-shadow: var(--shadow-modal);
}

.settings-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
}

.settings-head h2 {
  margin: 0;
  font-size: 16px;
  font-family: var(--font-display);
  font-weight: 500;
}

.icon-x {
  border: 1px solid var(--border);
  background: var(--surface-soft);
  color: var(--text-secondary);
  border-radius: var(--radius-control);
  height: 30px;
  padding: 0 10px;
  cursor: pointer;
  font-size: 12px;
}

.icon-x:hover {
  color: var(--text);
  border-color: var(--border-strong);
}

.settings-section {
  margin-top: 14px;
}

.settings-section h3 {
  margin: 0 0 7px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-secondary);
  letter-spacing: 0.06em;
  text-transform: uppercase;
}

.theme-seg {
  display: flex;
  padding: 3px;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  background: var(--surface-soft);
}

.theme-seg.full .theme-seg-btn {
  flex: 1;
}

.theme-seg-btn {
  height: 32px;
  padding: 0 10px;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}

.theme-seg-btn.active {
  background: var(--surface);
  color: var(--text);
  box-shadow: 0 1px 2px rgba(12, 13, 18, 0.06);
}

.setting-toggle-row {
  width: 100%;
  min-height: 58px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 9px 11px;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  background: color-mix(in srgb, var(--surface-soft) 82%, var(--surface));
  color: var(--text);
  text-align: left;
  cursor: pointer;
  box-shadow: inset 0 1px 0 var(--edge-highlight);
}

.setting-toggle-row:hover:not(:disabled) {
  border-color: var(--border-strong);
  background: var(--surface-soft);
}

.setting-toggle-row:disabled {
  cursor: wait;
  opacity: 0.7;
}

.setting-toggle-copy {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.setting-toggle-copy strong {
  font-size: 12.5px;
  font-weight: 650;
}

.setting-toggle-copy small {
  color: var(--text-secondary);
  font-size: 11px;
  line-height: 1.4;
}

.setting-toggle {
  width: 36px;
  height: 20px;
  display: flex;
  align-items: center;
  flex-shrink: 0;
  padding: 2px;
  border: 1px solid var(--border-strong);
  border-radius: 999px;
  background: var(--surface-wash);
  transition: background 150ms ease, border-color 150ms ease;
}

.setting-toggle.active {
  justify-content: flex-end;
  border-color: color-mix(in srgb, var(--accent) 58%, var(--border));
  background: var(--accent);
}

.setting-toggle-thumb {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: #ffffff;
  box-shadow: 0 1px 2px rgba(12, 13, 18, 0.18);
}

.setting-error {
  margin: 7px 0 0;
  color: var(--danger);
  font-size: 11.5px;
}

.setting-success {
  margin: 7px 0 0;
  color: var(--success);
  font-size: 11.5px;
}

.update-setting-head {
  min-height: 48px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  background: color-mix(in srgb, var(--surface-soft) 82%, var(--surface));
}

.update-setting-head > div {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.update-setting-head strong {
  font-size: 12.5px;
}

.update-setting-head small {
  color: var(--text-secondary);
  font-family: var(--font-mono);
}

.settings-update-button,
.update-available-row {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  border: 1px solid var(--button-secondary-border);
  border-radius: var(--radius-control);
  background: var(--button-secondary-bg);
  color: var(--button-secondary-text);
  cursor: pointer;
}

.settings-update-button {
  min-height: 32px;
  padding: 0 10px;
  font-size: 12px;
}

.setting-toggle-row.compact {
  min-height: 52px;
  margin-top: 7px;
}

.update-available-row {
  width: 100%;
  min-height: 36px;
  margin-top: 7px;
  color: var(--accent);
  font-size: 12px;
  font-weight: 600;
}

.settings-update-button:hover:not(:disabled),
.update-available-row:hover {
  border-color: var(--button-secondary-border-hover);
  background: var(--button-secondary-bg-hover);
}

.settings-update-button:disabled {
  cursor: default;
  opacity: .7;
}

.language-icon { flex-shrink: 0; color: var(--accent); }
</style>
