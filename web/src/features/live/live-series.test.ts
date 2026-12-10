import { describe, expect, it } from 'vitest'

import type { LivePoint } from '@/api/generated/LivePoint'

import { peaks, rowsFor } from './live-series'

const points: LivePoint[] = [
  {
    at: '2026-12-10T10:00:00Z',
    thisPc: { downloadBytesPerSec: 100, uploadBytesPerSec: 10 },
    wholeHome: null,
  },
  {
    at: '2026-12-10T10:00:02Z',
    thisPc: { downloadBytesPerSec: 300, uploadBytesPerSec: 5 },
    wholeHome: { downloadBytesPerSec: 9000, uploadBytesPerSec: 800 },
  },
  {
    at: '2026-12-10T10:00:04Z',
    thisPc: { downloadBytesPerSec: 200, uploadBytesPerSec: 50 },
    wholeHome: { downloadBytesPerSec: 7000, uploadBytesPerSec: 900 },
  },
]

describe('rowsFor', () => {
  it('takes the speed of this PC', () => {
    expect(rowsFor('pc', points).map((row) => row.received)).toEqual([100, 300, 200])
  })

  it('leaves a gap, not a zero, where the whole home was not measured', () => {
    const rows = rowsFor('home', points)

    expect(rows[0]).toEqual({ at: '2026-12-10T10:00:00Z', received: null, sent: null })
    expect(rows.map((row) => row.received)).toEqual([null, 9000, 7000])
  })
})

describe('peaks', () => {
  it('finds the fastest download and the fastest upload on their own', () => {
    expect(peaks(rowsFor('pc', points))).toEqual({ received: 300, sent: 50 })
  })

  it('skips the points that were not measured', () => {
    expect(peaks(rowsFor('home', points))).toEqual({ received: 9000, sent: 900 })
  })

  it('says nothing when nothing was measured', () => {
    expect(peaks([])).toBeNull()
    expect(peaks(rowsFor('home', points.slice(0, 1)))).toBeNull()
  })
})
