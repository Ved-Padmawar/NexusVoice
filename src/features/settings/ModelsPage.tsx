import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { CaretRightIcon, CpuIcon, DesktopIcon, HardDrivesIcon, TimerIcon, TranslateIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { useSlice } from '../../shared/mirror'
import { toastError } from '../../shared/toastError'
import { Button } from '../../shared/ui/Button'
import { SectionState } from '../../shared/ui/SectionState'
import { Segmented } from '../../shared/ui/Segmented'
import { VendorMark } from '../../shared/ui/VendorMark'
import { cn } from '../../shared/utils'
import { VENDOR_NAME, vendorForFamily } from '../../shared/vendors'
import { AccuracyMeter, SpeedMeter } from '../models/Meter'
import { ModelCard } from '../models/ModelCard'
import { ModelManagerModal } from '../models/ModelManagerModal'
import { formatModelSize, isStreaming, pickRole, type CatalogModel, type ModelId } from '../models/models'
import {
  NO_MODELS, rescanModels, switchModel, useCatalog, useDownloadedModels, useHardwareProfile, useModelInUse,
  useRankedLanguageName, useRanking,
} from '../models/queries'
import { useTranscribeOn } from '../server/queries'
import { ServerModal } from '../server/ServerModal'
import { ServerUnreachable, TranscribeOn } from '../server/TranscribeOn'
import { LanguageSection } from './LanguageSection'
import { ModelUnloadSelect } from './ModelUnloadSelect'
import { useKeptByRecording } from './queries'
import { Section, SettingsCard } from './SettingRow'

const FILTERS = { all: 'All', installed: 'Downloaded', streaming: 'Streaming', multilingual: 'Multilingual' }
type Filter = keyof typeof FILTERS

/** A server's models can only be seen and changed while it is connected. */
function useReachable() {
  const { server, link } = useTranscribeOn()
  return server === null || link.kind === 'online'
}

export function ManageDownloads() {
  const [open, setOpen] = useState(false)
  const onDisk = useDownloadedModels()
  return (
    <>
      <Button variant="chip" disabled={!useReachable()} onClick={() => setOpen(true)} className="group">
        <HardDrivesIcon size={14} weight="bold" className="text-accent-ink" />
        Manage downloads
        <span className="font-normal text-muted tabular-nums">{formatModelSize(onDisk.reduce((sum, m) => sum + m.sizeBytes, 0))}</span>
        <CaretRightIcon size={10} weight="bold" className="text-fg-2 transition-transform group-hover:translate-x-0.5" />
      </Button>
      <ModelManagerModal open={open} onClose={() => setOpen(false)} />
    </>
  )
}

const Measure = ({ label, children }: { label: string; children: ReactNode }) => (
  <div>
    <dt className="text-xs text-muted">{label}</dt>
    <dd className="mt-1 flex h-4 items-center gap-1.5 text-sm font-semibold whitespace-nowrap text-fg tabular-nums">{children}</dd>
  </div>
)

function Choice({ icon, label, inert, children }: { icon: ReactNode; label: string; inert?: boolean; children: ReactNode }) {
  return (
    <div data-setting={label} inert={inert} className={cn('flex h-13 items-center gap-2 px-4', inert && 'dimmed')}>
      <span className="text-muted">{icon}</span>
      <p className="flex-1 truncate text-sm font-medium text-fg-2">{label}</p>
      {children}
    </div>
  )
}

function useWhere() {
  const { server, link } = useTranscribeOn()
  const shared = useSlice('host', host => host.kind === 'on')
  const { data: pc } = useHardwareProfile()
  const engine = useSlice('engine', engine => engine)
  if (server) {
    if (link.kind === 'online') return `Running on ${server.name}`
    return link.kind === 'offline' ? `${server.name} is offline` : `Connecting to ${server.name}…`
  }
  const gpu = pc?.gpuName ?? 'this PC'
  if (engine.state === 'restarting') return 'The engine stopped. Restarting it…'
  if (engine.state === 'loading') return `Loading onto ${engine.onCpu ? 'the processor' : gpu}…`
  if (engine.onCpu) return 'Running on the processor, slower: the graphics card failed'
  return `Running on ${gpu}${shared ? ', shared with your devices' : ''}`
}

/** The model at work, and the three choices that shape how it runs. */
function InUse({ model, onServerSettings }: { model: CatalogModel | undefined; onServerSettings: () => void }) {
  const where = useWhere()
  const reachable = useReachable()
  const errorPercent = useRanking().models.find(r => r.id === model?.id)?.errorPercent
  const language = useRankedLanguageName()
  const vendor = model && vendorForFamily(model.family)

  let detail = where
  if (model && vendor) detail = `${VENDOR_NAME[vendor]} · ${where}`
  else if (!model && reachable) detail = 'Download one below to start dictating.'

  return (
    <SettingsCard>
      <div className="flex flex-wrap items-center gap-x-10 gap-y-4 p-4">
        <div className="flex min-w-60 flex-1 items-center gap-3.5">
          <span className="grid size-12 shrink-0 place-items-center rounded-xl bg-field ring-1 ring-line-soft ring-inset">
            {vendor ? <VendorMark vendor={vendor} className="size-6" /> : <CpuIcon size={22} weight="bold" className="text-muted" />}
          </span>
          <div className="min-w-0">
            <p className="flex items-center gap-2">
              <span className="truncate text-lg font-bold tracking-[-0.02em] text-fg">{model?.displayName ?? 'No model yet'}</span>
              {model && reachable && <span className="shrink-0 rounded-sm bg-success-soft px-1.5 text-xs leading-5 font-semibold text-success">In use</span>}
            </p>
            <p role="status" className="truncate text-sm text-muted">{detail}</p>
          </div>
        </div>
        {model && (
          <dl className="flex gap-8 pr-1">
            <Measure label="Accuracy"><AccuracyMeter errorPercent={errorPercent} language={language} /></Measure>
            <Measure label="30 s of speech"><SpeedMeter waitSeconds={model.waitSeconds} /></Measure>
            <Measure label="Size">{formatModelSize(model.sizeBytes)}</Measure>
          </dl>
        )}
      </div>
      <div className="grid divide-y divide-line-soft @3xl:grid-cols-[1.12fr_1fr_1fr] @3xl:divide-x @3xl:divide-y-0">
        <Choice icon={<DesktopIcon size={15} weight="bold" />} label="Runs on"><TranscribeOn onSettings={onServerSettings} /></Choice>
        <Choice icon={<TranslateIcon size={15} weight="bold" />} label="Language" inert={!reachable}><LanguageSection /></Choice>
        <Choice icon={<TimerIcon size={15} weight="bold" />} label="Unload when idle"><ModelUnloadSelect /></Choice>
      </div>
    </SettingsCard>
  )
}

function AllModels({ catalog }: { catalog: CatalogModel[] }) {
  const [filter, setFilter] = useState<Filter>('all')
  const [switching, setSwitching] = useState(false)
  const onDisk = useDownloadedModels()
  const inUse = useModelInUse()
  const kept = useKeptByRecording('model')
  const { picks, models: ranked } = useRanking()
  const language = useRankedLanguageName()
  const installed = useMemo(() => new Set(onDisk.map(m => m.variant)), [onDisk])

  // On disk first, then the rest; smallest first. Choosing a model never reorders.
  const ordered = useMemo(() => (
    [...catalog].sort((a, b) => Number(installed.has(b.id)) - Number(installed.has(a.id)) || a.sizeBytes - b.sizeBytes)
  ), [catalog, installed])

  const matching: Record<Filter, CatalogModel[]> = {
    all: ordered,
    installed: ordered.filter(m => installed.has(m.id)),
    streaming: ordered.filter(isStreaming),
    multilingual: ordered.filter(m => m.multilingual),
  }

  const use = async (id: ModelId) => {
    setSwitching(true)
    try {
      await switchModel(id)
      toast.success('Model updated')
    } catch (e) {
      toastError(e, 'Could not switch model')
    } finally {
      setSwitching(false)
    }
  }

  return (
    <Section title="All models" action={
      <Segmented
        aria-label="Filter models"
        value={filter}
        onChange={setFilter}
        options={(Object.keys(FILTERS) as Filter[]).map(value => ({
          value,
          label: <>{FILTERS[value]} <span className="tabular-nums">{matching[value].length}</span></>,
        }))}
      />
    }>
      {matching[filter].length === 0 && <p className="py-16 text-center text-sm text-muted">No models here yet.</p>}
      <div className="grid grid-cols-2 gap-3 @3xl:grid-cols-3">
        {matching[filter].map(model => (
          <ModelCard
            key={model.id}
            model={model}
            loaded={inUse === model.id}
            waiting={inUse === model.id && kept}
            installed={installed.has(model.id)}
            role={pickRole(picks, model.id)}
            errorPercent={ranked.find(r => r.id === model.id)?.errorPercent}
            language={language}
            disabled={switching}
            onUse={use}
          />
        ))}
      </div>
    </Section>
  )
}

export function ModelsPage() {
  const [serverOpen, setServerOpen] = useState(false)
  const { data: catalog = NO_MODELS, status, error, refetch } = useCatalog()
  const inUse = useModelInUse()
  const reachable = useReachable()
  useEffect(rescanModels, [])
  const openServerSettings = () => setServerOpen(true)

  return (
    <>
      <SectionState status={status} error={error?.message} onRetry={refetch} skeleton={null}>
        <InUse model={catalog.find(m => m.id === inUse)} onServerSettings={openServerSettings} />
        {reachable ? <AllModels catalog={catalog} /> : <ServerUnreachable onSettings={openServerSettings} />}
      </SectionState>
      <ServerModal open={serverOpen} onClose={() => setServerOpen(false)} />
    </>
  )
}
