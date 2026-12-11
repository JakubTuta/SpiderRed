import { describe, expect, it } from 'vitest'

import { parseDeviceSearch, parseDevicesSearch } from './search-params'

describe('parseDevicesSearch', () => {
  it('leaves out the defaults so the plain address stays short', () => {
    expect(parseDevicesSearch({ view: 'map', filter: 'all' })).toEqual({
      view: undefined,
      filter: undefined,
      sel: undefined,
    })
  })

  it('keeps a list view, a filter and a picked device', () => {
    expect(parseDevicesSearch({ view: 'list', filter: 'new', sel: 4 })).toEqual({
      view: 'list',
      filter: 'new',
      sel: 4,
    })
  })

  it('reads a device id from text, and drops what is not an id', () => {
    expect(parseDevicesSearch({ sel: '7' }).sel).toBe(7)
    expect(parseDevicesSearch({ sel: 'abc' }).sel).toBeUndefined()
    expect(parseDevicesSearch({ sel: -2 }).sel).toBeUndefined()
    expect(parseDevicesSearch({ filter: 'weird' }).filter).toBeUndefined()
  })
})

describe('parseDeviceSearch', () => {
  it('asks for the name field only when told to', () => {
    expect(parseDeviceSearch({ rename: true }).rename).toBe(true)
    expect(parseDeviceSearch({ rename: 'true' }).rename).toBe(true)
    expect(parseDeviceSearch({}).rename).toBeUndefined()
  })
})
