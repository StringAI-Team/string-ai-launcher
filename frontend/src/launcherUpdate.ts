import { computed, ref } from 'vue'
import { bridge, errorText, isCommandError, onEvent, type LauncherUpdateInfo, type LauncherUpdateProgress } from './bridge'
import { i18n } from './i18n'

const currentVersion = ref('')
const autoCheck = ref(true)
const checking = ref(false)
const installing = ref(false)
const installed = ref(false)
const update = ref<LauncherUpdateInfo | null>(null)
const progress = ref<LauncherUpdateProgress | null>(null)
const error = ref('')
const noUpdate = ref(false)
const dialogOpen = ref(false)
let initialized = false
let startupTimer = 0

const progressPercent = computed(() => {
  const value = progress.value
  if (!value?.total || value.total <= 0) return null
  return Math.min(100, Math.round((value.downloaded / value.total) * 100))
})

function localizedUpdateError(cause: unknown) {
  if (!isCommandError(cause)) return errorText(cause)
  const keys: Record<string, string> = {
    UPDATE_CHECK_FAILED: 'settingsUi.update.errors.check',
    UPDATE_DOWNLOAD_FAILED: 'settingsUi.update.errors.download',
    UPDATE_SIGNATURE_FAILED: 'settingsUi.update.errors.signature',
    UPDATE_INSTALL_FAILED: 'settingsUi.update.errors.install',
    NO_PENDING_UPDATE: 'settingsUi.update.errors.pending'
  }
  const key = keys[cause.code]
  return key ? i18n.global.t(key) : errorText(cause)
}

async function initializeLauncherUpdates() {
  if (initialized) return
  initialized = true

  onEvent('launcher-update:progress', (payload) => {
    progress.value = payload as LauncherUpdateProgress
    if (progress.value.stage === 'ready') {
      installed.value = true
      installing.value = false
    }
  })

  try {
    const settings = await bridge().GetUpdateSettings()
    currentVersion.value = settings.currentVersion
    autoCheck.value = settings.autoCheck
    if (settings.autoCheck) {
      startupTimer = window.setTimeout(() => void checkForUpdates(true), 5000)
    }
  } catch (cause) {
    error.value = localizedUpdateError(cause)
  }
}

async function setAutoCheckUpdates(enabled: boolean) {
  const previous = autoCheck.value
  autoCheck.value = enabled
  try {
    const settings = await bridge().SetAutoCheckUpdates(enabled)
    currentVersion.value = settings.currentVersion
    autoCheck.value = settings.autoCheck
  } catch (cause) {
    autoCheck.value = previous
    throw cause
  }
}

async function checkForUpdates(silent = false) {
  if (checking.value) return update.value
  checking.value = true
  error.value = ''
  noUpdate.value = false
  try {
    update.value = await bridge().CheckLauncherUpdate()
    if (!update.value) noUpdate.value = true
    if (!silent && update.value) dialogOpen.value = true
    return update.value
  } catch (cause) {
    if (!silent) error.value = localizedUpdateError(cause)
    return null
  } finally {
    checking.value = false
  }
}

async function installLauncherUpdate() {
  if (installing.value || !update.value) return
  installing.value = true
  installed.value = false
  progress.value = null
  error.value = ''
  try {
    await bridge().InstallLauncherUpdate()
  } catch (cause) {
    const message = localizedUpdateError(cause)
    installing.value = false
    await checkForUpdates(true)
    error.value = message
  }
}

function openUpdateDialog() {
  if (update.value) dialogOpen.value = true
}

function closeUpdateDialog() {
  if (!installing.value) dialogOpen.value = false
}

function disposeLauncherUpdateTimer() {
  window.clearTimeout(startupTimer)
}

export const launcherUpdate = {
  currentVersion,
  autoCheck,
  checking,
  installing,
  installed,
  update,
  progress,
  progressPercent,
  error,
  noUpdate,
  dialogOpen,
  initializeLauncherUpdates,
  setAutoCheckUpdates,
  checkForUpdates,
  installLauncherUpdate,
  openUpdateDialog,
  closeUpdateDialog,
  restart: async () => {
    error.value = ''
    try {
      await bridge().RestartLauncher()
    } catch (cause) {
      error.value = localizedUpdateError(cause)
    }
  },
  disposeLauncherUpdateTimer
}
