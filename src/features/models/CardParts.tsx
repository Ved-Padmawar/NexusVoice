import { useEffect, useRef, useState, type ReactNode } from 'react'
import {
  ArrowClockwiseIcon, CheckIcon, CpuIcon, DownloadSimpleIcon, HourglassMediumIcon, PlayIcon, TrashIcon, WarningCircleIcon,
} from '@phosphor-icons/react'
import { Button } from '../../shared/ui/Button'
import { Popover } from '../../shared/ui/Popover'
import { VendorMark } from '../../shared/ui/VendorMark'
import { VENDOR_NAME, vendorForFamily } from '../../shared/vendors'
import { cn } from '../../shared/utils'
import { DownloadProgress } from './DownloadProgress'
import { formatModelSize, type ModelId } from './models'
import { startDownload, useDownload } from './queries'

const ACTION = 'flex-1 hover:bg-accent-soft hover:text-accent-ink hover:ring-accent-line [&_svg]:text-accent-ink'

/** The card every downloadable model uses, speech and speaker models alike:
 *  `selected` is the one in use. */
export function ModelCardFrame({ selected, children }: { selected: boolean; children: ReactNode }) {
  return (
    <article
      className={cn(
        'flex min-w-0 flex-col gap-3 rounded-2xl bg-panel p-4 ring-inset transition-shadow duration-200',
        selected ? 'ring-2 ring-accent' : 'ring-1 ring-line-soft',
      )}
    >
      {children}
    </article>
  )
}

/** Vendor mark, vendor name and badges over the model's name. */
export function ModelCardHeader({ family, name, badges }: { family: string; name: string; badges?: ReactNode }) {
  const vendor = vendorForFamily(family)
  return (
    <header className="flex items-start gap-3">
      <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-field ring-1 ring-line-soft ring-inset">
        {vendor ? <VendorMark vendor={vendor} className="size-5" /> : <CpuIcon size={18} className="text-muted" />}
      </span>
      <div className="min-w-0 flex-1">
        <p className="flex items-center gap-1.5 text-2xs text-muted">
          {vendor && VENDOR_NAME[vendor]}
          {badges}
        </p>
        <h3 className="mt-0.5 truncate text-sm font-semibold text-fg">{name}</h3>
      </div>
    </header>
  )
}

/** The card's own description, with the full text in a popover when it is clipped. */
export function ModelDescription({ family, name, text }: { family: string; name: string; text: string }) {
  const ref = useRef<HTMLParagraphElement>(null)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  const [open, setOpen] = useState(false)
  const vendor = vendorForFamily(family)

  useEffect(() => () => clearTimeout(timer.current), [])

  const show = () => {
    clearTimeout(timer.current)
    timer.current = setTimeout(() => {
      const el = ref.current
      if (el && el.scrollHeight > el.clientHeight + 1) setOpen(true)
    }, 300)
  }
  const hide = () => {
    clearTimeout(timer.current)
    setOpen(false)
  }

  return (
    <>
      <p
        ref={ref}
        tabIndex={0}
        onPointerEnter={show}
        onPointerLeave={hide}
        onFocus={show}
        onBlur={hide}
        className="line-clamp-2 min-h-[2lh] rounded-xs text-xs text-pretty text-muted"
      >
        {text}
      </p>
      <Popover open={open} onOpenChange={setOpen} anchorRef={ref} className="w-72 p-3">
        <div className="flex items-center gap-2.5">
          <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-field">
            {vendor ? <VendorMark vendor={vendor} className="size-4.5" /> : <CpuIcon size={16} className="text-muted" />}
          </span>
          <div className="min-w-0">
            <p className="truncate text-sm font-semibold text-fg">{name}</p>
            {vendor && <p className="text-2xs text-muted">{VENDOR_NAME[vendor]}</p>}
          </div>
        </div>
        <p className="mt-2.5 text-xs leading-normal text-fg-2">{text}</p>
      </Popover>
    </>
  )
}

/** One row: spread across the card, each cell as wide as its content. */
export function ModelFacts({ children }: { children: ReactNode }) {
  return <dl className="flex justify-between gap-3 rounded-xl bg-field px-3 py-2 whitespace-nowrap">{children}</dl>
}

export function ModelFact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt className="text-2xs text-muted">{label}</dt>
      <dd className="mt-0.5 flex items-center gap-1.5 text-xs font-semibold text-fg tabular-nums">{children}</dd>
    </div>
  )
}

/** What can be done with the model: use it, download it, or watch it download.
 *  `onDelete` adds a Delete beside Use for models with no manager of their own. */
export function ModelFooter({ id, sizeBytes, installed, loaded, waiting = false, disabled = false, onUse, onDelete }: {
  id: ModelId
  sizeBytes: number
  installed: boolean
  loaded: boolean
  /** Chosen, but the recording in progress finishes on the previous model. */
  waiting?: boolean
  disabled?: boolean
  onUse: () => void
  onDelete?: () => void
}) {
  // Per-card subscription: a progress tick re-renders only this card.
  const download = useDownload(id)
  const failed = download?.status === 'error'

  return (
    <>
      {failed && download.error && (
        <p className="-mt-1 truncate text-2xs text-danger" title={download.error}>
          <WarningCircleIcon size={11} weight="fill" className="inline align-[-1px]" /> {download.error}
        </p>
      )}

      <footer className="mt-auto flex h-8 items-center gap-2">
        {installed ? (
          <>
            {loaded ? (
              <span className="inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg bg-accent text-xs font-semibold text-accent-fg">
                {waiting
                  ? <><HourglassMediumIcon size={12} weight="bold" />From your next recording</>
                  : <><CheckIcon size={12} weight="bold" />In use</>}
              </span>
            ) : (
              <Button variant="chip" onClick={onUse} disabled={disabled} className={ACTION}>
                <PlayIcon size={12} weight="bold" />Use
              </Button>
            )}
            {onDelete && (
              <Button variant="chip" onClick={onDelete} className="hover:bg-danger-soft hover:text-danger hover:ring-danger/40">
                <TrashIcon size={12} weight="bold" />Delete
              </Button>
            )}
          </>
        ) : download && !failed ? (
          <DownloadProgress id={id} download={download} />
        ) : (
          <Button
            variant="chip"
            onClick={() => void startDownload(id)}
            disabled={disabled}
            className={cn(ACTION, failed && 'text-danger ring-danger/40 hover:bg-danger-soft hover:text-danger hover:ring-danger/60 [&_svg]:text-danger')}
          >
            {failed ? <ArrowClockwiseIcon size={12} weight="bold" /> : <DownloadSimpleIcon size={12} weight="bold" />}
            {failed ? 'Retry' : 'Download'}
            <span className="font-normal tabular-nums opacity-70">{formatModelSize(sizeBytes)}</span>
          </Button>
        )}
      </footer>
    </>
  )
}
