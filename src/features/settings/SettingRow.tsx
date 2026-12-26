import type { ReactNode } from 'react'
import { InfoIcon, TrashIcon } from '@phosphor-icons/react'
import { cn } from '../../shared/utils'
import { ProgressBar } from '../../shared/ui/ProgressBar'

/** An ⓘ beside a title: the longer explanation, on hover or focus. */
function InfoTip({ text }: { text: string }) {
  return (
    <span tabIndex={0} aria-label={text} data-tip={text} className="inline-grid size-4 shrink-0 cursor-help place-items-center text-muted transition-colors hover:text-fg">
      <InfoIcon size={14} weight="bold" />
    </span>
  )
}

/** One setting: icon tile, title over a description, its control on the right.
 *  `below` adds a full-width line under the row. */
export function SettingRow({ icon, title, tip, description, below, children }: {
  icon: ReactNode
  title: string
  tip?: string
  description?: ReactNode
  below?: ReactNode
  children: ReactNode
}) {
  return (
    <div className="flex flex-1 flex-col justify-center gap-2.5 px-4 py-3">
      <div className="flex items-center gap-3">
        <span className="grid size-8 shrink-0 place-items-center rounded-[10px] bg-accent-soft text-accent-ink">{icon}</span>
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-2 text-sm font-semibold text-fg">{title}{tip && <InfoTip text={tip} />}</p>
          {description}
        </div>
        {children}
      </div>
      {below}
    </div>
  )
}

/** As tall as the line of description it stands in for. */
export const Progress = ({ value }: { value: number }) => (
  <span className="flex h-4 items-center gap-2.5">
    <ProgressBar value={value} className="flex-1" />
    <span className="w-8 text-right text-xs font-semibold text-fg-2 tabular-nums">{value}%</span>
  </span>
)

/** Deletes the files a setting keeps. Hidden, it leaves its room. Disabled, it
 *  still shows its tip, which says why. */
export function DeleteFiles({ label, tip = label, disabled, hidden, onClick }: {
  label: string
  tip?: string
  disabled?: boolean
  hidden?: boolean
  onClick: () => void
}) {
  return (
    <button
      type="button"
      aria-label={label}
      data-tip={tip}
      data-tip-align="end"
      disabled={disabled}
      onClick={onClick}
      className={cn('grid size-7 shrink-0 cursor-pointer place-items-center rounded-lg text-muted enabled:hover:bg-danger-soft enabled:hover:text-danger disabled:cursor-default disabled:text-muted/40', hidden && 'invisible')}
    >
      <TrashIcon size={14} weight="bold" />
    </button>
  )
}

/** A titled block of a settings tab. */
export function SettingsGroup({ title, children, className = '' }: { title: string; children: ReactNode; className?: string }) {
  return (
    <section className={`flex min-w-0 flex-col ${className}`}>
      <h2 className="mb-2 text-sm font-semibold text-fg-2">{title}</h2>
      {children}
    </section>
  )
}

/** Cards of rows share one look: a hairline between rows. */
export function SettingsCard({ children, className = '' }: { children: ReactNode; className?: string }) {
  return (
    <div className={`flex flex-col divide-y divide-line-soft rounded-2xl bg-panel ring-1 ring-line-soft ring-inset ${className}`}>
      {children}
    </div>
  )
}
