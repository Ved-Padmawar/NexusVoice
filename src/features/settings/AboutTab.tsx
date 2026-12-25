import type { ReactNode } from 'react'
import {
  ArrowCircleUpIcon, ArrowClockwiseIcon, ArrowsClockwiseIcon, CheckCircleIcon, CpuIcon, DownloadSimpleIcon,
  FileTextIcon, FolderOpenIcon, GraphicsCardIcon, LightningIcon, MemoryIcon, TrashIcon, WarningCircleIcon,
  WaveformIcon, XIcon,
} from '@phosphor-icons/react'
import { toast } from 'sonner'
import { useSlice } from '../../app/mirror'
import { useAppStore } from '../../app/store/useAppStore'
import logoUrl from '../../assets/logo.png'
import { commands } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { relaunchApp } from '../../shared/relaunch'
import { Button } from '../../shared/ui/Button'
import { VendorMark } from '../../shared/ui/VendorMark'
import { cn } from '../../shared/utils'
import { vendorForFamily } from '../../shared/vendors'
import { cancelCudaDownload, downloadCuda, removeCuda, useCuda } from '../models/cuda'
import { formatModelSize } from '../models/models'
import { NO_MODELS, useCatalog, useHardwareProfile, useModelsOnDisk } from '../models/queries'
import { useComputerName, useOnServer } from '../server/queries'
import { SettingRow, SettingsCard, SettingsGroup } from './SettingRow'

const BACKEND: Record<string, string> = { cuda: 'CUDA', vulkan: 'Vulkan', metal: 'Metal', cpu: 'Processor' }

const Detail = ({ children, danger = false }: { children: ReactNode; danger?: boolean }) => (
  <p className={cn('text-xs text-pretty tabular-nums', danger ? 'text-danger' : 'text-muted')}>{children}</p>
)

const Progress = ({ value }: { value: number }) => (
  <span className="flex items-center gap-2.5">
    <span className="h-1 w-24 overflow-hidden rounded-full bg-fg/10">
      <span className="block h-full rounded-full bg-accent transition-[width] duration-300 ease-linear" style={{ width: `${value}%` }} />
    </span>
    <span className="w-8 text-right text-xs font-semibold text-fg-2 tabular-nums">{value}%</span>
  </span>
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

  const [icon, detail, action] = ((): [ReactNode, string, ReactNode] => {
    switch (status) {
      case 'checking': return [arrows, 'Looking for updates…', check]
      case 'up-to-date': return [<CheckCircleIcon key="i" size={16} weight="fill" className="text-success" />, 'You’re up to date', check]
      case 'available': return [arrowUp, `Version ${next} is available`, <Button key="a" variant="primary" onClick={downloadUpdate}><DownloadSimpleIcon size={12} weight="bold" />Install update</Button>]
      case 'downloading': return [arrowUp, `Downloading version ${next}`, <Progress key="a" value={progress} />]
      case 'ready': return [arrowUp, `Version ${next} is ready. Restart to finish updating.`, <Button key="a" variant="primary" onClick={restartForUpdate}><ArrowClockwiseIcon size={12} weight="bold" />Restart</Button>]
      case 'error': return [<WarningCircleIcon key="i" size={16} weight="bold" className="text-danger" />, error ?? 'Update failed. Check your network connection.', check]
      default: return [arrows, 'See if there is a newer version', check]
    }
  })()

  return (
    <SettingRow icon={icon} tone="accent" title={`Version ${__APP_VERSION__}`} description={<Detail danger={status === 'error'}>{detail}</Detail>}>
      {action}
    </SettingRow>
  )
}

/** Download, restart into, or remove the on-demand CUDA pack. NVIDIA only. */
function CudaRow({ backend }: { backend: string | null }) {
  const cuda = useCuda()
  const error = useAppStore(s => s.cudaError)
  if (!cuda?.supported) return null

  const download = <Button variant="tinted" onClick={downloadCuda}><DownloadSimpleIcon size={12} weight="bold" />Download</Button>
  const restart = <Button variant="outline" onClick={relaunchApp}><ArrowClockwiseIcon size={12} weight="bold" />Restart</Button>

  const [detail, action] = ((): [string, ReactNode] => {
    if (cuda.downloadProgress !== null) {
      return [cuda.verifying ? 'Verifying' : 'Downloading', (
        <span key="a" className="flex items-center gap-1">
          <Progress value={cuda.downloadProgress} />
          <Button variant="ghost" size="icon" aria-label="Cancel download" onClick={cancelCudaDownload} className="hover:bg-danger-soft hover:text-danger"><XIcon size={12} weight="bold" /></Button>
        </span>
      )]
    }
    switch (cuda.pack) {
      case 'pendingInstall': return ['Downloaded. Restart to start using it.', restart]
      case 'pendingRemoval': return ['Restart to finish removing it', restart]
      case 'installed': return [
        backend === 'cuda' ? 'Transcription runs on CUDA' : 'CUDA could not start, so NexusVoice uses Vulkan',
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
    <SettingRow icon={<LightningIcon size={16} weight="duotone" />} title="CUDA acceleration" description={<Detail danger={!!error}>{error ?? detail}</Detail>}>
      {action}
    </SettingRow>
  )
}

function Fact({ icon, label, value, detail }: { icon: ReactNode; label: string; value?: string; detail?: string }) {
  return (
    <SettingRow icon={icon} title={label} description={detail && <Detail>{detail}</Detail>}>
      <span className="truncate text-sm text-fg-2 tabular-nums">{value ?? 'Detecting…'}</span>
    </SettingRow>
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
        mark: vendor ? <VendorMark vendor={vendor} className="size-3.5" /> : <CpuIcon size={14} />,
      }
    }),
    { id: 'audio', name: 'Saved audio', bytes: audioBytes, mark: <WaveformIcon size={14} className="text-accent-ink" /> },
  ].filter(p => p.bytes > 0).sort((a, b) => b.bytes - a.bytes)

  if (parts.length === 0) {
    return <p className="flex-1 p-4 text-sm text-muted">Nothing yet. Models and saved audio show here.</p>
  }
  return (
    <div className="flex-1 p-4">
      <p className="text-xl font-bold tracking-tight text-fg tabular-nums">{formatModelSize(parts.reduce((sum, p) => sum + p.bytes, 0))}</p>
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
    </div>
  )
}

export function AboutTab() {
  const profile = useHardwareProfile().data
  const onServer = useOnServer()
  const computer = useComputerName()

  const openLogs = () => {
    commands.openLogsFolder().catch(e => toast.error(extractErrorMessage(e, 'Could not open the logs folder')))
  }

  return (
    <div className="@container flex flex-col gap-5">
      <SettingsCard className="relative isolate overflow-hidden">
        <div className="pointer-events-none absolute inset-0 -z-10 bg-[radial-gradient(60%_140%_at_100%_0%,var(--accent-soft),transparent_70%)]" />
        <div className="flex items-center gap-4 p-4">
          <img src={logoUrl} alt="" className="size-12 rounded-xl" />
          <div className="min-w-0">
            <p className="text-lg font-bold tracking-tight text-fg">NexusVoice</p>
            <p className="text-sm text-fg-2">{onServer
              ? 'Speech to text that runs on your own server.'
              : 'Speech to text that runs on this computer. Your audio never leaves it.'}</p>
          </div>
        </div>
        <UpdateRow />
      </SettingsCard>

      {/* The last rows keep their own height, so CUDA and Logs line up. */}
      <div className="grid gap-5 @2xl:grid-cols-2">
        <SettingsGroup title="This PC">
          <SettingsCard className="flex-1 *:last:flex-none">
            <Fact
              icon={<GraphicsCardIcon size={16} weight="duotone" />}
              label="Graphics"
              value={profile?.gpuName}
              detail={profile?.vramGb ? `${profile.vramGb} GB VRAM` : undefined}
            />
            <Fact icon={<MemoryIcon size={16} weight="duotone" />} label="Memory" value={profile && `${profile.ramGb} GB`} />
            <Fact
              icon={<CpuIcon size={16} weight="duotone" />}
              label="Transcribes with"
              value={onServer ? computer : profile && (BACKEND[profile.executionProvider] ?? profile.executionProvider.toUpperCase())}
            />
            <CudaRow backend={profile?.executionProvider ?? null} />
          </SettingsCard>
        </SettingsGroup>

        <SettingsGroup title="On your disk">
          <SettingsCard className="flex-1 *:last:flex-none">
            <Storage />
            <SettingRow
              icon={<FileTextIcon size={16} weight="duotone" />}
              title="Logs"
              description={<Detail>Attach them when you report a problem</Detail>}
            >
              <Button variant="outline" onClick={openLogs}><FolderOpenIcon size={12} weight="bold" />Open folder</Button>
            </SettingRow>
          </SettingsCard>
        </SettingsGroup>
      </div>
    </div>
  )
}
