import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, renderHook, waitFor } from '@testing-library/react'
import { onlineManager, QueryClientProvider } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { queryClient } from '../../shared/queryClient'
import { queryKeys } from '../../shared/queryKeys'
import { NO_FILTERS, PAGE_SIZE, useDeleteTranscript, useHistoryFeed } from '../../features/history/queries'
import { useDeleteDictionaryEntry, useDictionary, useUpdateDictionary } from '../../features/dictionary/queries'
import type { DictionaryResponse } from '../../shared/bindings'
import type { Transcript } from '../../shared/types'
import { mirror, type Send } from '../utils'
import { revisionOf, setWindowShown } from '../../shared/mirror'

type ToastOptions = { onAutoClose?: () => void; onDismiss?: () => void; action?: { onClick: () => void } }
const toasts = vi.hoisted(() => [] as ToastOptions[])
vi.mock('sonner', () => ({ toast: Object.assign((_: string, options: ToastOptions) => { toasts.push(options) }, { error: vi.fn(), dismiss: vi.fn() }) }))
/** The undo window ran out: the real delete goes ahead. */
const closeUndoToast = () => act(async () => { toasts.at(-1)?.onAutoClose?.() })
const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
const row = (id: number): Transcript => ({ id, content: `Transcript ${id}`, createdAt: `2026-09-02T12:00:${String(id % 60).padStart(2, '0')}Z`, wordCount: 2, durationSeconds: 1, targetApp: null, pinned: false, audioPath: null, sourceName: null, model: null, pending: false, revision: 0 })
const pages = (rows: Transcript[]) => ({ pages: [{ rows }], pageParams: [{ cursorCreatedAt: null, cursorId: null }] })
const ids = (data?: { pages: { rows: Transcript[] }[] }) => data?.pages.flatMap(p => p.rows).map(t => t.id)
/** The feed as it reads at the History revision this window holds. */
const feedKey = () => [...queryKeys.transcripts(NO_FILTERS), revisionOf('history')]
beforeEach(async () => {
  queryClient.clear()
  toasts.length = 0
  await mirror()
  vi.mocked(invoke).mockReset().mockResolvedValue([])
})
afterEach(() => { cleanup(); queryClient.clear(); onlineManager.setOnline(true) })

describe('local Query cache', () => {
  it('only fetches search results when there is a search term', async () => {
    const { result } = renderHook(() => ({ ...useHistoryFeed('hello', NO_FILTERS) }), { wrapper })
    await waitFor(() => expect(result.current.isSuccess).toBe(true))
    expect(invoke).toHaveBeenCalledTimes(1)
    expect(vi.mocked(invoke).mock.calls[0][0]).toBe('search_transcripts')
  })

  it('loads local transcripts while the network is offline', async () => {
    onlineManager.setOnline(false)
    const { result } = renderHook(() => ({ ...useHistoryFeed('', NO_FILTERS) }), { wrapper })
    await waitFor(() => expect(result.current.isSuccess).toBe(true), { timeout: 200 })
    expect(invoke).toHaveBeenCalledTimes(1)
  })

  it('writes the local dictionary while the network is offline', async () => {
    onlineManager.setOnline(false)
    const { result } = renderHook(() => useUpdateDictionary(), { wrapper })
    act(() => result.current.mutate({ term: 'teh', replacement: 'the' }))
    await waitFor(() => expect(result.current.isSuccess).toBe(true), { timeout: 200 })
    expect(invoke).toHaveBeenCalledTimes(1)
  })
})

describe('History revisions', () => {
  let send: Send
  /** Rust committed a write to History at `rev`. */
  const historyAt = (rev: number) => send({ slice: 'history', rev, value: rev })
  /** Answers each feed read in turn; one left undefined stays in flight. */
  const reads = (answers: (Transcript[] | Error | undefined)[]) => {
    let pending: (rows: Transcript[]) => void = () => {}
    vi.mocked(invoke).mockImplementation(() => {
      const answer = answers.shift()
      if (answer === undefined) return new Promise(resolve => { pending = resolve })
      return answer instanceof Error ? Promise.reject(answer) : Promise.resolve(answer)
    })
    return (rows: Transcript[]) => act(async () => { pending(rows) })
  }
  const feedReads = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'get_transcripts').length
  const fullPage = Array.from({ length: PAGE_SIZE }, (_, i) => row(200 - i))

  beforeEach(async () => { send = await mirror() })
  afterEach(() => { act(() => setWindowShown(true)) })

  it('reads every page it had loaded again at a new revision', async () => {
    reads([fullPage, [row(1)], [row(201), ...fullPage.slice(0, -1)], [fullPage.at(-1)!, row(1)]])
    // Read during render, as the feed does.
    const { result } = renderHook(() => {
      const { data, fetchNextPage } = useHistoryFeed('', NO_FILTERS)
      return { pages: data?.pages.length, ids: ids(data), fetchNextPage }
    }, { wrapper })
    await waitFor(() => expect(result.current.pages).toBe(1))
    await act(async () => { await result.current.fetchNextPage() })

    await historyAt(1)

    await waitFor(() => expect(result.current.ids?.[0]).toBe(201))
    expect(result.current.pages).toBe(2)
    expect(result.current.ids?.at(-1)).toBe(1)
  })

  it('drops a read that began before a newer revision, pages still to come included', async () => {
    const finishOlder = reads([fullPage, [row(1)], undefined, fullPage, [row(3)]])
    const { result } = renderHook(() => {
      const { data, fetchNextPage } = useHistoryFeed('', NO_FILTERS)
      return { ids: ids(data), fetchNextPage }
    }, { wrapper })
    await waitFor(() => expect(result.current.ids).toHaveLength(PAGE_SIZE))
    await act(async () => { await result.current.fetchNextPage() })

    await historyAt(1)
    await historyAt(2)
    await waitFor(() => expect(result.current.ids?.at(-1)).toBe(3))
    await finishOlder(fullPage)

    expect(result.current.ids?.at(-1)).toBe(3)
    expect(feedReads()).toBe(5)
  })

  it('reads nothing at new revisions while hidden to the tray', async () => {
    reads([[row(1)]])
    const { result } = renderHook(() => useHistoryFeed('', NO_FILTERS), { wrapper })
    await waitFor(() => expect(ids(result.current.data)).toEqual([1]))
    setWindowShown(false)

    await historyAt(1)
    await historyAt(2)

    expect(feedReads()).toBe(1)
    expect(ids(result.current.data)).toEqual([1])
  })

  it('reads once at the newest revision when shown again', async () => {
    reads([[row(1)], [row(3)]])
    const { result } = renderHook(() => useHistoryFeed('', NO_FILTERS), { wrapper })
    await waitFor(() => expect(ids(result.current.data)).toEqual([1]))
    setWindowShown(false)
    await historyAt(1)
    await historyAt(2)

    act(() => setWindowShown(true))

    await waitFor(() => expect(ids(result.current.data)).toEqual([3]))
    expect(feedReads()).toBe(2)
  })

  it('tries a failed read again, so the change it was for still shows', async () => {
    reads([[row(1)], new Error('database is locked'), [row(2)]])
    const { result } = renderHook(() => useHistoryFeed('', NO_FILTERS), { wrapper })
    await waitFor(() => expect(ids(result.current.data)).toEqual([1]))

    await historyAt(1)

    await waitFor(() => expect(ids(result.current.data)).toEqual([2]))
  })
})

describe('deleting behind Undo', () => {
  it('puts a deleted transcript back and never deletes it when Undo is clicked', async () => {
    queryClient.setQueryData(feedKey(), pages([row(2), row(1)]))
    const { result } = renderHook(() => ({ feed: useHistoryFeed('', NO_FILTERS), del: useDeleteTranscript() }), { wrapper })
    act(() => result.current.del(2))
    expect(ids(result.current.feed.data)).toEqual([1])
    // Sonner dismisses the toast after its action runs; that must not delete.
    act(() => { toasts.at(-1)?.action?.onClick(); toasts.at(-1)?.onDismiss?.() })
    expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === 'delete_transcript')).toBe(false)
    expect(ids(result.current.feed.data)).toEqual([2, 1])
  })

  it('puts the newest deleted transcript back on Ctrl+Z and never deletes it', async () => {
    queryClient.setQueryData(feedKey(), pages([row(2), row(1)]))
    const { result } = renderHook(() => ({ feed: useHistoryFeed('', NO_FILTERS), del: useDeleteTranscript() }), { wrapper })
    act(() => result.current.del(2))
    act(() => { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true })) })
    act(() => toasts.at(-1)?.onDismiss?.())
    expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === 'delete_transcript')).toBe(false)
    expect(ids(result.current.feed.data)).toEqual([2, 1])
  })

  it('leaves Ctrl+Z to a focused text field and keeps the delete pending', async () => {
    // Ids of its own: a committed delete stays hidden for the session.
    queryClient.setQueryData(feedKey(), pages([row(6), row(5)]))
    const { result } = renderHook(() => ({ feed: useHistoryFeed('', NO_FILTERS), del: useDeleteTranscript() }), { wrapper })
    act(() => result.current.del(6))
    const input = document.body.appendChild(document.createElement('input'))
    act(() => { input.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true })) })
    input.remove()
    expect(ids(result.current.feed.data)).toEqual([5])
    await closeUndoToast()
    expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === 'delete_transcript')).toBe(true)
  })

  it('keeps a pending delete hidden when a refetch returns it, and gone once it commits', async () => {
    queryClient.setQueryData(feedKey(), pages([row(3), row(2), row(1)]))
    // The database still holds both rows until their undo windows close.
    vi.mocked(invoke).mockImplementation((cmd) => Promise.resolve(cmd === 'delete_transcript' ? undefined : [row(3), row(2), row(1)]))
    const { result } = renderHook(() => ({ feed: useHistoryFeed('', NO_FILTERS), del: useDeleteTranscript() }), { wrapper })
    act(() => { result.current.del(2); result.current.del(1) })
    const [deleteTwo, deleteOne] = [...toasts]
    act(() => deleteOne.action?.onClick())
    await act(async () => { await result.current.feed.refetch() })
    expect(ids(result.current.feed.data)).toEqual([3, 1])

    vi.mocked(invoke).mockImplementation((cmd) => Promise.resolve(cmd === 'delete_transcript' ? undefined : [row(3), row(1)]))
    await act(async () => { deleteTwo.onAutoClose?.() })
    await waitFor(() => expect(ids(result.current.feed.data)).toEqual([3, 1]))
  })

  it('keeps a deleted transcript hidden when History reopens on the list cached before the delete', async () => {
    queryClient.setQueryData(feedKey(), pages([row(8), row(7)]))
    const { result } = renderHook(() => useDeleteTranscript(), { wrapper })
    const feed = renderHook(() => useHistoryFeed('', NO_FILTERS), { wrapper })
    act(() => result.current(8))
    feed.unmount()
    await closeUndoToast()
    expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === 'delete_transcript')).toBe(true)

    const reopened = renderHook(() => useHistoryFeed('', NO_FILTERS), { wrapper })
    expect(ids(reopened.result.current.data)).toEqual([7])
  })

  it('keeps a pending dictionary delete hidden when Rust sends the list again', async () => {
    const entry = (id: number): DictionaryResponse => ({ id, term: `term ${id}`, replacement: `fix ${id}`, hits: 0, createdAt: '2026-09-02T12:00:00Z', learned: false })
    const send = await mirror([{ slice: 'dictionary', rev: 0, value: [entry(1), entry(2)] }])
    const { result } = renderHook(() => ({ list: useDictionary(), del: useDeleteDictionaryEntry() }), { wrapper })
    act(() => result.current.del(entry(2)))
    // A dictation counted a hit before the delete went out.
    await send({ slice: 'dictionary', rev: 1, value: [entry(1), { ...entry(2), hits: 1 }] })
    expect(result.current.list.map(e => e.id)).toEqual([1])
  })
})

describe('saves', () => {
  it('settles a dictionary save only once the list shows it', async () => {
    const send = await mirror()
    vi.mocked(invoke).mockImplementation(cmd => Promise.resolve(cmd === 'update_dictionary' ? { rev: 1 } : null))
    const { result } = renderHook(() => ({ list: useDictionary(), update: useUpdateDictionary() }), { wrapper })
    let settled = false
    await act(async () => { void result.current.update.mutateAsync({ term: 'teh', replacement: 'the' }).then(() => { settled = true }) })
    expect(settled).toBe(false)
    await send({ slice: 'dictionary', rev: 1, value: [{ id: 1, term: 'teh', replacement: 'the', hits: 0, createdAt: '2026-09-02T12:00:00Z', learned: false }] })
    await waitFor(() => expect(settled).toBe(true))
    expect(result.current.list).toHaveLength(1)
  })
})
