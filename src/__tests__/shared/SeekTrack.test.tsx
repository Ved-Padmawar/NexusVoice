import { describe, it, expect, vi } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import { SeekTrack } from '../../shared/ui/SeekTrack'

describe('SeekTrack', () => {
  it('nudges by five percent with the arrow keys and ignores other keys', () => {
    const onSeek = vi.fn()
    render(<SeekTrack fraction={0.5} onSeek={onSeek} />)
    const slider = screen.getByRole('slider', { name: 'Seek' })

    fireEvent.keyDown(slider, { key: 'ArrowRight' })
    fireEvent.keyDown(slider, { key: 'ArrowLeft' })
    fireEvent.keyDown(slider, { key: 'a' })

    expect(onSeek.mock.calls).toEqual([[0.55], [0.45]])
  })
})
