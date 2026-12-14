import { http, HttpResponse } from 'msw'

import type { Alert } from '@/api/generated/Alert'
import type { BackendMode } from '@/api/generated/BackendMode'
import type { BlockedStats } from '@/api/generated/BlockedStats'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { BlockList } from '@/api/generated/BlockList'
import type { BlockListRefresh } from '@/api/generated/BlockListRefresh'
import type { Change } from '@/api/generated/Change'
import type { Connection } from '@/api/generated/Connection'
import type { ConnectionAbout } from '@/api/generated/ConnectionAbout'
import type { ConnectRouterRequest } from '@/api/generated/ConnectRouterRequest'
import type { CreateRuleRequest } from '@/api/generated/CreateRuleRequest'
import type { Device } from '@/api/generated/Device'
import type { DeviceLookupList } from '@/api/generated/DeviceLookupList'
import type { DeviceSource } from '@/api/generated/DeviceSource'
import type { DevicePresenceList } from '@/api/generated/DevicePresenceList'
import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import type { FeedList } from '@/api/generated/FeedList'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import type { HistorySize } from '@/api/generated/HistorySize'
import type { HistoryResolution } from '@/api/generated/HistoryResolution'
import type { InsightReport } from '@/api/generated/InsightReport'
import type { LiveSpeed } from '@/api/generated/LiveSpeed'
import type { OpenConnectionList } from '@/api/generated/OpenConnectionList'
import type { Quality } from '@/api/generated/Quality'
import type { QualityHistory } from '@/api/generated/QualityHistory'
import type { SpeedTestList } from '@/api/generated/SpeedTestList'
import type { MergeDeviceRequest } from '@/api/generated/MergeDeviceRequest'
import type { NameCheck } from '@/api/generated/NameCheck'
import type { NamedLookupList } from '@/api/generated/NamedLookupList'
import type { NamedUsageList } from '@/api/generated/NamedUsageList'
import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import type { Problem } from '@/api/generated/Problem'
import type { Rule } from '@/api/generated/Rule'
import type { RefreshBlockListsRequest } from '@/api/generated/RefreshBlockListsRequest'
import type { RulePreview } from '@/api/generated/RulePreview'
import type { RouterStatus } from '@/api/generated/RouterStatus'
import type { Settings } from '@/api/generated/Settings'
import type { TrafficList } from '@/api/generated/TrafficList'
import type { UpdateBlockingRequest } from '@/api/generated/UpdateBlockingRequest'
import type { UpdateBlockListRequest } from '@/api/generated/UpdateBlockListRequest'
import type { UpdateRuleRequest } from '@/api/generated/UpdateRuleRequest'
import type { UpdateSettingsRequest } from '@/api/generated/UpdateSettingsRequest'
import type { UsageBucket } from '@/api/generated/UsageBucket'
import type { UsageHistory } from '@/api/generated/UsageHistory'

/** Full URL of an API path as seen by the tests (see `VITE_API_BASE_URL` in vite.config.ts). */
export function api(path: string): string {
  return `http://api.test${path}`
}

export const connectedNetwork: NetworkSummary = {
  connected: true,
  adapterKind: 'ethernet',
  adapterName: 'Ethernet',
  adapterDescription: 'Realtek Gaming 2.5GbE Family Controller',
  localIp: '192.168.18.110',
  subnet: '192.168.18.0/24',
  gatewayIp: '192.168.18.1',
  dnsServers: ['192.168.18.1', '1.1.1.1'],
  deviceCount: 3,
  onlineDeviceCount: 2,
  searching: false,
  searchLimited: false,
  otherNetwork: false,
  lastSearchAt: null,
  homeTraffic: null,
  routerSharesTraffic: null,
}

export const disconnectedNetwork: NetworkSummary = {
  connected: false,
  adapterKind: null,
  adapterName: null,
  adapterDescription: null,
  localIp: null,
  subnet: null,
  gatewayIp: null,
  dnsServers: [],
  deviceCount: 0,
  onlineDeviceCount: 0,
  searching: false,
  searchLimited: false,
  otherNetwork: false,
  lastSearchAt: null,
  homeTraffic: null,
  routerSharesTraffic: null,
}

function device(overrides: Partial<Device> & Pick<Device, 'id' | 'mac' | 'name'>): Device {
  return {
    otherMacs: [],
    userName: null,
    discoveredName: null,
    model: null,
    vendor: null,
    kind: 'unknown',
    isRouter: false,
    isThisPc: false,
    usesPrivateAddress: false,
    online: true,
    ips: [],
    firstSeen: '2026-12-01T10:00:00Z',
    lastSeen: '2026-12-01T10:00:00Z',
    link: null,
    ...overrides,
  }
}

export function initialDevices(): Device[] {
  return [
    device({
      id: 1,
      mac: '54:db:a2:92:15:a0',
      name: 'Your router',
      isRouter: true,
      ips: ['192.168.18.1'],
    }),
    device({
      id: 2,
      mac: '74:56:3c:e5:cb:be',
      name: 'This PC',
      isThisPc: true,
      ips: ['192.168.18.110'],
    }),
    device({
      id: 3,
      mac: 'da:a1:19:00:00:01',
      name: 'Unnamed device',
      usesPrivateAddress: true,
      online: false,
      ips: ['192.168.18.105'],
    }),
  ]
}

export const sampleConnections: Connection[] = [
  {
    program: 'vivaldi',
    processId: 8572,
    localAddress: '192.168.18.110',
    localPort: 1183,
    remoteAddress: '44.255.220.134',
    remotePort: 443,
    remoteKind: 'internet',
    remoteName: 'Internet',
    service: 'secure web pages',
  },
  {
    program: 'vivaldi',
    processId: 8572,
    localAddress: '192.168.18.110',
    localPort: 1431,
    remoteAddress: '146.75.122.214',
    remotePort: 443,
    remoteKind: 'internet',
    remoteName: 'Internet',
    service: 'secure web pages',
  },
  {
    program: 'vivaldi',
    processId: 8572,
    localAddress: '192.168.18.110',
    localPort: 1500,
    remoteAddress: '192.168.18.1',
    remotePort: 80,
    remoteKind: 'device',
    remoteName: 'Your router',
    service: 'web pages',
  },
]

export function initialTraffic(): TrafficList {
  return { available: false, items: [] }
}

export function initialSettings(): Settings {
  return {
    discoveryEnabled: true,
    notifyNewDevices: true,
    historyDays: 30,
    weeklyDigest: false,
    dnsSensor: false,
    checkUpdates: true,
    qualityCheck: true,
    liveIntervalSecs: 2,
  }
}

/** A week in which SpiderRed has not watched yet, with nothing to say. */
export function initialInsights(): InsightReport {
  const nothing = { receivedBytes: 0, sentBytes: 0, measuredSeconds: 0 }
  return {
    week: {
      // Midnight on this PC, as the server sends it, whatever the time zone of the test run.
      from: new Date(2026, 10, 25).toISOString(),
      to: new Date(2026, 11, 2).toISOString(),
      thisWeek: { watchedSeconds: 0, thisPc: nothing, home: nothing },
      weekBefore: null,
      comparison: { kind: 'tooLittleMeasured' },
      topPrograms: [],
      topWebsites: [],
      newDevices: [],
      newDeviceCount: 0,
    },
    items: [],
  }
}

/** What the fake history endpoints answer, without the range, which comes from the request. */
export interface FakeHistory {
  usage: UsageBucket[]
  programs: Omit<NamedUsageList, 'range'>
  websites: Omit<NamedUsageList, 'range'>
  devices: Omit<DevicePresenceList, 'range' | 'resolution'>
  /** The `range` of every history request, oldest first. */
  requestedRanges: string[]
  /** How many times "Delete history" was asked for. */
  deletions: number
  /** What `GET /api/v1/history/size` answers. */
  usedBytes: number
}

export function initialHistory(): FakeHistory {
  return {
    usage: [],
    programs: { items: [], otherReceivedBytes: 0, otherSentBytes: 0, kinds: [] },
    websites: { items: [], otherReceivedBytes: 0, otherSentBytes: 0, kinds: [] },
    devices: { starts: [], watchedSeconds: [], items: [] },
    requestedRanges: [],
    deletions: 0,
    usedBytes: 4_300_000,
  }
}

/** The home name server as it is when nobody has set it up. */
export function initialLookupSensor(): DnsSensorStatus {
  return {
    state: 'off',
    problem: null,
    address: null,
    backup: null,
    upstreams: [],
    answering: null,
    checkedAt: null,
    lookupsLastHour: 0,
    lastLookupAt: null,
    checks: {
      pcUsesItself: null,
      backupNameServer: null,
      addressFromRouter: null,
      networkIsPublic: null,
      hasBattery: null,
      sleepsAfterMinutes: null,
      ipv6NameServer: null,
    },
    coverage: {
      devicesOnline: 0,
      using: [],
      notUsing: [],
      encryptedDns: [],
      measuredSeconds: 0,
    },
  }
}

/** What the fake name-lookup endpoints answer. */
export interface FakeLookups {
  status: DnsSensorStatus
  devices: Omit<DeviceLookupList, 'range'>
  /** The names each device asked for, by device id. */
  names: Record<number, Omit<NamedLookupList, 'range' | 'deviceId'>>
  /** What turning the sensor on does: it starts, or the server says the helper is missing. */
  turnOn: 'starts' | 'needsHelper'
  /** The `range` of every request for lookups, oldest first. */
  requestedRanges: string[]
}

export function initialLookups(): FakeLookups {
  return {
    status: initialLookupSensor(),
    devices: { items: [], totalLookups: 0, measuredSeconds: 0 },
    names: {},
    turnOn: 'starts',
    requestedRanges: [],
  }
}

/** A sensor that works: this PC answers on its address and the router is the backup. */
export function runningLookupSensor(): DnsSensorStatus {
  return {
    ...initialLookupSensor(),
    state: 'running',
    address: '192.168.18.110',
    backup: '192.168.18.1',
    upstreams: ['192.168.18.1'],
    answering: true,
    checkedAt: '2026-12-02T10:00:00Z',
  }
}

/** How long one bucket is for a range, as the server decides it. */
function resolutionOf(range: HistoryRange): HistoryResolution {
  if (range === 'hour') return 'minute'
  return range === 'day' || range === 'week' ? 'hour' : 'day'
}

/** Reads the `range` of a history request. The page always sends one. */
function rangeOf(request: Request): HistoryRange {
  const range = new URL(request.url).searchParams.get('range')
  fake.history.requestedRanges.push(range ?? '')
  // The tests only ask for the five names the server knows.
  return (range ?? 'day') as HistoryRange
}

/** No plain words for any program or website. */
function noWords(): ConnectionAbout {
  return { programs: {}, websites: {} }
}

/** Blocking as the service reports it to an administrator: on, nothing paused. */
export function initialBlocking(): BlockingStatus {
  return {
    state: 'on',
    canChange: true,
    pausedUntil: null,
    pauseReason: null,
    blockedPrograms: 0,
    blockedDevices: 0,
    nameRulesWaiting: false,
    lastChangeId: null,
  }
}

/** The router connector as the service reports it to an administrator before anything is connected. */
export function initialRouter(): RouterStatus {
  return {
    maker: 'Fibrain',
    suggested: 'halny',
    connector: null,
    state: 'notConnected',
    lastReadAt: null,
    deviceCount: 0,
    userHint: 'apiuser',
    passwordHint: '15A0APIpass',
    canChange: true,
  }
}

/** What the fake service keeps about rules: the rules, the changes, and the next ids. */
export interface FakeRules {
  rules: Rule[]
  /** Newest first, like the service lists them. */
  changes: Change[]
  /** The rule a change made, so an undo can take it back. */
  undo: Record<number, { kind: 'remove' | 'restore'; rule: Rule }>
  nextRuleId: number
  nextChangeId: number
  /** What a preview says for everything. */
  preview: RulePreview
}

export function initialRules(): FakeRules {
  return {
    rules: [],
    changes: [],
    undo: {},
    nextRuleId: 1,
    nextChangeId: 1,
    preview: { bytesLastWeek: 1_500_000, lookupsLastWeek: null, daysSeen: 3 },
  }
}

/** The block lists as the service reports them before anything was chosen: all off, no copy yet. */
export function idleListRefresh(): BlockListRefresh {
  return { working: false, lastLookedAt: null, problems: [] }
}

export function initialBlockLists(): BlockList[] {
  const list = (id: string, title: string, license: string, licenseNote = ''): BlockList => ({
    id,
    title,
    description: `${title} blocks websites that show ads or follow people around.`,
    homepage: `https://example.com/${id}`,
    license,
    licenseNote,
    enabled: false,
    watchOnly: false,
    state: 'waitingForDownload',
    updatedAt: null,
    nameCount: 0,
    exceptionCount: 0,
    blockedLookups: 0,
    wouldBlockLookups: 0,
  })
  return [
    list(
      'stevenblack',
      'Ads and trackers (StevenBlack)',
      'MIT',
      'The list joins lists of other people, and each of those has its own license.',
    ),
    list('hagezi-light', 'Ads and trackers, light (HaGeZi)', 'GPL-3.0'),
    list('adguard-dns', 'AdGuard DNS filter', 'GPL-3.0'),
  ]
}

function noQuality(): Quality {
  return {
    enabled: true,
    home: null,
    internet: null,
    summary: 'Checking your connection…',
    everySeconds: 5,
  }
}

function noQualityHistory(): QualityHistory {
  return { range: 'day', resolution: 'hour', items: [] }
}

function noBlockedStats(): Omit<BlockedStats, 'range'> {
  return { blockedLookups: 0, totalLookups: 0, measuredSeconds: 0, items: [], buckets: [] }
}

function noSpeedTests(): SpeedTestList {
  return { items: [] }
}

/** Nothing happened yet. */
function noFeed(): FeedList {
  return { items: [], latestId: 0, about: noWords() }
}

function noOpenConnections(): OpenConnectionList {
  return { items: [], usageMeasured: true, about: noWords() }
}

function noLiveSpeed(): LiveSpeed {
  return { intervalMs: 2000, points: [] }
}

/** Mutable state behind the fake API, so a rename shows up in the next list request. */
export const fake = {
  /** The alerts the backend kept, oldest first. */
  alerts: [] as Alert[],
  /** Where the fake backend says it runs. */
  mode: 'inProcess' as BackendMode,
  network: connectedNetwork,
  devices: initialDevices(),
  connections: sampleConnections,
  /** Plain words for the programs and websites of `connections`. Empty: nothing is known. */
  connectionAbout: noWords(),
  settings: initialSettings(),
  traffic: initialTraffic(),
  history: initialHistory(),
  insights: initialInsights(),
  lookups: initialLookups(),
  blocking: initialBlocking(),
  rules: initialRules(),
  lists: initialBlockLists(),
  /** What the service says about downloading the copies of the lists. */
  listRefresh: idleListRefresh(),
  /** Every body sent to `POST /api/v1/block-lists/refresh`, oldest first. */
  listRefreshRequests: [] as RefreshBlockListsRequest[],
  router: initialRouter(),
  /** Every body sent to `POST /api/v1/router/connect`, oldest first. */
  routerRequests: [] as ConnectRouterRequest[],
  /** The points of the live speed chart. Empty: nothing was measured yet. */
  live: noLiveSpeed(),
  /** What each device said about itself, by device id. A device that is not here said nothing. */
  deviceSaid: {} as Record<number, { sources: DeviceSource[]; services: string[] }>,
  /** How many times "Search now" was pressed. */
  searchesStarted: 0,
  /** The lines of the live feed. Empty: nothing happened yet. */
  feed: noFeed(),
  /** The connections that are open now. Empty: nothing is connected. */
  openConnections: noOpenConnections(),
  /** What the echo requests to the router and the name server showed. */
  quality: noQuality(),
  /** The connection quality history. Empty items: nothing was measured. */
  qualityHistory: noQualityHistory(),
  /** The speed tests that were run. Empty: none yet. */
  speedTests: noSpeedTests(),
  /** What the ad blocker blocked. Nothing: no lookups were counted. */
  blocked: noBlockedStats(),
  /** What `GET /api/v1/rules/check` says, by name. A name that is not here is open. */
  nameChecks: {} as Record<string, Omit<NameCheck, 'name'>>,
  /** Every name that was checked, oldest first. */
  checkedNames: [] as string[],
}

/** The fake server-sent event stream: lets a test push events and see what the app sent. */
export const eventStream = {
  controllers: [] as ReadableStreamDefaultController<Uint8Array>[],
  /** The `Authorization` header of every request for the stream, oldest first. */
  authorizations: [] as (string | null)[],
}

/** Sends an event to every open stream, as the server would. `data` is for `live.changed`. */
export function emitEvent(name: string, data = '{}'): void {
  const bytes = new TextEncoder().encode(`event: ${name}\ndata: ${data}\n\n`)
  for (const controller of eventStream.controllers) controller.enqueue(bytes)
}

/** Ends every open stream, as a stopped or restarted server would. */
export function endEventStreams(): void {
  for (const controller of eventStream.controllers.splice(0)) {
    try {
      controller.close()
    } catch {
      // The app already closed it.
    }
  }
}

export function resetFake(): void {
  fake.alerts = []
  fake.mode = 'inProcess'
  fake.network = connectedNetwork
  fake.devices = initialDevices()
  fake.connections = sampleConnections
  fake.connectionAbout = noWords()
  fake.settings = initialSettings()
  fake.traffic = initialTraffic()
  fake.history = initialHistory()
  fake.insights = initialInsights()
  fake.lookups = initialLookups()
  fake.blocking = initialBlocking()
  fake.rules = initialRules()
  fake.lists = initialBlockLists()
  fake.listRefresh = idleListRefresh()
  fake.listRefreshRequests = []
  fake.router = initialRouter()
  fake.routerRequests = []
  fake.live = noLiveSpeed()
  fake.feed = noFeed()
  fake.openConnections = noOpenConnections()
  fake.deviceSaid = {}
  fake.searchesStarted = 0
  fake.quality = noQuality()
  fake.qualityHistory = noQualityHistory()
  fake.speedTests = noSpeedTests()
  fake.blocked = noBlockedStats()
  fake.nameChecks = {}
  fake.checkedNames = []
  endEventStreams()
  eventStream.authorizations = []
}

export function problem(status: number, detail: string, type = 'about:blank'): Response {
  const body: Problem = { type, title: 'Problem', status, detail }
  return HttpResponse.json(body, {
    status,
    headers: { 'Content-Type': 'application/problem+json' },
  })
}

/** Programs the fake service refuses to block, like the real one. */
const protectedPrograms = ['svchost', 'lsass', 'msmpeng']

/** Website names the fake service never blocks, like the real one. */
const neverBlockedNames = ['github.com', 'windowsupdate.com']

/** Whether the name, or a name above it, is one that is never blocked. */
function isNeverBlocked(name: string): boolean {
  return neverBlockedNames.some((known) => name === known || name.endsWith(`.${known}`))
}

/** The answer for a change that this caller may not make, or nothing when it is allowed. */
function refuseControl(): Response | null {
  if (fake.blocking.state === 'needsService') {
    return problem(
      422,
      'Blocking only works while the SpiderRed background helper runs.',
      'urn:spiderred:problem:needs-service',
    )
  }
  if (!fake.blocking.canChange) {
    return problem(
      403,
      'Only a Windows administrator can change what SpiderRed blocks.',
      'urn:spiderred:problem:needs-admin',
    )
  }
  return null
}

/** Writes a change to the fake list, newest first. Only the newest one can be undone. */
/** How many devices have a rule that blocks for real, as the status counts them. */
function countBlockedDevices(): number {
  return fake.rules.rules.filter(
    (rule) =>
      rule.subject.kind === 'device' && rule.enabled && rule.mode === 'enforce' && rule.inEffect,
  ).length
}

function recordChange(text: string, undo: { kind: 'remove' | 'restore'; rule: Rule }): number {
  const id = fake.rules.nextChangeId++
  fake.rules.changes = [
    { id, at: new Date().toISOString(), text, canUndo: true },
    ...fake.rules.changes.map((c) => ({ ...c, canUndo: false })),
  ].slice(0, 50)
  fake.rules.undo[id] = undo
  return id
}

export const handlers = [
  http.get(api('/api/v1/events'), ({ request }) => {
    eventStream.authorizations.push(request.headers.get('Authorization'))
    let mine: ReadableStreamDefaultController<Uint8Array> | undefined
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        mine = controller
        eventStream.controllers.push(controller)
        // The test fetch only answers once the body has something in it. A real server sends
        // its headers at once.
        controller.enqueue(new TextEncoder().encode(': connected\n\n'))
      },
      cancel() {
        eventStream.controllers = eventStream.controllers.filter((c) => c !== mine)
      },
    })
    return new HttpResponse(body, { headers: { 'Content-Type': 'text/event-stream' } })
  }),
  http.get(api('/api/v1/health'), () =>
    HttpResponse.json({ status: 'ok', version: '0.1.0', uptimeSecs: 1, mode: fake.mode }),
  ),
  http.get(api('/api/v1/alerts'), () => HttpResponse.json({ items: fake.alerts })),
  http.get(api('/api/v1/network'), () => HttpResponse.json(fake.network)),
  http.get(api('/api/v1/live'), () => HttpResponse.json(fake.live)),
  http.get(api('/api/v1/feed'), () => HttpResponse.json(fake.feed)),
  http.get(api('/api/v1/feed/open'), () => HttpResponse.json(fake.openConnections)),
  http.get(api('/api/v1/quality'), () => HttpResponse.json(fake.quality)),
  http.get(api('/api/v1/speed-tests'), () => HttpResponse.json(fake.speedTests)),
  http.get(api('/api/v1/history/quality'), ({ request }) => {
    const range = new URL(request.url).searchParams.get('range') ?? 'day'
    return HttpResponse.json({ ...fake.qualityHistory, range })
  }),
  http.post(api('/api/v1/network/home'), () => {
    fake.network = { ...fake.network, otherNetwork: false }
    return HttpResponse.json(fake.network)
  }),
  http.get(api('/api/v1/devices'), () => HttpResponse.json({ items: fake.devices })),
  http.get(api('/api/v1/devices/:id'), ({ params }) => {
    const device = fake.devices.find((item) => String(item.id) === params.id)
    if (!device) return problem(404, 'There is no device with this id.')
    const said = fake.deviceSaid[device.id] ?? { sources: [], services: [] }
    return HttpResponse.json({ device, ...said })
  }),
  http.post(api('/api/v1/discovery/scan'), () => {
    fake.searchesStarted += 1
    return HttpResponse.json(fake.network, { status: 202 })
  }),
  http.get(api('/api/v1/connections'), () =>
    HttpResponse.json({ items: fake.connections, about: fake.connectionAbout }),
  ),
  http.get(api('/api/v1/traffic'), () => HttpResponse.json(fake.traffic)),
  http.get(api('/api/v1/insights'), () => HttpResponse.json(fake.insights)),
  http.get(api('/api/v1/history/usage'), ({ request }) => {
    const range = rangeOf(request)
    return HttpResponse.json({
      range,
      resolution: resolutionOf(range),
      items: fake.history.usage,
    } satisfies UsageHistory)
  }),
  http.get(api('/api/v1/history/programs'), ({ request }) =>
    HttpResponse.json({
      range: rangeOf(request),
      ...fake.history.programs,
    } satisfies NamedUsageList),
  ),
  http.get(api('/api/v1/history/websites'), ({ request }) =>
    HttpResponse.json({
      range: rangeOf(request),
      ...fake.history.websites,
    } satisfies NamedUsageList),
  ),
  http.get(api('/api/v1/history/devices'), ({ request }) => {
    const range = rangeOf(request)
    return HttpResponse.json({
      range,
      resolution: resolutionOf(range),
      ...fake.history.devices,
    } satisfies DevicePresenceList)
  }),
  http.get(api('/api/v1/lookups'), () => HttpResponse.json(fake.lookups.status)),
  http.get(api('/api/v1/history/lookup-devices'), ({ request }) => {
    const range = new URL(request.url).searchParams.get('range') ?? 'day'
    fake.lookups.requestedRanges.push(range)
    return HttpResponse.json({
      // The tests only ask for the ranges the server knows.
      range: range as HistoryRange,
      ...fake.lookups.devices,
    } satisfies DeviceLookupList)
  }),
  http.get(api('/api/v1/history/lookups'), ({ request }) => {
    const query = new URL(request.url).searchParams
    const deviceId = Number(query.get('device'))
    const names = fake.lookups.names[deviceId]
    if (!names) return problem(404, 'There is no device with that id.')
    return HttpResponse.json({
      range: (query.get('range') ?? 'day') as HistoryRange,
      deviceId,
      ...names,
    } satisfies NamedLookupList)
  }),
  http.get(api('/api/v1/history/blocked'), ({ request }) => {
    const range = new URL(request.url).searchParams.get('range') ?? 'day'
    fake.lookups.requestedRanges.push(range)
    return HttpResponse.json({
      range: range as HistoryRange,
      ...fake.blocked,
    } satisfies BlockedStats)
  }),
  http.get(api('/api/v1/rules/check'), ({ request }) => {
    const raw = new URL(request.url).searchParams.get('name') ?? ''
    // The server cleans a pasted address up; the fake only does what the tests need.
    const name = raw
      .trim()
      .toLowerCase()
      .replace(/^https?:\/\//, '')
      .replace(/[/?#].*$/, '')
    fake.checkedNames.push(name)
    if (!name.includes('.')) {
      return problem(422, 'That is not a website name.', 'urn:spiderred:problem:invalid-rule')
    }
    const allowing = fake.rules.rules.find(
      (rule) =>
        rule.action === 'allow' &&
        rule.enabled &&
        rule.subject.kind === 'websites' &&
        rule.subject.names.some((other) => name === other || name.endsWith(`.${other}`)),
    )
    if (allowing) {
      return HttpResponse.json({
        name,
        outcome: 'allowed',
        ruleId: allowing.id,
        listId: null,
      } satisfies NameCheck)
    }
    const found = fake.nameChecks[name] ?? { outcome: 'open', ruleId: null, listId: null }
    return HttpResponse.json({ name, ...found } satisfies NameCheck)
  }),
  http.delete(api('/api/v1/history'), () => {
    const deletions = fake.history.deletions + 1
    // What is left after a delete: the devices, the rules and the empty tables.
    fake.history = { ...initialHistory(), deletions, usedBytes: 120_000 }
    return new HttpResponse(null, { status: 204 })
  }),
  http.get(api('/api/v1/history/size'), () =>
    HttpResponse.json({ usedBytes: fake.history.usedBytes } satisfies HistorySize),
  ),
  http.get(api('/api/v1/blocking'), () => HttpResponse.json(fake.blocking)),
  http.patch(api('/api/v1/blocking'), async ({ request }) => {
    const change = (await request.json()) as UpdateBlockingRequest
    const refused = refuseControl()
    if (refused) return refused
    const minutes = { fifteenMinutes: 15, oneHour: 60 } as const
    if (change.pause === 'resume') {
      fake.blocking = { ...fake.blocking, state: 'on', pausedUntil: null, pauseReason: null }
    } else if (change.pause) {
      const length = change.pause === 'untilResumed' ? null : minutes[change.pause]
      fake.blocking = {
        ...fake.blocking,
        state: 'paused',
        pausedUntil: length === null ? null : new Date(Date.now() + length * 60_000).toISOString(),
        pauseReason: 'user',
      }
    }
    return HttpResponse.json(fake.blocking)
  }),
  http.get(api('/api/v1/rules'), () => HttpResponse.json({ items: fake.rules.rules })),
  http.get(api('/api/v1/rules/preview'), ({ request }) => {
    const names = new URL(request.url).searchParams.get('names')
    if (names?.split(',').some((name) => isNeverBlocked(name.trim().toLowerCase()))) {
      return problem(
        422,
        'SpiderRed never blocks this name, because Windows or SpiderRed needs it to work.',
        'urn:spiderred:problem:protected',
      )
    }
    return HttpResponse.json(fake.rules.preview)
  }),
  http.post(api('/api/v1/rules'), async ({ request }) => {
    const refused = refuseControl()
    if (refused) return refused
    const body = (await request.json()) as CreateRuleRequest
    if (body.subject.kind === 'program') {
      const program = body.subject.program
        .trim()
        .toLowerCase()
        .replace(/\.exe$/, '')
      if (protectedPrograms.includes(program)) {
        return problem(
          422,
          'Windows needs this program to work, so SpiderRed will not block it.',
          'urn:spiderred:problem:protected',
        )
      }
      if (
        fake.rules.rules.some((r) => r.subject.kind === 'program' && r.subject.program === program)
      ) {
        return problem(
          422,
          'This program has a rule already. Change that rule instead.',
          'urn:spiderred:problem:invalid-rule',
        )
      }
      body.subject = { kind: 'program', program }
    } else if (body.subject.kind === 'device') {
      const deviceId = body.subject.deviceId
      const target = fake.devices.find((d) => d.id === deviceId)
      if (body.action === 'allow') {
        return problem(
          422,
          'A device can be blocked, but not allowed.',
          'urn:spiderred:problem:invalid-rule',
        )
      }
      if (!target) {
        return problem(
          422,
          'SpiderRed does not know this device. Pick one from the list.',
          'urn:spiderred:problem:invalid-rule',
        )
      }
      if (target.isRouter || target.isThisPc) {
        return problem(
          422,
          'Blocking your router or this PC would cut the whole home or SpiderRed itself.',
          'urn:spiderred:problem:protected',
        )
      }
      if (
        fake.rules.rules.some((r) => r.subject.kind === 'device' && r.subject.deviceId === deviceId)
      ) {
        return problem(
          422,
          'This device has a rule already. Change that rule instead.',
          'urn:spiderred:problem:invalid-rule',
        )
      }
    } else {
      const names = body.subject.names.map((name) => name.trim().toLowerCase().replace(/^\*\./, ''))
      if (names.some((name) => !name.includes('.'))) {
        return problem(
          422,
          'That is not a website name. Use a name like example.com.',
          'urn:spiderred:problem:invalid-rule',
        )
      }
      if (body.action === 'block' && names.some(isNeverBlocked)) {
        return problem(
          422,
          'SpiderRed never blocks this name, because Windows or SpiderRed needs it to work.',
          'urn:spiderred:problem:protected',
        )
      }
      body.subject = { kind: 'websites', names, deviceId: body.subject.deviceId }
    }
    const rule: Rule = {
      id: fake.rules.nextRuleId++,
      subject: body.subject,
      action: body.action,
      mode: body.mode,
      timing: body.timing,
      enabled: true,
      inEffect: true,
      createdAt: new Date().toISOString(),
      blockedLookups: 0,
      wouldBlockLookups: 0,
    }
    fake.rules.rules = [rule, ...fake.rules.rules]
    const deviceId = body.subject.kind === 'device' ? body.subject.deviceId : null
    const label =
      body.subject.kind === 'program'
        ? body.subject.program
        : body.subject.kind === 'device'
          ? `${fake.devices.find((d) => d.id === deviceId)?.name ?? 'a device'}'s internet`
          : (body.subject.names[0] ?? 'websites')
    const text =
      body.mode === 'watchOnly'
        ? `Started watching ${label}. Nothing is blocked yet.`
        : `Blocked ${label}.`
    const id = recordChange(text, { kind: 'remove', rule })
    fake.blocking = { ...fake.blocking, lastChangeId: id, blockedDevices: countBlockedDevices() }
    return HttpResponse.json(rule, { status: 201 })
  }),
  http.patch(api('/api/v1/rules/:id'), async ({ params, request }) => {
    const refused = refuseControl()
    if (refused) return refused
    const body = (await request.json()) as UpdateRuleRequest
    const found = fake.rules.rules.find((r) => String(r.id) === params.id)
    if (!found) return problem(404, 'There is no rule with this id.')
    const enabled = body.enabled ?? found.enabled
    const updated: Rule = {
      ...found,
      enabled,
      mode: body.mode ?? found.mode,
      timing: body.timing ?? found.timing,
      inEffect: enabled,
    }
    fake.rules.rules = fake.rules.rules.map((r) => (r.id === updated.id ? updated : r))
    const id = recordChange('Changed the rule.', { kind: 'restore', rule: found })
    fake.blocking = { ...fake.blocking, lastChangeId: id, blockedDevices: countBlockedDevices() }
    return HttpResponse.json(updated)
  }),
  http.delete(api('/api/v1/rules/:id'), ({ params }) => {
    const refused = refuseControl()
    if (refused) return refused
    const found = fake.rules.rules.find((r) => String(r.id) === params.id)
    if (!found) return problem(404, 'There is no rule with this id.')
    fake.rules.rules = fake.rules.rules.filter((r) => r.id !== found.id)
    const id = recordChange('Removed the rule.', { kind: 'restore', rule: found })
    fake.blocking = { ...fake.blocking, lastChangeId: id, blockedDevices: countBlockedDevices() }
    return new HttpResponse(null, { status: 204 })
  }),
  http.get(api('/api/v1/changes'), () => HttpResponse.json({ items: fake.rules.changes })),
  http.post(api('/api/v1/changes/:id/undo'), ({ params }) => {
    const refused = refuseControl()
    if (refused) return refused
    const id = Number(params.id)
    const action = fake.rules.undo[id]
    if (!action) return problem(404, 'There is no change with this id.')
    if (fake.blocking.lastChangeId !== id) {
      return problem(
        422,
        'This change cannot be undone, because the rule it touched has changed since. Make the rule again by hand.',
        'urn:spiderred:problem:cannot-undo',
      )
    }
    fake.rules.rules =
      action.kind === 'remove'
        ? fake.rules.rules.filter((r) => r.id !== action.rule.id)
        : [action.rule, ...fake.rules.rules.filter((r) => r.id !== action.rule.id)]
    fake.rules.changes = fake.rules.changes.map((c) => ({ ...c, canUndo: false }))
    fake.blocking = { ...fake.blocking, lastChangeId: null, blockedDevices: countBlockedDevices() }
    return HttpResponse.json(fake.blocking)
  }),
  http.get(api('/api/v1/block-lists'), () =>
    HttpResponse.json({ items: fake.lists, refresh: fake.listRefresh }),
  ),
  // The service downloads in the background: it answers at once and says it is working.
  http.post(api('/api/v1/block-lists/refresh'), async ({ request }) => {
    const refused = refuseControl()
    if (refused) return refused
    fake.listRefreshRequests.push((await request.json()) as RefreshBlockListsRequest)
    fake.listRefresh = { ...fake.listRefresh, working: true }
    return HttpResponse.json({ items: fake.lists, refresh: fake.listRefresh }, { status: 202 })
  }),
  http.patch(api('/api/v1/block-lists/:id'), async ({ params, request }) => {
    const refused = refuseControl()
    if (refused) return refused
    const body = (await request.json()) as UpdateBlockListRequest
    const found = fake.lists.find((list) => list.id === params.id)
    if (!found) return problem(404, 'There is no block list with this id.')
    const updated: BlockList = {
      ...found,
      enabled: body.enabled ?? found.enabled,
      watchOnly: body.watchOnly ?? found.watchOnly,
    }
    fake.lists = fake.lists.map((list) => (list.id === updated.id ? updated : list))
    return HttpResponse.json(updated)
  }),
  http.get(api('/api/v1/router'), () => HttpResponse.json(fake.router)),
  // The password "wrong" is refused by the fake router, and "silent" gets no answer.
  http.post(api('/api/v1/router/connect'), async ({ request }) => {
    if (fake.router.state === 'needsService') {
      return problem(
        422,
        'Reading your router only works while the SpiderRed background helper runs.',
        'urn:spiderred:problem:needs-service',
      )
    }
    if (!fake.router.canChange) {
      return problem(
        403,
        'Only a Windows administrator can change what SpiderRed blocks.',
        'urn:spiderred:problem:needs-admin',
      )
    }
    const body = (await request.json()) as ConnectRouterRequest
    fake.routerRequests.push(body)
    if (body.password === 'wrong') {
      return problem(
        422,
        'The router did not accept that user name and password. Nothing was saved.',
        'urn:spiderred:problem:router-refused',
      )
    }
    if (body.password === 'silent') {
      return problem(
        422,
        'SpiderRed could not reach the router. Many routers keep this closed, and some internet providers lock it.',
        'urn:spiderred:problem:router-unreachable',
      )
    }
    fake.router = {
      ...fake.router,
      connector: body.connector,
      state: 'working',
      lastReadAt: new Date().toISOString(),
      deviceCount: 3,
      userHint: null,
      passwordHint: null,
    }
    return HttpResponse.json(fake.router)
  }),
  http.delete(api('/api/v1/router'), () => {
    if (!fake.router.canChange) {
      return problem(
        403,
        'Only a Windows administrator can change what SpiderRed blocks.',
        'urn:spiderred:problem:needs-admin',
      )
    }
    fake.router = { ...initialRouter(), canChange: fake.router.canChange }
    return new HttpResponse(null, { status: 204 })
  }),
  http.get(api('/api/v1/settings'), () => HttpResponse.json(fake.settings)),
  http.patch(api('/api/v1/settings'), async ({ request }) => {
    const change = (await request.json()) as UpdateSettingsRequest
    if (change.dnsSensor === true && fake.lookups.turnOn === 'needsHelper') {
      return problem(
        422,
        'The home name server only works while the SpiderRed background helper runs.',
      )
    }
    fake.settings = { ...fake.settings, ...change }
    if (change.dnsSensor === true) fake.lookups.status = runningLookupSensor()
    if (change.dnsSensor === false) fake.lookups.status = initialLookupSensor()
    return HttpResponse.json(fake.settings)
  }),
  http.post(api('/api/v1/devices/:id/merge'), async ({ params, request }) => {
    const body = (await request.json()) as MergeDeviceRequest
    const keep = fake.devices.find((d) => String(d.id) === params.id)
    const other = fake.devices.find((d) => d.id === body.otherId)
    if (!keep || !other) return problem(404, 'There is no device with this id.')
    if (keep.id === other.id) return problem(422, 'Pick a different device.')
    const hasRules = fake.rules.rules.some((r) => {
      const device =
        r.subject.kind === 'device' || r.subject.kind === 'websites' ? r.subject.deviceId : null
      return device === keep.id || device === other.id
    })
    if (hasRules) {
      const refused = refuseControl()
      if (refused) return refused
    }
    const merged: Device = {
      ...keep,
      otherMacs: [...keep.otherMacs, other.mac, ...other.otherMacs],
      ips: [...keep.ips, ...other.ips],
      online: keep.online || other.online,
      name: keep.userName ?? other.userName ?? keep.name,
      userName: keep.userName ?? other.userName,
    }
    fake.devices = fake.devices
      .filter((d) => d.id !== other.id)
      .map((d) => (d.id === keep.id ? merged : d))
    return HttpResponse.json(merged)
  }),
  http.patch(api('/api/v1/devices/:id'), async ({ params, request }) => {
    const body = (await request.json()) as { name: string | null }
    const found = fake.devices.find((d) => String(d.id) === params.id)
    if (!found) return problem(404, 'There is no device with this id.')
    const updated: Device = {
      ...found,
      userName: body.name,
      name:
        body.name ??
        (found.isRouter
          ? 'Your router'
          : found.isThisPc
            ? 'This PC'
            : (found.discoveredName ?? 'Unnamed device')),
    }
    fake.devices = fake.devices.map((d) => (d.id === updated.id ? updated : d))
    return HttpResponse.json(updated)
  }),
]
