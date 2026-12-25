import { useState, useEffect, useRef, useCallback } from 'react'
import { CheckIcon, CpuIcon, GraphicsCardIcon, DownloadSimpleIcon, CircleNotchIcon, ArrowsClockwiseIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { commands, type RankedModel_Serialize as RankedModel } from '../../shared/bindings'
import { useEventListener } from '../../shared/hooks'
import { extractErrorMessage } from '../../shared/errors'
import { cn } from '../../shared/utils'
import { VENDOR_NAME, vendorForFamily } from '../../shared/vendors'
import { VendorMark } from '../../shared/ui/VendorMark'
import { useChoice } from '../../app/useChoice'
import { formatModelSize, isStreaming, PICK_LABEL, type CatalogModel, type ModelId, type PickRole } from './models'
import {
  NO_MODELS, startDownload, useCatalog, useDownload, useHardwareProfile, useLanguages, useModelInUse,
  useRanking, useRankedLanguageName,
} from './queries'
import { AUTO, LanguageSelect } from './LanguageSelect'
import { AccuracyMeter, SpeedMeter } from './Meter'
import { useOnServer } from '../server/queries'
import { ServerModal } from '../server/ServerModal'
import { useAppStore } from '../../app/store/useAppStore'
import { Button } from '../../shared/ui/Button'
import { Modal } from '../../shared/ui/Modal'

const NO_LANGUAGES: { code: string; name: string }[] = []

const saveLanguage = (code: string) => commands.setSetupLanguage(code)
const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not set language'))

const WHY: Record<PickRole, string> = {
  best: 'The best balance of accuracy and speed for this PC.',
  fast: 'Quick even without a GPU, for the least wait.',
  accurate: 'The fewest mistakes, with a slightly longer wait.',
}

/** A selection circle, ticked when chosen. */
function Check({ on, className }: { on: boolean; className?: string }) {
  return (
    <span className={cn(
      'grid size-4 shrink-0 place-items-center rounded-full transition-colors duration-200',
      on ? 'bg-accent text-accent-fg' : 'ring-[1.5px] ring-fg/35 ring-inset',
      className,
    )}>
      {on && <CheckIcon size={9} weight="bold" />}
    </span>
  )
}

function Mark({ model }: { model: CatalogModel }) {
  const vendor = vendorForFamily(model.family)
  return (
    <span className="grid size-7 shrink-0 place-items-center rounded-lg bg-field ring-1 ring-line-soft ring-inset">
      {vendor ? <VendorMark vendor={vendor} className="size-4" /> : <CpuIcon size={14} className="text-muted" />}
    </span>
  )
}

function vendorName(model: CatalogModel) {
  const vendor = vendorForFamily(model.family)
  return vendor ? VENDOR_NAME[vendor] : null
}

function StreamingPill() {
  return <span className="rounded-md bg-accent-2-soft px-1.5 text-2xs font-semibold text-accent-2-ink">Streaming</span>
}

/** Check, model, accuracy, speed, size: the list's columns. */
const ROW = 'grid grid-cols-[16px_minmax(0,1fr)_96px_96px_68px] items-center gap-3 px-5'

export function ModelPickerModal() {
  const setModelChosen = useAppStore(s => s.setModelChosen)
  const catalogQuery = useCatalog()
  const catalog = catalogQuery.data ?? NO_MODELS

  const hardware = useHardwareProfile()
  const profile = hardware.data
  const ranking = useRanking()
  const { picks } = ranking
  const languages = useLanguages().data ?? NO_LANGUAGES
  const { pending, choose } = useChoice('settings', 'language', saveLanguage, saveFailed)
  // Until the user picks for this language, the pick is the recommendation.
  const [picked, setPicked] = useState<{ id: ModelId; language: string } | null>(null)
  const selected = picked?.language === ranking.language ? picked.id : picks.best
  const [confirming, setConfirming] = useState(false)
  const [confirmed, setConfirmed] = useState(false)
  const [startError, setStartError] = useState<string | null>(null)
  // Otherwise Confirm sits disabled with no explanation when the probe fails.
  const hardwareError = hardware.isError ? extractErrorMessage(hardware.error, 'Could not detect your hardware') : null
  const loadError = catalogQuery.isError ? 'Could not load the model catalog.' : hardwareError ?? startError

  // Returning user whose modelChosen got reset but model is on disk: skip the
  // modal. Judged as it opens only; later changes follow the user's pick.
  const inUse = useModelInUse()
  const [onDiskAtOpen] = useState(inUse !== null)
  useEffect(() => {
    if (onDiskAtOpen) setModelChosen(true)
  }, [onDiskAtOpen, setModelChosen])

  // A server that already has a model leaves nothing to choose.
  const [serverOpen, setServerOpen] = useState(false)
  const onServer = useOnServer()
  useEffect(() => {
    if (onServer && inUse) setModelChosen(true)
  }, [onServer, inUse, setModelChosen])

  // The pick whose download is awaited, from the click on, so a cancel that
  // lands while the download is still starting is not missed.
  const awaiting = useRef<ModelId | null>(null)

  // After a failed or cancelled download: back to the list.
  const backToChoice = useCallback(() => {
    awaiting.current = null
    setConfirmed(false)
    setConfirming(false)
  }, [])

  // Rust switches to the pick once it is on disk; never before.
  const handleConfirm = async () => {
    if (!selected) return
    awaiting.current = selected
    setConfirming(true)
    if (!(await startDownload(selected, { activate: true }))) {
      awaiting.current = null
      setStartError('Could not start the download.')
      setConfirming(false)
      return
    }
    setStartError(null)
    if (awaiting.current === selected) setConfirmed(true)
  }

  // A cancel from elsewhere leaves nothing to wait for.
  useEventListener('modelDownloadCancelled', ({ id }) => {
    if (id === awaiting.current) backToChoice()
  })

  const download = useDownload(selected)
  // Close once Rust reports the pick active and on disk.
  const switched = inUse === selected
  useEffect(() => {
    if (confirmed && switched) setModelChosen(true)
  }, [confirmed, switched, setModelChosen])

  const byId = new Map(catalog.map(m => [m.id, m]))
  const selectedModel = byId.get(selected) ?? null
  const language = pending?.value ?? ranking.language
  const rankedIn = useRankedLanguageName()
  const speaking = ranking.language === AUTO ? 'several languages' : rankedIn

  // One card per model, holding every role it was picked for.
  const cards: { rank: RankedModel; model: CatalogModel; roles: PickRole[] }[] = []
  for (const role of ['best', 'fast', 'accurate'] as const) {
    const card = cards.find(c => c.model.id === picks[role])
    const rank = ranking.models.find(r => r.id === picks[role])
    const model = byId.get(picks[role])
    if (card) card.roles.push(role)
    else if (rank && model) cards.push({ rank, model, roles: [role] })
  }
  const others = ranking.models.flatMap(rank => {
    const model = byId.get(rank.id)
    return model && !cards.some(c => c.model.id === rank.id) ? [{ rank, model }] : []
  })
  const hidden = catalog.length - ranking.models.length
  const pick = (id: ModelId) => setPicked({ id, language: ranking.language })

  // No onClose: a model must be chosen before the app can record.
  return (
    <Modal open aria-labelledby="picker-title" className="h-160 w-190 overscroll-none">
      <header className="flex shrink-0 items-center gap-3 border-b border-line-soft px-5 py-3.5">
        <div className="min-w-0 flex-1">
          <h2 id="picker-title" className="text-md font-bold tracking-tight text-fg">Choose your speech model</h2>
          <p className="text-xs text-muted">Ranked for your language on this PC.</p>
        </div>
        {profile && (
          <span className="flex h-8 min-w-0 items-center gap-1.5 rounded-lg bg-field px-2.5 text-2xs text-fg-2 ring-1 ring-line-soft ring-inset">
            <GraphicsCardIcon size={12} className="shrink-0 text-muted" />
            <span className="truncate">{profile.gpuName} · {profile.executionProvider.toUpperCase()}</span>
          </span>
        )}
        <span className="block w-52.5 shrink-0">
          <LanguageSelect value={language} languages={languages} onChange={choose} disabled={confirming} />
        </span>
      </header>

      <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-none px-5 pt-3.5">
        <p className="mb-2 text-xs font-semibold text-fg">Best for {speaking} on this PC</p>
        <div className="grid auto-cols-fr grid-flow-col gap-2.5" role="radiogroup" aria-label="Recommended models">
          {cards.map(({ rank, model, roles }) => {
            const on = selected === model.id
            return (
              <button
                key={model.id}
                type="button"
                role="radio"
                aria-checked={on}
                disabled={confirming}
                onClick={() => pick(model.id)}
                className={cn(
                  'relative flex min-w-0 cursor-pointer flex-col gap-2 rounded-xl p-3 text-left ring-inset transition-[background-color,box-shadow] duration-200 disabled:cursor-not-allowed',
                  on ? 'bg-accent-soft ring-[1.5px] ring-accent' : 'bg-surface ring-1 ring-line-soft hover:bg-surface-hover',
                )}
              >
                <Check on={on} className="absolute top-3 right-3" />
                <span className="flex flex-wrap items-center gap-1 pr-6 text-2xs">
                  {isStreaming(model) && <StreamingPill />}
                  {roles.map(role => (
                    <span key={role} className={cn('rounded-md px-1.5 font-semibold', role === 'best' ? 'bg-accent-soft text-accent-ink' : 'bg-panel text-fg-2')}>
                      {PICK_LABEL[role]}
                    </span>
                  ))}
                </span>
                <span className="flex min-w-0 items-center gap-2.5">
                  <Mark model={model} />
                  <span className="min-w-0">
                    <span className="block text-2xs text-muted">{vendorName(model)}</span>
                    <span className="block truncate text-sm font-semibold text-fg">{model.displayName}</span>
                  </span>
                </span>
                <span className="text-xs text-fg-2">{WHY[roles[0]]}</span>
                <dl className="grid grid-cols-3 border-t border-fg/15 pt-2 text-2xs">
                  {[
                    { label: 'Accuracy', value: <AccuracyMeter errorPercent={rank.errorPercent} language={rankedIn} /> },
                    { label: 'Speed', value: <SpeedMeter waitSeconds={model.waitSeconds} /> },
                    { label: 'Download', value: formatModelSize(model.sizeBytes) },
                  ].map(({ label, value }, i) => (
                    <div key={label} className={cn('min-w-0', i > 0 && 'relative pl-3 before:absolute before:inset-y-0.75 before:left-0 before:w-px before:bg-fg/15')}>
                      <dt className="text-muted">{label}</dt>
                      <dd className="mt-0.5 flex items-center gap-1.5 text-xs font-semibold text-fg tabular-nums">{value}</dd>
                    </div>
                  ))}
                </dl>
              </button>
            )
          })}
        </div>

        {others.length > 0 && (
          <>
            <p className="mt-4 mb-1.5 text-xs">
              <span className="font-semibold text-fg">Other models</span>
              <span className="ml-2 text-muted">{others.length} more that speak {speaking}</span>
            </p>
            <div className="-mx-5" role="radiogroup" aria-label="Other models">
              <div className={cn(ROW, 'h-7 border-b border-line-soft text-2xs text-muted')}>
                <span />
                <span>Model</span>
                <span data-tip="Words wrong on the FLEURS benchmark in this language. More bars, fewer mistakes.">Accuracy</span>
                <span data-tip="Time to finish 30 seconds of speech on this PC. More bars, less wait.">Speed</span>
                <span className="text-right">Download</span>
              </div>
              {others.map(({ rank, model }) => {
                const on = selected === model.id
                return (
                  <button
                    key={model.id}
                    type="button"
                    role="radio"
                    aria-checked={on}
                    disabled={confirming}
                    onClick={() => pick(model.id)}
                    className={cn(
                      ROW,
                      'h-10 w-full cursor-pointer text-left text-xs transition-colors duration-150 not-first-of-type:border-t not-first-of-type:border-line-soft disabled:cursor-not-allowed',
                      on ? 'bg-accent-soft' : 'hover:bg-surface-hover',
                    )}
                  >
                    <Check on={on} />
                    <span className="flex min-w-0 items-center gap-2.5">
                      <Mark model={model} />
                      <span className="truncate font-semibold text-fg">{model.displayName}</span>
                      {isStreaming(model) && <StreamingPill />}
                    </span>
                    <span className="flex items-center gap-1.5 font-semibold text-fg"><AccuracyMeter errorPercent={rank.errorPercent} language={rankedIn} /></span>
                    <span className="flex items-center gap-1.5 text-fg-2 tabular-nums"><SpeedMeter waitSeconds={model.waitSeconds} /></span>
                    <span className="text-right text-fg-2 tabular-nums">{formatModelSize(model.sizeBytes)}</span>
                  </button>
                )
              })}
            </div>
          </>
        )}
        {hidden > 0 && (
          <p className="pt-2 pb-2.5 text-2xs text-muted">
            {hidden} {hidden === 1 ? "model doesn't" : "models don't"} support {ranking.language === AUTO ? 'auto-detect' : rankedIn} and {hidden === 1 ? 'is' : 'are'} hidden.
          </p>
        )}
      </div>

      <div className="shrink-0 border-t border-line-soft px-5 py-3">
        {confirmed && download?.status === 'error' ? (
          <div className="flex items-center justify-between gap-4 transition-opacity starting:opacity-0">
            <p className="text-[11px] min-w-0 truncate text-danger">
              {download.error ?? 'Download failed'}
            </p>
            <Button variant="tinted" className="shrink-0 min-w-44" onClick={backToChoice}>
              <ArrowsClockwiseIcon size={12} weight="bold" />
              Try again
            </Button>
          </div>
        ) : confirmed ? (
          <div className="flex flex-col gap-2 transition-opacity starting:opacity-0">
            <div className="flex items-center justify-between text-[11px] mb-1">
              <span className="text-fg-2">
                {download ? 'Downloading model…' : 'Download complete - loading…'}
              </span>
              <span className="text-accent-ink font-semibold tabular-nums">
                {download?.progress ?? 100}%
              </span>
            </div>
            <div className="h-0.75 rounded-full bg-line overflow-hidden">
              <div
                className="h-full rounded-full bg-accent transition-[width] duration-300 ease-linear starting:w-0"
                style={{ width: `${download?.progress ?? 100}%` }}
              />
            </div>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-4 transition-opacity starting:opacity-0">
            <p className={`text-[11px] min-w-0 truncate ${loadError ? 'text-danger' : 'text-muted'}`}>
              {loadError ??
                (selectedModel
                  ? `${selectedModel.displayName} · ${formatModelSize(selectedModel.sizeBytes)} download`
                  : 'Select a model to continue')}
            </p>
            {loadError && catalog.length === 0 ? (
              <Button
                variant="primary"
                className="shrink-0 min-w-44"
                onClick={() => void catalogQuery.refetch()}
              >
                <ArrowsClockwiseIcon size={12} weight="bold" />
                Try again
              </Button>
            ) : (
              <span className="flex shrink-0 gap-2">
                {!onServer && (
                  <Button variant="ghost" onClick={() => setServerOpen(true)} disabled={confirming}>
                    Use a server instead
                  </Button>
                )}
                <Button
                  variant="tinted"
                  className="shrink-0 min-w-44"
                  onClick={handleConfirm}
                  disabled={confirming || !selected}
                >
                  {confirming ? (
                    <>
                      <CircleNotchIcon size={12} className="animate-spin" weight="bold" />
                      Starting download…
                    </>
                  ) : (
                    <>
                      <DownloadSimpleIcon size={12} weight="bold" />
                      Download &amp; continue
                    </>
                  )}
                </Button>
              </span>
            )}
          </div>
        )}
      </div>

      <ServerModal open={serverOpen} onClose={() => setServerOpen(false)} />
    </Modal>
  )
}
