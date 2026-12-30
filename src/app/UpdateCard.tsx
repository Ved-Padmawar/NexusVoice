import type { CSSProperties, ReactNode } from 'react'
import { ArrowClockwiseIcon, DownloadSimpleIcon } from '@phosphor-icons/react'
import { useAppStore } from './store/useAppStore'
import { Button } from '../shared/ui/Button'
import { cn } from '../shared/utils'

const PHASE = 'col-start-1 row-start-1 transition-[opacity,filter,visibility] duration-300'
const EDGELESS = 'h-full rounded-[10px] ring-0 hover:ring-0'
const phase = (shown: boolean) => (shown ? 'visible opacity-100 blur-0' : 'invisible opacity-0 blur-[3px]')

const DOTS = Array.from({ length: 14 }, (_, i) => i)

/** Runs a light round the edge of the button inside. */
function LitEdge({ shown, className, children }: { shown: boolean; className: string; children: ReactNode }) {
  return (
    <span className={cn(PHASE, phase(shown), 'lit-edge relative isolate grid h-8 overflow-hidden rounded-lg p-0.5', className)}>
      {DOTS.map(i => <i key={i} aria-hidden="true" style={{ '--i': i } as CSSProperties} />)}
      <span aria-hidden="true" className="absolute inset-0.5 -z-10 rounded-[10px] bg-sidebar" />
      {children}
    </span>
  )
}

/** The whole update flow in one card: Install, then it fills as it downloads,
 *  then Restart. The phases share one grid cell, so the card keeps its size. */
export function UpdateCard() {
  const status = useAppStore(s => s.updateStatus)
  const version = useAppStore(s => s.updateVersion)
  const progress = useAppStore(s => s.updateProgress)
  const downloadUpdate = useAppStore(s => s.downloadUpdate)
  const restartForUpdate = useAppStore(s => s.restartForUpdate)

  if (status !== 'available' && status !== 'downloading' && status !== 'ready') return null

  return (
    <div className="grid px-2 pb-2">
      <LitEdge shown={status === 'available'} className="bg-accent/25">
        <Button variant="tinted" onClick={downloadUpdate} tabIndex={status === 'available' ? 0 : -1} className={EDGELESS}>
          <DownloadSimpleIcon size={13} weight="bold" />Install v{version}
        </Button>
      </LitEdge>
      <span
        role="progressbar"
        aria-valuenow={progress}
        aria-label="Downloading update"
        className={cn(PHASE, phase(status === 'downloading'), 'relative inline-flex h-8 items-center justify-center overflow-hidden rounded-lg bg-accent-soft px-3.5 text-xs font-semibold text-accent-ink tabular-nums ring-1 ring-accent-line ring-inset')}
      >
        <span className="absolute inset-y-0 left-0 bg-accent/30" style={{ width: `${progress}%` }} />
        <span className="relative">Downloading {progress}%</span>
      </span>
      <LitEdge shown={status === 'ready'} className="bg-success/25">
        <Button variant="success" onClick={restartForUpdate} tabIndex={status === 'ready' ? 0 : -1} className={EDGELESS}>
          <ArrowClockwiseIcon size={13} weight="bold" />Restart to update
        </Button>
      </LitEdge>
    </div>
  )
}
