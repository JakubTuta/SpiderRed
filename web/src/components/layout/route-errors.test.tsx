import { screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { renderApp } from '@/test/render'

vi.mock('@/features/devices/device-list', () => ({
  DeviceList: () => {
    throw new Error('the page broke')
  },
}))

describe('a page that crashes', () => {
  it('says so inside the page frame, so the menu stays and there is a way home', async () => {
    // React logs the error it catches. It is expected here.
    vi.spyOn(console, 'error').mockImplementation(() => undefined)

    await renderApp('/devices')

    expect(
      await screen.findByText('Something went wrong while showing this page.'),
    ).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Settings' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Go to the overview' })).toBeInTheDocument()
  })
})
