<script lang="ts" setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Settings2, RefreshCcw } from 'lucide-vue-next'
import { bridge, errorText } from '../bridge'
import type { Profile, KeySelectSummary, ClientStatus, SetupResult } from '../bridge'
import { resolveAvatarURL } from '../avatar'
import { accountName } from '../accountName'
import { clientName, orderedClients } from '../clientPresentation'
import { isAvailableKey, isKeyCompatible } from '../keySelection'
import PixelLoader from './PixelLoader.vue'
import KeyActions from './KeyActions.vue'
import ConnectionCheck from './ConnectionCheck.vue'
import AppSelect from './AppSelect.vue'

const props = defineProps<{ guest?: boolean; active?: boolean }>()

const { t } = useI18n()

const loading = ref(true)
const errorMsg = ref('')
const keysError = ref('')
const profile = ref<Profile | null>(null)
const keys = ref<KeySelectSummary[]>([])
const clients = ref<ClientStatus[]>([])
const clientsLoading = ref(false)
const clientOptions = computed(() => orderedClients(clients.value).map((client) => ({ value: client.id, label: clientName(client) })))

const selectingKey = ref<KeySelectSummary | null>(null)
const targetClient = ref<ClientStatus | null>(null)
const targetClientID = computed({
  get: () => targetClient.value?.id ?? null,
  set: (id: string | null) => { targetClient.value = clients.value.find((client) => client.id === id) ?? null },
})
const settingUp = ref(false)
const setupClientId = ref<string | null>(null)
let setupRequest = 0
let setupToken: object | null = null
const setupResult = ref<SetupResult | null>(null)
const setupError = ref('')
const avatarFailed = ref(false)
const avatarSrc = computed(() => resolveAvatarURL(profile.value?.user.avatar_url))
const displayName = computed(() => accountName(profile.value?.user) || t('experience.account.noUsername'))
const loaded = ref(false)
const syncing = ref(false)
const syncedAt = ref('')
let disposed = false
const availableKeys = computed(() => keys.value.filter(isAvailableKey))

const g = () => bridge()

function notify(msg: string) {
  window.dispatchEvent(new CustomEvent('stringai:toast', { detail: { kind: 'success', message: msg } }))
}

function notifyErr(msg: string) {
  window.dispatchEvent(new CustomEvent('stringai:toast', { detail: { kind: 'error', message: msg } }))
}

async function load() {
  if (props.guest || syncing.value) return
  syncing.value = true
  loading.value = !loaded.value
  errorMsg.value = ''
  keysError.value = ''
  const [profileResult, keysResult] = await Promise.allSettled([g().GetProfile(), g().GetKeys()])
  if (disposed) return
  if (profileResult.status === 'fulfilled') {
    profile.value = profileResult.value
    avatarFailed.value = false
  } else {
    errorMsg.value = errorText(profileResult.reason)
  }
  if (keysResult.status === 'fulfilled') {
    keys.value = keysResult.value?.keys ?? []
  } else {
    keysError.value = errorText(keysResult.reason)
  }
  loaded.value = true
  loading.value = false
  syncing.value = false
  if (profileResult.status === 'fulfilled' && keysResult.status === 'fulfilled') syncedAt.value = new Date().toLocaleTimeString()
}

async function reloadKeys() {
  await load()
}

async function pickKey(k: KeySelectSummary) {
  const request = ++setupRequest
  selectingKey.value = k
  targetClient.value = null
  setupResult.value = null
  setupError.value = ''
  clients.value = []
  clientsLoading.value = true
  try {
    const list = await g().GetClients()
    if (request !== setupRequest || disposed) return
    clients.value = list.filter((c) => c.installed && c.enabled && !c.conflict)
  } catch (e) {
    if (request !== setupRequest || disposed) return
    clients.value = []
    setupError.value = errorText(e)
  } finally {
    if (request === setupRequest) clientsLoading.value = false
  }
}

async function runSetup() {
  if (settingUp.value || clientsLoading.value) return
  if (!selectingKey.value || !targetClient.value) {
    setupError.value = t('home.needClient')
    return
  }
  if (!isKeyCompatible(selectingKey.value, targetClient.value.id)) {
    setupError.value = t('experience.availability.KEY_NOT_AVAILABLE')
    return
  }
  if (setupClientId.value) return
  const token = {}
  const request = ++setupRequest
  const clientId = targetClient.value.id
  const keyId = selectingKey.value.id
  setupToken = token
  setupClientId.value = clientId
  settingUp.value = true
  setupError.value = ''
  await nextTick()
  try {
    const result = await g().OneClickSetupWithKeyID(clientId, keyId)
    if (request !== setupRequest || selectingKey.value?.id !== keyId) return
    setupResult.value = result
    notify(t('home.importOk'))
  } catch (e) {
    if (request !== setupRequest || selectingKey.value?.id !== keyId) return
    const text = errorText(e)
    if (text.includes('SETUP_CANCELLED')) return
    const reason = text.includes('SETUP_IN_PROGRESS')
      ? t('main.msg.setupInProgress')
      : text.includes('WORKBUDDY_RUNNING')
        ? t('main.msg.workBuddyRunning')
        : text
    setupError.value = reason
  } finally {
    if (setupToken === token) {
      setupClientId.value = null
      settingUp.value = false
    }
  }
}

function cancelSetupRequest() {
  const clientId = setupClientId.value
  if (clientId) void g().CancelClientSetup(clientId).catch((error) => notifyErr(errorText(error)))
  setupRequest += 1
  setupToken = null
  setupClientId.value = null
  settingUp.value = false
}

function close() {
  if (settingUp.value) return
  cancelSetupRequest()
  selectingKey.value = null
  setupResult.value = null
}

onMounted(() => {
  if (!props.guest && props.active) void load()
  else loading.value = false
})

watch(() => props.active, (active) => {
  if (active && !props.guest) void load()
})
function refreshActive() { if (props.active && !props.guest) void load() }
onMounted(() => {
  window.addEventListener('focus', refreshActive)
  window.addEventListener('stringai:account-refresh', refreshActive)
})
onBeforeUnmount(() => {
  cancelSetupRequest()
  disposed = true
  window.removeEventListener('focus', refreshActive)
  window.removeEventListener('stringai:account-refresh', refreshActive)
})
</script>

<template>
  <div class="home-view">
    <div v-if="!props.guest" class="account-refresh">
      <span v-if="syncedAt">{{ t('experience.account.synced', { time: syncedAt }) }}</span>
      <button class="btn-ghost sm" :disabled="syncing" :title="t('experience.account.refresh')" :aria-label="t('experience.account.refresh')" @click="load"><RefreshCcw :size="16" /></button>
    </div>
    <p v-if="profile && errorMsg" class="notice error" role="alert">{{ errorMsg }}</p>
    <div v-if="props.guest" class="empty">
      <span class="notice">{{ t('main.msg.notLoggedIn') }}</span>
    </div>
    <div v-if="loading" class="grid-loading">
      <PixelLoader :size="22" :label="t('common.loading')" /><span>{{ t('common.loading') }}</span>
    </div>

    <div v-else-if="errorMsg && !profile" class="empty">
      <span class="notice error">{{ errorMsg }}</span>
      <button class="btn-ghost sm" @click="load">{{ t('common.retry') }}</button>
    </div>

    <template v-else-if="!props.guest">
      <header v-if="profile" class="profile-panel">
        <div class="profile-main">
          <div class="avatar-wrap">
            <img v-if="avatarSrc && !avatarFailed" :src="avatarSrc" :alt="displayName" class="avatar-img" @error="avatarFailed = true" />
            <span v-else class="avatar-letter">{{ displayName.charAt(0).toUpperCase() }}</span>
          </div>
          <div class="profile-meta">
            <h1 class="profile-name" :title="displayName">{{ displayName }}</h1>
            <p class="profile-email mono">{{ profile.user.email }}</p>
          </div>
        </div>
        <div class="overview-metrics">
          <div class="metric-card">
            <span class="metric-label">{{ t('home.availableKeys') }}</span>
            <strong class="metric-value mono">{{ keysError ? '-' : availableKeys.length }}</strong>
          </div>
        </div>
      </header>

      <section class="keys-section">
        <div class="section-head">
          <h2>{{ t('home.myKeys') }}</h2>
        </div>

        <KeyActions class="keys-toolbar" :empty="!syncing && !keysError && !availableKeys.length" :disabled="syncing" @refresh="load" />
        <div v-if="keysError" class="keys-error">
          <span class="notice error">{{ keysError }}</span>
          <button class="btn-secondary sm" @click="reloadKeys">{{ t('common.retry') }}</button>
        </div>

        <div v-else-if="keys.length" class="key-list">
          <div v-for="k in keys" :key="k.id" class="key-row" :class="{ 'is-managed': k.auto_managed }">
            <div class="key-info">
              <span class="key-name" :title="k.name">{{ k.name }}</span>
              <span class="key-purpose mono">{{ k.purpose }}</span>
            </div>
            <div class="key-mid">
              <code class="key-masked mono">{{ k.masked_key }}</code>
            </div>
            <div class="key-row-actions">
              <span class="badge" :class="k.status === 'active' ? 'ok' : 'muted'">{{ k.status }}</span>
              <button class="btn-primary key-configure-button sm" :disabled="!isAvailableKey(k)" @click="pickKey(k)">
                <Settings2 :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t('home.importToClient') }}
              </button>
            </div>
          </div>
        </div>
      </section>
    </template>

    <div v-if="selectingKey" class="modal-mask" @click.self="close">
      <div class="modal" role="dialog" :aria-label="t('home.importTitle')" @click.stop>
        <header class="modal-head">
          <h3>{{ t('home.importTitle') }}</h3>
          <button type="button" class="modal-x" :disabled="settingUp" @click="close">{{ t('common.close') }}</button>
        </header>

        <template v-if="setupResult">
          <div class="setup-success">
            <div class="success-row">
              <span class="pill ok">{{ t('home.importDone') }}</span>
            </div>
            <div v-if="setupResult.settingsPath" class="setup-field">
              <span class="setup-label">{{ t('main.settingsPathLabel') }}</span>
              <code class="mono setup-value path">{{ setupResult.settingsPath }}</code>
            </div>
            <div v-if="setupResult.restartRequired" class="notice warn">
              {{ t('main.runningRestartLoad') }}
            </div>
          </div>
          <ConnectionCheck v-if="targetClient" :key="targetClient.id" :client-id="targetClient.id" />
          <footer class="modal-foot">
            <button class="btn-primary sm" @click="close">{{ t('common.done') }}</button>
          </footer>
        </template>

        <template v-else>
          <div class="selected-key">
            <span class="setup-label">{{ t('home.selectedKey') }}</span>
            <code class="mono setup-value">{{ selectingKey.masked_key }}</code>
          </div>

          <div class="setup-field">
            <span class="setup-label">{{ t('home.targetClient') }}</span>
            <AppSelect v-model="targetClientID" :options="clientOptions" :label="t('home.targetClient')" :placeholder="clientsLoading ? t('common.loading') : t('home.chooseClient')" :disabled="clientsLoading || settingUp" />
            <p v-if="!clientsLoading && !clients.length && !setupError" class="hint" role="status">{{ t('experience.selection.noClients') }}</p>
          </div>

          <p class="hint">{{ t('experience.keys.importHint') }}</p>

          <div v-if="setupError" class="notice error">{{ setupError }}</div>
          <footer class="modal-foot">
            <button class="btn-ghost sm" :disabled="settingUp" @click="close">{{ t('common.cancel') }}</button>
            <button class="btn-primary sm" :disabled="settingUp || clientsLoading || !targetClient" @click="runSetup">
              <PixelLoader v-if="settingUp" :size="15" :label="t('main.setupInProgress')" />
              {{ settingUp ? t('main.setupInProgress') : t('home.confirmImport') }}
            </button>
          </footer>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.account-refresh { display: flex; align-items: center; justify-content: flex-end; gap: 8px; min-height: 34px; margin-bottom: 10px; color: var(--text-secondary); font-size: 12px; }
.home-view {
  padding: 24px;
  height: 100%;
  overflow-y: auto;
}

.grid-loading,
.empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-height: 220px;
  color: var(--text-secondary);
  font-size: 13px;
}

.empty.small {
  min-height: 126px;
  border: 1px dashed var(--border-strong);
  border-radius: var(--radius-card);
  background: var(--surface-soft);
}

.empty .notice {
  margin: 0;
}

.profile-panel {
  display: flex;
  flex-wrap: wrap;
  gap: 20px;
  padding: 22px;
  background:
    radial-gradient(440px 180px at 12% 0%, var(--accent-soft), transparent 70%),
    linear-gradient(135deg, var(--surface), var(--surface-soft));
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  box-shadow: var(--shadow-card);
  margin-bottom: 20px;
}

.profile-main {
  display: flex;
  flex: 1 1 220px;
  align-items: center;
  gap: 16px;
  min-width: 0;
}

.avatar-wrap {
  width: 62px;
  height: 62px;
  flex-shrink: 0;
  border-radius: var(--radius-icon);
  overflow: hidden;
  background: var(--accent-soft);
  display: grid;
  place-items: center;
  border: 1px solid color-mix(in srgb, var(--accent) 17%, var(--border));
  box-shadow: inset 0 1px 0 var(--edge-highlight);
}

.avatar-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.avatar-letter {
  font-size: 25px;
  font-weight: 600;
  color: var(--accent);
}

.profile-meta {
  min-width: 0;
}

.panel-eyebrow {
  display: inline-flex;
  margin-bottom: 5px;
  color: var(--accent);
  font-size: 11px;
  font-weight: 760;
  letter-spacing: 0.08em;
  text-transform: uppercase;
}

.profile-name {
  margin: 0;
  font-size: 23px;
  font-family: var(--font-display);
  font-weight: 500;
  letter-spacing: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.profile-email {
  margin: 4px 0 0;
  font-size: 12.5px;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.overview-metrics {
  display: grid;
  flex: 0 1 360px;
  width: 360px;
  min-width: 0;
  max-width: 100%;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  align-self: stretch;
}

.metric-card {
  display: flex;
  min-width: 0;
  flex-direction: column;
  justify-content: center;
  gap: 3px;
  padding: 12px 14px;
  background: color-mix(in srgb, var(--surface) 76%, transparent);
  border: 1px solid color-mix(in srgb, var(--border) 84%, transparent);
  border-radius: var(--radius-control);
}

.metric-label {
  font-size: 11px;
  color: var(--text-secondary);
  font-weight: 600;
}

.metric-value {
  font-size: 18px;
  font-weight: 600;
  color: var(--text);
  overflow-wrap: anywhere;
}


.keys-section {
  container-type: inline-size;
  padding: 20px;
  background: color-mix(in srgb, var(--surface-raised) 90%, transparent);
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  box-shadow: var(--shadow-card);
}

.section-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 15px;
}

.section-head h2 {
  margin: 0;
  font-size: 17px;
  font-family: var(--font-display);
  font-weight: 500;
  letter-spacing: 0;
}

.key-list {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.keys-section > .keys-toolbar {
  margin: 0 0 16px;
}

.keys-error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 64px;
  padding: 10px 12px;
  border: 1px solid var(--danger-border);
  border-radius: var(--radius-control);
  background: var(--danger-soft);
}

.keys-error .notice {
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  word-break: break-word;
}

.key-row {
  display: grid;
  grid-template-columns: minmax(0, 0.7fr) minmax(0, 1fr) auto;
  align-items: center;
  column-gap: 12px;
  row-gap: 4px;
  padding: 13px 14px;
  background: var(--surface);
  border: 1px solid color-mix(in srgb, var(--border) 86%, transparent);
  border-radius: var(--radius-card);
  box-shadow: 0 1px 2px rgba(12, 13, 18, 0.035);
}

.key-row:hover {
  border-color: color-mix(in srgb, var(--accent) 18%, var(--border));
  box-shadow: var(--shadow-card);
}

.key-row.is-managed {
  background: linear-gradient(90deg, var(--accent-softer), var(--surface) 42%);
  border-color: color-mix(in srgb, var(--accent) 24%, var(--border));
}

.key-info {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.key-name {
  font-size: 13.5px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.key-purpose {
  font-size: 11px;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.key-mid {
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: 4px;
}

.key-row-actions {
  display: flex;
  flex-wrap: wrap;
  min-width: 0;
  align-self: center;
  align-items: center;
  justify-content: flex-end;
  gap: 12px;
}

.key-configure-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  max-width: 100%;
  white-space: normal;
  overflow-wrap: anywhere;
}

.key-configure-button svg { flex-shrink: 0; }

.key-masked {
  min-width: 0;
  font-size: 12px;
  color: var(--text-secondary);
  background: var(--surface-soft);
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  padding: 7px 10px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}





.badge {
  flex-shrink: 0;
  padding: 4px 9px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 700;
  border: 1px solid transparent;
}

.badge.ok {
  background: var(--success-soft);
  color: var(--success);
  border-color: var(--success-border);
}

.badge.muted {
  background: var(--surface-soft);
  color: var(--text-secondary);
  border-color: var(--border);
}

.modal-mask {
  position: fixed;
  inset: 0;
  z-index: 50;
  background: rgba(12, 13, 18, 0.42);
  display: grid;
  place-items: center;
  padding: 24px;
  backdrop-filter: blur(8px);
}

.modal {
  width: min(470px, 100%);
  max-height: calc(100dvh - 48px);
  overflow-y: auto;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  box-shadow: var(--shadow-modal);
  padding: 20px;
}

.modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
}

.modal-head h3 {
  margin: 0;
  font-size: 16px;
  font-family: var(--font-display);
  font-weight: 500;
}

.modal-x {
  flex-shrink: 0;
  border: 1px solid var(--border);
  background: var(--surface-soft);
  color: var(--text-secondary);
  border-radius: var(--radius-control);
  height: 30px;
  padding: 0 10px;
  cursor: pointer;
  font-size: 12px;
}

.modal-x:hover {
  color: var(--text);
  border-color: var(--border-strong);
}

.modal-foot {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 18px;
}

.setup-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  margin-top: 13px;
}

.setup-label {
  font-size: 11px;
  color: var(--text-secondary);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  font-weight: 700;
}

.setup-value {
  padding: 9px 10px;
  background: var(--surface-soft);
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  font-size: 12px;
  word-break: break-all;
}

.setup-value.path {
  color: var(--text-secondary);
}

.selected-key {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.key-input {
  height: 40px;
  padding: 0 12px;
  background: var(--surface-soft);
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  font-size: 13px;
  outline: none;
}

.key-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 13%, transparent);
}

.hint {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--text-secondary);
  line-height: 1.5;
}

.notice {
  margin-top: 12px;
  padding: 9px 12px;
  border-radius: var(--radius-control);
  font-size: 12.5px;
  line-height: 1.5;
}

.notice.error {
  background: var(--danger-soft);
  border: 1px solid var(--danger-border);
  color: var(--danger);
}

.notice.warn {
  background: var(--warning-soft);
  border: 1px solid var(--warning-border);
  color: var(--warning);
}

.setup-success {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.success-row {
  display: flex;
}

.pill.ok {
  padding: 4px 12px;
  border-radius: 999px;
  background: var(--success-soft);
  color: var(--success);
  border: 1px solid var(--success-border);
  font-size: 12px;
  font-weight: 700;
}

@container (max-width: 560px) {
  .key-row { grid-template-columns: minmax(0, 0.7fr) minmax(0, 1fr); row-gap: 12px; }
  .key-row-actions { grid-column: 1 / -1; }
}

@container (max-width: 340px) {
  .key-row { grid-template-columns: minmax(0, 1fr); }
}

@media (max-width: 760px) {
  .profile-panel {
    flex-direction: column;
  }

  .profile-main {
    flex-basis: auto;
  }

  .overview-metrics {
    flex-basis: auto;
  }

  .section-head {
    align-items: flex-start;
    flex-direction: column;
  }

}
</style>
