import { describe, it, expect, vi, beforeEach } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { useAppStore } from '../../../app/store/useAppStore'
import { queryClient } from '../../../shared/queryClient'
import { queryKeys } from '../../../shared/queryKeys'
import { revisionOf } from '../../../shared/mirror'
import { NO_FILTERS } from '../../../features/history/queries'
import type { Transcript } from '../../../shared/types'

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }))
vi.mock('sonner', () => ({ toast: { error: vi.fn(), success: vi.fn() } }))

const mockInvoke = vi.mocked(invoke)

const page = (start: number, count: number) =>
  Array.from({ length: count }, (_, i) => ({
    id: start + i + 1,
    content: `t${start + i}`,
    wordCount: 1,
    durationSeconds: null,
    targetApp: null,
    createdAt: `2026-01-01T00:00:${String(start + i + 1).padStart(2, '0')}`,
  }))

const feedRows = () =>
  queryClient.getQueryData<{ pages: { rows: Transcript[] }[] }>([...queryKeys.transcripts(NO_FILTERS), revisionOf('history')])
    ?.pages.flatMap(page => page.rows) ?? []

beforeEach(() => {
  mockInvoke.mockReset()
  queryClient.clear()
  useAppStore.setState({ starting: false })
})

describe('useAppStore — startup', () => {
  it('coalesces concurrent starts and waits for initial data before revealing the page', async () => {
    let finishTranscripts!: (value: never[]) => void
    mockInvoke.mockImplementation(cmd => cmd === 'get_transcripts'
      ? new Promise(resolve => { finishTranscripts = resolve })
      : Promise.resolve([]))
    useAppStore.setState({ starting: true })
    const first = useAppStore.getState().startup()
    const second = useAppStore.getState().startup()
    expect(first).toBe(second)
    await vi.waitFor(() => expect(finishTranscripts).toBeTypeOf('function'))
    expect(useAppStore.getState().starting).toBe(true)
    for (const command of ['wait_for_app_ready', 'get_transcripts', 'get_usage_stats', 'get_daily_words', 'get_model_catalog', 'get_languages']) {
      expect(mockInvoke.mock.calls.filter(([cmd]) => cmd === command)).toHaveLength(1)
    }
    finishTranscripts([])
    await first
    expect(useAppStore.getState().starting).toBe(false)
  })

  it('shows the pages when the database is unavailable, and loads them on a retry', async () => {
    mockInvoke.mockResolvedValue([]).mockRejectedValueOnce({ code: 'database_unavailable', message: 'database locked' })
    await useAppStore.getState().startup()
    expect(useAppStore.getState().starting).toBe(false)

    const transcripts = page(0, 2)
    mockInvoke.mockImplementation(cmd => Promise.resolve(cmd === 'get_transcripts' ? transcripts : []))
    await useAppStore.getState().startup()

    expect(mockInvoke.mock.calls.filter(([cmd]) => cmd === 'wait_for_app_ready')).toHaveLength(2)
    expect(feedRows()).toEqual(transcripts)
  })
})
