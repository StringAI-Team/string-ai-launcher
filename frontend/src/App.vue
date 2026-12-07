<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue"
import { bridge, isTauri, onEvent, offEvents, errorText } from "./bridge"
import type { Snapshot } from "./bridge"
import { i18n } from "./i18n"
import WindowTitlebar from "./components/WindowTitlebar.vue"
import AppShell from "./components/AppShell.vue"
import LoginView from "./components/LoginView.vue"
import PixelLoader from "./components/PixelLoader.vue"
import LauncherUpdateDialog from "./components/LauncherUpdateDialog.vue"
import { launcherUpdate } from "./launcherUpdate"
import MainSiteDialog from './components/MainSiteDialog.vue'

type Phase = "boot" | "login" | "main"
const phase = ref<Phase>("boot")
const guestMode = ref(false)
const bootMsg = ref(i18n.global.t("app.restoringSession"))
const toast = ref<{ kind: "error" | "success"; message: string } | null>(null)
const installMsg = ref("")
let refreshGeneration = 0

const g = () => bridge()

function notify(kind: "error" | "success", message: string) {
  toast.value = { kind, message }
  window.setTimeout(() => {
    if (toast.value?.message === message) toast.value = null
  }, 4000)
}

function resolvePhase(snap: Snapshot): Phase {
  if (snap.session?.has_jwt && snap.me) {
    guestMode.value = false
    return "main"
  }
  guestMode.value = true
  return "main"
}

async function refresh() {
  const generation = ++refreshGeneration
  try {
    const snap: Snapshot = await g().GetSnapshot()
    if (generation !== refreshGeneration) return
    phase.value = resolvePhase(snap)
  } catch (err) {
    if (generation !== refreshGeneration) return
    guestMode.value = true
    phase.value = "main"
    bootMsg.value = ""
  }
}

async function initialize() {
  try {
    const session = await g().GetSession()
    if (!session.has_jwt) {
      guestMode.value = true
      phase.value = "main"
      return
    }
  } catch {
    guestMode.value = true
    phase.value = "main"
    return
  }
  await refresh()
}

function onSkipLogin() {
  guestMode.value = true
  phase.value = "main"
}

function onLogin() {
  phase.value = "login"
}

async function onAuthLoggedIn(_data: unknown) {
  refreshGeneration += 1
  guestMode.value = false
  phase.value = "main"
}

function onAuthError(data: unknown) {
  notify("error", errorText(data))
  phase.value = "login"
}

function onSnapshotReady(_data: unknown) {
  refresh()
}

function onInstallProgress(data: unknown) {
  const p = data as { tool_id?: string; message?: string; done?: number; total?: number }
  const key = p.message ? `main.stage.${p.message}` : ""
  installMsg.value = key && i18n.global.te(key) ? i18n.global.t(key) : ""
}

onMounted(() => {
  if (!isTauri()) {
    bootMsg.value = "not running inside Tauri"
    phase.value = "login"
    return
  }
  onEvent("snapshot:ready", onSnapshotReady)
  onEvent("auth:logged-in", onAuthLoggedIn)
  onEvent("auth:error", onAuthError)
  onEvent("install:progress", onInstallProgress)
  window.addEventListener("stringai:toast", onToastEvent as EventListener)
  void launcherUpdate.initializeLauncherUpdates()
  void initialize()
})

onBeforeUnmount(() => {
  offEvents("snapshot:ready", "auth:logged-in", "auth:error", "install:progress")
  window.removeEventListener("stringai:toast", onToastEvent as EventListener)
  launcherUpdate.disposeLauncherUpdateTimer()
})

function onToastEvent(e: Event) {
  const detail = (e as CustomEvent<{ kind: "error" | "success"; message: string }>).detail
  notify(detail.kind, detail.message)
}

function onLogout() {
  refreshGeneration += 1
  guestMode.value = true
  phase.value = "main"
}
</script>

<template>
  <div class="app">
    <WindowTitlebar />
    <div class="app-body">
      <div v-if="phase === 'boot'" class="center">
        <PixelLoader :size="42" :label="bootMsg" />
        <span class="boot-msg">{{ bootMsg }}</span>
      </div>

      <LoginView v-else-if="phase === 'login'" @skip="onSkipLogin" />

      <AppShell v-else :key="guestMode ? 'guest' : 'user'" :guest="guestMode" :install-msg="installMsg" @logout="onLogout" @login="onLogin" />
    </div>

    <Transition name="fade">
      <div v-if="toast" class="toast" :class="toast.kind">{{ toast.message }}</div>
    </Transition>
    <LauncherUpdateDialog />
    <MainSiteDialog />
  </div>
</template>

<style scoped>
.app {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--bg);
}

.app-body {
  flex: 1;
  min-height: 0;
  display: flex;
}

.center {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 14px;
}

.boot-msg {
  color: var(--text-secondary);
  font-size: 13px;
}

.toast {
  position: fixed;
  bottom: 20px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 100;
  padding: 10px 16px;
  border-radius: var(--radius-control);
  background: var(--surface);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-card-hover);
  color: var(--text);
  font-size: 13px;
  max-width: 80%;
  backdrop-filter: blur(16px);
}

.toast.error {
  border-color: var(--danger-border);
  color: var(--danger);
  background: var(--danger-soft);
}

.toast.success {
  border-color: var(--success-border);
  color: var(--success);
  background: var(--success-soft);
}
</style>
