import { act, fireEvent, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { bootstrapMirror } from '../../app/mirrorBootstrap'
import { PillRecovery } from '../../pill/PillRecovery'

afterEach(() => { vi.restoreAllMocks(); document.body.innerHTML = '' })

it('offers the pill window its small recovery button when the pill crashes', async () => {
  // React logs caught render errors; silence it so the run stays readable.
  vi.spyOn(console, 'error').mockImplementation(() => {})
  vi.mocked(invoke).mockResolvedValue({ rev: 0, patches: [] })
  document.body.innerHTML = '<div id="root"></div>'
  let broken = true
  const Pill = () => {
    if (broken) throw new Error('kaboom')
    return <p>the pill</p>
  }
  await act(async () => {
    bootstrapMirror([], () => <Pill />, { fallback: (message, retry) => <PillRecovery message={message} retry={retry} /> })
  })

  broken = false
  fireEvent.click(screen.getByRole('button', { name: /try again/i }))
  expect(screen.getByText('the pill')).toBeInTheDocument()
})
