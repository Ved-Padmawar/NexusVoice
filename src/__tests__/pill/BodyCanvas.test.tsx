import { render } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { BodyCanvas } from '../../pill/BodyCanvas'
import { BODIES } from '../../pill/voices'

afterEach(() => { vi.restoreAllMocks(); vi.useRealTimers() })

it('stops drawing once an idle pill has settled, and draws again when it listens', () => {
  vi.useFakeTimers()
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ scale() {} } as never)
  const draw = vi.spyOn(BODIES, 'liquid').mockImplementation(() => {})
  const body = (mode: 'idle' | 'recording') => (
    <BodyCanvas voice="liquid" width={32} height={32} mode={mode} levelsRef={{ current: [] }} accent="1,2,3" />
  )
  const view = render(body('idle'))
  vi.advanceTimersByTime(1000)
  expect(draw.mock.calls.length).toBeGreaterThan(30)

  vi.advanceTimersByTime(2000)
  draw.mockClear()
  vi.advanceTimersByTime(1000)
  expect(draw).not.toHaveBeenCalled()

  view.rerender(body('recording'))
  vi.advanceTimersByTime(5000)
  expect(draw.mock.calls.length).toBeGreaterThan(200)
})
