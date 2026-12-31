import type { ReactNode } from 'react'
import {
  ArrowCircleUpIcon, ArrowClockwiseIcon, ArrowsClockwiseIcon, CheckCircleIcon, CircuitryIcon, CpuIcon, DownloadSimpleIcon,
  FolderOpenIcon, GraphicsCardIcon, LightningIcon, MemoryIcon, TrashIcon, WarningCircleIcon,
  WaveformIcon, XIcon,
} from '@phosphor-icons/react'
import { useSlice } from '../../shared/mirror'
import { useAppStore } from '../../app/store/useAppStore'
import logoUrl from '../../assets/logo.png'
import { commands, type HardwareProfileResponse } from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { Button } from '../../shared/ui/Button'
import { IconButton } from '../../shared/ui/IconButton'
import { VendorMark } from '../../shared/ui/VendorMark'
import { cn } from '../../shared/utils'
import { vendorForFamily } from '../../shared/vendors'
import { cancelCudaDownload, downloadCuda, removeCuda, useCuda } from '../models/cuda'
import { formatModelSize } from '../models/models'
import { NO_MODELS, useCatalog, useHardwareProfile, useModelsOnDisk } from '../models/queries'
import { useComputerName, useOnServer } from '../server/queries'
import { Progress, Section, SettingRow, SettingsCard } from './SettingRow'

const BACKEND: Record<string, string> = { cuda: 'CUDA', vulkan: 'Vulkan', metal: 'Metal', cpu: 'CPU' }

const Detail = ({ children, danger = false }: { children: ReactNode; danger?: boolean }) => (
  <p className={cn('text-xs text-pretty tabular-nums', danger ? 'text-danger' : 'text-muted')}>{children}</p>
)

/** The installed version, and checking, downloading and restarting into the next. */
function UpdateRow() {
  const status = useAppStore(s => s.updateStatus)
  const next = useAppStore(s => s.updateVersion)
  const progress = useAppStore(s => s.updateProgress)
  const error = useAppStore(s => s.updateError)
  const checkForUpdate = useAppStore(s => s.checkForUpdate)
  const downloadUpdate = useAppStore(s => s.downloadUpdate)
  const restartForUpdate = useAppStore(s => s.restartForUpdate)

  const arrows = <ArrowsClockwiseIcon size={16} weight="bold" />
  const arrowUp = <ArrowCircleUpIcon size={16} weight="bold" />
  const check = (
    <Button variant="outline" disabled={status === 'checking'} onClick={checkForUpdate}>
      <ArrowsClockwiseIcon size={12} weight="bold" className={cn(status === 'checking' && 'animate-spin')} />Check for updates
    </Button>
  )

  const [icon, detail, action] = ((): [ReactNode, ReactNode, ReactNode] => {
    switch (status) {
      case 'checking': return [arrows, 'Looking for updates…', check]
      case 'up-to-date': return [<CheckCircleIcon key="i" size={16} weight="fill" className="text-success" />, 'You’re up to date', check]
      case 'available': return [arrowUp, `Version ${next} is available`, <Button key="a" variant="primary" onClick={downloadUpdate}><DownloadSimpleIcon size={12} weight="bold" />Install update</Button>]
      case 'downloading': return [arrowUp, <Progress key="d" value={progress} />, null]
      case 'ready': return [arrowUp, `Version ${next} is ready. Restart to finish updating.`, <Button key="a" variant="outline" onClick={restartForUpdate}><ArrowClockwiseIcon size={12} weight="bold" />Restart</Button>]
      case 'error': return [<WarningCircleIcon key="i" size={16} weight="bold" className="text-danger" />, error ?? 'Update failed. Check your network connection.', check]
      default: return [arrows, 'See if there is a newer version', check]
    }
  })()

  return (
    <SettingRow icon={icon} name="Updates" title={`Version ${__APP_VERSION__}`} description={<Detail danger={status === 'error'}>{detail}</Detail>}>
      {action}
    </SettingRow>
  )
}

/** Download, repair or remove the on-demand CUDA pack. NVIDIA only. */
function CudaRow({ backend }: { backend: string | null }) {
  const cuda = useCuda()
  const error = useAppStore(s => s.cudaError)
  if (!cuda?.supported) return null

  const download = <Button variant="tinted" onClick={downloadCuda}><DownloadSimpleIcon size={12} weight="bold" />Download</Button>

  const [detail, action] = ((): [ReactNode, ReactNode] => {
    if (cuda.downloadProgress !== null) {
      return [
        cuda.verifying ? 'Verifying' : <Progress key="d" value={cuda.downloadProgress} />,
        <IconButton key="a" tone="danger" size="sm" aria-label="Cancel download" onClick={cancelCudaDownload}><XIcon size={12} weight="bold" /></IconButton>,
      ]
    }
    switch (cuda.pack) {
      case 'installed': return [
        backend === null || backend === 'cuda' ? 'Transcription runs on CUDA' : 'CUDA could not start, so NexusVoice uses Vulkan',
        <Button key="a" variant="danger" onClick={removeCuda}><TrashIcon size={12} weight="bold" />Remove</Button>,
      ]
      case 'damaged': return [
        'A file failed its check, so NexusVoice uses Vulkan. Repairing downloads only what changed.',
        <Button key="a" variant="tinted" onClick={downloadCuda}><ArrowsClockwiseIcon size={12} weight="bold" />Repair</Button>,
      ]
      case 'unverified': return ['Your copy predates verification, so NexusVoice uses Vulkan', download]
      default: return ['Faster on NVIDIA GPUs, about 500 MB', download]
    }
  })()

  return (
    <SettingRow icon={<LightningIcon size={16} weight="bold" />} title="CUDA acceleration" description={<Detail danger={!!error}>{error ?? detail}</Detail>}>
      {action}
    </SettingRow>
  )
}

/** Without the trademarks, and the memory some names end with: it has its own box. */
const shortGpuName = (name: string) => name.replace(/\((R|TM)\)|\(\d+ ?GB\)$/gi, '').trim()

function Stat({ icon, label, value, unit, className }: {
  icon: ReactNode
  label: string
  value?: ReactNode
  unit?: string
  className?: string
}) {
  return (
    <div className={cn('min-w-0 flex-1 px-4 py-2.5', className)}>
      <dt className="flex items-center gap-1.5 text-xs whitespace-nowrap text-muted">
        <span className="text-accent-ink">{icon}</span>{label}
      </dt>
      <dd className="mt-0.5 truncate text-lg font-bold tracking-tight text-fg tabular-nums">
        {value ?? '…'}
        {unit && value != null && <span className="ml-1 text-sm font-normal tracking-normal text-muted">{unit}</span>}
      </dd>
    </div>
  )
}

/** The graphics card, over what it and the PC have to work with. */
function Specs({ profile }: { profile?: HardwareProfileResponse }) {
  const onServer = useOnServer()
  const computer = useComputerName()
  const backend = profile && (BACKEND[profile.executionProvider] ?? profile.executionProvider.toUpperCase())
  // Rust reports no memory when it finds no graphics card.
  const noGpu = profile?.vramGb === 0

  let gpu = 'Detecting…'
  if (profile) gpu = noGpu ? 'No graphics card' : shortGpuName(profile.gpuName)

  return (
    <>
      <div className="flex flex-1 items-center gap-3.5 rounded-t-2xl bg-[radial-gradient(75%_150%_at_0_50%,var(--accent-soft),transparent_75%)] p-4">
        <span className="grid size-12 shrink-0 place-items-center rounded-xl bg-field text-accent-ink ring-1 ring-line-soft ring-inset">
          <GraphicsCardIcon size={24} weight="bold" />
        </span>
        <div className="min-w-0">
          <Detail>Graphics</Detail>
          <p className="text-lg font-bold tracking-tight text-balance text-fg">{gpu}</p>
        </div>
      </div>
      <dl className="flex divide-x divide-line-soft">
        {!noGpu && <Stat icon={<CircuitryIcon size={14} weight="bold" />} label="VRAM" value={profile?.vramGb} unit="GB" />}
        <Stat icon={<MemoryIcon size={14} weight="bold" />} label="Memory" value={profile?.ramGb} unit="GB" />
        <Stat icon={<CpuIcon size={14} weight="bold" />} label="Transcribes with" value={onServer ? computer : backend} className="flex-[1.35]" />
      </dl>
    </>
  )
}

/** What the app keeps, largest first, each at its share of the whole. */
function Storage() {
  const onDisk = useModelsOnDisk()
  const catalog = useCatalog().data ?? NO_MODELS
  const audioBytes = useSlice('savedAudio', s => s.bytes)

  const parts = [
    ...onDisk.map(({ variant, sizeBytes }) => {
      const model = catalog.find(m => m.id === variant)
      const vendor = model && vendorForFamily(model.family)
      return {
        id: variant,
        name: model?.displayName ?? variant,
        bytes: sizeBytes,
        mark: vendor ? <VendorMark vendor={vendor} className="size-3.5" /> : <CpuIcon size={14} weight="bold" />,
      }
    }),
    { id: 'audio', name: 'Saved audio', bytes: audioBytes, mark: <WaveformIcon size={14} weight="bold" className="text-accent-ink" /> },
  ].filter(p => p.bytes > 0).sort((a, b) => b.bytes - a.bytes)

  if (parts.length === 0) {
    return <p className="text-sm text-muted">Nothing yet. Models and saved audio show here.</p>
  }
  return (
    <>
      <p className="text-xl font-bold tracking-tight text-fg tabular-nums">
        {formatModelSize(parts.reduce((sum, p) => sum + p.bytes, 0))}
        <span className="ml-1.5 text-sm font-normal tracking-normal text-muted">on your disk</span>
      </p>
      <div aria-hidden="true" className="mt-2.5 flex h-2 gap-0.5">
        {parts.map((p, i) => (
          <span key={p.id} className="min-w-1 rounded-[3px] bg-accent" style={{ flexGrow: p.bytes, opacity: Math.max(0.25, 1 - i * 0.25) }} />
        ))}
      </div>
      <ul className="mt-3.5 flex flex-col gap-2">
        {parts.map(p => (
          <li key={p.id} className="flex items-center gap-2 text-sm text-fg-2">
            <span className="grid size-4 shrink-0 place-items-center">{p.mark}</span>
            <span className="min-w-0 flex-1 truncate">{p.name}</span>
            <span className="text-muted tabular-nums">{formatModelSize(p.bytes)}</span>
          </li>
        ))}
      </ul>
    </>
  )
}

export function AboutPage() {
  const { data: profile, isPlaceholderData } = useHardwareProfile()
  const onServer = useOnServer()

  const openLogs = () => {
    commands.openLogsFolder().catch(e => toastError(e, 'Could not open the logs folder'))
  }

  return (
    <>
      <div className="relative isolate flex items-center gap-5 overflow-hidden rounded-2xl bg-panel p-6 ring-1 ring-line-soft ring-inset">
        <div className="pointer-events-none absolute inset-0 -z-10 bg-[radial-gradient(60%_140%_at_100%_50%,var(--accent-soft),transparent_70%)]" />
        <img src={logoUrl} alt="" className="size-14 rounded-2xl" />
        <div className="min-w-0 flex-1">
          <p className="text-xl font-bold tracking-tight text-fg">NexusVoice</p>
          <p className="mt-0.5 text-sm text-pretty text-fg-2">{onServer
            ? 'Speech to text that runs on your own server.'
            : 'Speech to text that runs on this computer. Your audio never leaves it.'}</p>
        </div>
        <div data-setting="Logs" className="shrink-0 rounded-lg">
          <Button variant="outline" onClick={openLogs} className="ring-muted/70 hover:ring-muted"><FolderOpenIcon size={12} weight="bold" />Open logs</Button>
        </div>
      </div>

      {/* The last rows keep their own height, so CUDA and Updates line up. */}
      <div className="grid gap-5 @2xl:grid-cols-2">
        <Section title="This PC">
          <SettingsCard className="flex-1 *:last:flex-none">
            <Specs profile={profile} />
            <CudaRow backend={isPlaceholderData ? null : profile?.executionProvider ?? null} />
          </SettingsCard>
        </Section>

        <Section title="App">
          <SettingsCard className="flex-1 *:last:flex-none">
            <div data-setting="Storage" className="flex-1 p-4"><Storage /></div>
            <UpdateRow />
          </SettingsCard>
        </Section>
      </div>
    </>
  )
}
