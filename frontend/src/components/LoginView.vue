<script lang="ts" setup>
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { bridge, errorText } from '../bridge'
import SettingsSheet from './SettingsSheet.vue'
import PixelLoader from './PixelLoader.vue'
import authLoginArt from '../assets/auth/auth-login.webp'
import launcherIcon from '../assets/launcher-icon.png'

const emit = defineEmits<{
  (e: 'skip'): void
}>()

const { t } = useI18n()

const loginLoading = ref(false)
const errorMsg = ref('')
const infoMsg = ref('')
const settingsOpen = ref(false)

async function doLogin() {
  errorMsg.value = ''
  infoMsg.value = ''
  loginLoading.value = true
  try {
    const url = await bridge().StartLogin()
    if (url) infoMsg.value = t('auth.loginHint')
  } catch (e) {
    errorMsg.value = errorText(e)
  } finally {
    loginLoading.value = false
  }
}

function doSkip() {
  emit('skip')
}

</script>

<template>
  <div class="login-page">
    <div class="login-chrome">
      <button type="button" class="gear-btn" :title="t('settingsUi.title')" :aria-label="t('settingsUi.title')" @click="settingsOpen = true">
        <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
          <path d="M8.2 2.8h3.6l.4 1.7a5.8 5.8 0 0 1 1.5.9l1.7-.6 1.8 3.1-1.3 1.2c.1.4.1.8.1 1.2s0 .8-.1 1.2l1.3 1.2-1.8 3.1-1.7-.6a5.8 5.8 0 0 1-1.5.9l-.4 1.7H8.2l-.4-1.7a5.8 5.8 0 0 1-1.5-.9l-1.7.6L2.8 12.9l1.3-1.2A5.9 5.9 0 0 1 4 10c0-.4 0-.8.1-1.2L2.8 7.6 4.6 4.5l1.7.6a5.8 5.8 0 0 1 1.5-.9l.4-1.4Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>
          <circle cx="10" cy="10" r="2.4" stroke="currentColor" stroke-width="1.4"/>
        </svg>
      </button>
    </div>

    <SettingsSheet :open="settingsOpen" @update:open="settingsOpen = $event" />

    <aside class="login-art" aria-hidden="true">
      <img :src="authLoginArt" alt="" />
    </aside>
    <span class="login-divider login-divider-vertical" aria-hidden="true"></span>
    <span class="login-divider login-divider-horizontal" aria-hidden="true"></span>

    <div class="login-center">
      <div class="brand">
        <img class="brand-logo" :src="launcherIcon" alt="" aria-hidden="true" />
        <h1 class="brand-name font-display">{{ t('app.name') }}</h1>
        <p class="brand-sub">{{ t('app.tagline') }}</p>
      </div>

      <div class="card">
        <form @submit.prevent="doLogin">
          <p class="gateway-hint mono">https://www.string.ink/login</p>
          <button class="btn-primary submit-btn" type="submit" :disabled="loginLoading">
            <PixelLoader v-if="loginLoading" :size="18" :label="t('auth.loggingIn')" />
            {{ loginLoading ? t('auth.loggingIn') : t('auth.loginAction') }}
          </button>
          <button type="button" class="skip-btn" :disabled="loginLoading" @click="doSkip">
            {{ t('auth.skipAction') }}
          </button>
        </form>

        <Transition name="fade">
          <div v-if="errorMsg" class="notice error" role="alert">
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
              <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.6"/>
              <path d="M8 4.8v3.7M8 10.9v.1" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>
            </svg>
            <span>{{ errorMsg }}</span>
          </div>
        </Transition>
        <Transition name="fade">
          <div v-if="infoMsg" class="notice success" role="status">
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
              <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.6"/>
              <path d="m5.2 8.2 1.9 1.9 3.7-3.9" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>
            </svg>
            <span>{{ infoMsg }}</span>
          </div>
        </Transition>
      </div>
    </div>
  </div>
</template>

<style scoped>
.login-page {
  position: relative;
  flex: 1;
  min-width: 0;
  height: 100%;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) clamp(260px, 32vw, 340px);
  background: #f7f8fa;
  isolation: isolate;
}

:root[data-theme="dark"] .login-page {
  background: #101114;
}

:root[data-theme="dark"] .login-art {
  background: #181a20;
}

:root[data-theme="dark"] .login-art img {
  filter: saturate(0.7) contrast(1.04) brightness(0.68);
}

:root[data-theme="dark"] .login-divider {
  background: #4b5563;
}

.login-art {
  grid-column: 2;
  grid-row: 1;
  overflow: hidden;
  margin-bottom: 62px;
  background: #e8ebef;
}

.login-art img {
  width: 100%;
  height: 100%;
  display: block;
  object-fit: cover;
  filter: saturate(0.86) contrast(0.98);
  transform: scale(1.01);
}

.login-divider {
  position: absolute;
  z-index: 2;
  pointer-events: none;
  background: #d1d5db;
}

.login-divider-vertical {
  top: 0;
  right: clamp(260px, 32vw, 340px);
  bottom: 0;
  width: 1px;
}

.login-divider-horizontal {
  right: 0;
  bottom: 62px;
  width: clamp(260px, 32vw, 340px);
  height: 1px;
}

.login-chrome {
  position: absolute;
  top: 18px;
  right: calc(clamp(260px, 32vw, 340px) + 20px);
  z-index: 5;
  display: flex;
}

.gear-btn {
  width: 40px;
  height: 40px;
  display: grid;
  place-items: center;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  background: var(--surface);
  color: var(--text-secondary);
  box-shadow: var(--shadow-card);
  cursor: pointer;
  backdrop-filter: blur(16px);
}

.gear-btn:hover {
  color: var(--text);
  border-color: var(--border-strong);
  background: var(--surface-soft);
}

.login-center {
  grid-column: 1;
  grid-row: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 38px 48px 60px;
}

.brand {
  display: flex;
  flex-direction: column;
  align-items: center;
  margin-bottom: 26px;
}

.brand-logo {
  width: 64px;
  height: 64px;
  display: block;
  margin-bottom: 13px;
  object-fit: cover;
  border-radius: 14px;
  background: var(--surface);
  border: 1px solid var(--border);
  box-shadow: 0 10px 24px rgba(12, 13, 18, 0.05);
}

.brand-name {
  margin: 0;
  font-size: 30px;
  font-weight: 500;
  letter-spacing: 0;
}

.brand-sub {
  margin: 7px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.card {
  width: 426px;
  max-width: 100%;
  background: transparent;
  border: 0;
  border-radius: 0;
  box-shadow: none;
  padding: 0;
}

form {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.gateway-hint {
  margin: -4px 0 0;
  font-size: 12.5px;
  color: var(--text-secondary);
}

.field {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.field label {
  font-size: 13px;
  font-weight: 600;
}

.field input {
  height: 58px;
  padding: 0 16px;
  background: rgba(255, 255, 255, 0.72);
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  font-size: 14px;
  outline: none;
  box-shadow: 0 8px 18px rgba(15, 23, 42, 0.045);
}

.field input.mono {
  font-family: var(--font-mono);
  font-size: 13px;
  letter-spacing: 0.01em;
}

.field input::placeholder {
  color: color-mix(in srgb, var(--text-secondary) 68%, transparent);
}

.field input:hover {
  border-color: var(--border-strong);
}

.field input:focus {
  border-color: rgba(15, 23, 42, 0.34);
  background: rgba(255, 255, 255, 0.9);
  box-shadow: 0 0 0 3px rgba(15, 23, 42, 0.08), 0 10px 20px rgba(15, 23, 42, 0.07);
}

:root[data-theme="dark"] .field input {
  border-color: rgba(255, 255, 255, 0.16);
  background: rgba(21, 24, 38, 0.62);
  color: #f7f7f4;
  box-shadow: 0 8px 18px rgba(0, 0, 0, 0.18);
}

:root[data-theme="dark"] .field input:focus {
  border-color: rgba(255, 255, 255, 0.26);
  background: rgba(21, 24, 38, 0.76);
  box-shadow: 0 0 0 3px rgba(148, 163, 184, 0.12), 0 10px 22px rgba(0, 0, 0, 0.2);
}

.btn-primary {
  background: linear-gradient(135deg, #292b32 0%, #0c0d12 100%);
  border: 1px solid #0c0d12;
  color: #fff;
  border-radius: var(--radius-control);
  font-weight: 600;
  cursor: pointer;
  box-shadow: 0 8px 18px rgba(12, 13, 18, 0.12);
}

.btn-primary:hover:not(:disabled) {
  background: #292b32;
}

.btn-primary:active:not(:disabled) {
  transform: translateY(1px);
}

.btn-primary:disabled {
  background: color-mix(in srgb, var(--text-secondary) 28%, var(--surface));
  border-color: transparent;
  box-shadow: none;
  cursor: not-allowed;
}

.submit-btn,
.skip-btn {
  height: 42px;
  width: 100%;
}

.submit-btn {
  margin-top: 4px;
  font-size: 14px;
}

.skip-btn {
  margin-top: 8px;
  background: transparent;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  color: var(--text-secondary);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
}

.skip-btn:hover:not(:disabled) {
  color: var(--text);
  background: var(--surface-soft);
  border-color: var(--border-strong);
}

.skip-btn:disabled {
  color: var(--text-secondary);
  opacity: 0.55;
  cursor: not-allowed;
}

.notice {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 14px;
  padding: 10px 12px;
  border-radius: var(--radius-control);
  font-size: 13px;
  line-height: 1.45;
}

@media (max-width: 760px) {
  .login-page {
    display: flex;
  }

  .login-art,
  .login-divider {
    display: none;
  }

  .login-chrome {
    right: 18px;
  }

  .login-center {
    width: 100%;
    padding: 34px 24px 48px;
  }
}

@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) .login-page {
    background: #101114;
  }

  :root:not([data-theme="light"]) .login-art {
    background: #181a20;
  }

  :root:not([data-theme="light"]) .login-art img {
    filter: saturate(0.7) contrast(1.04) brightness(0.68);
  }

  :root:not([data-theme="light"]) .login-divider {
    background: #4b5563;
  }

  :root:not([data-theme="light"]) .field input {
    border-color: rgba(255, 255, 255, 0.16);
    background: rgba(21, 24, 38, 0.62);
    color: #f7f7f4;
    box-shadow: 0 8px 18px rgba(0, 0, 0, 0.18);
  }

  :root:not([data-theme="light"]) .field input:focus {
    border-color: rgba(255, 255, 255, 0.26);
    background: rgba(21, 24, 38, 0.76);
    box-shadow: 0 0 0 3px rgba(148, 163, 184, 0.12), 0 10px 22px rgba(0, 0, 0, 0.2);
  }
}

.notice svg {
  flex-shrink: 0;
  margin-top: 2px;
}

.notice.error {
  background: var(--danger-soft);
  border: 1px solid var(--danger-border);
  color: var(--danger);
}

.notice.success {
  background: var(--success-soft);
  border: 1px solid var(--success-border);
  color: var(--success);
}
</style>
