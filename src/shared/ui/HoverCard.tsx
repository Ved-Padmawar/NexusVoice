import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Popover } from './Popover'

const DELAY_MS = 250
/** The card only informs, so closing it moves the focus nowhere. */
const NO_FOCUS = { current: null }

type Props = {
  icon: ReactNode
  title: string
  subtitle?: string | null
  text: string
  /** Open only while the trigger's own text is cut off. */
  whenClipped?: boolean
  className: string
  'aria-label'?: string
  children: ReactNode
}

/** Text that explains itself in a small card, on hover or keyboard focus. */
export function HoverCard({ icon, title, subtitle, text, whenClipped = false, className, 'aria-label': label, children }: Props) {
  const ref = useRef<HTMLSpanElement>(null)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  const [open, setOpen] = useState(false)

  useEffect(() => () => clearTimeout(timer.current), [])

  const show = () => {
    clearTimeout(timer.current)
    timer.current = setTimeout(() => {
      const el = ref.current
      if (el && (!whenClipped || el.scrollHeight > el.clientHeight + 1)) setOpen(true)
    }, DELAY_MS)
  }
  const hide = () => {
    clearTimeout(timer.current)
    setOpen(false)
  }

  return (
    <>
      <span ref={ref} tabIndex={0} aria-label={label} onPointerEnter={show} onPointerLeave={hide} onFocus={show} onBlur={hide} className={className}>
        {children}
      </span>
      <Popover open={open} onOpenChange={setOpen} anchorRef={ref} focusRef={NO_FOCUS} className="w-72 p-3">
        <div className="flex items-center gap-2.5">
          {icon}
          <div className="min-w-0">
            <p className="truncate text-sm font-semibold text-fg">{title}</p>
            {subtitle && <p className="text-xs text-muted">{subtitle}</p>}
          </div>
        </div>
        <p className="mt-2.5 text-xs leading-normal text-pretty whitespace-pre-line text-fg-2">{text}</p>
      </Popover>
    </>
  )
}
