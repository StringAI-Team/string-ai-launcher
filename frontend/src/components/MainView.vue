<script lang="ts" setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { BookOpen, Check, CheckCircle2, Download, ExternalLink, KeyRound, ListRestart, RefreshCcw, RotateCw, Settings2, ShieldCheck, Trash2, Undo2 } from 'lucide-vue-next'
import { bridge, errorText, isCommandError, offEvents, onEvent } from '../bridge'
import type { ClientStatus, InstallProgress, KeySelectSummary, SetupResult, ToolActionPlan } from '../bridge'
import { clientLogo } from '../assets/clients/logo'
import { clientName, clientDescription, isDesktopClient, orderedClients, preferredGuideClient } from '../clientPresentation'
import PixelLoader from './PixelLoader.vue'
import KeyActions from './KeyActions.vue'
import ConnectionCheck from './ConnectionCheck.vue'
import SetupGuide from './SetupGuide.vue'
import ClientAvailability from './ClientAvailability.vue'
import { guidePreference, setGuidePreference } from '../onboarding'
import { isAvailableKey, isKeyCompatible, matchingConfiguredKey } from '../keySelection'

const props = withDefaults(defineProps<{ installMsg: string; guest?: boolean; active?: boolean }>(), { active: true })
const emit = defineEmits<{
  (e: 'login'): void
}>()

const { t, te } = useI18n()

const clients = ref<ClientStatus[]>([])
const displayedClients = computed(() => orderedClients(clients.value))
const guideClient = computed(() => preferredGuideClient(clients.value))
const guideClientSelector = computed(() => guideClient.value
  ? `[data-guide-client="true"] [data-tour-action="${guideClient.value.action}"]:not(:disabled)`
  : '.page-actions .refresh-button')
const loading = ref(true)
const catalogError = ref('')
const setupTarget = ref<ClientStatus | null>(null)
const setupResult = ref<SetupResult | null>(null)
const setupError = ref('')
const setupKeys = ref<KeySelectSummary[]>([])
const currentSetupKey = ref<KeySelectSummary | null>(null)
const selectedSetupKey = ref<KeySelectSummary | null>(null)
const setupClientLoading = ref(false)
let setupLoadVersion = 0
const setupKeysLoading = ref(false)
const setupKeysError = ref('')
const openPromptTarget = ref<ClientStatus | null>(null)
const openPromptNeedsRestart = computed(() => Boolean(openPromptTarget.value?.configured && !openPromptTarget.value?.foreignURL && openPromptTarget.value?.running && openPromptTarget.value?.canRestart))
const settingUp = ref(false)
const setupClientId = ref<string | null>(null)
let setupToken: object | null = null
const installing = ref<string | null>(null)
const planning = ref<string | null>(null)
const installTarget = ref<ClientStatus | null>(null)
const installPlan = ref<ToolActionPlan | null>(null)
const installError = ref('')
const installStage = ref('')
let disposeInstallProgress: (() => void) | undefined
const uninstalling = ref<string | null>(null)
const planningUninstall = ref<string | null>(null)
const uninstallTarget = ref<ClientStatus | null>(null)
const uninstallPlan = ref<ToolActionPlan | null>(null)
const uninstallMsg = ref('')
const busying = ref<string | null>(null)
const busyAction = ref<'restore' | 'resolve' | 'restart' | 'models' | 'open' | null>(null)
let setupRequest = 0
let setupWatch = 0
let setupWatching = false
const openError = ref('')
const connectionTarget = ref<ClientStatus | null>(null)
const connectionBusy = ref(false)
const guideOpen = ref(guidePreference('resume') || (!guidePreference('seen') && !guidePreference('completed')))
const guideHeight = ref(250)
const guideVisible = computed(() => props.active && guideOpen.value && !installTarget.value && !uninstallTarget.value && !openPromptTarget.value && !connectionTarget.value)
const setupOpened = ref(false)
const setupOpening = ref(false)
const setupDialog = ref<HTMLElement | null>(null)
let setupOpener: HTMLElement | null = null
const setupAvailable = computed(() => !loading.value && !setupClientLoading.value && clients.value.some((client) =>
  client.id === setupTarget.value?.id && client.enabled && client.installed && !client.conflict))
const setupBusy = computed(() => settingUp.value || connectionBusy.value || setupOpening.value)
const guideStep = computed(() => props.guest ? 0 : setupTarget.value ? setupResult.value ? 3 : 2 : 1)
const guidePage = ref(guideStep.value)
watch(guideStep, (step) => { guidePage.value = step })
const guideBusy = computed(() => setupBusy.value || setupKeysLoading.value || (setupClientLoading.value && Boolean(selectedSetupKey.value)) || loading.value || Boolean(planning.value || installing.value))
const guideFailed = computed(() => Boolean(catalogError.value || setupError.value || setupKeysError.value || openError.value))
const guideAction = computed(() => {
  if (setupOpened.value) return 'done'
  if (guideBusy.value) return 'working'
  if (props.guest) return 'login'
  if (!setupTarget.value) {
    if (!guideClient.value) return 'unavailable'
    if (guideClient.value.action !== 'configure') return 'install'
    return guideClient.value.client.id === 'codex_desktop' ? 'desktop' : 'client'
  }
  if (setupClientLoading.value) return 'key'
  if (!setupAvailable.value) return 'unavailable'
  if (setupResult.value) return 'open'
  return 'key'
})
const guideTargetSelector = computed(() => {
  if (guidePage.value !== guideStep.value) {
    if (guidePage.value === 0) return setupTarget.value ? '.setup-modal .modal-head' : '.account-meta'
    if (guidePage.value === 1 && setupTarget.value) return '.setup-modal .modal-x'
    if (guidePage.value === 2 && setupResult.value) return '.setup-change-key'
    if (setupTarget.value) return '.setup-key-list'
    return guideClientSelector.value
  }
  if (setupTarget.value) {
    if (setupResult.value) return '.setup-open'
    if (setupKeysLoading.value) return '.setup-key-loading'
    return setupKeys.value.length ? '.setup-key-list' : '.setup-key-actions'
  }
  if (props.guest) return '[data-tour-action="login"]'
  return guideClientSelector.value
})
const guideFallbackSelector = computed(() => setupTarget.value ? '.setup-modal .modal-head' : '.page-actions .refresh-button')
const guideDescription = computed(() => {
  if (guidePage.value === guideStep.value && guideAction.value === 'desktop') return 'experience.guide.desktopFirst'
  if (guidePage.value === guideStep.value && guideAction.value === 'install' && guideClient.value && isDesktopClient(guideClient.value.client)) return 'experience.guide.installFirst'
  if (guidePage.value === guideStep.value && guideAction.value === 'install') return 'experience.guide.actions.install'
  if (guidePage.value === guideStep.value) return `experience.guide.location.${guideAction.value}`
  const page = guidePage.value
  if (page === 0) return 'experience.guide.review.signedIn'
  if (page === 1) return setupTarget.value ? 'experience.guide.review.clientDialog' : 'experience.guide.location.client'
  if (page === 2) return setupResult.value ? 'experience.guide.review.savedKey' : 'experience.guide.review.key'
  return 'experience.guide.review.start'
})

function startGuide() {
  guidePage.value = guideStep.value
  guideOpen.value = true
  setGuidePreference('seen', true)
  setGuidePreference('resume', Boolean(props.guest))
}

function closeGuide() {
  guideOpen.value = false
  setGuidePreference('resume', false)
}

function resetSetupProbe() {
  setupOpened.value = false
  openError.value = ''
}

watch(setupAvailable, (available) => { if (!available) resetSetupProbe() })

const g = () => bridge()

function notify(msg: string) {
  window.dispatchEvent(new CustomEvent('stringai:toast', { detail: { kind: 'success', message: msg } }))
}

function notifyErr(msg: string) {
  window.dispatchEvent(new CustomEvent('stringai:toast', { detail: { kind: 'error', message: msg } }))
}

function requireLogin(): boolean {
  if (!props.guest) return true
  emit('login')
  return false
}

function setupErrorText(error: unknown): string {
  if (isCommandError(error) && error.code.startsWith('CONNECTION_')) {
    return t(`experience.connection.errors.${error.code}`)
  }
  const text = errorText(error)
  if (text.includes('LAUNCHER_ROUTING_NOT_CONFIGURED')) {
    return t('main.msg.launcherRoutingNotConfigured')
  }
  if (text.includes('LAUNCHER_ROUTING_INVALID')) {
    return t('main.msg.launcherRoutingInvalid')
  }
  if (text.includes('WORKBUDDY_RUNNING')) {
    return t('main.msg.workBuddyRunning')
  }
  if (text.includes('SETUP_IN_PROGRESS')) {
    return t('main.msg.setupInProgress')
  }
  if (text.includes('SETUP_CANCELLED')) {
    return ''
  }
  return text
}

function clientBusy(id: string) {
  return busying.value === id || setupClientId.value === id
}

async function load(silent = false) {
  if (!silent) loading.value = true
  try {
    clients.value = await g().GetClients()
  } catch (e) {
    if (!silent) clients.value = []
    notifyErr(errorText(e))
  } finally {
    if (!silent) loading.value = false
  }
}

async function refreshClients() {
  if (loading.value) return
  loading.value = true
  catalogError.value = ''
  try {
    if (!props.guest) {
      const snapshot = await g().GetSnapshot()
      if (!snapshot.tool_catalog || !snapshot.config_templates || !snapshot.install_catalog) {
        throw new Error(t('experience.catalogUnavailable'))
      }
    }
    clients.value = await g().GetClients()
  } catch (e) {
    // Existing-key adapters are independent of the default-key catalog.
    try { clients.value = await g().GetClients() }
    catch { clients.value = clients.value.map((client) => ({ ...client, enabled: false, availabilityError: 'CATALOG_UNAVAILABLE' })) }
    catalogError.value = errorText(e)
    notifyErr(catalogError.value)
  } finally {
    loading.value = false
  }
}

function missingText(c: ClientStatus): string {
  if (c.status === 'coming_soon') return t('main.comingSoonHint')
  if (c.installable) return t('main.missingInstallable')
  if (c.website) return t('main.missingGetClient')
  return t('main.missingGeneric')
}

function badge(c: ClientStatus): { key: string; cls: string } {
  if (c.status === 'coming_soon') return { key: t('main.badge.comingSoon'), cls: 'muted' }
  if (c.conflict) return { key: t('main.badge.conflict'), cls: 'warn' }
  if (c.managed && c.configured) return { key: t('main.badge.managed'), cls: 'ok' }
  if (c.configured) return { key: t('main.badge.configured'), cls: 'ok' }
  if (c.foreignURL) return { key: t('main.badge.foreign'), cls: 'warn' }
  if (!c.installed) return { key: t('main.badge.missing'), cls: 'muted' }
  return { key: t('main.badge.unconfigured'), cls: 'muted' }
}

async function install(c: ClientStatus) {
  if (planning.value || installing.value || uninstalling.value) return
  if (!requireLogin()) return
  installError.value = ''
  installStage.value = ''
  planning.value = c.id
  try {
    installPlan.value = await g().PlanToolAction(c.id)
    installTarget.value = c
  } catch (e) {
    notifyErr(errorText(e))
    installPlan.value = null
    installTarget.value = null
  } finally {
    planning.value = null
  }
}

async function confirmInstall() {
  const plan = installPlan.value
  const target = installTarget.value
  if (!plan || !target || installing.value || installError.value) return
  installing.value = target.id
  installStage.value = t('main.stage.preparing')
  try {
    await g().RunToolAction(plan.id)
    notify(`${clientName(target)}: ${t('main.msg.installOk')}`)
    installPlan.value = null
    installTarget.value = null
    await load()
  } catch (e) {
    installError.value = errorText(e)
  } finally {
    installing.value = null
  }
}

async function closeInstall() {
  if (installing.value || !installPlan.value) return
  try {
    await g().CancelToolAction(installPlan.value.id)
  } finally {
    installPlan.value = null
    installTarget.value = null
    installError.value = ''
    installStage.value = ''
  }
}

async function openClientHelp(client: ClientStatus, topic: 'install' | 'uninstall' | 'configure') {
  try { await g().OpenClientHelp(client.id, topic) }
  catch (e) { notifyErr(errorText(e)) }
}

function onInstallProgress(value: unknown) {
  const progress = value as InstallProgress
  if (!installing.value || progress.tool_id !== installing.value) return
  const key = `main.stage.${progress.message}`
  installStage.value = te(key) ? t(key) : t('main.installing')
  if (progress.kind === 'download_bytes') {
    installStage.value = progress.total > 0
      ? `${t('maintenance.downloading')} ${formatBytes(progress.done)} / ${formatBytes(progress.total)}`
      : `${t('maintenance.downloading')} ${formatBytes(progress.done)}`
  }
}

async function uninstall(c: ClientStatus) {
  if (planningUninstall.value || uninstalling.value || installing.value) return
  if (!requireLogin()) return
  planningUninstall.value = c.id
  try {
    uninstallPlan.value = await g().PlanToolUninstall(c.id)
    uninstallTarget.value = c
  } catch (e) {
    notifyErr(errorText(e))
    uninstallPlan.value = null
    uninstallTarget.value = null
  } finally {
    planningUninstall.value = null
  }
}

async function confirmUninstall() {
  const plan = uninstallPlan.value
  const target = uninstallTarget.value
  if (!plan || !target || uninstalling.value) return
  uninstalling.value = target.id
  try {
    await g().RunToolUninstall(plan.id)
    notify(`${clientName(target)}: ${t('main.msg.uninstallOk')}`)
    uninstallPlan.value = null
    uninstallTarget.value = null
    await load()
  } catch (e) {
    notifyErr(errorText(e))
    uninstallPlan.value = null
    uninstallTarget.value = null
  } finally {
    uninstalling.value = null
  }
}

async function closeUninstall() {
  if (uninstalling.value || !uninstallPlan.value) return
  try {
    await g().CancelToolAction(uninstallPlan.value.id)
  } finally {
    uninstallPlan.value = null
    uninstallTarget.value = null
  }
}

function planStepText(step: string): string {
  const key = `main.installPlan.steps.${step}`
  return te(key) ? t(key) : step
}

function onUninstallProgress(value: unknown) {
  const progress = value as InstallProgress
  const key = progress?.message ? `main.stage.${progress.message}` : ''
  uninstallMsg.value = key && te(key) ? t(key) : t('main.uninstalling')
}

function formatBytes(value: number): string {
  if (!value) return t('main.installPlan.unknownSize')
  const units = ['B', 'KB', 'MB', 'GB']
  let size = value
  let index = 0
  while (size >= 1024 && index < units.length - 1) {
    size /= 1024
    index += 1
  }
  return `${size >= 10 || index === 0 ? size.toFixed(0) : size.toFixed(1)} ${units[index]}`
}

function setupKeyCompatible(key: KeySelectSummary, client: ClientStatus): boolean {
  return isKeyCompatible(key, client.id)
}

async function loadSetupKeys(c: ClientStatus) {
  if (setupBusy.value || setupKeysLoading.value || setupClientLoading.value) return
  const request = ++setupLoadVersion
  const isCurrent = () => request === setupLoadVersion && setupTarget.value?.id === c.id
  setupKeysLoading.value = true
  setupClientLoading.value = true
  setupKeysError.value = ''
  setupError.value = ''
  setupKeys.value = []
  currentSetupKey.value = null
  selectedSetupKey.value = null
  const refreshClient = g().GetClient(c.id).then((latest) => {
    if (!isCurrent()) return
    clients.value = clients.value.map((client) => client.id === c.id ? latest : client)
    setupTarget.value = latest
    currentSetupKey.value = matchingConfiguredKey(setupKeys.value, latest)
  }).catch((e) => {
    if (!isCurrent()) return
    clients.value = clients.value.map((client) => client.id === c.id ? { ...client, enabled: false, availabilityError: 'CATALOG_UNAVAILABLE' } : client)
    setupError.value = errorText(e)
  }).finally(() => {
    if (isCurrent()) setupClientLoading.value = false
  })
  try {
    const result = await g().GetKeys()
    if (!isCurrent()) return
    setupKeys.value = (result.keys ?? []).filter(isAvailableKey)
    currentSetupKey.value = matchingConfiguredKey(setupKeys.value, setupTarget.value ?? c)
  } catch (e) {
    if (isCurrent()) setupKeysError.value = errorText(e)
  } finally {
    if (isCurrent()) setupKeysLoading.value = false
  }
  await refreshClient
  if (isCurrent() && selectedSetupKey.value && setupAvailable.value) await runSetup()
  await nextTick()
  if (!isCurrent() || selectedSetupKey.value) return
  const list = setupDialog.value?.querySelector<HTMLElement>('.setup-key-list')
  const saved = list?.querySelector<HTMLElement>('.setup-key-option.saved')
  if (list && saved) list.scrollTop += saved.getBoundingClientRect().top - list.getBoundingClientRect().top - 6
}

function stopSetupWatch() {
  if (!setupWatch) return
  window.clearInterval(setupWatch)
  setupWatch = 0
}

async function refreshSetupRunning() {
  const id = setupTarget.value?.id
  const request = setupLoadVersion
  if (!id || setupResult.value || setupWatching || setupBusy.value || setupClientLoading.value) return
  setupWatching = true
  try {
    const fresh = await g().GetClient(id)
    if (request !== setupLoadVersion || setupTarget.value?.id !== id || setupResult.value || setupBusy.value) return
    clients.value = clients.value.map((client) => client.id === id ? fresh : client)
    setupTarget.value = fresh
  } catch (error) {
    if (request === setupLoadVersion && setupTarget.value?.id === id) notifyErr(errorText(error))
  } finally {
    setupWatching = false
  }
}

function openSetup(c: ClientStatus) {
  if (!requireLogin()) return
  if (!c.enabled || !c.installed || c.conflict || loading.value || setupBusy.value) return
  setupOpener = document.activeElement instanceof HTMLElement ? document.activeElement : null
  setupRequest += 1
  setupTarget.value = c
  setupResult.value = null
  setupError.value = ''
  setupKeys.value = []
  selectedSetupKey.value = null
  setupKeysError.value = ''
  openError.value = ''
  resetSetupProbe()
  stopSetupWatch()
  setupWatch = window.setInterval(() => {
    void refreshSetupRunning()
  }, 2000)
  void loadSetupKeys(c)
  void nextTick(() => setupDialog.value?.focus())
}

function selectSetupKey(key: KeySelectSummary) {
  if (setupBusy.value || !setupTarget.value || !setupKeyCompatible(key, setupTarget.value)) return
  selectedSetupKey.value = key
  setupError.value = ''
  // A slow client inspection must finish before the selected key can be written.
  if (!setupClientLoading.value) void runSetup()
}

async function runSetup() {
  const c = setupTarget.value
  if (!c || !setupAvailable.value || setupBusy.value || setupKeysLoading.value || setupKeysError.value) return
  const key = selectedSetupKey.value
  if (!key || !setupKeys.value.some((item) => item.id === key.id)) {
    setupError.value = t('main.msg.selectKeyFirst')
    return
  }
  if (!setupKeyCompatible(key, c)) {
    setupError.value = t('experience.availability.KEY_NOT_AVAILABLE')
    return
  }
  if (setupClientId.value) return
  const token = {}
  const request = ++setupRequest
  const clientId = c.id
  setupToken = token
  setupClientId.value = clientId
  settingUp.value = true
  setupError.value = ''
  resetSetupProbe()
  await nextTick()
  try {
    const result = await g().OneClickSetupWithKeyID(c.id, key.id)
    if (request !== setupRequest || setupTarget.value?.id !== clientId) return
    setupResult.value = result
    setupTarget.value = { ...c, configured: true, configuredKeyId: setupResult.value.configuredKeyId, keyPreview: setupResult.value.keyPreview }
    clients.value = clients.value.map((client) => client.id === c.id ? setupTarget.value! : client)
    currentSetupKey.value = key
  } catch (e) {
    if (request !== setupRequest || setupTarget.value?.id !== clientId) return
    const text = setupErrorText(e)
    if (text) setupError.value = text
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

function closeSetup() {
  if (setupBusy.value) return
  ++setupLoadVersion
  setupClientLoading.value = false
  stopSetupWatch()
  const shouldRefresh = Boolean(setupResult.value)
  cancelSetupRequest()
  setupTarget.value = null
  setupResult.value = null
  setupError.value = ''
  setupKeys.value = []
  currentSetupKey.value = null
  selectedSetupKey.value = null
  setupKeysError.value = ''
  setupKeysLoading.value = false
  openError.value = ''
  resetSetupProbe()
  if (shouldRefresh) void load(true)
  void nextTick(() => setupOpener?.focus())
}

function onSetupKeydown(event: KeyboardEvent) {
  if (!setupTarget.value) return
  if (document.querySelector('dialog[open]')) return
  if (event.key === 'Escape') { event.preventDefault(); closeSetup(); return }
  if (event.key !== 'Tab') return
  const controls = [
    ...Array.from(setupDialog.value?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), select:not(:disabled)') ?? []),
    ...Array.from(document.querySelectorAll<HTMLElement>('.setup-guide button:not(:disabled)')),
  ]
  const first = controls[0]
  const last = controls.at(-1)
  if (!first || !last) { event.preventDefault(); setupDialog.value?.focus(); return }
  if (event.shiftKey && (document.activeElement === first || document.activeElement === setupDialog.value)) {
    event.preventDefault(); last.focus()
  } else if (!event.shiftKey && (document.activeElement === last || document.activeElement === setupDialog.value)) {
    event.preventDefault(); first.focus()
  }
}

watch(setupResult, () => { void nextTick(() => setupDialog.value?.focus()) })

async function changeSetupKey() {
  const target = setupTarget.value
  if (!target || setupBusy.value) return
  setupResult.value = null
  setupError.value = ''
  resetSetupProbe()
  await loadSetupKeys(target)
}

async function openConfiguredClient() {
  const target = setupTarget.value
  if (!target || !setupResult.value || !setupAvailable.value || setupBusy.value || setupOpened.value) return
  setupOpening.value = true
  openError.value = ''
  try {
    if (setupResult.value.restartRequired && target.canRestart) await g().RestartClient(target.id)
    else await g().OpenClient(target.id)
    setupOpened.value = true
    if (guideOpen.value) {
      setGuidePreference('completed', true)
      setGuidePreference('resume', false)
    }
  } catch (e) { openError.value = errorText(e) }
  finally { setupOpening.value = false }
}

async function refreshModels(c: ClientStatus) {
  if (!requireLogin()) return
  busying.value = c.id
  busyAction.value = 'models'
  try {
    const models = await g().RefreshClientModels(c.id)
    notify(t('main.msg.modelsRefreshed', { count: models.length }))
    await load(true)
  } catch (e) {
    notifyErr(errorText(e))
  } finally {
    busying.value = null
    busyAction.value = null
  }
}

async function restore(c: ClientStatus) {
  if (!requireLogin()) return
  busying.value = c.id
  busyAction.value = 'restore'
  try {
    const needRestart = await g().RestoreClient(c.id)
    notify(needRestart ? t('main.msg.restoredNeedRestart') : t('main.msg.restored'))
    await load()
  } catch (e) {
    notifyErr(errorText(e))
  } finally {
    busying.value = null
    busyAction.value = null
  }
}

async function resolveConflict(c: ClientStatus) {
  if (!requireLogin()) return
  busying.value = c.id
  busyAction.value = 'resolve'
  try {
    await g().ResolveConfigConflict(c.id)
    notify(t('main.msg.resolveKept'))
    await load()
  } catch (e) {
    notifyErr(errorText(e))
  } finally {
    busying.value = null
    busyAction.value = null
  }
}

async function restart(c: ClientStatus) {
  if (!requireLogin()) return
  busying.value = c.id
  busyAction.value = 'restart'
  try {
    await g().RestartClient(c.id)
    notify(t('main.msg.restarted'))
    await load()
  } catch (e) {
    notifyErr(errorText(e))
  } finally {
    busying.value = null
    busyAction.value = null
  }
}

async function openClient(c: ClientStatus) {
  openError.value = ''
  busying.value = c.id
  busyAction.value = 'open'
  try {
    await g().OpenClient(c.id)
    await load(true)
  } catch (e) {
    openError.value = errorText(e)
    notifyErr(openError.value)
  } finally {
    if (busying.value === c.id) {
      busying.value = null
      busyAction.value = null
    }
  }
}

function requestOpen(c: ClientStatus) {
  if (!requireLogin()) return
  if (!c.configured || c.foreignURL || (c.running && c.canRestart)) {
    openPromptTarget.value = c
    return
  }
  void openClient(c)
}

function configureBeforeOpen() {
  const target = openPromptTarget.value
  if (!target) return
  const needsRestart = openPromptNeedsRestart.value
  openPromptTarget.value = null
  if (needsRestart) void restart(target)
  else openSetup(target)
}

function continueWithoutSetup() {
  const target = openPromptTarget.value
  if (!target) return
  openPromptTarget.value = null
  void openClient(target)
}

async function openWebsite(c: ClientStatus) {
  if (!requireLogin()) return
  try {
    await g().OpenClientWebsite(c.id)
  } catch (e) {
    notifyErr(errorText(e))
  }
}

onMounted(() => {
  if (guideOpen.value) {
    setGuidePreference('seen', true)
    setGuidePreference('resume', Boolean(props.guest))
  }
  void load()
  onEvent('uninstall:progress', onUninstallProgress)
  disposeInstallProgress = onEvent('install:progress', onInstallProgress)
  window.addEventListener('focus', refreshSetupKeys)
})

watch(() => props.active, (active) => {
  if (active && !props.guest) void load(true)
})

function refreshSetupKeys() {
  if (setupTarget.value && !setupResult.value && !props.guest) void loadSetupKeys(setupTarget.value)
}

onBeforeUnmount(() => {
  stopSetupWatch()
  cancelSetupRequest()
  ++setupLoadVersion
  offEvents('uninstall:progress')
  disposeInstallProgress?.()
  window.removeEventListener('focus', refreshSetupKeys)
})
</script>

<template>
  <div class="main-view">
    <header class="page-head">
      <div>
        <h1 class="page-title">{{ t('main.title') }}</h1>
        <p class="page-sub">{{ t('main.subtitle') }}</p>
      </div>
      <div class="page-actions">
        <button class="btn-secondary sm guide-button" type="button" @click="startGuide">
          <BookOpen :size="15" aria-hidden="true" />
          {{ t('experience.guide.title') }}
        </button>
        <button
          class="refresh-button"
          type="button"
          :aria-busy="loading"
          :aria-label="t('main.refresh')"
          :title="t('main.refresh')"
          :disabled="loading || setupBusy"
          @click="refreshClients"
        >
          <PixelLoader v-if="loading" :size="16" :label="t('common.loading')" />
          <RefreshCcw v-else :size="15" :stroke-width="1.8" aria-hidden="true" />
        </button>
      </div>
    </header>

    <SetupGuide v-if="guideVisible" :step="guideStep" :page="guidePage" :busy="guideBusy" :failed="guideFailed" :completed="setupOpened" start-stage="open" :description="guideDescription" :target-selector="guideTargetSelector" :fallback-selector="guideFallbackSelector" @close="closeGuide" @back="guidePage = Math.max(0, guidePage - 1)" @next="guidePage = Math.min(3, guidePage + 1)" @resize="guideHeight = $event" @keydown="onSetupKeydown" />
    <p v-if="catalogError" class="notice error" role="alert">{{ catalogError }}</p>

    <ClientAvailability v-if="!guest && !loading" :clients="clients" />

    <div v-if="loading" class="grid-loading">
      <PixelLoader :size="22" :label="t('common.loading')" /><span>{{ t('common.loading') }}</span>
    </div>

    <div v-else-if="!clients.length" class="empty">
      {{ t('common.error') }}
    </div>

    <div v-else class="client-grid">
      <article
        v-for="c in displayedClients"
        :key="c.id"
        class="client-card"
        :data-client-id="c.id"
        :data-guide-client="guideClient?.client.id === c.id"
        :class="{ 'is-conflict': c.conflict, 'is-uninstalled': !c.installed, 'is-coming-soon': c.status === 'coming_soon' }"
      >
        <div class="card-top">
          <span class="client-logo">
            <img class="client-logo-image theme-light" :src="clientLogo(c.id, 'light')" :alt="clientName(c)" width="26" height="26"/>
            <img class="client-logo-image theme-dark" :src="clientLogo(c.id, 'dark')" alt="" width="26" height="26" aria-hidden="true"/>
          </span>
          <div class="client-id">
            <span class="client-name" :title="clientName(c)">{{ clientName(c) }}</span>
            <span class="client-id-sub">{{ t(isDesktopClient(c) ? 'experience.clients.desktop' : 'experience.clients.cli') }}</span>
          </div>
          <span class="badge" :class="badge(c).cls">{{ badge(c).key }}</span>
        </div>

        <p v-if="clientDescription(c)" class="client-summary">{{ clientDescription(c) }}</p>
        <div class="card-desc">
          <template v-if="c.id === 'claude_desktop'">
            {{ t('maintenance.claudeDesktopConfig') }}
          </template>
          <template v-else-if="!c.installed">
            {{ missingText(c) }}
          </template>
          <template v-else-if="c.conflict">
            <strong>{{ t('main.externalChangeTitle') }}</strong>
            <span class="desc-sub">{{ t('main.externalChangeBody') }}</span>
          </template>
          <template v-else-if="c.configured">
            {{ c.managed ? t('main.managedBackup') : t('main.currentGatewayKey', { preview: c.keyPreview }) }}
            <span class="desc-sub mono">{{ c.configPath }}</span>
          </template>
          <template v-else-if="c.foreignURL">
            {{ t('main.foreignConfig') }}
            <span class="desc-sub mono">{{ c.configPath }}</span>
          </template>
          <template v-else-if="c.running">
            {{ t('main.msg.runningExitFirst', { name: clientName(c) }) }}
            <span v-if="c.configPath" class="desc-sub mono">{{ c.configPath }}</span>
          </template>
          <template v-else>{{ t('maintenance.readyToConfigure') }}</template>
        </div>

        <div class="card-actions">
          <template v-if="!c.installed">
            <span v-if="c.status === 'coming_soon'" class="coming-soon-note">{{ t('main.comingSoon') }}</span>
            <button v-else-if="c.installable" class="btn-primary card-action-btn sm" data-tour-action="install" :disabled="Boolean(planning) || Boolean(installing)" @click="install(c)">
              <PixelLoader v-if="planning === c.id" :size="15" :label="t('main.planningInstall')" />
              <Download v-else :size="14" :stroke-width="1.8" aria-hidden="true" />
              {{ planning === c.id ? t('main.planningInstall') : t('main.oneClickInstall') }}
            </button>
            <button v-else-if="c.website" class="btn-secondary card-action-btn sm" data-tour-action="download" @click="openWebsite(c)">
              <ExternalLink :size="14" :stroke-width="1.8" aria-hidden="true" />
              {{ t('main.getClient') }}
            </button>
          </template>

          <template v-else>
            <div class="action-main">
              <span class="installed-state" data-tour-action="installed" role="status">
                <CheckCircle2 :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t('main.installed') }}
              </span>
              <button class="btn-secondary open-client-button card-action-btn sm" data-tour-action="open" :disabled="clientBusy(c.id)" @click="requestOpen(c)">
                <ExternalLink :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t('main.open') }}
              </button>
              <button
                v-if="c.conflict"
                class="btn-secondary card-action-btn sm"
                :disabled="clientBusy(c.id)"
                :title="t('main.keepConfigResolve')"
                @click="resolveConflict(c)"
              >
                <PixelLoader v-if="busying === c.id && busyAction === 'resolve'" :size="15" :label="t('common.loading')" />
                <ShieldCheck v-else :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t('main.keepAndResolve') }}
              </button>
              <button v-else-if="c.id === 'claude_desktop'" class="btn-secondary card-action-btn sm" @click="openClientHelp(c, 'configure')">
                <BookOpen :size="14" />{{ t('maintenance.configurationGuide') }}
              </button>
              <button v-else class="btn-primary card-action-btn sm" data-tour-action="configure" :data-guide-target="guideOpen && !props.guest && c.enabled && guideClient?.client.id === c.id" :disabled="!c.enabled || clientBusy(c.id)" @click="openSetup(c)">
                <Settings2 :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ c.configured && !c.foreignURL ? t('main.reconfigure') : t('main.oneClickSetup') }}
              </button>
            </div>
            <div v-if="c.configured && !c.conflict" class="action-tools">
              <button v-if="c.configured && !c.conflict" class="btn-ghost card-action-btn sm" @click="connectionTarget = c">
                <ShieldCheck :size="14" />{{ t('experience.connection.title') }}
              </button>
              <button
                v-if="c.configured && c.running && c.canRestart && !c.conflict"
                class="btn-ghost card-action-btn sm"
                :disabled="clientBusy(c.id)"
                :title="t('main.confirmRestart')"
                @click="restart(c)"
              >
                <PixelLoader v-if="busying === c.id && busyAction === 'restart'" :size="15" :label="t('common.loading')" />
                <RotateCw v-else :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t('main.restartNow') }}
              </button>
              <button
                v-if="c.id === 'workbuddy_cn' && c.configured && !c.conflict"
                class="btn-ghost card-action-btn sm"
                :disabled="clientBusy(c.id)"
                :title="t('main.refreshModelsTitle')"
                @click="refreshModels(c)"
              >
                <PixelLoader v-if="busying === c.id && busyAction === 'models'" :size="15" :label="t('common.loading')" />
                <ListRestart v-else :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t('main.refreshModels') }}
              </button>
              <button
                v-if="c.configured && !c.conflict"
                class="btn-ghost card-action-btn sm"
                :disabled="clientBusy(c.id)"
                :title="t('main.restorePersonalTitle')"
                @click="restore(c)"
              >
                <PixelLoader v-if="busying === c.id && busyAction === 'restore'" :size="15" :label="t('common.loading')" />
                <Undo2 v-else :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t('main.restorePersonal') }}
              </button>
            </div>
            <div v-if="c.uninstallable || c.uninstallHelp" class="action-maintenance">
              <button
                v-if="c.uninstallable"
                class="btn-secondary card-action-btn uninstall-entry sm"
                :disabled="Boolean(planningUninstall) || Boolean(uninstalling)"
                @click="uninstall(c)"
              >
                <PixelLoader v-if="planningUninstall === c.id" :size="15" :label="t('main.planningUninstall')" />
                <Trash2 v-else :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ planningUninstall === c.id ? t('main.planningUninstall') : t('main.oneClickUninstall') }}
              </button>
              <button v-else class="btn-secondary card-action-btn uninstall-entry sm" @click="openClientHelp(c, 'uninstall')">
                <Trash2 :size="14" :stroke-width="1.8" aria-hidden="true" />
                {{ t(c.uninstallHelpKind === 'system' ? 'maintenance.systemUninstall' : 'maintenance.uninstallGuide') }}
              </button>
            </div>
          </template>
        </div>
      </article>
    </div>

    <div v-if="props.installMsg && installing" class="install-log">
      <PixelLoader :size="15" :label="props.installMsg" />{{ props.installMsg }}
    </div>

    <div v-if="installPlan && installTarget" class="modal-mask" @click.self="closeInstall">
      <div class="modal install-modal" role="dialog" :aria-label="t('main.installPlan.title', { name: clientName(installTarget) })" @click.stop>
        <header class="modal-head">
          <h3>{{ t('main.installPlan.title', { name: clientName(installTarget) }) }}</h3>
          <button type="button" class="modal-x" :disabled="Boolean(installing)" @click="closeInstall">{{ t('common.close') }}</button>
        </header>

        <p class="hint">{{ t('maintenance.installConfirm') }}</p>
        <dl class="plan-details">
          <div><dt>{{ t('main.installPlan.version') }}</dt><dd class="mono">{{ installPlan.version }}</dd></div>
          <div><dt>{{ t('main.installPlan.source') }}</dt><dd>{{ installPlan.source }}</dd></div>
          <div><dt>{{ t('main.installPlan.fallback') }}</dt><dd>{{ installPlan.fallbackSource }}</dd></div>
          <div><dt>{{ t('main.installPlan.size') }}</dt><dd>{{ formatBytes(installPlan.downloadSize) }}</dd></div>
          <div><dt>{{ t('main.installPlan.target') }}</dt><dd class="mono path-value">{{ installPlan.target }}</dd></div>
          <div><dt>{{ t('main.installPlan.permission') }}</dt><dd>{{ installPlan.requiresAdmin ? t('main.installPlan.adminRequired') : installTarget.id === 'codex_desktop' ? t('maintenance.packagePermission') : t('main.installPlan.currentUser') }}</dd></div>
        </dl>

        <ol class="plan-steps">
          <li v-for="step in installPlan.steps" :key="step">{{ planStepText(step) }}</li>
        </ol>

        <div v-if="installing" class="notice install-progress">
          <PixelLoader :size="16" :label="installStage || t('main.installing')" />
          <span>{{ installStage || t('main.installing') }}</span>
        </div>
        <div v-if="installError" class="notice error" role="alert">{{ installError }}</div>

        <footer class="modal-foot">
          <button class="btn-ghost sm" :disabled="Boolean(installing)" @click="closeInstall">{{ installError ? t('common.close') : t('main.cancel') }}</button>
          <button v-if="installError" class="btn-secondary sm" @click="openClientHelp(installTarget, 'install')"><ExternalLink :size="14" />{{ t('maintenance.officialInstall') }}</button>
          <button v-else class="btn-primary sm" :disabled="Boolean(installing)" @click="confirmInstall">
            <PixelLoader v-if="installing" :size="15" :label="t('main.installing')" />
            {{ installing ? t('main.installing') : t('main.installPlan.confirm') }}
          </button>
        </footer>
      </div>
    </div>

    <div v-if="uninstallPlan && uninstallTarget" class="modal-mask" @click.self="closeUninstall">
      <div class="modal install-modal" role="dialog" aria-modal="true" :aria-label="t('main.uninstallPlan.title', { name: clientName(uninstallTarget) })" @click.stop>
        <header class="modal-head">
          <h3>{{ t('main.uninstallPlan.title', { name: clientName(uninstallTarget) }) }}</h3>
          <button type="button" class="modal-x" :disabled="Boolean(uninstalling)" @click="closeUninstall">{{ t('common.close') }}</button>
        </header>

        <p class="hint">{{ t('main.uninstallPlan.confirmHint') }}</p>
        <div class="preserve-notice" role="note">
          <svg width="16" height="16" viewBox="0 0 20 20" fill="none" aria-hidden="true">
            <path d="M10 2.5 16 5v4.7c0 3.7-2.4 6.2-6 7.8-3.6-1.6-6-4.1-6-7.8V5l6-2.5Z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>
            <path d="m7.4 9.9 1.7 1.7 3.5-3.7" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
          </svg>
          <span>{{ t('main.uninstallPlan.preservePersonalData') }}</span>
        </div>
        <div v-if="uninstallPlan.preservePaths?.length" class="preserve-paths">
          <span>{{ t('main.uninstallPlan.preservedLocations') }}</span>
          <code v-for="path in uninstallPlan.preservePaths" :key="path" class="mono">{{ path }}</code>
        </div>
        <div v-if="uninstallPlan.removePaths?.length" class="preserve-paths remove-paths">
          <span>{{ t('main.uninstallPlan.removedLocations') }}</span>
          <code v-for="path in uninstallPlan.removePaths" :key="path" class="mono">{{ path }}</code>
        </div>
        <dl class="plan-details">
          <div><dt>{{ t('main.uninstallPlan.target') }}</dt><dd class="mono path-value">{{ uninstallPlan.target }}</dd></div>
          <div><dt>{{ t('main.uninstallPlan.permission') }}</dt><dd>{{ uninstallPlan.requiresAdmin ? t('main.uninstallPlan.adminRequired') : t('main.uninstallPlan.currentUser') }}</dd></div>
        </dl>

        <ol class="plan-steps">
          <li v-for="step in uninstallPlan.steps" :key="step">{{ planStepText(step) }}</li>
        </ol>

        <div v-if="uninstalling" class="notice install-progress">
          <PixelLoader :size="16" :label="uninstallMsg || t('main.uninstalling')" />
          <span>{{ uninstallMsg || t('main.uninstalling') }}</span>
        </div>

        <footer class="modal-foot">
          <button class="btn-ghost sm" :disabled="Boolean(uninstalling)" @click="closeUninstall">{{ t('main.cancel') }}</button>
          <button class="btn-danger-soft sm" :disabled="Boolean(uninstalling)" @click="confirmUninstall">
            <PixelLoader v-if="uninstalling" :size="15" :label="t('main.uninstalling')" />
            {{ uninstalling ? t('main.uninstalling') : t('main.uninstallPlan.confirm', { name: clientName(uninstallTarget) }) }}
          </button>
        </footer>
      </div>
    </div>

    <div v-if="openPromptTarget" class="modal-mask" @click.self="openPromptTarget = null">
      <div class="modal" role="dialog" :aria-label="t('main.openPrompt.title', { name: clientName(openPromptTarget) })" @click.stop>
        <header class="modal-head">
          <h3>{{ t('main.openPrompt.title', { name: clientName(openPromptTarget) }) }}</h3>
          <button type="button" class="modal-x" @click="openPromptTarget = null">{{ t('common.close') }}</button>
        </header>
        <p class="hint">{{ t(openPromptNeedsRestart ? 'experience.guide.runningClient' : 'main.openPrompt.body', { name: clientName(openPromptTarget) }) }}</p>
        <footer class="modal-foot">
          <button class="btn-ghost sm" @click="continueWithoutSetup">{{ t(openPromptNeedsRestart ? 'experience.guide.openExisting' : 'main.openPrompt.openAnyway') }}</button>
          <button class="btn-primary sm" @click="configureBeforeOpen">{{ t(openPromptNeedsRestart ? 'experience.guide.restart' : 'main.openPrompt.configure', { name: clientName(openPromptTarget) }) }}</button>
        </footer>
      </div>
    </div>

    <!-- 一键配置弹窗 -->
    <div v-if="setupTarget" class="modal-mask" :class="{ 'guide-active': guideVisible }" :style="{ '--guide-height': `${guideHeight}px` }" @click.self="closeSetup">
      <div ref="setupDialog" class="modal setup-modal" role="dialog" aria-modal="true" :aria-owns="guideVisible ? 'launcher-setup-tour' : undefined" tabindex="-1" :aria-label="t('main.setupTitle', { name: clientName(setupTarget) })" @click.stop @keydown="onSetupKeydown">
        <header class="modal-head">
          <h3>{{ t('main.setupTitle', { name: clientName(setupTarget) }) }}</h3>
          <button type="button" class="modal-x" :disabled="setupBusy" @click="closeSetup">{{ t('common.close') }}</button>
        </header>

        <p v-if="!setupClientLoading && !setupAvailable" class="notice error" role="alert">{{ t('experience.availability.CATALOG_UNAVAILABLE') }}</p>

        <template v-if="setupResult">
          <div class="setup-success">
            <div class="success-row">
              <span class="pill ok">{{ t('main.setupSuccess') }}</span>
            </div>
            <div class="setup-field">
              <span class="setup-label">{{ t('main.keyPreviewLabel') }}</span>
              <code class="mono setup-value">{{ setupResult.keyPreview }}</code>
            </div>
            <div v-if="setupResult.settingsPath" class="setup-field">
              <span class="setup-label">{{ t('main.settingsPathLabel') }}</span>
              <code class="mono setup-value path">{{ setupResult.settingsPath }}</code>
            </div>
            <div v-if="setupResult.restartRequired" class="notice warn">
              {{ t(setupTarget.canRestart ? 'experience.guide.restartWarning' : 'experience.guide.newSessionWarning') }}
            </div>
          </div>
          <ConnectionCheck :key="setupTarget.id" class="setup-connection" :client-id="setupTarget.id" @busy="connectionBusy = $event" />
          <p v-if="openError" class="notice error" role="alert">{{ openError }}</p>
          <p v-if="setupOpened" class="notice" role="status">{{ t('experience.guide.finishedDetail') }}</p>
          <footer class="modal-foot">
            <button class="btn-ghost sm setup-change-key" :disabled="setupBusy" @click="changeSetupKey">{{ t('experience.guide.changeKey') }}</button>
            <button class="btn-ghost sm" :disabled="setupBusy" @click="closeSetup">{{ t('main.done') }}</button>
            <button class="btn-primary sm setup-open" :data-guide-target="guideOpen && guideAction === 'open'" :disabled="setupBusy || !setupAvailable || setupOpened" @click="openConfiguredClient">
              <PixelLoader v-if="setupOpening" :size="14" :label="t('common.loading')" />
              <Check v-else-if="setupOpened" :size="14" />
              <RotateCw v-else-if="setupResult.restartRequired && setupTarget.canRestart" :size="14" /><ExternalLink v-else :size="14" />
              {{ t(setupOpening ? 'common.loading' : setupOpened ? 'experience.guide.finished' : setupResult.restartRequired && setupTarget.canRestart ? 'experience.guide.restart' : 'experience.guide.open', { name: clientName(setupTarget) }) }}
            </button>
          </footer>
        </template>

        <template v-else>
          <div v-if="setupError" class="notice error">{{ setupError }}</div>
          <div v-if="setupTarget.configured && setupTarget.keyPreview" class="setup-current-key" role="status">
            <span class="setup-label">{{ t('experience.keys.current') }}</span>
            <strong v-if="currentSetupKey">{{ currentSetupKey.name }}</strong>
            <code class="mono">{{ setupTarget.keyPreview }}</code>
            <small v-if="!currentSetupKey">{{ t('experience.keys.unidentified') }}</small>
          </div>
          <div class="setup-key-field">
            <div class="setup-key-heading">
              <span class="setup-label">{{ t('main.setupKeyLabel') }}</span>
            </div>
            <div v-if="setupKeysLoading" class="setup-key-loading" role="status">
              <PixelLoader :size="18" :label="t('main.setupKeyLoading')" />
              <span>{{ t('main.setupKeyLoading') }}</span>
            </div>
            <div v-else-if="setupKeysError" class="notice error">{{ setupKeysError }}<button class="btn-ghost sm" @click="loadSetupKeys(setupTarget)">{{ t('common.retry') }}</button></div>
            <div v-else-if="!setupKeys.length" class="setup-key-empty">
              <KeyRound :size="18" :stroke-width="1.8" aria-hidden="true" />
              <span>{{ t('main.noSetupKeys') }}</span>
            </div>
            <div v-else class="setup-key-list" :data-guide-target="guideOpen && guideAction === 'key'" role="radiogroup" :aria-label="t('main.setupKeyLabel')">
              <button
                v-for="key in setupKeys"
                :key="key.id"
                type="button"
                class="setup-key-option"
                :class="{ selected: selectedSetupKey?.id === key.id, saved: currentSetupKey?.id === key.id }"
                :disabled="settingUp || (!setupClientLoading && !setupAvailable) || !setupKeyCompatible(key, setupTarget)"
                :aria-checked="selectedSetupKey?.id === key.id"
                role="radio"
                @click="selectSetupKey(key)"
              >
                <span class="setup-key-icon" aria-hidden="true">
                  <Check v-if="selectedSetupKey?.id === key.id" :size="15" :stroke-width="2" />
                  <KeyRound v-else :size="15" :stroke-width="1.8" />
                </span>
                <span class="setup-key-meta">
                  <span class="setup-key-name">{{ key.name }}</span>
                  <span v-if="currentSetupKey?.id === key.id" class="current-key-tag">{{ t(setupTarget.configuredKeyId ? 'experience.keys.saved' : 'experience.keys.matched') }}</span>
                  <code class="mono setup-key-mask">{{ key.masked_key }}</code>
                </span>
              </button>
            </div>
          </div>
          <KeyActions v-if="!setupKeysLoading && !settingUp" class="setup-key-actions" :empty="!setupKeysError && !setupKeys.length" @refresh="loadSetupKeys(setupTarget)" />
          <p v-if="settingUp || (selectedSetupKey && setupClientLoading)" class="hint setup-save-status" role="status" aria-live="polite">
            <PixelLoader :size="15" :label="t('main.setupInProgress')" />
            {{ t('main.setupInProgress') }}
          </p>
          <p v-else class="hint">{{ t('experience.keys.autoSave') }}</p>
          <footer class="modal-foot">
            <button class="btn-ghost sm" :disabled="settingUp" @click="closeSetup">{{ t('main.cancel') }}</button>
            <button v-if="setupError && selectedSetupKey" class="btn-primary sm setup-retry" :disabled="setupBusy || setupKeysLoading || !setupAvailable" @click="runSetup">{{ t('common.retry') }}</button>
          </footer>
        </template>
      </div>
    </div>

    <div v-if="connectionTarget" class="modal-mask" @click.self="!connectionBusy && (connectionTarget = null)">
      <div class="modal" role="dialog" aria-modal="true" :aria-label="t('experience.connection.title')">
        <header class="modal-head"><h3>{{ clientName(connectionTarget) }}</h3><button class="modal-x" :disabled="connectionBusy" @click="connectionTarget = null">{{ t('common.close') }}</button></header>
        <ConnectionCheck :key="connectionTarget.id" :client-id="connectionTarget.id" @busy="connectionBusy = $event" />
      </div>
    </div>

  </div>
</template>

<style scoped>
.modal.setup-modal { width: min(520px, 100%); max-height: calc(100dvh - 48px); overflow-y: auto; }
.setup-modal .setup-connection { padding: 16px; border-top: 0; }
.setup-modal .modal-foot { flex-wrap: wrap; }
.setup-save-status { display: flex; align-items: center; gap: 8px; }
.setup-current-key { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding: 12px; margin-bottom: 16px; border-radius: var(--radius-control); background: var(--accent-softer); }
.setup-current-key .setup-label, .setup-current-key small { flex-basis: 100%; }
.setup-current-key strong, .setup-current-key code { overflow-wrap: anywhere; }
.setup-current-key small { color: var(--text-secondary); line-height: 1.5; }
.current-key-tag { align-self: flex-start; max-width: 100%; overflow-wrap: anywhere; padding: 2px 6px; border-radius: 4px; color: var(--success); background: var(--success-soft); font-size: 11px; }
@media (min-width: 960px) {
  .modal-mask.guide-active { padding-right: 364px; }
}
@media (max-width: 959px) {
  .modal-mask.guide-active { align-items: flex-start; padding-bottom: calc(var(--guide-height) + 40px); }
  .guide-active .modal.setup-modal { max-height: calc(100dvh - var(--guide-height) - 72px); }
}
.main-view {
  padding: 24px;
  height: 100%;
  overflow-y: auto;
}

.page-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 20px;
  padding: 20px 22px;
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  background:
    radial-gradient(360px 160px at 10% 0%, var(--accent-soft), transparent 68%),
    linear-gradient(135deg, var(--surface), var(--surface-soft));
  box-shadow: var(--shadow-card);
}

.page-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-left: auto;
  flex-shrink: 0;
}

.guide-button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
}

.page-title {
  margin: 0;
  font-size: 22px;
  font-family: var(--font-display);
  font-weight: 500;
  letter-spacing: 0;
}

.page-sub {
  margin: 5px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.refresh-button {
  width: 32px;
  height: 32px;
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 999px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: background 140ms ease, border-color 140ms ease, color 140ms ease;
}

.refresh-button:hover {
  background: var(--surface-soft);
  border-color: var(--border);
  color: var(--text-primary);
}

.refresh-button:active {
  transform: translateY(0.5px);
}

.refresh-button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.refresh-button :deep(.pixel-loader),
.grid-loading :deep(.pixel-loader) {
  display: block;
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

.grid-loading {
  line-height: 1;
}

.client-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr));
  grid-auto-rows: 1fr;
  gap: 14px;
}

.client-card {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 13px;
  height: 100%;
  padding: 17px;
  background: color-mix(in srgb, var(--surface-raised) 94%, transparent);
  border: 1px solid color-mix(in srgb, var(--border) 86%, transparent);
  border-radius: var(--radius-card);
  box-shadow: var(--shadow-card);
  transition: border-color 150ms ease, box-shadow 150ms ease, transform 150ms ease;
}

.client-card:hover {
  border-color: color-mix(in srgb, var(--accent) 22%, var(--border));
  box-shadow: var(--shadow-card-hover);
  transform: translateY(-1px);
}

.client-card.is-conflict {
  border-color: var(--danger-border);
  background: linear-gradient(180deg, var(--danger-soft), var(--surface) 42%);
}

.client-card.is-uninstalled {
  opacity: 0.9;
}

.client-card.is-coming-soon {
  opacity: 0.72;
}

.card-top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 11px;
}

.client-logo {
  width: 40px;
  height: 40px;
  flex-shrink: 0;
  display: grid;
  place-items: center;
  border: 1px solid var(--border);
  border-radius: var(--radius-icon);
  background: var(--surface-soft);
  color: var(--text-secondary);
  box-shadow: inset 0 1px 0 var(--edge-highlight);
}

.client-logo-image {
  display: block;
}

.client-id {
  flex: 1 1 120px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.client-name {
  font-size: 14px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.client-id-sub {
  font-size: 11px;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.client-summary {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--text-secondary);
  overflow-wrap: anywhere;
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

.badge.warn {
  background: var(--warning-soft);
  color: var(--warning);
  border-color: var(--warning-border);
}

.badge.muted {
  background: var(--surface-soft);
  color: var(--text-secondary);
  border-color: var(--border);
}

.card-desc {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12.5px;
  color: var(--text-secondary);
  line-height: 1.5;
  min-height: 38px;
  padding: 10px 11px;
  border-radius: var(--radius-control);
  background: var(--surface-soft);
}

.card-desc strong {
  color: var(--warning);
  font-size: 12.5px;
}

.desc-sub {
  font-size: 11px;
  color: var(--text-secondary);
  word-break: break-all;
}

.card-actions {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: auto;
}

.action-main,
.action-tools {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.action-main .installed-state {
  margin-right: auto;
}

.action-tools {
  justify-content: flex-end;
  min-height: 37px;
  padding-top: 7px;
  border-top: 1px solid color-mix(in srgb, var(--border) 72%, transparent);
}

.card-action-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  min-height: 30px;
  max-width: 100%;
  white-space: normal;
  overflow-wrap: anywhere;
}

.action-maintenance {
  display: flex;
  justify-content: flex-end;
  min-width: 0;
  min-height: 30px;
}

.card-action-btn svg {
  flex-shrink: 0;
}

.installed-state {
  min-height: 30px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--success);
  font-size: 12px;
  font-weight: 650;
}

.btn-danger-soft {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--danger-border);
  border-radius: var(--radius-control);
  background: var(--danger-soft);
  color: var(--danger);
  font: inherit;
  font-weight: 600;
  cursor: pointer;
}

.btn-danger-soft.sm {
  min-height: 30px;
  padding: 0 11px;
  font-size: 12px;
}

.btn-danger-soft:hover:not(:disabled) {
  border-color: var(--danger);
}

.btn-danger-soft:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.open-client-button {
  border-color: var(--border-strong);
  background: color-mix(in srgb, var(--surface) 78%, transparent);
}

.open-client-button:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--accent) 42%, var(--border-strong));
}

.coming-soon-note {
  min-height: 30px;
  display: inline-flex;
  align-items: center;
  color: var(--text-secondary);
  font-size: 12px;
}

.install-log {
  margin-top: 16px;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 9px 12px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--surface-raised);
  font-size: 12.5px;
  color: var(--text-secondary);
  box-shadow: var(--shadow-card);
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
  width: min(450px, 100%);
  max-height: calc(100dvh - 48px);
  overflow-y: auto;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  box-shadow: var(--shadow-modal);
  padding: 20px;
}

.install-modal {
  width: min(560px, 100%);
}

.plan-details {
  margin: 14px 0 0;
}

.plan-details > div {
  display: grid;
  grid-template-columns: 112px minmax(0, 1fr);
  gap: 14px;
  padding: 8px 0;
  border-bottom: 1px solid var(--border);
}

.plan-details dt,
.plan-details dd {
  margin: 0;
  font-size: 12px;
  line-height: 1.45;
}

.plan-details dt {
  color: var(--text-secondary);
}

.plan-details dd {
  color: var(--text);
  min-width: 0;
}

.path-value {
  word-break: break-all;
}

.plan-steps {
  margin: 14px 0 0;
  padding-left: 22px;
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.7;
}

.install-progress {
  margin-top: 14px;
  display: flex;
  align-items: center;
  gap: 8px;
  background: var(--surface-soft);
  border: 1px solid var(--border);
  color: var(--text-secondary);
}

.preserve-notice {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 12px;
  padding: 10px 11px;
  border: 1px solid var(--success-border);
  border-radius: var(--radius-control);
  background: var(--success-soft);
  color: var(--success);
  font-size: 12.5px;
  line-height: 1.5;
}

.preserve-notice svg {
  flex-shrink: 0;
  margin-top: 1px;
}

.preserve-paths {
  display: flex;
  flex-direction: column;
  gap: 5px;
  margin-top: 10px;
  color: var(--text-secondary);
  font-size: 11.5px;
}

.preserve-paths code {
  padding: 7px 9px;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  background: var(--surface-soft);
  color: var(--text-secondary);
  word-break: break-all;
}

.modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 14px;
}

.modal-head h3 {
  margin: 0;
  font-size: 16px;
  font-family: var(--font-display);
  font-weight: 500;
}

.modal-x {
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
  justify-content: flex-end;
  gap: 8px;
  margin-top: 18px;
}

.hint {
  margin: 0;
  padding: 12px;
  border-radius: var(--radius-control);
  background: var(--surface-soft);
  font-size: 13px;
  color: var(--text-secondary);
  line-height: 1.55;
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

.setup-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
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

.setup-key-field {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 12px;
}

.setup-key-heading {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
}

.setup-key-loading,
.setup-key-empty {
  min-height: 66px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 12px;
  border: 1px dashed var(--border-strong);
  border-radius: var(--radius-control);
  background: var(--surface-soft);
  color: var(--text-secondary);
  font-size: 12.5px;
}

.setup-key-list {
  max-height: 220px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  overflow-y: auto;
  padding: 6px;
  border-radius: var(--radius-control);
}

.setup-key-actions {
  margin: 16px 0;
}

.setup-key-option {
  flex-shrink: 0;
  width: 100%;
  min-height: 56px;
  display: grid;
  grid-template-columns: 28px minmax(0, 1fr) auto;
  align-items: center;
  gap: 9px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-control);
  background: var(--button-secondary-bg);
  color: var(--button-secondary-text);
  text-align: left;
  cursor: pointer;
  box-shadow: none;
}

.setup-key-option:hover:not(:disabled) {
  border-color: var(--button-secondary-border-hover);
  background: var(--button-secondary-bg-hover);
}

.setup-key-option.selected {
  border-color: color-mix(in srgb, var(--accent) 55%, var(--border-strong));
  background: var(--accent-softer);
}

.setup-key-option:disabled {
  opacity: 0.48;
  cursor: not-allowed;
}

.setup-key-icon {
  width: 28px;
  height: 28px;
  display: grid;
  place-items: center;
  border-radius: var(--radius-control);
  background: var(--surface-soft);
  color: var(--accent);
}

.setup-key-meta {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.setup-key-name,
.setup-key-mask {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.setup-key-name {
  font-size: 12.5px;
  font-weight: 650;
}

.setup-key-mask {
  color: var(--text-secondary);
  font-size: 11px;
}



.notice {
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

</style>
