import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import { ServerSection } from '../../../features/settings/ServerSection'
import { mirror, settingsAt } from '../../utils'

const mockInvoke = vi.mocked(invoke)
const address = 'http://gpu:7870'

beforeEach(() => { mockInvoke.mockReset() })

describe('ServerSection', () => {
  it('asks for the server before the first switch, and stays on the form when it refuses', async () => {
    await mirror()
    render(<ServerSection />)
    mockInvoke.mockRejectedValue({ code: 'connection_failed', message: "The server didn't accept that API key." })

    fireEvent.click(screen.getByRole('radio', { name: 'Server' }))
    fireEvent.change(screen.getByLabelText('Address'), { target: { value: address } })
    fireEvent.change(screen.getByLabelText('API key'), { target: { value: 'wrong' } })
    fireEvent.click(screen.getByRole('button', { name: 'Connect' }))

    expect(await screen.findByRole('alert')).toHaveTextContent("didn't accept that API key")
    expect(screen.getByRole('radio', { name: 'This PC' })).toBeChecked()
  })

  it('switches back to a saved server without asking again', async () => {
    const send = await mirror([settingsAt(0, { server: { enabled: false, address } })])
    render(<ServerSection />)
    mockInvoke.mockResolvedValue({ rev: 1 })

    fireEvent.click(screen.getByRole('radio', { name: 'Server' }))
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('set_server_enabled', { enabled: true }))
    await send(settingsAt(1, { server: { enabled: true, address } }))

    expect(screen.queryByRole('dialog')).toBeNull()
    expect(screen.getByRole('radio', { name: 'Server' })).toBeChecked()
  })
})
