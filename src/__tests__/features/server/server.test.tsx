import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { invoke } from '@tauri-apps/api/core'
import type { Link, SavedServer_Serialize } from '../../../shared/bindings'
import { ServerModal } from '../../../features/server/ServerModal'
import { ServerUnreachable } from '../../../features/server/TranscribeOn'
import { ModelsPage } from '../../../features/settings/ModelsPage'
import { mirror, renderWithQuery, settingsAt, type PatchAt } from '../../utils'

const mockInvoke = vi.mocked(invoke)
const address = 'http://gpu:7870'
const saved: SavedServer_Serialize[] = [
  { id: 1, name: 'Gaming PC', icon: 'desktop', address, hasKey: true, model: null },
  { id: 2, name: 'Office PC', icon: 'server', address: 'http://office:7870', hasKey: false, model: null },
]

const linkAt = (rev: number, id: number, link: Link): PatchAt =>
  ({ slice: 'server', rev, value: { id, link, selected: null, models: [], downloads: [] } })

const openModal = () => render(<ServerModal open onClose={() => {}} />)

beforeEach(() => { mockInvoke.mockReset() })

describe('server settings', () => {
  it('asks for the first server at once, and stays on the form when it refuses', async () => {
    await mirror()
    openModal()
    mockInvoke.mockRejectedValue({ code: 'connection_failed', message: 'That computer asks for an API key.' })

    fireEvent.change(screen.getByLabelText('Address'), { target: { value: address } })
    fireEvent.click(screen.getByRole('button', { name: 'Icon' }))
    fireEvent.click(screen.getByRole('option', { name: 'Laptop' }))
    fireEvent.click(screen.getByRole('button', { name: 'Connect' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('asks for an API key')
    expect(screen.getByLabelText('Address')).toHaveValue(address)
    expect(screen.getByRole('button', { name: 'Icon' })).toHaveTextContent('Laptop')
  })

  it('does not show the last server’s connection as the newly chosen one’s', async () => {
    await mirror([settingsAt(0, { server: { using: 2, saved } }), linkAt(0, 1, { kind: 'offline', message: 'Gone.' })])
    mockInvoke.mockImplementation(cmd => Promise.resolve(cmd === 'get_model_catalog' ? [] : null))
    renderWithQuery(<ModelsPage />)

    expect(await screen.findByRole('button', { name: 'Transcribe on' })).toHaveTextContent('Office PC')
    expect(screen.getByRole('status')).toHaveTextContent('Connecting to Office PC')
  })

  it('says why a server is out of reach and goes back to this PC in one click', async () => {
    await mirror([settingsAt(0, { server: { using: 1, saved } }), linkAt(0, 1, { kind: 'offline', message: 'It is asleep.' })])
    render(<ServerUnreachable onSettings={() => {}} />)
    mockInvoke.mockResolvedValue({ rev: 0 })

    expect(screen.getByText(/It is asleep/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Use This PC' }))
    await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('use_server', { id: null }))
  })

  it('keeps the key hidden until asked for, and asks before replacing it', async () => {
    await mirror([
      settingsAt(0, { host: { enabled: true, requireKey: true } }),
      { slice: 'host', rev: 0, value: { kind: 'on', address, apiKey: 'secret' } },
    ])
    openModal()

    expect(screen.queryByText('secret')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Show API key' }))
    expect(screen.getByText('secret')).toBeInTheDocument()

    mockInvoke.mockResolvedValue(null)
    fireEvent.click(screen.getByRole('button', { name: 'Make a new key' }))
    expect(mockInvoke).not.toHaveBeenCalledWith('renew_host_key')
    fireEvent.click(screen.getByRole('button', { name: 'New key' }))
    expect(mockInvoke).toHaveBeenCalledWith('renew_host_key')
  })
})
