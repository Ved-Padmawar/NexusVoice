import { useState, type ReactNode } from 'react'
import { InfoIcon, TrashIcon } from '@phosphor-icons/react'
import { Button } from '../../shared/ui/Button'
import { HoverCard } from '../../shared/ui/HoverCard'
import { IconButton } from '../../shared/ui/IconButton'
import { ProgressBar } from '../../shared/ui/ProgressBar'
import { cn } from '../../shared/utils'

const IconTile = ({ children }: { children: ReactNode }) => (
  <span className="grid size-8 shrink-0 place-items-center rounded-[10px] bg-accent-soft text-accent-ink">{children}</span>
)

/** One setting: icon tile, title over a description, its control on the right.
 *  `tip` is the longer explanation, behind an ⓘ. `below` adds a full-width line under the row.
 *  `name` is what the search finds it by, when its title changes. */
export function SettingRow({ icon, title, name = title, tip, description, below, children }: {
  icon: ReactNode
  title: string
  name?: string
  tip?: string
  description?: ReactNode
  below?: ReactNode
  children?: ReactNode
}) {
  return (
    <div data-setting={name} className="flex flex-1 flex-col justify-center gap-2.5 px-4 py-3">
      <div className="flex items-center gap-3">
        <IconTile>{icon}</IconTile>
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-2 text-sm font-semibold text-fg">
            {title}
            {tip && (
              <HoverCard
                icon={<IconTile>{icon}</IconTile>}
                title={title}
                text={tip}
                aria-label={tip}
                className="inline-grid size-4 shrink-0 cursor-help place-items-center rounded-full text-muted transition-colors hover:text-fg"
              >
                <InfoIcon size={14} weight="bold" />
              </HoverCard>
            )}
          </p>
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

/** Deletes the files a setting keeps, once asked twice. Hidden, it leaves its
 *  room. Disabled, it still shows its tip, which says why. */
export function DeleteFiles({ label, tip = label, disabled, hidden, onClick }: {
  label: string
  tip?: string
  disabled?: boolean
  hidden?: boolean
  onClick: () => void
}) {
  const [confirming, setConfirming] = useState(false)
  if (confirming) {
    return (
      // Over the text's free end, so nothing beside it moves.
      <span className="relative h-7 w-7 shrink-0">
        <Button
          variant="danger-confirm"
          autoFocus
          aria-label={`Confirm: ${label}`}
          className="absolute inset-y-0 right-0 h-7"
          onClick={() => { setConfirming(false); onClick() }}
          onBlur={() => setConfirming(false)}
          onKeyDown={e => { if (e.key === 'Escape') setConfirming(false) }}
        >
          {label}?
        </Button>
      </span>
    )
  }
  return (
    <IconButton
      tone="danger"
      aria-label={label}
      data-tip={tip}
      data-tip-align="end"
      disabled={disabled}
      onClick={() => setConfirming(true)}
      className={hidden ? 'invisible' : undefined}
    >
      <TrashIcon size={14} weight="bold" />
    </IconButton>
  )
}

export function Section({ title, note, action, className, children }: {
  title: string
  note?: string
  action?: ReactNode
  className?: string
  children: ReactNode
}) {
  return (
    <section data-setting={title} className={cn('flex min-w-0 flex-col', className)}>
      <div className="mb-2.5 flex min-h-5 items-center gap-2.5">
        <h2 className="shrink-0 text-base leading-5 font-semibold text-fg">{title}</h2>
        {note && <p className="truncate text-sm text-muted">{note}</p>}
        {action && <span className="ml-auto shrink-0">{action}</span>}
      </div>
      {children}
    </section>
  )
}

/** Cards of rows share one look: a hairline between rows. */
export function SettingsCard({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div className={cn('flex flex-col divide-y divide-line-soft rounded-2xl bg-panel ring-1 ring-line-soft ring-inset', className)}>
      {children}
    </div>
  )
}
