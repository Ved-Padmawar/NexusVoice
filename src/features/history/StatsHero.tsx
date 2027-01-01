import { memo, useEffect, useState, type CSSProperties } from 'react'
import { WarningCircleIcon } from '@phosphor-icons/react'
import { useOpenSettings } from '../../app/useOpenSettings'
import { cn, fmtTime, plural } from '../../shared/utils'
import { useSlice } from '../../shared/mirror'
import { HotkeyKeys } from '../../shared/ui/Kbd'
import { SectionState } from '../../shared/ui/SectionState'
import { VendorMark } from '../../shared/ui/VendorMark'
import { vendorForFamily } from '../../shared/vendors'
import { useCatalog, useModelInUse, useModelInUseName } from '../models/queries'
import { useComputerName, useOnServer } from '../server/queries'
import { useDailyWords, useStats, WAVE_DAYS } from './queries'

const TYPING_WPM = 40

/** The stats grow in on the first visit a session; later visits open settled. */
let enteredThisSession = false

function HeroSkeleton() {
  return <div className="h-64 animate-pulse rounded-2xl bg-panel ring-1 ring-inset ring-line-soft" />
}

const statLabel = 'text-xs text-muted'
const statValue = 'text-xl font-semibold tracking-tight text-fg tabular-nums'

const waveTipFmt = new Intl.DateTimeFormat(undefined, { weekday: 'short', month: 'short', day: 'numeric' })
const waveAxisFmt = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' })

/** The last 60 days drawn as a voice: one bar per day, scaled to the busiest. */
const DayWave = memo(function DayWave() {
  const { data } = useDailyWords(WAVE_DAYS)
  if (!data) return <div className="h-33.5" />
  const peak = Math.max(1, ...data.map(d => d.words))
  return (
    <div className="px-8 pt-6 pb-5">
      <div className="daywave flex h-20 items-stretch gap-0.75" role="img" aria-label={`Words per day, last ${WAVE_DAYS} days`}>
        {data.map(({ day, words }, i) => (
          <span
            key={day.getTime()}
            data-tip={`${waveTipFmt.format(day)}\n${plural(words, 'word')}`}
            data-tip-align={i < 6 ? 'start' : i >= WAVE_DAYS - 6 ? 'end' : undefined}
            data-today={i === WAVE_DAYS - 1 || undefined}
            style={{ '--v': words / peak, '--i': i } as CSSProperties}
          >
            <i />
          </span>
        ))}
      </div>
      <div className="mt-2 flex justify-between text-xs text-muted tabular-nums">
        <span>{waveAxisFmt.format(data[0].day)}</span>
        <span>{waveAxisFmt.format(data[WAVE_DAYS / 2].day)}</span>
        <span className="font-semibold text-accent-ink">Today</span>
      </div>
    </div>
  )
})

/** The model the next dictation uses, and the way to change it. Left out of a
 *  narrow window, where the card has no room for it. */
function ModelInUse() {
  const id = useModelInUse()
  const name = useModelInUseName()
  const family = useCatalog().data?.find(model => model.id === id)?.family
  const vendor = family ? vendorForFamily(family) : null
  const onServer = useOnServer()
  const computer = useComputerName()
  const openSettings = useOpenSettings()
  if (!name) return null
  return (
    <button
      type="button"
      onClick={() => openSettings('models')}
      className="flex cursor-pointer items-center gap-1.5 border-muted/60 font-semibold text-fg-2 transition-colors not-first:border-l not-first:pl-4 hover:text-fg max-lg:hidden"
    >
      {vendor && <VendorMark vendor={vendor} className="size-3.5 shrink-0" />}
      <span className="max-w-64 truncate">{onServer ? `${name} on ${computer}` : name}</span>
    </button>
  )
}

/** The keys to hold, or what is wrong with them. */
function HotkeyLine() {
  const keys = useSlice('settings', settings => settings.hotkeys.pushToTalk)
  const granted = useSlice('hotkeys', hotkeys => hotkeys.pushToTalk)
  const openSettings = useOpenSettings()
  const caps = keys && <HotkeyKeys keys={keys.split('+')} />
  if (keys && granted === keys) return <p className="flex items-center gap-1.5">Hold {caps} anywhere to dictate</p>
  return (
    <button
      type="button"
      onClick={() => openSettings('recording', 'Recording')}
      className="group flex cursor-pointer items-center gap-1.5 font-medium text-warning"
    >
      <WarningCircleIcon size={14} weight="fill" className="shrink-0" />
      {caps ? <>{caps} used by another app</> : 'No hotkey set'}
      <span className="font-semibold text-fg-2 underline decoration-muted/60 underline-offset-3 transition-colors group-hover:text-fg">{caps ? 'Change' : 'Set one'}</span>
    </button>
  )
}

export function StatsHero({ stats }: { stats: ReturnType<typeof useStats> }) {
  const [settled] = useState(() => enteredThisSession)
  useEffect(() => { enteredThisSession = true }, [])
  const s = stats.data
  const savedSeconds = s ? Math.max(0, Math.round((s.totalWords / TYPING_WPM) * 60 - s.speakingTimeSeconds)) : 0
  const hours = Math.floor(savedSeconds / 3600)
  const minutes = Math.floor((savedSeconds % 3600) / 60)
  const dash = (v: string | undefined) => v ?? '—'

  return (
    <SectionState status={stats.status} error={stats.error?.message} onRetry={stats.refetch} skeleton={<HeroSkeleton />} hasData={s != null}>
      <section data-settled={settled || undefined} className="relative isolate overflow-hidden rounded-2xl bg-panel ring-1 ring-inset ring-line-soft">
        <div className="pointer-events-none absolute inset-0 -z-10 bg-[radial-gradient(70%_120%_at_100%_0%,var(--accent-soft),transparent_60%),radial-gradient(50%_90%_at_0%_100%,var(--accent-2-soft),transparent_70%)]" />
        <div className="flex items-stretch justify-between gap-8 px-8 pt-7">
          <div>
            <p className="text-[13px] font-medium text-fg-2">You skipped typing for</p>
            <p
              className="mt-2 flex items-baseline gap-1 text-display font-bold tracking-tighter text-fg tabular-nums"
              aria-label={s ? `${hours} hours ${minutes} minutes` : undefined}
            >
              {s ? (
                <>
                  <span className="count" style={{ '--to': hours } as CSSProperties} />
                  <span className="mr-3 text-2xl font-semibold tracking-tight text-muted">h</span>
                  <span className="count" style={{ '--to': minutes } as CSSProperties} />
                  <span className="text-2xl font-semibold tracking-tight text-muted">m</span>
                </>
              ) : '—'}
            </p>
            {s && (
              <p className="mt-3 max-w-[46ch] text-sm text-muted text-pretty">
                {s.totalWords.toLocaleString()} words at a {TYPING_WPM} wpm typing pace, minus the {fmtTime(s.speakingTimeSeconds)} you spent saying them.
              </p>
            )}
          </div>
          <div className="flex shrink-0 flex-col items-end justify-between gap-5">
          {/* No width of its own, so a long line never squeezes the text on the left. */}
          <div className="flex h-5.25 w-0 min-w-full items-center justify-end gap-4 text-xs whitespace-nowrap text-muted *:shrink-0">
            <HotkeyLine />
            <ModelInUse />
          </div>
          <dl className="grid grid-cols-2 gap-x-9 gap-y-4 pb-1">
            <div><dt className={statLabel}>Words</dt><dd className={statValue}>{dash(s?.totalWords.toLocaleString())}</dd></div>
            <div><dt className={statLabel}>Speaking</dt><dd className={statValue}>{dash(s && fmtTime(s.speakingTimeSeconds))}</dd></div>
            <div><dt className={statLabel}>Dictations</dt><dd className={statValue}>{dash(s?.totalSessions.toLocaleString())}</dd></div>
            <div>
              <dt className={statLabel}>Pace</dt>
              <dd className={cn(statValue, 'flex items-center gap-2')}>
                {dash(s && String(s.avgPaceWpm))}
                {s && (
                  <>
                    <svg viewBox="0 0 20 20" className="size-4 -rotate-90" aria-hidden="true">
                      <circle cx="10" cy="10" r="8" fill="none" stroke="var(--border)" strokeWidth="3" />
                      <circle className="ring-fill" cx="10" cy="10" r="8" fill="none" stroke="var(--accent)" strokeWidth="3" strokeLinecap="round" pathLength="100" strokeDasharray={`${Math.min(100, s.avgPaceWpm / 2)} 100`} />
                    </svg>
                    <span className="text-xs font-medium text-muted">wpm</span>
                  </>
                )}
              </dd>
            </div>
          </dl>
          </div>
        </div>
        <DayWave />
      </section>
    </SectionState>
  )
}
