/** What a phone needs typed in to use a fixed address, as far as SpiderRed can work it out. */
export interface StaticValues {
  /** The router's address. */
  router: string | null
  /** How many bits of an address name the network, such as 24. */
  prefix: number | null
  /** An address that a router rarely hands out, in the same network. */
  suggested: string | null
}

/** The last number tried for a fixed address: routers hand out the low numbers first. */
const SUGGESTED_HOST = 250

/** Reads the router and prefix from the network summary and suggests a free-looking address. */
export function staticValues(gateway: string | null, subnet: string | null): StaticValues {
  const prefixText = /\/(\d{1,2})$/.exec(subnet ?? '')?.[1]
  const prefix = prefixText === undefined ? null : Number(prefixText)
  const parts = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.\d{1,3}$/.exec(gateway ?? '')
  // Only a /24 is certain: the first three numbers are the network and the last is the device.
  const suggested =
    prefix === 24 && parts !== null ? `${parts[1]}.${parts[2]}.${parts[3]}.${SUGGESTED_HOST}` : null
  return { router: gateway, prefix, suggested }
}
