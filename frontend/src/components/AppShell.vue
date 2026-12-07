<script lang="ts" setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { KeyRound, LogIn, LogOut, Settings, SquareTerminal, UserRound, Blocks } from 'lucide-vue-next'
import { bridge, errorText } from '../bridge'
import type { Me } from '../bridge'
import launcherIcon from '../assets/launcher-icon.png'
import HomeView from './HomeView.vue'
import MainView from './MainView.vue'
import ResourcesView from './ResourcesView.vue'
import PixelLoader from './PixelLoader.vue'
import SettingsSheet from './SettingsSheet.vue'
import { resolveAvatarURL } from '../avatar'
import { accountName } from '../accountName'
import { launcherUpdate } from '../launcherUpdate'

const props = defineProps<{ guest?: boolean; installMsg: string }>()

const emit = defineEmits<{
  (e: 'logout'): void
  (e: 'login'): void
}>()

const { t } = useI18n()
const me = ref<Me | null>(null)
const loading = ref(true)
const settingsOpen = ref(false)
const view = ref<'home' | 'clients' | 'resources'>('clients')
const avatarFailed = ref(false)
const logoutConfirmOpen = ref(false)
const loggingOut = ref(false)
const avatarSrc = computed(() => resolveAvatarURL(me.value?.user.avatar_url))
const displayName = computed(() => accountName(me.value?.user) || t('experience.account.noUsername'))

function notify(msg: string) {
  window.dispatchEvent(new CustomEvent('stringai:toast', { detail: { kind: 'error', message: msg } }))
}

async function loadUser() {
  if (props.guest) {
    me.value = null
    loading.value = false
    return
  }
  loading.value = true
  try {
    const profile = await bridge().GetProfile()
    me.value = { user: profile.user, routing: profile.routing }
    avatarFailed.value = false
  } catch (e) {
    notify(errorText(e))
  } finally {
    loading.value = false
  }
}

async function doLogout() {
  if (loggingOut.value) return
  loggingOut.value = true
  try {
    await bridge().Logout()
  } catch (e) {
    notify(errorText(e))
    loggingOut.value = false
    return
  }
  me.value = null
  logoutConfirmOpen.value = false
  loggingOut.value = false
  emit('logout')
}

onMounted(() => {
  void loadUser()
})

function navigateHome() {
  if (props.guest) {
    emit('login')
    return
  }
  view.value = 'home'
}


onMounted(() => window.addEventListener('stringai:navigate-home', navigateHome))
onMounted(() => window.addEventListener('stringai:account-refresh', loadUser))
onBeforeUnmount(() => {
  window.removeEventListener('stringai:navigate-home', navigateHome)
  window.removeEventListener('stringai:account-refresh', loadUser)
})
</script>

<template>
  <div class="main-page">
    <aside class="sidebar">
      <div class="side-brand" data-tauri-drag-region>
        <img class="side-brand-icon" :src="launcherIcon" alt="" aria-hidden="true" draggable="false" data-tauri-drag-region />
        <span class="side-brand-name" data-tauri-drag-region>String AI Launcher</span>
      </div>

      <nav class="side-nav">
        <button class="nav-item" :class="{ active: view === 'clients' }" @click="view = 'clients'">
          <SquareTerminal :size="17" :stroke-width="1.8" aria-hidden="true" />
          <span>{{ t('shell.navClients') }}</span>
        </button>
        <button class="nav-item" :class="{ active: view === 'home' }" aria-current="page" @click="navigateHome">
          <KeyRound :size="17" :stroke-width="1.8" aria-hidden="true" />
          <span>{{ t('shell.navHome') }}</span>
        </button>

        <button class="nav-item resource-nav" :class="{ active: view === 'resources' }" @click="view = 'resources'"><Blocks :size="17" /><span>{{ t('experience.resources.title') }}</span></button>
      </nav>

      <div class="side-footer">
        <div class="account-row" :class="{ 'is-loading': loading }">
          <span class="avatar" aria-hidden="true">
            <PixelLoader v-if="loading" :size="13" :label="t('common.loading')" />
            <img v-else-if="me && avatarSrc && !avatarFailed" :src="avatarSrc" alt="" @error="avatarFailed = true" />
            <template v-else-if="me">{{ displayName.charAt(0).toUpperCase() }}</template>
            <UserRound v-else :size="17" :stroke-width="1.8" />
          </span>
          <div class="account-meta">
            <template v-if="loading">
              <span class="account-name">{{ t('common.loading') }}</span>
              <span class="account-detail">www.string.ink</span>
            </template>
            <template v-else-if="me">
              <span class="account-name" :title="displayName">{{ displayName }}</span>
              <span class="account-detail" :title="me.user.email">{{ me.user.email }}</span>
            </template>
            <template v-else>
              <span class="account-name">{{ t('shell.guestTitle') }}</span>
              <span class="account-detail">www.string.ink</span>
            </template>
          </div>
          <button
            v-if="!loading"
            type="button"
            class="account-action"
            :data-tour-action="me ? undefined : 'login'"
            :class="{ 'icon-only': me }"
            :title="me ? t('shell.logout') : t('shell.guestLogin')"
            :aria-label="me ? t('shell.logout') : t('shell.guestLogin')"
            @click="me ? logoutConfirmOpen = true : emit('login')"
          >
            <LogOut v-if="me" :size="14" :stroke-width="1.8" aria-hidden="true" />
            <template v-else>
              <LogIn :size="14" :stroke-width="1.8" aria-hidden="true" />
              {{ t('shell.guestLogin') }}
            </template>
          </button>
        </div>
        <div class="footer-tools">
          <button type="button" class="gear-btn" :title="t('settingsUi.title')" :aria-label="t('settingsUi.title')" @click="settingsOpen = true">
            <Settings :size="17" :stroke-width="1.8" aria-hidden="true" />
            <span>{{ t('settingsUi.title') }}</span>
            <span v-if="launcherUpdate.update.value" class="update-dot" aria-hidden="true" />
          </button>
        </div>
      </div>
    </aside>

    <main class="content">
      <HomeView v-show="view === 'home'" :guest="props.guest" :active="view === 'home'" />
      <MainView v-show="view === 'clients'" :active="view === 'clients' && !settingsOpen" :install-msg="props.installMsg" :guest="props.guest" @login="emit('login')" />
      <ResourcesView v-if="view === 'resources'" />
    </main>

    <SettingsSheet :open="settingsOpen" @update:open="settingsOpen = $event" />

    <div v-if="logoutConfirmOpen" class="logout-mask" @click.self="!loggingOut && (logoutConfirmOpen = false)">
      <div class="logout-dialog" role="dialog" aria-modal="true" :aria-label="t('shell.logoutTitle')" @click.stop>
        <header class="logout-head">
          <h2>{{ t('shell.logoutTitle') }}</h2>
          <button type="button" :disabled="loggingOut" :aria-label="t('common.close')" @click="logoutConfirmOpen = false">×</button>
        </header>
        <p>{{ t('shell.logoutConfirm') }}</p>
        <footer class="logout-actions">
          <button type="button" class="logout-confirm-button" :disabled="loggingOut" @click="doLogout">
            <PixelLoader v-if="loggingOut" :size="15" :label="t('shell.loggingOut')" />
            {{ loggingOut ? t('shell.loggingOut') : t('shell.logoutConfirmAction') }}
          </button>
          <button type="button" class="logout-cancel-button" :disabled="loggingOut" @click="logoutConfirmOpen = false">
            {{ t('common.cancel') }}
          </button>
        </footer>
      </div>
    </div>
  </div>
</template>

<style scoped>
.resource-nav { height: auto !important; min-height: 38px; padding-top: 8px !important; padding-bottom: 8px !important; }
.resource-nav span { overflow-wrap: anywhere; }
.main-page {
  display: flex;
  flex: 1;
  min-width: 0;
  height: 100%;
  padding: 10px;
  gap: 10px;
  background: var(--bg);
}

.sidebar {
  width: 216px;
  flex-shrink: 0;
  background: var(--surface-raised);
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  box-shadow: var(--shadow-card);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  backdrop-filter: blur(18px);
}

.side-brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 20px 16px 13px;
  user-select: none;
  cursor: default;
}

.side-brand-icon {
  width: 33px;
  height: 33px;
  flex-shrink: 0;
  object-fit: cover;
  border-radius: var(--radius-icon);
  background: var(--surface);
  box-shadow: inset 0 0 0 1px var(--border), 0 1px 2px rgba(12, 13, 18, 0.08);
}

.update-dot {
  width: 7px;
  height: 7px;
  margin-left: auto;
  flex: 0 0 auto;
  border-radius: 50%;
  background: var(--danger);
}

.side-brand-name {
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: 0;
  white-space: nowrap;
}

.side-nav {
  flex: 1;
  min-height: 0;
  padding: 6px 10px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  height: 38px;
  padding: 0 11px;
  border: 1px solid transparent;
  border-radius: var(--radius-control);
  background: transparent;
  color: var(--text-secondary);
  font-size: 13.5px;
  font-weight: 600;
  text-align: left;
  cursor: pointer;
}

.nav-item svg {
  flex-shrink: 0;
}

.nav-item:not(.disabled):hover {
  background: var(--surface-soft);
  border-color: var(--border);
  color: var(--text);
}

.nav-item.active,
.nav-item.active:hover {
  background: var(--accent-softer);
  border-color: color-mix(in srgb, var(--accent) 30%, var(--border));
  color: var(--accent);
  box-shadow: 0 1px 2px rgba(12, 13, 18, 0.04);
}

.side-footer {
  border-top: 1px solid color-mix(in srgb, var(--border) 70%, transparent);
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  background: color-mix(in srgb, var(--surface-soft) 72%, transparent);
}

.account-row {
  display: flex;
  align-items: center;
  gap: 9px;
  min-height: 46px;
  padding: 6px 7px;
  border: 1px solid transparent;
  border-radius: var(--radius-control);
  background: transparent;
  transition: background 150ms ease, border-color 150ms ease;
}

.account-row:hover:not(.is-loading) {
  background: var(--surface-soft);
  border-color: color-mix(in srgb, var(--border) 76%, transparent);
}

.avatar {
  width: 34px;
  height: 34px;
  flex-shrink: 0;
  border-radius: var(--radius-control);
  background: var(--accent-soft);
  color: var(--accent);
  font-size: 14px;
  font-weight: 600;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid color-mix(in srgb, var(--accent) 16%, var(--border));
  overflow: hidden;
}

.avatar img {
  width: 100%;
  height: 100%;
  display: block;
  object-fit: cover;
}

.account-meta {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.account-name {
  font-size: 13px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.account-detail {
  font-size: 11.5px;
  color: var(--text-secondary);
  cursor: default;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.account-action {
  flex-shrink: 0;
  min-height: 28px;
  padding: 0 7px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border: 0;
  border-radius: var(--radius-control);
  background: transparent;
  color: var(--text-secondary);
  font-size: 11.5px;
  cursor: pointer;
}

.account-action:hover {
  background: var(--surface);
  color: var(--text);
}

.account-action.icon-only {
  width: 30px;
  height: 30px;
  min-height: 30px;
  justify-content: center;
  padding: 0;
}

.footer-tools {
  display: flex;
}

.gear-btn {
  width: 100%;
  height: 34px;
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 9px;
  padding: 0 9px;
  border: 1px solid transparent;
  border-radius: var(--radius-control);
  background: transparent;
  color: var(--text-secondary);
  font-size: 12.5px;
  cursor: pointer;
}

.gear-btn:hover {
  color: var(--text);
  border-color: color-mix(in srgb, var(--border) 76%, transparent);
  background: var(--surface-soft);
}

.content {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  border: 1px solid color-mix(in srgb, var(--border) 70%, transparent);
  border-radius: var(--radius-panel);
  background: color-mix(in srgb, var(--surface-raised) 88%, transparent);
  box-shadow: inset 0 1px 0 var(--edge-highlight);
}

.logout-mask {
  position: fixed;
  inset: 0;
  z-index: 90;
  display: grid;
  place-items: center;
  padding: 24px;
  background: rgba(8, 10, 15, 0.52);
  backdrop-filter: blur(7px);
}

.logout-dialog {
  width: min(400px, 100%);
  padding: 18px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-panel);
  background: var(--surface);
  box-shadow: var(--shadow-modal);
}

.logout-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.logout-head h2 {
  margin: 0;
  font-family: var(--font-display);
  font-size: 17px;
  font-weight: 500;
}

.logout-head button {
  width: 30px;
  height: 30px;
  display: grid;
  place-items: center;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  background: var(--surface-soft);
  color: var(--text-secondary);
  cursor: pointer;
}

.logout-dialog p {
  margin: 14px 0 0;
  padding: 11px 12px;
  border: 1px solid var(--warning-border);
  border-radius: var(--radius-control);
  background: var(--warning-soft);
  color: var(--warning);
  font-size: 12.5px;
  line-height: 1.6;
}

.logout-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 18px;
}

.logout-confirm-button,
.logout-cancel-button {
  min-height: 34px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0 13px;
  border-radius: var(--radius-control);
  font: inherit;
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  box-shadow: none;
}

.logout-confirm-button {
  border: 1px solid var(--border-strong);
  background: var(--surface-soft);
  color: var(--text-secondary);
}

.logout-confirm-button:hover:not(:disabled) {
  background: var(--surface-wash);
  color: var(--text);
}

.logout-cancel-button {
  border: 1px solid #0c0d12;
  background: #0c0d12;
  color: #ffffff;
}

.logout-cancel-button:hover:not(:disabled) {
  background: #292b32;
}

.logout-confirm-button:disabled,
.logout-cancel-button:disabled {
  cursor: not-allowed;
  opacity: 0.58;
}
</style>
