import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { BucketBars, PresenceTrack } from './charts'
import { Segmented, OnOffSwitch } from './controls'
import { ConfirmDialog } from './modal'
import { ToastProvider, useToast } from './toast'

describe('Segmented', () => {
  it('marks the chosen option and reports a click', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <Segmented
        label="View"
        value="map"
        onChange={onChange}
        options={[
          { value: 'map', label: 'Map' },
          { value: 'list', label: 'List' },
        ]}
      />,
    )
    const group = screen.getByRole('group', { name: 'View' })
    expect(within(group).getByRole('button', { name: 'Map' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(within(group).getByRole('button', { name: 'List' }))
    expect(onChange).toHaveBeenCalledWith('list')
  })

  it('does not report a click on a disabled option', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <Segmented
        label="Whose speed"
        value="pc"
        onChange={onChange}
        options={[
          { value: 'pc', label: 'This PC' },
          { value: 'home', label: 'Whole home', disabled: true },
        ]}
      />,
    )
    await user.click(screen.getByRole('button', { name: 'Whole home' }))
    expect(onChange).not.toHaveBeenCalled()
  })
})

describe('OnOffSwitch', () => {
  it('is a switch with a name, and says On or Off', async () => {
    const user = userEvent.setup()
    function Harness() {
      const [on, setOn] = useState(false)
      return <OnOffSwitch label="Ad blocker" checked={on} onCheckedChange={setOn} showWord />
    }
    render(<Harness />)
    const toggle = screen.getByRole('switch', { name: 'Ad blocker' })
    expect(toggle).not.toBeChecked()
    expect(screen.getByText('Off')).toBeInTheDocument()
    await user.click(toggle)
    expect(toggle).toBeChecked()
    expect(screen.getByText('On')).toBeInTheDocument()
  })
})

describe('ToastProvider', () => {
  function Harness({ onUndo }: { onUndo: () => void }) {
    const toast = useToast()
    return (
      <button
        type="button"
        onClick={() => {
          toast('Rule deleted.', { onUndo })
        }}
      >
        Delete
      </button>
    )
  }

  it('shows the message in a status region and runs Undo once, then goes away', async () => {
    const user = userEvent.setup()
    const onUndo = vi.fn()
    render(
      <ToastProvider>
        <Harness onUndo={onUndo} />
      </ToastProvider>,
    )
    await user.click(screen.getByRole('button', { name: 'Delete' }))
    expect(screen.getByRole('status')).toHaveTextContent('Rule deleted.')
    await user.click(screen.getByRole('button', { name: 'Undo' }))
    expect(onUndo).toHaveBeenCalledTimes(1)
    expect(screen.queryByRole('button', { name: 'Undo' })).not.toBeInTheDocument()
  })
})

describe('ConfirmDialog', () => {
  it('asks first, and acts only on the confirm button', async () => {
    const user = userEvent.setup()
    const onConfirm = vi.fn()
    const onOpenChange = vi.fn()
    render(
      <ConfirmDialog
        open
        onOpenChange={onOpenChange}
        title="Delete all history?"
        confirmLabel="Delete it"
        onConfirm={onConfirm}
      >
        This cannot be undone.
      </ConfirmDialog>,
    )
    const dialog = screen.getByRole('alertdialog', { name: 'Delete all history?' })
    expect(onConfirm).not.toHaveBeenCalled()
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    expect(onConfirm).not.toHaveBeenCalled()
    await user.click(within(dialog).getByRole('button', { name: 'Delete it' }))
    expect(onConfirm).toHaveBeenCalledTimes(1)
  })
})

describe('BucketBars', () => {
  it('names every bucket, including the ones that were not measured', () => {
    render(
      <BucketBars
        ariaLabel="Downloaded per hour"
        buckets={[
          { ratio: 1, state: 'ok', label: '10:00, 2 GB' },
          { ratio: 0, state: 'notMeasured', label: '11:00, not measured' },
          { ratio: 0, state: 'notKept', label: '12:00, older than what is kept' },
        ]}
      />,
    )
    expect(screen.getByRole('img', { name: 'Downloaded per hour' })).toBeInTheDocument()
    expect(screen.getByTitle('11:00, not measured')).toBeInTheDocument()
    expect(screen.getByTitle('12:00, older than what is kept')).toBeInTheDocument()
  })
})

describe('PresenceTrack', () => {
  it('describes the strip for a screen reader', () => {
    render(
      <PresenceTrack
        cells={['home', 'home', 'away', 'notMeasured']}
        ariaLabel="Monday: home 2 hours"
      />,
    )
    expect(screen.getByRole('img', { name: 'Monday: home 2 hours' })).toBeInTheDocument()
  })
})
