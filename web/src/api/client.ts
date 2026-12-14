import type { AlertList } from './generated/AlertList'
import type { BlockingStatus } from './generated/BlockingStatus'
import type { BlockedStats } from './generated/BlockedStats'
import type { BlockList } from './generated/BlockList'
import type { BlockListList } from './generated/BlockListList'
import type { ChangeList } from './generated/ChangeList'
import type { ConnectionList } from './generated/ConnectionList'
import type { ConnectRouterRequest } from './generated/ConnectRouterRequest'
import type { CreateRuleRequest } from './generated/CreateRuleRequest'
import type { Device } from './generated/Device'
import type { DeviceDetail } from './generated/DeviceDetail'
import type { DeviceList } from './generated/DeviceList'
import type { DeviceLookupList } from './generated/DeviceLookupList'
import type { DevicePresenceList } from './generated/DevicePresenceList'
import type { DnsSensorStatus } from './generated/DnsSensorStatus'
import type { FeedList } from './generated/FeedList'
import type { Health } from './generated/Health'
import type { InsightReport } from './generated/InsightReport'
import type { HistoryRange } from './generated/HistoryRange'
import type { HistorySize } from './generated/HistorySize'
import type { LiveSpeed } from './generated/LiveSpeed'
import type { OpenConnectionList } from './generated/OpenConnectionList'
import type { Quality } from './generated/Quality'
import type { QualityHistory } from './generated/QualityHistory'
import type { SpeedTestList } from './generated/SpeedTestList'
import type { MergeDeviceRequest } from './generated/MergeDeviceRequest'
import type { NameCheck } from './generated/NameCheck'
import type { NamedLookupList } from './generated/NamedLookupList'
import type { NamedUsageList } from './generated/NamedUsageList'
import type { NetworkSummary } from './generated/NetworkSummary'
import type { Problem } from './generated/Problem'
import type { Rule } from './generated/Rule'
import type { RuleList } from './generated/RuleList'
import type { RulePreview } from './generated/RulePreview'
import type { RouterStatus } from './generated/RouterStatus'
import type { Settings } from './generated/Settings'
import type { TrafficList } from './generated/TrafficList'
import type { UpdateBlockingRequest } from './generated/UpdateBlockingRequest'
import type { RefreshBlockListsRequest } from './generated/RefreshBlockListsRequest'
import type { UpdateBlockListRequest } from './generated/UpdateBlockListRequest'
import type { UpdateDeviceRequest } from './generated/UpdateDeviceRequest'
import type { UpdateRuleRequest } from './generated/UpdateRuleRequest'
import type { UpdateSettingsRequest } from './generated/UpdateSettingsRequest'
import type { UsageHistory } from './generated/UsageHistory'
import { apiFetch } from './connection'

/** The backend answered with an error, or could not be reached. */
export class ApiError extends Error {
  /** HTTP status, or `0` when the backend could not be reached. */
  readonly status: number
  /** The problem type of the answer, like `urn:spiderred:problem:protected`. */
  readonly type: string

  constructor(status: number, message: string, type = 'about:blank') {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.type = type
  }
}

/** The problem types a screen reacts to (see `ApiError.type`). */
export const PROBLEM = {
  protected: 'urn:spiderred:problem:protected',
  needsAdmin: 'urn:spiderred:problem:needs-admin',
  needsService: 'urn:spiderred:problem:needs-service',
  routerRefused: 'urn:spiderred:problem:router-refused',
  routerUnreachable: 'urn:spiderred:problem:router-unreachable',
  cannotUndo: 'urn:spiderred:problem:cannot-undo',
  tooSoon: 'urn:spiderred:problem:too-soon',
} as const

const UNREACHABLE = "SpiderRed's background service is not answering. Please try again in a moment."
const GENERIC = 'Something went wrong. Please try again.'

/** Sends a request and throws an `ApiError` unless the backend answered with success. */
async function send(path: string, init?: RequestInit): Promise<Response> {
  let response: Response
  try {
    response = await apiFetch(path, init)
  } catch {
    throw new ApiError(0, UNREACHABLE)
  }
  if (!response.ok) {
    const problem = await readProblem(response)
    throw new ApiError(response.status, problem.message, problem.type)
  }
  return response
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await send(path, init)
  // The backend is our own and its types are generated from the Rust definitions.
  return (await response.json()) as T
}

/** Reads the user-facing sentence and the type of a problem+json body. */
async function readProblem(response: Response): Promise<{ message: string; type: string }> {
  try {
    const problem = (await response.json()) as Partial<Problem>
    return {
      message:
        typeof problem.detail === 'string' && problem.detail !== '' ? problem.detail : GENERIC,
      type: typeof problem.type === 'string' ? problem.type : 'about:blank',
    }
  } catch {
    return { message: GENERIC, type: 'about:blank' }
  }
}

/** The newest alerts, such as "a new device joined". Oldest first, only the last few are kept. */
export function getAlerts(): Promise<AlertList> {
  return request('/api/v1/alerts')
}

/** Which backend answers and which version it is. */
export function getHealth(): Promise<Health> {
  return request('/api/v1/health')
}

export function getNetwork(): Promise<NetworkSummary> {
  return request('/api/v1/network')
}

/** How good the way to the router and to the internet was over the last minutes. */
export function getQuality(): Promise<Quality> {
  return request('/api/v1/quality')
}

/** The speed tests that were run, newest first. */
export function getSpeedTests(): Promise<SpeedTestList> {
  return request('/api/v1/speed-tests')
}

/** What happened on the network lately, in plain words. Kept in memory by the backend. */
export function getFeed(): Promise<FeedList> {
  return request('/api/v1/feed')
}

/** The connections that are open now, with when each opened and what it moved (ADR-048). */
export function getOpenConnections(): Promise<OpenConnectionList> {
  return request('/api/v1/feed/open')
}

/** The last ten minutes of how fast this PC and the whole home moved data. */
export function getLiveSpeed(): Promise<LiveSpeed> {
  return request('/api/v1/live')
}

/** Says the network this PC is on is the person's own, so a search may run here. */
export function acceptNetwork(): Promise<NetworkSummary> {
  return request('/api/v1/network/home', { method: 'POST' })
}

export async function getDevices(): Promise<Device[]> {
  return (await request<DeviceList>('/api/v1/devices')).items
}

export function getConnections(): Promise<ConnectionList> {
  return request('/api/v1/connections')
}

export function getInsights(): Promise<InsightReport> {
  return request('/api/v1/insights')
}

export function getTraffic(): Promise<TrafficList> {
  return request('/api/v1/traffic')
}

export function getSettings(): Promise<Settings> {
  return request('/api/v1/settings')
}

/** Saves the settings that are present in `change`. The others stay as they are. */
export function updateSettings(change: UpdateSettingsRequest): Promise<Settings> {
  return request('/api/v1/settings', {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(change),
  })
}

/** Makes `otherId` part of the device `keepId`. Answers with the merged device. */
/** One device, with what each source said about it. */
export function getDevice(id: number): Promise<DeviceDetail> {
  return request(`/api/v1/devices/${id}`)
}

/** Starts a network search now. Answers before it has started, with the network as it was. */
export function searchNow(): Promise<NetworkSummary> {
  return request('/api/v1/discovery/scan', { method: 'POST' })
}

export function mergeDevice(keepId: number, otherId: number): Promise<Device> {
  const body: MergeDeviceRequest = { otherId }
  return request(`/api/v1/devices/${keepId}/merge`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  })
}

/** How much data this PC and the whole home used, one entry per stretch of time. */
export function getUsageHistory(range: HistoryRange): Promise<UsageHistory> {
  return request(`/api/v1/history/usage?range=${range}`)
}

/** How good the connection was per stretch of time. */
export function getQualityHistory(range: HistoryRange): Promise<QualityHistory> {
  return request(`/api/v1/history/quality?range=${range}`)
}

/** The programs that used the most data. */
export function getProgramHistory(range: HistoryRange): Promise<NamedUsageList> {
  return request(`/api/v1/history/programs?range=${range}`)
}

/** The websites that used the most data. */
export function getWebsiteHistory(range: HistoryRange): Promise<NamedUsageList> {
  return request(`/api/v1/history/websites?range=${range}`)
}

/** How long each device was online. */
export function getDeviceHistory(range: HistoryRange): Promise<DevicePresenceList> {
  return request(`/api/v1/history/devices?range=${range}`)
}

/** How the home name server is doing, and which devices ask it (ADR-027). */
export function getLookupSensor(): Promise<DnsSensorStatus> {
  return request('/api/v1/lookups')
}

/** How often each device asked for names. The range must not be `hour`. */
export function getLookupDevices(range: HistoryRange): Promise<DeviceLookupList> {
  return request(`/api/v1/history/lookup-devices?range=${range}`)
}

/** The names one device asked for most often. The range must not be `hour`. */
export function getDeviceLookups(deviceId: number, range: HistoryRange): Promise<NamedLookupList> {
  return request(`/api/v1/history/lookups?range=${range}&device=${deviceId}`)
}

/** How many lookups were blocked, and which names were blocked most (ADR-045). Not for `hour`. */
export function getBlockedStats(range: HistoryRange): Promise<BlockedStats> {
  return request(`/api/v1/history/blocked?range=${range}`)
}

/**
 * What the rules and block lists do with a website name right now, and which one decides
 * (ADR-045). The name may be a pasted address.
 */
export function checkName(name: string): Promise<NameCheck> {
  return request(`/api/v1/rules/check?name=${encodeURIComponent(name)}`)
}

/** How many bytes the saved data takes on this PC, about. */
export function getHistorySize(): Promise<HistorySize> {
  return request('/api/v1/history/size')
}

/** Deletes all history. Devices and settings stay. */
export async function deleteHistory(): Promise<void> {
  await send('/api/v1/history', { method: 'DELETE' })
}

/** Sets a device's name, or removes it when `name` is `null`. */
export function renameDevice(id: number, name: string | null): Promise<Device> {
  const body: UpdateDeviceRequest = { name }
  return request(`/api/v1/devices/${id}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  })
}

/** How blocking is doing, and whether this program may change it (ADR-030). */
export function getBlocking(): Promise<BlockingStatus> {
  return request('/api/v1/blocking')
}

/** Pauses blocking, or ends the pause. Needs a Windows administrator. */
export function updateBlocking(change: UpdateBlockingRequest): Promise<BlockingStatus> {
  return request('/api/v1/blocking', {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(change),
  })
}

/** How the router connector is doing. Never holds the password (ADR-035). */
export function getRouter(): Promise<RouterStatus> {
  return request('/api/v1/router')
}

/** Tries a user name and password once and keeps them only if the router accepts them. */
export function connectRouter(connection: ConnectRouterRequest): Promise<RouterStatus> {
  return request('/api/v1/router/connect', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(connection),
  })
}

/** Forgets the router: its password and the names it gave. */
export async function forgetRouter(): Promise<void> {
  await send('/api/v1/router', { method: 'DELETE' })
}

/** Every rule, newest first. */
export async function getRules(): Promise<Rule[]> {
  return (await request<RuleList>('/api/v1/rules')).items
}

/** Makes a rule. */
export function createRule(rule: CreateRuleRequest): Promise<Rule> {
  return request('/api/v1/rules', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(rule),
  })
}

/** Changes the parts of a rule that are present in `change`. */
export function updateRule(id: number, change: Partial<UpdateRuleRequest>): Promise<Rule> {
  return request(`/api/v1/rules/${id}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(change),
  })
}

/** Removes a rule. */
export async function deleteRule(id: number): Promise<void> {
  await send(`/api/v1/rules/${id}`, { method: 'DELETE' })
}

/**
 * The block lists of the catalog and what was chosen for each, and how the download of their
 * copies is going (ADR-033).
 */
export function getBlockLists(): Promise<BlockListList> {
  return request('/api/v1/block-lists')
}

/**
 * Downloads the lists that are switched on now. With `force` every one of them again, otherwise
 * only the ones that have no copy or whose copy is a week old. Needs a Windows administrator.
 * The service answers at once and downloads in the background.
 */
export function refreshBlockLists(force: boolean): Promise<BlockListList> {
  return request('/api/v1/block-lists/refresh', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ force } satisfies RefreshBlockListsRequest),
  })
}

/** Switches a list on or off, or makes it only watch. Needs a Windows administrator. */
export function updateBlockList(
  id: string,
  change: Partial<UpdateBlockListRequest>,
): Promise<BlockList> {
  return request(`/api/v1/block-lists/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(change),
  })
}

/** What a program would have touched in the last week, if it were blocked. */
export function getProgramPreview(program: string): Promise<RulePreview> {
  return request(`/api/v1/rules/preview?program=${encodeURIComponent(program)}`)
}

/**
 * What website names would have touched in the last week, if they were blocked. With `deviceId`
 * only that device counts.
 */
export function getWebsitesPreview(names: string[], deviceId: number | null): Promise<RulePreview> {
  const device = deviceId === null ? '' : `&deviceId=${deviceId}`
  return request(`/api/v1/rules/preview?names=${encodeURIComponent(names.join(','))}${device}`)
}

/** What blocking all of a device's internet would have touched in the last week. */
export function getDevicePreview(deviceId: number): Promise<RulePreview> {
  return request(`/api/v1/rules/preview?deviceId=${deviceId}`)
}

/** The last changes to rules and to the pause, newest first. */
export async function getChanges(): Promise<ChangeList['items']> {
  return (await request<ChangeList>('/api/v1/changes')).items
}

/** Takes back the newest change that can be undone. Answers with how blocking is doing. */
export function undoChange(id: number): Promise<BlockingStatus> {
  return request(`/api/v1/changes/${id}/undo`, { method: 'POST' })
}
