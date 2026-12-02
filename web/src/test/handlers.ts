import { http, HttpResponse } from 'msw'

import type { Connection } from '@/api/generated/Connection'
import type { Device } from '@/api/generated/Device'
import type { MergeDeviceRequest } from '@/api/generated/MergeDeviceRequest'
import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import type { Problem } from '@/api/generated/Problem'
import type { Settings } from '@/api/generated/Settings'
import type { TrafficList } from '@/api/generated/TrafficList'
import type { UpdateSettingsRequest } from '@/api/generated/UpdateSettingsRequest'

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
  },
]

export function initialTraffic(): TrafficList {
  return { available: false, items: [] }
}

export function initialSettings(): Settings {
  return { discoveryEnabled: false, notifyNewDevices: true, historyDays: 30 }
}

/** Mutable state behind the fake API, so a rename shows up in the next list request. */
export const fake = {
  network: connectedNetwork,
  devices: initialDevices(),
  connections: sampleConnections,
  settings: initialSettings(),
  traffic: initialTraffic(),
}

/** The fake server-sent event stream: lets a test push events and see what the app sent. */
export const eventStream = {
  controllers: [] as ReadableStreamDefaultController<Uint8Array>[],
  /** The `Authorization` header of every request for the stream, oldest first. */
  authorizations: [] as (string | null)[],
}

/** Sends an event to every open stream, as the server would. */
export function emitEvent(name: string): void {
  const bytes = new TextEncoder().encode(`event: ${name}\ndata: {}\n\n`)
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
  fake.network = connectedNetwork
  fake.devices = initialDevices()
  fake.connections = sampleConnections
  fake.settings = initialSettings()
  fake.traffic = initialTraffic()
  endEventStreams()
  eventStream.authorizations = []
}

export function problem(status: number, detail: string): Response {
  const body: Problem = { type: 'about:blank', title: 'Problem', status, detail }
  return HttpResponse.json(body, {
    status,
    headers: { 'Content-Type': 'application/problem+json' },
  })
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
    HttpResponse.json({ status: 'ok', version: '0.1.0', uptimeSecs: 1, mode: 'inProcess' }),
  ),
  http.get(api('/api/v1/alerts'), () => HttpResponse.json({ items: [] })),
  http.get(api('/api/v1/network'), () => HttpResponse.json(fake.network)),
  http.get(api('/api/v1/devices'), () => HttpResponse.json({ items: fake.devices })),
  http.get(api('/api/v1/connections'), () => HttpResponse.json({ items: fake.connections })),
  http.get(api('/api/v1/traffic'), () => HttpResponse.json(fake.traffic)),
  http.get(api('/api/v1/settings'), () => HttpResponse.json(fake.settings)),
  http.patch(api('/api/v1/settings'), async ({ request }) => {
    const change = (await request.json()) as UpdateSettingsRequest
    fake.settings = { ...fake.settings, ...change }
    return HttpResponse.json(fake.settings)
  }),
  http.post(api('/api/v1/devices/:id/merge'), async ({ params, request }) => {
    const body = (await request.json()) as MergeDeviceRequest
    const keep = fake.devices.find((d) => String(d.id) === params.id)
    const other = fake.devices.find((d) => d.id === body.otherId)
    if (!keep || !other) return problem(404, 'There is no device with this id.')
    if (keep.id === other.id) return problem(422, 'Pick a different device.')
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
