import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { SpeedTestResult } from '@/api/generated/SpeedTestResult'
import type { SpeedTestStatus } from '@/api/generated/SpeedTestStatus'
import { rememberRateUnit } from '@/lib/screen-flags'
import { api, fake, problem } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { SpeedTestCard } from './speed-test-card'

const tauri = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn(() => true) }))
vi.mock('@tauri-apps/api/core', () => tauri)

function result(overrides: Partial<SpeedTestResult> = {}): SpeedTestResult {
  return {
    at: new Date().toISOString(),
    downloadMbps: 94.2,
    uploadMbps: 11,
    latencyMs: 14,
    server: 'WAW',
    summary: 'Good for video in 4K on 3 screens at once.',
    ...overrides,
  }
}

/**
 * Plays the desktop app: it answers `speed_test_status` with the next of `statuses` (the last
 * one repeats), and `start_speed_test` with `started`. Returns the commands it was asked.
 */
function desktop(statuses: SpeedTestStatus[], started: SpeedTestStatus) {
  const asked: string[] = []
  const queue = [...statuses]
  tauri.invoke.mockImplementation((command: string) => {
    asked.push(command)
    if (command === 'start_speed_test') return Promise.resolve(started)
    if (command === 'speed_test_status') {
      const next = queue.length > 1 ? queue.shift() : queue[0]
      return Promise.resolve(next)
    }
    return Promise.reject(new Error(`unexpected command ${command}`))
  })
  return asked
}

beforeEach(() => {
  tauri.invoke.mockReset()
  tauri.isTauri.mockReturnValue(true)
  // Internet plans are sold in bits, so most of these tests read the speeds that way.
  rememberRateUnit('bits')
})

describe('SpeedTestCard in the desktop app', () => {
  it('invites the first test and starts it only when the button is pressed', async () => {
    const user = userEvent.setup()
    const asked = desktop([{ state: 'idle' }], { state: 'running', step: 'latency', mbps: null })
    renderWithProviders(<SpeedTestCard />)

    expect(await screen.findByText(/You have not tested your speed yet/)).toBeInTheDocument()
    expect(asked).not.toContain('start_speed_test')
    await user.click(screen.getByRole('button', { name: 'Test my speed' }))

    expect(
      await screen.findByText('Checking how quickly the test server answers…'),
    ).toBeInTheDocument()
    expect(asked).toContain('start_speed_test')
    expect(screen.getByRole('button', { name: 'Testing…' })).toBeDisabled()
  })

  it('shows each part, the speed so far and what is done while a test runs', async () => {
    desktop([{ state: 'running', step: 'download', mbps: 82.4 }], { state: 'idle' })
    renderWithProviders(<SpeedTestCard />)

    expect(await screen.findByText('Measuring how fast data comes in…')).toBeInTheDocument()
    expect(screen.getByRole('status')).toHaveTextContent('Measuring how fast data comes in…')
    expect(screen.getByText('82 Mbit/s')).toBeInTheDocument()
    const parts = screen.getAllByRole('listitem').map((item) => item.textContent)
    expect(parts).toEqual(['DelayDone', 'Download82 Mbit/s', 'UploadWaiting'])
    expect(screen.getByRole('progressbar', { name: 'Speed test progress' })).toHaveAttribute(
      'aria-valuenow',
      '1',
    )
  })

  it('asks the app again while a test runs and shows the result when it is done', async () => {
    desktop(
      [
        { state: 'running', step: 'upload', mbps: 9.1 },
        { state: 'done', result: result() },
      ],
      { state: 'idle' },
    )
    renderWithProviders(<SpeedTestCard />)

    expect(await screen.findByText('Measuring how fast data goes out…')).toBeInTheDocument()

    expect(
      await screen.findByText('Good for video in 4K on 3 screens at once.', {}, { timeout: 3000 }),
    ).toBeInTheDocument()
    expect(screen.getByText('94 Mbit/s')).toBeInTheDocument()
    expect(screen.getByText('11 Mbit/s')).toBeInTheDocument()
    expect(screen.getByText('14 ms')).toBeInTheDocument()
    expect(
      screen.getByText(/Tested just now with a Cloudflare test server \(WAW\)\./),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Test again' })).toBeInTheDocument()
  })

  it('writes the speeds in bytes when that is the unit the person chose', async () => {
    rememberRateUnit('bytes')
    desktop([{ state: 'done', result: result() }], { state: 'idle' })
    renderWithProviders(<SpeedTestCard />)

    expect(await screen.findByText('11.8 MB/s')).toBeInTheDocument()
    expect(screen.getByText('1.4 MB/s')).toBeInTheDocument()
    expect(screen.queryByText(/Mbit\/s/)).not.toBeInTheDocument()
  })

  it('shows the last saved test while no test has run in this session', async () => {
    fake.speedTests = { items: [result({ summary: 'Slow. Web pages load, but video may stop.' })] }
    desktop([{ state: 'idle' }], { state: 'idle' })
    renderWithProviders(<SpeedTestCard />)

    expect(await screen.findByText(/Slow\. Web pages load/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Test again' })).toBeInTheDocument()
  })

  it('says why a test did not work, in the words the app gave, and can try again', async () => {
    desktop(
      [
        {
          state: 'failed',
          message: 'The speed test is not available right now. Please try again later.',
        },
      ],
      { state: 'running', step: 'latency', mbps: null },
    )
    renderWithProviders(<SpeedTestCard />)

    const alert = await screen.findByRole('alert')
    expect(within(alert).getByText('The speed test did not work')).toBeInTheDocument()
    expect(within(alert).getByText(/not available right now/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('says so when the app could not start the test', async () => {
    const user = userEvent.setup()
    tauri.invoke.mockImplementation((command: string) =>
      command === 'speed_test_status'
        ? Promise.resolve({ state: 'idle' })
        : Promise.reject(new Error('The app is busy.')),
    )
    renderWithProviders(<SpeedTestCard />)

    await user.click(await screen.findByRole('button', { name: 'Test my speed' }))

    expect(await screen.findByText('We could not start the test')).toBeInTheDocument()
    expect(screen.getByText('The app is busy.')).toBeInTheDocument()
  })

  it('says so when the app does not answer', async () => {
    tauri.invoke.mockRejectedValue(new Error('The app did not answer.'))
    renderWithProviders(<SpeedTestCard />)

    expect(await screen.findByText('The app did not answer.')).toBeInTheDocument()
  })

  it('explains what is sent, and that it uses data, in the help', async () => {
    desktop([{ state: 'idle' }], { state: 'idle' })
    renderWithProviders(<SpeedTestCard />)

    const help = await screen.findByRole('button', { name: 'What does the speed test send?' })
    // Keyboard focus opens the tip without a delay.
    act(() => {
      help.focus()
    })

    const tip = await screen.findByRole('tooltip')
    expect(tip).toHaveTextContent(/up to about 200 MB/)
    expect(tip).toHaveTextContent(/nothing about your PC/)
  })

  it('lists the earlier tests under the newest one', async () => {
    fake.speedTests = {
      items: [
        result({ at: '2026-12-09T19:42:00Z', downloadMbps: 271, uploadMbps: 40 }),
        result({ at: '2026-12-07T08:15:00Z', downloadMbps: 94, uploadMbps: 38, summary: 'Older.' }),
      ],
    }
    desktop([{ state: 'idle' }], { state: 'idle' })
    renderWithProviders(<SpeedTestCard />)

    await screen.findByRole('button', { name: 'Test again' })
    const earlier = screen.getByRole('heading', { name: 'Earlier results' }).parentElement
    if (earlier === null) throw new Error('the earlier results have no box')
    const rows = within(earlier).getAllByRole('listitem')
    expect(rows).toHaveLength(1)
    expect(rows[0]).toHaveTextContent('94 Mbit/s')
    expect(rows[0]).toHaveTextContent('38 Mbit/s')
  })
})

describe('SpeedTestCard in a browser', () => {
  beforeEach(() => {
    tauri.isTauri.mockReturnValue(false)
  })

  it('says the test needs the app, and offers no button', async () => {
    renderWithProviders(<SpeedTestCard />)

    expect(await screen.findByText(/runs in the SpiderRed app on your PC/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Test/ })).not.toBeInTheDocument()
    expect(tauri.invoke).not.toHaveBeenCalled()
  })

  it('still shows the last test that the app saved', async () => {
    fake.speedTests = { items: [result()] }
    renderWithProviders(<SpeedTestCard />)

    expect(
      await screen.findByText('Good for video in 4K on 3 screens at once.'),
    ).toBeInTheDocument()
  })

  it('says so when the saved tests could not be loaded', async () => {
    server.use(http.get(api('/api/v1/speed-tests'), () => problem(500, 'No tests today.')))
    renderWithProviders(<SpeedTestCard />)

    await waitFor(() => {
      expect(screen.getByText('No tests today.')).toBeInTheDocument()
    })
  })

  it('shows the card on the Speed and quality page', async () => {
    await renderApp('/speed')

    expect(await screen.findByRole('region', { name: 'Speed test' })).toBeInTheDocument()
  })
})
