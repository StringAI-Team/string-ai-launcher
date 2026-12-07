import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"
import { confirmMainSite } from './siteNavigation'
import { i18n } from './i18n'

// Tauri command/event bridge. Secrets remain in the Rust main process.
export interface CommandError {
  code: string
  message: string
}

export interface LauncherBridge {
  ListResources(): Promise<ResourceSummary[]>
  BackupResources(): Promise<string>
  SetResourceEnabled(id: string, enabled: boolean): Promise<ResourceSummary>
  InstallStringMcp(client: string, keyID: number): Promise<ResourceSummary>
  GetSession(): Promise<SessionSummary>
  GetLaunchAtLogin(): Promise<boolean>
  SetLaunchAtLogin(enabled: boolean): Promise<void>
  GetUpdateSettings(): Promise<UpdateSettings>
  SetAutoCheckUpdates(enabled: boolean): Promise<UpdateSettings>
  CheckLauncherUpdate(): Promise<LauncherUpdateInfo | null>
  InstallLauncherUpdate(): Promise<void>
  RestartLauncher(): Promise<void>
  GetSnapshot(): Promise<Snapshot>
  GetProfile(): Promise<Profile>
  GetKeys(): Promise<KeysResult>
  GetConnectionModels(clientID: string): Promise<string[]>
  TestConnection(clientID: string, model: string): Promise<{ model: string; latencyMs: number }>
  SetBaseURL(baseURL: string): Promise<void>
  StartLogin(): Promise<string>
  CancelLogin(): Promise<void>
  Logout(): Promise<void>
  OpenKeyManagementPage(): Promise<void>
  GetClients(): Promise<ClientStatus[]>
  GetClient(clientID: string): Promise<ClientStatus>
  OneClickSetupWithKeyID(clientID: string, keyID: number): Promise<SetupResult>
  CancelClientSetup(clientID: string): Promise<void>
  RestoreClient(clientID: string): Promise<boolean>
  ResolveConfigConflict(clientID: string): Promise<void>
  RefreshClientModels(clientID: string): Promise<string[]>
  RestartClient(clientID: string): Promise<void>
  CloseClient(clientID: string): Promise<void>
  OpenClient(clientID: string): Promise<void>
  OpenClientWebsite(clientID: string): Promise<void>
  OpenClientHelp(clientID: string, topic: 'install' | 'uninstall' | 'configure'): Promise<void>

  PlanToolAction(toolID: string): Promise<ToolActionPlan>
  RunToolAction(planID: string): Promise<void>
  PlanToolUninstall(toolID: string): Promise<ToolActionPlan>
  RunToolUninstall(planID: string): Promise<void>
  CancelToolAction(planID: string): Promise<void>
}

export interface UpdateSettings {
  currentVersion: string
  autoCheck: boolean
}

export interface ResourceSummary {
  id: string
  groupId: string
  client: string
  kind: 'mcp' | 'skills' | 'prompts'
  name: string
  description: string
  category: string
  source: 'local' | 'string'
  path: string
  enabled: boolean
  installed: boolean
  content: string
  version: string
  author: string
  bytes: number
}

export interface LauncherUpdateInfo {
  currentVersion: string
  version: string
  notes: string
  publishedAt: string
  downloadSize?: number
}

export interface LauncherUpdateProgress {
  stage: 'started' | 'downloading' | 'downloaded' | 'ready'
  downloaded: number
  total?: number
}

// ---- DTO mirrors for the Rust command boundary ----

export interface SessionSummary {
  base_url: string
  has_jwt: boolean
  has_refresh_token: boolean
}

export interface UserSummary {
  id: number
  email: string
  username: string
  status: string
  avatar_url?: string
}

export interface RoutingSummary {
  status: string
  error_code?: string
}

export interface KeySummary {
  id: number
  name: string
  purpose: string
  status: string
  masked_key: string
  secret_returned: boolean
  requires_rotation: boolean
  routing: RoutingSummary
}

export interface Me {
  user: UserSummary
  launcher_key?: KeySummary
  routing: RoutingSummary
}

export interface KeySelectSummary {
  id: number
  name: string
  purpose: string
  status: string
  masked_key: string
  is_hidden: boolean
  auto_managed: boolean
}

export interface Profile {
  user: UserSummary
  routing: RoutingSummary
  launcher_key?: KeySelectSummary
}

export interface KeysResult {
  keys: KeySelectSummary[]
}

export interface KeychainStatus {
  has_session_jwt: boolean
  has_launcher_secret: boolean
  launcher_secret_masked: string
}

export interface ToolCatalogTool {
  id: string
  name: string
  status: string
  protocols?: string[]
  description?: string
}

export interface ToolCatalog {
  routing: RoutingSummary
  tools: Record<string, ToolCatalogTool>
  version?: string
}

export interface ConfigTemplates {
  routing: RoutingSummary
  provider: ProviderTemplate
  tools: Record<string, ToolTemplate>
  version?: string
}

export interface ProviderTemplate {
  id: string
  name: string
  public_base_url: string
  api_key_header: string
  api_key_scheme: string
  secret_placeholder: string
  masked_key_placeholder: string
}

export interface ToolTemplate {
  enabled: boolean
  status: string
  base_url?: string
  wire_api?: string
  auth_env?: string
  default_model?: string
  write_targets?: Record<string, unknown>[]
  metadata?: Record<string, string>
}

export interface InstallAction {
  id: string
  kind: string
  label: string
  primary_url?: string
  fallback_url?: string
  manifest_url?: string
  checksums_url?: string
}

export interface ToolActionPlan {
  id: string
  toolId: string
  action: string
  title: string
  version: string
  source: string
  fallbackSource: string
  downloadSize: number
  target: string
  requiresAdmin: boolean
  steps: string[]
  removePaths?: string[]
  preservePaths?: string[]
  expiresAt: string
}

export interface InstallProgress {
  tool_id: string
  kind: string
  message: string
  done: number
  total: number
}

export interface InstallCatalog {
  platform: string
  arch: string
  region: string
  version?: string
  tools: Record<string, { recommended: string; actions: InstallAction[] }>
}

export interface Snapshot {
  session?: SessionSummary
  me?: Me
  tool_catalog?: ToolCatalog
  config_templates?: ConfigTemplates
  install_catalog?: InstallCatalog
  keychain?: KeychainStatus
}

export interface ClientStatus {
  id: string
  name: string
  installed: boolean
  configPath: string
  configured: boolean
  foreignURL: boolean
  keyPreview: string
  configuredKeyId?: number
  website: string
  kind: string
  status: string
  enabled: boolean
  installable: boolean
  availabilityError?: string
  uninstallable: boolean
  uninstallHelp?: boolean
  uninstallHelpKind?: 'system' | 'guide'
  managed: boolean
  conflict: boolean
  running: boolean
  canRestart: boolean
}

export interface SetupResult {
  settingsPath: string
  keyPreview: string
  configuredKeyId?: number
  clientName: string
  warning?: string
  restartRequired: boolean
}

// ---- Bridge access ----

const nativeBridge: LauncherBridge = {
  ListResources: () => invoke<ResourceSummary[]>('list_resources'),
  BackupResources: () => invoke<string>('backup_resources'),
  SetResourceEnabled: (id, enabled) => invoke<ResourceSummary>('set_resource_enabled', { id, enabled }),
  InstallStringMcp: (client, keyID) => invoke<ResourceSummary>('install_string_mcp', { client, keyId: keyID }),
  GetSession: () => invoke<SessionSummary>("get_session"),
  GetLaunchAtLogin: () => invoke<boolean>("get_launch_at_login"),
  SetLaunchAtLogin: (enabled) => invoke<void>("set_launch_at_login", { enabled }),
  GetUpdateSettings: () => invoke<UpdateSettings>("get_update_settings"),
  SetAutoCheckUpdates: (enabled) =>
    invoke<UpdateSettings>("set_auto_check_updates", { enabled }),
  CheckLauncherUpdate: () => invoke<LauncherUpdateInfo | null>("check_launcher_update"),
  InstallLauncherUpdate: () => invoke<void>("install_launcher_update"),
  RestartLauncher: () => invoke<void>("restart_launcher"),
  GetSnapshot: () => invoke<Snapshot>("get_snapshot"),
  GetProfile: () => invoke<Profile>("get_profile"),
  GetKeys: () => invoke<KeysResult>("get_keys"),
  GetConnectionModels: (clientID) => invoke<string[]>('get_connection_models', { clientId: clientID }),
  TestConnection: (clientID, model) => invoke('test_connection', { clientId: clientID, model }),
  SetBaseURL: (baseURL) => invoke<void>("set_base_url", { baseUrl: baseURL }),
  StartLogin: async () => (await confirmMainSite('login')) ? invoke<string>("start_login") : '',
  CancelLogin: () => invoke<void>("cancel_login"),
  Logout: () => invoke<void>("logout"),
  OpenKeyManagementPage: async () => { if (await confirmMainSite('keys')) await invoke<void>('open_key_management_page') },
  GetClients: () => invoke<ClientStatus[]>("get_clients"),
  GetClient: (clientID) => invoke<ClientStatus>("get_client", { clientId: clientID }),
  OneClickSetupWithKeyID: (clientID, keyID) =>
    invoke<SetupResult>("one_click_setup_with_key_id", { clientId: clientID, keyId: keyID }),
  CancelClientSetup: (clientID) => invoke<void>("cancel_client_setup", { clientId: clientID }),
  RestoreClient: (clientID) => invoke<boolean>("restore_client", { clientId: clientID }),
  ResolveConfigConflict: (clientID) =>
    invoke<void>("resolve_config_conflict", { clientId: clientID }),
  RefreshClientModels: (clientID) =>
    invoke<string[]>("refresh_client_models", { clientId: clientID }),
  RestartClient: (clientID) => invoke<void>("restart_client", { clientId: clientID }),
  CloseClient: (clientID) => invoke<void>("close_client", { clientId: clientID }),
  OpenClient: (clientID) => invoke<void>("open_client", { clientId: clientID }),
  OpenClientWebsite: (clientID) => invoke<void>("open_client_website", { clientId: clientID }),
  OpenClientHelp: (clientID, topic) => invoke<void>('open_client_help', { clientId: clientID, topic }),

  PlanToolAction: (toolID) => invoke<ToolActionPlan>("plan_tool_action", { toolId: toolID }),
  RunToolAction: (planID) => invoke<void>("run_tool_action", { planId: planID }),
  PlanToolUninstall: (toolID) => invoke<ToolActionPlan>("plan_tool_uninstall", { toolId: toolID }),
  RunToolUninstall: (planID) => invoke<void>("run_tool_uninstall", { planId: planID }),
  CancelToolAction: (planID) => invoke<void>("cancel_tool_action", { planId: planID })
}

const listeners = new Map<string, Promise<UnlistenFn>[]>()

export function bridge(): LauncherBridge {
  if (!isTauri()) throw new Error("tauri bridge not available")
  return nativeBridge
}

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window
}

export function onEvent(name: string, cb: (data: unknown) => void): () => void {
  const pending = listen<unknown>(name, (event) => cb(event.payload))
  const current = listeners.get(name) ?? []
  current.push(pending)
  listeners.set(name, current)
  return () => {
    const entries = listeners.get(name)
    if (!entries?.includes(pending)) return
    listeners.set(name, entries.filter(entry => entry !== pending))
    void pending.then(unlisten => unlisten())
  }
}

export function offEvents(...names: string[]): void {
  for (const name of names) {
    for (const pending of listeners.get(name) ?? []) pending.then((unlisten) => unlisten())
    listeners.delete(name)
  }
}

export function isCommandError(value: unknown): value is CommandError {
  return Boolean(value && typeof value === "object" && "code" in value && "message" in value)
}

export function errorText(err: unknown): string {
  if (isCommandError(err) && i18n.global.te(`maintenance.errors.${err.code}`)) {
    return i18n.global.t(`maintenance.errors.${err.code}`)
  }
  if (isCommandError(err) && i18n.global.te(`experience.availability.${err.code}`)) {
    return i18n.global.t(`experience.availability.${err.code}`)
  }
  if (isCommandError(err)) return `${err.code}: ${err.message}`
  if (err instanceof Error) return err.message
  return String(err)
}
