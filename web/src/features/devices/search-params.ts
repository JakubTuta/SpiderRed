/** How the Devices page shows devices. */
export type DevicesView = 'map' | 'list'

/** Which devices the Devices page shows. */
export type DevicesFilter = 'all' | 'online' | 'away' | 'new'

/** What the address of the Devices page says. Default values are left out to keep it short. */
export interface DevicesSearch {
  view?: DevicesView
  filter?: DevicesFilter
  /** The device that is picked, by id. */
  sel?: number
}

const FILTERS: readonly DevicesFilter[] = ['all', 'online', 'away', 'new']

/** Reads the address of the Devices page. Anything it does not know is dropped. */
export function parseDevicesSearch(search: Record<string, unknown>): DevicesSearch {
  const filter = FILTERS.find((candidate) => candidate === search.filter)
  const sel = typeof search.sel === 'number' ? search.sel : Number(search.sel)
  return {
    view: search.view === 'list' ? 'list' : undefined,
    filter: filter === undefined || filter === 'all' ? undefined : filter,
    sel: Number.isInteger(sel) && sel > 0 ? sel : undefined,
  }
}

/** What the address of one device page says. */
export interface DeviceSearch {
  /** Open with the name field ready, from "Give it a name". */
  rename?: true
}

/** Reads the address of one device page. */
export function parseDeviceSearch(search: Record<string, unknown>): DeviceSearch {
  return {
    rename:
      search.rename === true || search.rename === 'true' || search.rename === 1 ? true : undefined,
  }
}
