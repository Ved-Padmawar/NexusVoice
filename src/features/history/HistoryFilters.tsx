import { useRef, useState, type MouseEvent } from 'react'
import { ArrowCounterClockwiseIcon, CalendarBlankIcon, CaretLeftIcon, CaretRightIcon, FunnelSimpleIcon, XIcon } from '@phosphor-icons/react'
import { Button } from '../../shared/ui/Button'
import { Chip } from '../../shared/ui/Chip'
import { IconButton } from '../../shared/ui/IconButton'
import { Popover } from '../../shared/ui/Popover'
import { Segmented } from '../../shared/ui/Segmented'
import { Select } from '../../shared/ui/Select'
import { cn, localDateKey as toIso } from '../../shared/utils'
import { isFiltered, type TranscriptFilters } from '../../shared/queryKeys'
import { NO_FILTERS, useHistoryApps } from './queries'

type DateMode = 'range' | 'on'
type DateKey = 'from' | 'to' | 'on'
type Dates = Record<DateKey, string>

const fromIso = (s: string) => { const [y, m, d] = s.split('-').map(Number); return new Date(y, m - 1, d) }
const dateFmt = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric' })
const monthFmt = new Intl.DateTimeFormat('en-US', { month: 'long', year: 'numeric' })
const WEEKDAYS = ['Su', 'Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa']

type CalendarProps = {
  today: string
  view: Date
  onView: (view: Date) => void
  picked: string
  /** A band between the range's ends, only while choosing From or To. */
  band: { from: string; to: string } | null
  onPick: (value: string) => void
}

function Calendar({ today, view, onView, picked, band, onPick }: CalendarProps) {
  const y = view.getFullYear()
  const m = view.getMonth()
  const lead = new Date(y, m, 1).getDay()
  const shift = (by: number) => onView(new Date(y, m + by, 1))

  return (
    <>
      <div className="mb-2 flex items-center justify-between">
        <IconButton aria-label="Previous month" onClick={() => shift(-1)}><CaretLeftIcon size={14} weight="bold" /></IconButton>
        <b className="text-sm font-semibold">{monthFmt.format(view)}</b>
        <IconButton aria-label="Next month" onClick={() => shift(1)}><CaretRightIcon size={14} weight="bold" /></IconButton>
      </div>
      <div className="grid grid-cols-7 gap-0.5">
        {WEEKDAYS.map(d => (
          <span key={d} className="grid h-6 place-items-center text-xs font-semibold tracking-wider text-muted uppercase">{d}</span>
        ))}
        {Array.from({ length: 42 }, (_, i) => {
          const d = new Date(y, m, 1 - lead + i)
          const v = toIso(d)
          return (
            <button
              key={v}
              type="button"
              // Nothing can be dictated tomorrow.
              disabled={v > today}
              onClick={() => onPick(v)}
              className={cn(
                'grid h-7.5 cursor-pointer place-items-center rounded-[7px] text-xs text-fg transition-colors hover:bg-surface-hover disabled:cursor-default disabled:opacity-35 disabled:hover:bg-transparent',
                d.getMonth() !== m && 'text-muted',
                v === today && 'ring-1 ring-inset ring-line',
                band && v > band.from && v < band.to && 'rounded-none bg-surface',
                v === picked && 'rounded-[7px] bg-accent-soft font-semibold text-accent-ink ring-1 ring-inset ring-accent-line',
              )}
            >
              {d.getDate()}
            </button>
          )
        })}
      </div>
      <div className="mt-2 flex justify-between border-t border-line-soft pt-2">
        <Button variant="ghost" size="xs" onClick={() => onPick('')}>Clear</Button>
        <Button variant="ghost" size="xs" className="text-accent-ink" onClick={() => onPick(toIso(new Date()))}>Today</Button>
      </div>
    </>
  )
}

function DateFieldButton({ value, expanded, onClick }: {
  value: string
  expanded: boolean
  onClick: (event: MouseEvent<HTMLButtonElement>) => void
}) {
  return (
    <button
      type="button"
      aria-expanded={expanded}
      onClick={onClick}
      className="flex h-8 w-full cursor-pointer items-center gap-2 rounded-lg bg-field px-2.5 text-left text-xs ring-1 ring-inset ring-line-soft transition-shadow hover:ring-line"
    >
      <CalendarBlankIcon size={14} weight="bold" className="shrink-0 text-muted" />
      <span className={cn('min-w-0 truncate', value ? 'text-fg' : 'text-muted')}>{value ? dateFmt.format(fromIso(value)) : 'Pick a date'}</span>
    </button>
  )
}

const fieldLabel = 'text-xs font-semibold text-fg-2'

const daysBefore = (today: Date, days: number) => toIso(new Date(today.getFullYear(), today.getMonth(), today.getDate() - days))

/** Quick picks. One row in each mode, so switching never moves what is below. */
const PRESETS: Record<DateMode, { label: string; pick: (today: Date) => Partial<Dates> }[]> = {
  range: [
    { label: '7 days', pick: today => ({ from: daysBefore(today, 6), to: toIso(today) }) },
    { label: '30 days', pick: today => ({ from: daysBefore(today, 29), to: toIso(today) }) },
    { label: 'This month', pick: today => ({ from: toIso(new Date(today.getFullYear(), today.getMonth(), 1)), to: toIso(today) }) },
  ],
  on: [
    { label: 'Today', pick: today => ({ on: toIso(today) }) },
    { label: 'Yesterday', pick: today => ({ on: daysBefore(today, 1) }) },
  ],
}

const FIELDS: Record<DateMode, { key: DateKey; label: string }[]> = {
  range: [{ key: 'from', label: 'From' }, { key: 'to', label: 'To' }],
  on: [{ key: 'on', label: 'On' }],
}

/** The editor's state for applied filters: a range whose ends match is one day. */
function datesOf({ from, to }: TranscriptFilters): { mode: DateMode; dates: Dates } {
  if (from && from === to) return { mode: 'on', dates: { from: '', to: '', on: from } }
  return { mode: 'range', dates: { from: from ?? '', to: to ?? '', on: '' } }
}

type FilterDropdownProps = {
  filters: TranscriptFilters
  onChange: (filters: TranscriptFilters) => void
}

export function FilterDropdown({ filters, onChange }: FilterDropdownProps) {
  const { app: filterApp, sortAsc: filterSortAsc } = filters
  const [open, setOpen] = useState(false)
  const [dateMode, setDateMode] = useState(() => datesOf(filters).mode)
  const [dates, setDates] = useState(() => datesOf(filters).dates)
  const [app, setApp] = useState(filterApp)
  const [sortAsc, setSortAsc] = useState(filterSortAsc)
  const [calField, setCalField] = useState<DateKey | null>(null)
  const [calView, setCalView] = useState(() => new Date())
  // Read on each opening: the panel stays mounted while closed.
  const [today, setToday] = useState(() => new Date())
  const hasActive = isFiltered(filters)
  const apps = useHistoryApps().data ?? []

  const anchorRef = useRef<HTMLButtonElement>(null)
  const bodyRef = useRef<HTMLDivElement>(null)
  const calTrigger = useRef<HTMLButtonElement>(null)

  const handleOpenChange = (next: boolean) => {
    if (next) {
      setToday(new Date())
      const applied = datesOf(filters)
      setDateMode(applied.mode)
      setDates(applied.dates)
      setApp(filterApp)
      setSortAsc(filterSortAsc)
    }
    setCalField(null)
    setOpen(next)
  }

  const toggleField = (key: DateKey) => {
    if (calField === key) { setCalField(null); return }
    const value = dates[key]
    const v = value ? fromIso(value) : today
    setCalView(new Date(v.getFullYear(), v.getMonth(), 1))
    setCalField(key)
  }

  const pickDate = (value: string) => {
    if (!calField) return
    const next = { ...dates, [calField]: value }
    // Keep the range ordered: picking one end past the other swaps them, so neither is lost.
    if (calField !== 'on' && next.from && next.to && next.from > next.to) {
      [next.from, next.to] = [next.to, next.from]
    }
    setDates(next)
    setCalField(null)
  }

  const apply = () => {
    // Only the visible mode counts, so a cleared day can't fall back to a hidden range.
    const [from, to] = dateMode === 'on' ? [dates.on, dates.on] : [dates.from, dates.to]
    onChange({ from: from || null, to: to || null, app, sortAsc })
    handleOpenChange(false)
  }
  const reset = () => {
    setDates({ from: '', to: '', on: '' })
    setApp(null)
    setSortAsc(false)
    onChange(NO_FILTERS)
    handleOpenChange(false)
  }

  return (
    <>
      <IconButton
        ref={anchorRef}
        tone={hasActive ? 'tinted' : 'outlined'}
        size="lg"
        aria-label="Filter"
        aria-haspopup="dialog"
        aria-expanded={open}
        data-tip="Filter"
        data-tip-pos="bottom"
        data-tip-align="end"
        onClick={() => handleOpenChange(!open)}
      >
        <FunnelSimpleIcon size={14} weight="bold" />
      </IconButton>
      <Popover open={open} onOpenChange={handleOpenChange} anchorRef={anchorRef} placement="bottom-end" className="w-72 rounded-2xl p-4">
        <div ref={bodyRef} className="flex flex-col gap-3.5">
          <div className="flex flex-col gap-1.5">
            <span className={fieldLabel}>Date</span>
            <Segmented
              fill
              value={dateMode}
              onChange={setDateMode}
              options={[{ value: 'range', label: 'Range' }, { value: 'on', label: 'One day' }]}
            />
          </div>
          <div className="grid auto-cols-fr grid-flow-col gap-1.5">
            {PRESETS[dateMode].map(({ label, pick }) => {
              const next = { ...dates, ...pick(today) }
              const picked = FIELDS[dateMode].every(({ key }) => dates[key] === next[key])
              return (
                <Button
                  key={label}
                  variant={picked ? 'tinted' : 'secondary'}
                  size="sm"
                  aria-pressed={picked}
                  onClick={() => setDates(next)}
                  className="px-0"
                >
                  {label}
                </Button>
              )
            })}
          </div>
          <div className="flex gap-2">
            {FIELDS[dateMode].map(({ key, label }) => (
              <div key={key} className="flex min-w-0 flex-1 flex-col gap-1.5">
                <span className={fieldLabel}>{label}</span>
                <DateFieldButton value={dates[key]} expanded={calField === key} onClick={event => {
                  calTrigger.current = event.currentTarget
                  toggleField(key)
                }} />
              </div>
            ))}
          </div>
          {apps.length > 0 && (
            <div className="flex flex-col gap-1.5">
              <span className={fieldLabel}>App</span>
              <Select
                aria-label="App"
                value={app ?? ''}
                onChange={value => setApp(value || null)}
                options={[{ value: '', label: 'All apps', dividerAfter: true }, ...apps.map(name => ({ value: name, label: name }))]}
                searchPlaceholder="Search apps"
                className="h-8 px-2.5 text-xs"
              />
            </div>
          )}
          <div className="flex flex-col gap-1.5">
            <span className={fieldLabel}>Order</span>
            <Segmented
              fill
              value={sortAsc ? 'asc' : 'desc'}
              onChange={v => setSortAsc(v === 'asc')}
              options={[{ value: 'desc', label: 'Newest first' }, { value: 'asc', label: 'Oldest first' }]}
            />
          </div>
          <div className="flex items-center gap-2 border-t border-line-soft pt-3">
            <Button size="sm" variant="ghost" onClick={reset}><ArrowCounterClockwiseIcon size={12} weight="bold" />Reset</Button>
            <Button size="sm" variant="tinted" onClick={apply} className="ml-auto px-4">Apply</Button>
          </div>
        </div>
      </Popover>
      <Popover
        open={open && calField !== null}
        onOpenChange={() => setCalField(null)}
        // Beside the filter panel, never on top of the fields it edits.
        anchorRef={bodyRef}
        focusRef={calTrigger}
        placement="side"
        offset={22}
        className="w-64"
      >
        <div className="p-3">
          <Calendar
            today={toIso(today)}
            view={calView}
            onView={setCalView}
            picked={calField ? dates[calField] : ''}
            band={calField !== 'on' && dates.from && dates.to ? { from: dates.from, to: dates.to } : null}
            onPick={pickDate}
          />
        </div>
      </Popover>
    </>
  )
}

const chipDateFmt = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric' })

/** "3 Nov – 9 Nov · Slack · Oldest first": what the feed is narrowed to, in words. */
function describeFilters({ from, to, app, sortAsc }: TranscriptFilters) {
  const day = (iso: string) => chipDateFmt.format(fromIso(iso))
  const dates = from && to
    ? from === to ? `On ${day(from)}` : `${day(from)} – ${day(to)}`
    : from ? `Since ${day(from)}` : to ? `Until ${day(to)}` : null
  return [dates, app, sortAsc && 'Oldest first'].filter(Boolean).join(' · ')
}

/** Shows that the feed is filtered, and clears it in one click. */
export function FilterChip({ filters, onClear }: { filters: TranscriptFilters; onClear: () => void }) {
  return (
    <Chip active onClick={onClear} aria-label={`Clear filters: ${describeFilters(filters)}`}>
      {describeFilters(filters)}
      <XIcon size={11} weight="bold" />
    </Chip>
  )
}
