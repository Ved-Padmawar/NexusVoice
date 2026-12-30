import { Fragment, memo, useState, useRef, useEffect, useCallback, useMemo, type RefObject } from 'react'
import {
  BracketsCurlyIcon,
  ExportIcon, FileAudioIcon, FileTextIcon, KeyboardIcon, MagnifyingGlassIcon, MicrophoneIcon,
  PushPinIcon, TrashIcon, WarningCircleIcon, WaveformIcon,
} from '@phosphor-icons/react'
import { toast } from 'sonner'
import { shallow } from 'zustand/shallow'
import { commands, type ExportFormat } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import {
  useHistoryFeed,
  useStats,
  hiddenForUndo,
  useDeleteTranscript,
  NO_FILTERS,
  PAGE_SIZE,
} from './queries'
import { isFiltered, isNarrowed, type TranscriptFilters } from '../../shared/queryKeys'
import { useSlice } from '../../shared/mirror'
import { useOpenSettings } from '../../app/useOpenSettings'
import { cn, fmtTime, localDateKey, parseSqliteDate, plural } from '../../shared/utils'
import { Button } from '../../shared/ui/Button'
import { IconButton } from '../../shared/ui/IconButton'
import { HotkeyKeys } from '../../shared/ui/Kbd'
import { MenuItem, Popover } from '../../shared/ui/Popover'
import { CopyButton } from '../../shared/ui/CopyButton'
import { SearchInput } from '../../shared/ui/SearchInput'
import { SectionState } from '../../shared/ui/SectionState'
import { AudioPlayer } from './AudioPlayer'
import { ImportControls } from './ImportFlow'
import { FilterChip, FilterDropdown } from './HistoryFilters'
import { useHasJob } from './jobs'
import { HiddenJobs, RowJob } from './JobControls'
import { PinButton, RetranscribeButton } from './RowActions'
import { StatsHero } from './StatsHero'
import type { Transcript } from '../../shared/types'

function FeedSkeleton() {
  return (
    <div className="flex flex-col gap-5 py-4">
      {[0, 1, 2, 3].map(i => (
        <div key={i} className="grid grid-cols-[84px_1fr] gap-x-5">
          <div className="h-5 w-16 animate-pulse rounded bg-surface" />
          <div className="flex flex-col gap-2">
            <div className="h-3.5 w-full animate-pulse rounded bg-surface" />
            <div className="h-3.5 w-3/4 animate-pulse rounded bg-surface" />
          </div>
        </div>
      ))}
    </div>
  )
}

/** Exports what the search box and filters ask for, without waiting on the debounce. */
function ExportButton({ typedRef, filters }: { typedRef: RefObject<string>; filters: TranscriptFilters }) {
  const [open, setOpen] = useState(false)
  const [exporting, setExporting] = useState(false)
  const anchorRef = useRef<HTMLButtonElement>(null)

  const doExport = async (format: ExportFormat) => {
    setOpen(false)
    setExporting(true)
    try {
      const exported = await commands.exportTranscripts({
        query: typedRef.current.trim(), ...filters, exclude: hiddenForUndo(), format,
      })
      if (!exported) {
        toast.info('Nothing to export')
        return
      }
      toast.success(`Exported ${plural(exported.count, 'dictation')}`, {
        description: exported.path,
        action: { label: 'Show in folder', onClick: () => void commands.revealInFolder(exported.path).catch(e => toastError(e, 'Could not open the folder')) },
      })
    } catch (e) {
      toastError(e, 'Export failed')
    } finally {
      setExporting(false)
    }
  }

  return (
    <>
      <IconButton
        ref={anchorRef}
        tone="outlined"
        size="lg"
        aria-label="Export"
        aria-haspopup="menu"
        aria-expanded={open}
        data-tip="Export"
        data-tip-pos="bottom"
        data-tip-align="end"
        disabled={exporting}
        onClick={() => setOpen(o => !o)}
      >
        <ExportIcon size={14} weight="bold" />
      </IconButton>
      <Popover open={open} onOpenChange={setOpen} anchorRef={anchorRef} placement="bottom-end" className="min-w-44">
        <MenuItem onClick={() => doExport('txt')}>
          <FileTextIcon size={16} weight="bold" className="text-muted" />Plain text<span className="ml-auto font-mono text-xs text-muted">.txt</span>
        </MenuItem>
        <MenuItem onClick={() => doExport('json')}>
          <BracketsCurlyIcon size={16} weight="bold" className="text-muted" />JSON<span className="ml-auto font-mono text-xs text-muted">.json</span>
        </MenuItem>
      </Popover>
    </>
  )
}

/** Owns the typed text, so a keystroke re-renders only this box, not the feed.
 *  `typedRef` mirrors it, undebounced. */
function SearchBox({ onSearch, typedRef }: { onSearch: (term: string) => void; typedRef: RefObject<string> }) {
  const [query, setQuery] = useState('')

  useEffect(() => {
    const id = setTimeout(() => onSearch(query.trim()), 300)
    return () => clearTimeout(id)
  }, [query, onSearch])

  return (
    <SearchInput
      value={query}
      onChange={text => {
        typedRef.current = text
        setQuery(text)
      }}
      placeholder="Search transcripts…"
      aria-label="Search transcripts"
      wrapperClassName="w-56"
    />
  )
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' })
const dayFmt = new Intl.DateTimeFormat(undefined, { weekday: 'long', month: 'short', day: 'numeric' })
const dayYearFmt = new Intl.DateTimeFormat(undefined, { weekday: 'long', month: 'short', day: 'numeric', year: 'numeric' })

function dayLabel(date: Date) {
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(date).setHours(0, 0, 0, 0)) / 86_400_000)
  if (days === 0) return 'Today'
  if (days === 1) return 'Yesterday'
  return (date.getFullYear() === new Date().getFullYear() ? dayFmt : dayYearFmt).format(date)
}

function splitClock(date: Date) {
  const parts = timeFmt.formatToParts(date)
  const meridiem = parts.find(p => p.type === 'dayPeriod')?.value
  const clock = parts.filter(p => p.type !== 'dayPeriod').map(p => p.value).join('').trim()
  return { clock, meridiem }
}

type DayGroup = { key: string; label: string; items: Transcript[] }

function groupByDay(items: Transcript[]) {
  const groups: DayGroup[] = []
  for (const item of items) {
    const date = parseSqliteDate(item.createdAt)
    const key = localDateKey(date)
    const last = groups.at(-1)
    if (last?.key === key) last.items.push(item)
    // Keyed by day, not first row, so a new row doesn't remount the day.
    else groups.push({ key, label: dayLabel(date), items: [item] })
  }
  return groups
}

/** The last entry whose audio the limit still keeps, when older ones lost theirs. */
function audioBoundary(rows: Transcript[], keep: number, more: boolean): number | null {
  const kept = rows.filter(row => row.audioPath && !row.pinned)
  if (keep === 0 || kept.length !== keep) return null
  const last = kept[keep - 1]
  const older = rows.slice(rows.indexOf(last) + 1)
  return more || older.some(row => !row.audioPath) ? last.id : null
}

/** Where the saved-audio limit falls in the feed. */
function AudioBoundary({ keep, onChange }: { keep: number; onChange: () => void }) {
  return (
    <li className="flex items-center gap-3 py-2 pl-26 text-xs text-muted">
      <span className="h-px w-6 bg-line-soft" />
      <WaveformIcon size={13} weight="bold" />
      <span>Audio is kept for your last {keep === 1 ? 'entry' : `${keep} entries`} and anything pinned. Older ones keep their text.</span>
      <button type="button" onClick={onChange} className="cursor-pointer font-semibold text-accent-ink hover:underline">Change</button>
      <span className="h-px flex-1 bg-line-soft" />
    </li>
  )
}

/** Off screen, a row past the first page skips layout and paint, so a long
 *  history costs little more than a short one. The first page has none of it: a
 *  row starts at a guessed height, which would shift what is on screen. It also
 *  clips the row to its box, so not while its tooltips show. */
const SKIP_OFFSCREEN = '[contain-intrinsic-size:auto_84px] [content-visibility:auto] focus-within:[content-visibility:visible] hover:[content-visibility:visible]'

const ROW = "group relative grid grid-cols-[84px_minmax(0,1fr)_124px] gap-x-5 py-4 not-first:before:absolute not-first:before:top-0 not-first:before:right-0 not-first:before:left-26 not-first:before:h-px not-first:before:bg-line-soft not-first:before:content-['']"

const NONE_SHOWN: ReadonlySet<number> = new Set()

const TranscriptRow = memo(function TranscriptRow({ item, later, onDelete }: { item: Transcript; later: boolean; onDelete: (id: number) => void }) {
  const { clock, meridiem } = splitClock(parseSqliteDate(item.createdAt))
  // A pending import is busy before its job shows in the list too.
  const busy = useHasJob(item.id) || item.pending
  // A dictation that failed to transcribe keeps only its audio.
  const untranscribed = !item.pending && item.content === ''
  const parts = [
    item.sourceName
      ? (
        <span key="source" className="inline-flex items-center gap-1 font-semibold text-fg-2">
          <FileAudioIcon size={12} weight="bold" /><span className="max-w-56 truncate">{item.sourceName}</span>
        </span>
      )
      : <span key="source" className="font-semibold text-fg-2">{item.targetApp ?? 'Clipboard'}</span>,
    !item.pending && !untranscribed && <span key="words">{plural(item.wordCount, 'word')}</span>,
    !item.audioPath && item.durationSeconds != null && <span key="seconds">{fmtTime(Math.round(item.durationSeconds))}</span>,
    item.pinned && (
      <span key="pinned" className="inline-flex items-center gap-1 font-semibold text-accent-ink">
        <PushPinIcon size={11} weight="fill" />Pinned
      </span>
    ),
  ].filter(Boolean)
  return (
    <li className={cn(ROW, later && SKIP_OFFSCREEN)}>
      <p className="text-xl leading-tight font-bold tracking-tight text-fg tabular-nums">
        {clock}{meridiem && <small className="ml-0.5 text-xs font-semibold tracking-normal text-muted">{meridiem}</small>}
      </p>
      <div className="min-w-0">
        {item.pending ? (
          // No text yet to take the shape of: three lines, as a guess.
          <div aria-hidden="true" className="flex h-[4.875em] flex-col justify-center gap-2.5 text-[14.5px]">
            <div className="h-3.5 w-full animate-pulse rounded bg-surface" />
            <div className="h-3.5 w-full animate-pulse rounded bg-surface" />
            <div className="h-3.5 w-2/3 animate-pulse rounded bg-surface" />
          </div>
        ) : (
          <p className="text-[14.5px] leading-relaxed text-pretty text-fg-2">
            <span aria-busy={busy} className={cn('text-skeleton', busy && 'animate-pulse', untranscribed && 'text-muted')}>
              {untranscribed ? `Couldn't transcribe this.${item.audioPath ? ' Re-transcribe it to try again.' : ''}` : item.content}
            </span>
          </p>
        )}
        <div className="mt-1.5 flex min-h-6 items-center gap-2.5 text-xs text-muted tabular-nums">
          <span className="flex min-w-0 items-center gap-1.5">
            {parts.map((part, i) => <Fragment key={i}>{i > 0 && <span className="text-line">·</span>}{part}</Fragment>)}
          </span>
          {busy
            ? <RowJob id={item.id} />
            : item.audioPath && (
              <>
                <span className="h-3.5 w-px bg-line-soft" />
                <AudioPlayer id={item.id} path={item.audioPath} seconds={item.durationSeconds} />
              </>
            )}
        </div>
      </div>
      <div className="-mt-1 -mr-2 flex justify-self-end gap-0.5 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100 has-aria-expanded:opacity-100">
        {!busy && !untranscribed && <CopyButton text={item.content} />}
        {!busy && item.audioPath && <RetranscribeButton id={item.id} />}
        {item.audioPath && <PinButton id={item.id} pinned={item.pinned} />}
        <IconButton tone="danger" aria-label="Delete" onClick={() => onDelete(item.id)}>
          <TrashIcon size={15} weight="bold" />
        </IconButton>
      </div>
    </li>
  )
  // Each read of History returns new objects for rows that didn't change.
}, (a, b) => a.later === b.later && a.onDelete === b.onDelete && shallow(a.item, b.item))

type EmptyFeedProps = { searching: boolean; narrowed: boolean; hotkey: string | null; onClearFilters: () => void }

/** The empty feed says why it is empty: a search, a filter, or no dictations yet. */
function EmptyFeed({ searching, narrowed, hotkey, onClearFilters }: EmptyFeedProps) {
  const hint = searching
    ? narrowed ? 'Try different keywords or wider filters.' : 'Try different keywords or check your spelling.'
    : 'Try a wider date range or another app.'
  return (
    <div className="flex flex-col items-center gap-3 px-6 py-14 text-center">
      <span className="grid size-14 place-items-center rounded-full bg-accent-soft text-accent-ink">
        {searching || narrowed ? <MagnifyingGlassIcon size={24} /> : <MicrophoneIcon size={24} weight="duotone" />}
      </span>
      <p className="text-md font-semibold text-fg">
        {searching ? 'No results found' : narrowed ? 'Nothing matches these filters' : 'Your first dictation lands here'}
      </p>
      <p className="max-w-64 text-sm text-muted text-balance">
        {searching || narrowed ? hint : <>Hold {hotkey ? <HotkeyKeys keys={hotkey.split('+')} /> : 'your hotkey'} in any text box, speak, and let go.</>}
      </p>
      {narrowed && <Button size="sm" variant="outline" onClick={onClearFilters}>Clear filters</Button>}
    </div>
  )
}

export function Dashboard() {
  const keys = useSlice('settings', settings => settings.hotkeys.pushToTalk)
  const missingHotkey = keys === null
  const openSettings = useOpenSettings()
  const [searchTerm, setSearchTerm] = useState('')
  const typedRef = useRef('')
  const [filters, setFilters] = useState<TranscriptFilters>(NO_FILTERS)
  const observerRef = useRef<IntersectionObserver | null>(null)

  const isSearchMode = searchTerm.length > 0
  const active = useHistoryFeed(searchTerm, filters)
  const stats = useStats()
  const deleteTranscript = useDeleteTranscript()
  // Both read the same database: when both fail, one error says it once.
  const bothFailed = stats.status === 'error' && stats.data == null && active.status === 'error'
  const retryFeed = bothFailed
    ? () => { void stats.refetch(); void active.refetch() }
    : active.refetch

  const { fetchNextPage, hasNextPage, isFetchingNextPage, isFetching } = active
  const keep = useSlice('settings', settings => (settings.savedAudio.enabled ? settings.savedAudio.keep : 0))
  // Only an unfiltered feed shows where the audio limit falls.
  const wholeFeed = !isSearchMode && !isFiltered(filters)
  const { groups, boundaryId, seen, firstPage } = useMemo(() => {
    const rows = active.data?.pages.flatMap(page => page.rows) ?? []
    const seen = new Set<number>()
    const unique: Transcript[] = []
    for (const row of rows) {
      if (!seen.has(row.id)) {
        seen.add(row.id)
        unique.push(row)
      }
    }
    return {
      groups: groupByDay(unique),
      boundaryId: wholeFeed ? audioBoundary(unique, keep, hasNextPage) : null,
      seen,
      firstPage: new Set(unique.slice(0, PAGE_SIZE).map(row => row.id)),
    }
  }, [active.data, keep, wholeFeed, hasNextPage])
  // A feed error shows its message instead of the rows.
  const shown = active.status === 'success' ? seen : NONE_SHOWN
  const canFetchNext = hasNextPage && !isFetching
  // A ref callback, not an effect: the sentinel mounts only after the feed's
  // skeleton is replaced, which changes no effect dependency — an effect would
  // read a null ref and never re-run.
  const sentinelRef = useCallback((node: HTMLDivElement | null) => {
    observerRef.current?.disconnect()
    if (!node || !canFetchNext) return
    observerRef.current = new IntersectionObserver(
      // Never cancels a reread in flight: the next page would join the old pages.
      (entries) => { if (entries[0].isIntersecting) void fetchNextPage({ cancelRefetch: false }) },
      { threshold: 0.1 }
    )
    observerRef.current.observe(node)
  }, [canFetchNext, fetchNextPage])

  useEffect(() => () => observerRef.current?.disconnect(), [])

  return (
    <div data-no-topbar-fade className="page-scroll min-h-0 overflow-y-auto overscroll-none px-7 pb-8 before:block before:h-3 before:content-['']">
      {missingHotkey && (
        <div className="mb-4 flex items-center gap-3 rounded-xl bg-warning-soft py-2.5 pr-2.5 pl-4 text-sm text-fg ring-1 ring-inset ring-warning/30">
          <WarningCircleIcon size={18} weight="fill" className="shrink-0 text-warning" />
          <span className="flex-1">No hotkey set. NexusVoice can't hear you until a hotkey is set.</span>
          <Button size="sm" variant="primary" onClick={() => openSettings('recording', 'Recording')}>
            <KeyboardIcon size={14} weight="bold" />Set a hotkey
          </Button>
        </div>
      )}

      {!bothFailed && <StatsHero stats={stats} keys={keys} />}

      <div className={bothFailed ? undefined : 'mt-7'}>
        {/* The scroll box has no top padding (a spacer above stands in): sticky
            pins against the padding edge, which would leave rows showing above. */}
        <div className="sticky top-0 z-10 -mx-2 flex items-center gap-2.5 bg-bg px-2 py-2.5">
          <h2 className="text-md font-semibold tracking-tight text-fg">Recent dictations</h2>
          {isFiltered(filters) && <FilterChip filters={filters} onClear={() => setFilters(NO_FILTERS)} />}
          <HiddenJobs shown={shown} />
          <div className="ml-auto flex items-center gap-1.5">
            <SearchBox onSearch={setSearchTerm} typedRef={typedRef} />
            <FilterDropdown filters={filters} onChange={setFilters} />
            <ImportControls />
            <ExportButton typedRef={typedRef} filters={filters} />
          </div>
        </div>

        <SectionState
          status={active.status}
          error={active.error?.message}
          onRetry={retryFeed}
          skeleton={<FeedSkeleton />}
        >
          {groups.length === 0 ? (
            <EmptyFeed searching={isSearchMode} narrowed={isNarrowed(filters)} hotkey={keys} onClearFilters={() => setFilters(NO_FILTERS)} />
          ) : (
            <div className="flex flex-col">
              {groups.map(group => (
                <section key={group.key} className="mt-2">
                  <h3 className="flex items-center gap-2 py-2 text-xs font-semibold text-fg-2">
                    {group.label}
                    <span className="font-normal text-muted">{plural(group.items.length, 'dictation')}</span>
                    <span className="h-px flex-1 bg-line-soft" />
                  </h3>
                  <ol>
                    {group.items.map(item => (
                      <Fragment key={item.id}>
                        <TranscriptRow item={item} later={!firstPage.has(item.id)} onDelete={deleteTranscript} />
                        {item.id === boundaryId && (
                          <AudioBoundary keep={keep} onChange={() => openSettings('recording', 'Saved audio')} />
                        )}
                      </Fragment>
                    ))}
                  </ol>
                </section>
              ))}

              {/* Infinite scroll sentinel — pages the feed and search alike. */}
              {hasNextPage && (
                <div ref={sentinelRef} className="grid h-14 place-items-center">
                  {isFetchingNextPage && (
                    <span className="size-4 animate-[spin_0.65s_linear_infinite] rounded-full border-2 border-line border-t-accent" />
                  )}
                </div>
              )}
            </div>
          )}
        </SectionState>
      </div>
    </div>
  )
}
