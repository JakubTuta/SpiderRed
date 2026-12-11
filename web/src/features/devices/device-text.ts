import type { Device } from '@/api/generated/Device'
import { timeAgo } from '@/lib/format'

import { kindLabels } from './device-kind'
import { linkSentence } from './link-text'
import type { NameSource } from '@/api/generated/NameSource'

/** Who said it, in plain words, and how that source finds out. */
export const SOURCE_TEXT: Record<NameSource, { label: string; how: string }> = {
  mdns: {
    label: 'It announced itself',
    how: 'The device told everyone on the network its own name. Apple and Google devices, printers and many smart-home gadgets do this.',
  },
  ssdp: {
    label: 'It described itself',
    how: 'The device answered a "who is there?" call with a description of itself. TVs, speakers and game consoles often do this.',
  },
  netbios: {
    label: 'Its Windows name',
    how: 'The device answered with the name Windows uses for it. Windows PCs, network drives and some printers do this.',
  },
  dns: {
    label: 'A name server at home knows it',
    how: 'A name server on your network has a name for the device address, often the one the device asked the router for.',
  },
  router: {
    label: 'Your router',
    how: 'The router has the device in its own list and says what it is called there.',
  },
}

/** What a service that a device offers means. Names that are not here are shown as they are. */
const SERVICES: Record<string, string> = {
  '_googlecast._tcp': 'Google Cast (Chromecast, Google TV, some TVs and speakers)',
  '_airplay._tcp': 'AirPlay video (Apple TV, some TVs and speakers)',
  '_raop._tcp': 'AirPlay music',
  '_spotify-connect._tcp': 'Spotify Connect',
  '_androidtvremote2._tcp': 'Android TV remote',
  '_ipp._tcp': 'Printing',
  '_ipps._tcp': 'Printing',
  '_printer._tcp': 'Printing',
  '_pdl-datastream._tcp': 'Printing',
  '_scanner._tcp': 'Scanning',
  '_smb._tcp': 'Windows file sharing',
  '_afpovertcp._tcp': 'Apple file sharing',
  '_nfs._tcp': 'Network file sharing',
  '_ssh._tcp': 'Remote login (SSH)',
  '_sftp-ssh._tcp': 'Remote login (SSH)',
  '_http._tcp': 'A web page of its own',
  '_https._tcp': 'A web page of its own',
  '_homekit._tcp': 'Apple Home',
  '_hap._tcp': 'Apple Home',
  '_matter._tcp': 'Matter smart home',
  '_companion-link._tcp': 'Apple devices nearby (remote, handoff)',
  '_device-info._tcp': 'Says what model it is',
  '_workstation._tcp': 'A computer that shares itself',
  '_hue._tcp': 'Philips Hue',
  '_esphomelib._tcp': 'ESPHome gadget',
  '_sleep-proxy._udp': 'Keeps Apple devices reachable while they sleep',
  '_daap._tcp': 'iTunes sharing',
}

/** What a service means, in words. A service that is not known keeps its technical name. */
export function serviceText(service: string): string {
  return SERVICES[service] ?? service
}

/** Words for one entry of "What the device told SpiderRed": its name and model. */
export function saidText(said: { name: string | null; model: string | null }): string {
  if (said.name !== null && said.model !== null) return `${said.name} (model ${said.model})`
  if (said.name !== null) return said.name
  return said.model === null ? '' : `Model ${said.model}`
}

/** Reads a device id from the address. Anything that is not a whole number is no device. */
export function parseDeviceId(text: string): number | null {
  return /^\d{1,15}$/.test(text) ? Number(text) : null
}

/** "Online · seen just now" or "Away · seen 3 hours ago". */
export function statusText(device: Device, now: Date = new Date()): string {
  return `${device.online ? 'Online' : 'Away'} · seen ${timeAgo(device.lastSeen, now)}`
}

/** What the device probably is: "Your router", "Probably a phone" or "We can't tell yet". */
export function kindText(device: Device): string {
  if (device.isRouter) return 'Your router'
  if (device.isThisPc) return 'This PC'
  if (device.kind === 'unknown') return "We can't tell yet"
  return `Probably a ${kindLabels[device.kind]}`
}

/** Who made it, and when we do not know, why not. */
export function makerText(device: Device): string {
  if (device.vendor !== null) return device.vendor
  return device.usesPrivateAddress
    ? 'Unknown: it uses a private address'
    : "Unknown: we don't know this maker"
}

/** How it is connected, or "We can't tell" when the router does not say. */
export function connectionText(device: Device): string {
  return device.link === null ? "We can't tell" : linkSentence(device.link)
}

/** A short line under a name in a list: "Phone · Apple". */
export function kindAndMaker(device: Device): string {
  if (device.isRouter) return device.vendor === null ? 'Router' : `Router · ${device.vendor}`
  const kind = device.kind === 'unknown' ? 'Unknown kind' : capital(kindLabels[device.kind])
  return `${kind} · ${device.vendor ?? 'maker unknown'}`
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1)
}

/** When SpiderRed first saw a device: "Today, 12:58" for a new one, else "2 March 2026". */
export function firstSeenText(isoTime: string, now: Date = new Date()): string {
  const at = new Date(isoTime)
  if (Number.isNaN(at.getTime())) return 'at an unknown time'
  if (now.getTime() - at.getTime() < 24 * 60 * 60 * 1000 && at.getDate() === now.getDate()) {
    return `Today, ${at.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`
  }
  return at.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })
}
