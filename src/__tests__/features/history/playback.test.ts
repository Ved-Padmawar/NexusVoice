import { expect, it, vi } from 'vitest'
import { toast } from 'sonner'
import { stopIfPlaying, toggle, usePlayback } from '../../../features/history/playback'

vi.mock('sonner', () => ({ toast: { error: vi.fn() } }))
vi.mock('@tauri-apps/api/core', () => ({ convertFileSrc: (path: string) => path }))

it('ignores a superseded play rejection and reports a failure for the current file once', async () => {
  const players: FakeAudio[] = []
  class FakeAudio extends EventTarget {
    rejectPlay: (error: Error) => void = () => {}
    paused = true
    src = ''
    constructor() {
      super()
      players.push(this)
    }
    play() {
      this.paused = false
      return new Promise<void>((_, reject) => { this.rejectPlay = reject })
    }
    pause() { this.paused = true }
    removeAttribute() {}
  }
  vi.stubGlobal('Audio', FakeAudio)
  vi.stubGlobal('fetch', async () => new Response('audio'))
  vi.stubGlobal('URL', { createObjectURL: () => 'blob:audio', revokeObjectURL: () => {} })
  try {
    toggle(1, 'first.wav')
    await vi.waitFor(() => expect(players[0].paused).toBe(false))
    toggle(2, 'second.wav')
    await vi.waitFor(() => expect(players[1].paused).toBe(false))
    players[0].rejectPlay(new Error('superseded'))
    players[0].dispatchEvent(new Event('error'))
    await new Promise(resolve => setTimeout(resolve))
    expect(usePlayback.getState().id).toBe(2)
    expect(toast.error).not.toHaveBeenCalled()

    players[1].rejectPlay(new Error('unreadable'))
    await vi.waitFor(() => expect(usePlayback.getState().id).toBeNull())
    players[1].dispatchEvent(new Event('error'))
    expect(toast.error).toHaveBeenCalledExactlyOnceWith('Could not play the saved audio.')
  } finally {
    stopIfPlaying(2)
    vi.unstubAllGlobals()
  }
})
