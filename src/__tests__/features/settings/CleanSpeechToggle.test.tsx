import { describe, it, expect, vi, beforeEach } from 'vitest'
import { screen, fireEvent } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import { CleanSpeechToggle } from '../../../features/settings/CleanSpeechToggle'
import { mirror, renderWithQuery, settingsAt } from '../../utils'

const mockInvoke = vi.mocked(invoke)

beforeEach(() => {
  mockInvoke.mockReset().mockResolvedValue({ rev: 1 })
})

describe('CleanSpeechToggle', () => {
  it('downloads a model that failed again, though the setting is already on', async () => {
    await mirror([
      settingsAt(0, { cleanSpeech: true }),
      { slice: 'cleanup', rev: 0, value: { state: 'failed', value: 'No connection.' } },
    ])
    renderWithQuery(<CleanSpeechToggle />)
    expect(screen.getByText('No connection.')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))

    expect(mockInvoke.mock.calls.map(([cmd, args]) => [cmd, args])).toContainEqual(['set_clean_speech', { clean: true }])
  })

  it('while it is off, says nothing of a download and lets a finished one be deleted', async () => {
    // Newer than what the click above still waits for.
    const send = await mirror([settingsAt(2), { slice: 'cleanup', rev: 0, value: { state: 'downloading', value: 40 } }])
    renderWithQuery(<CleanSpeechToggle />)
    expect(screen.queryByText(/40%/)).toBeNull()
    expect(screen.queryByRole('button', { name: 'Delete its model' })).toBeNull()

    await send({ slice: 'cleanup', rev: 3, value: { state: 'ready' } })
    expect(screen.getByRole('button', { name: 'Delete its model' })).toBeEnabled()
    await send(settingsAt(4, { cleanSpeech: true }))
    expect(screen.getByRole('button', { name: 'Delete its model' })).toBeDisabled()
  })
})
