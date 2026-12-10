import { useRef, type KeyboardEvent } from 'react'
import { cn } from '../utils'

export type TabOption<T extends string> = { value: T; label: string }

/** Underline tabs. Only the selected tab is in the tab order; Left, Right, Home
 *  and End select and focus another. `name` ties each tab to its panel: give the
 *  panel `id={`${name}-panel`}` and `aria-labelledby={`${name}-tab-${value}`}`. */
export function Tabs<T extends string>({ name, value, options, onChange, 'aria-label': label, className }: {
  name: string
  value: T
  options: readonly TabOption<T>[]
  onChange: (value: T) => void
  'aria-label': string
  className?: string
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([])

  const onKeyDown = (e: KeyboardEvent) => {
    const at = options.findIndex(o => o.value === value)
    const next = e.key === 'ArrowRight' ? (at + 1) % options.length
      : e.key === 'ArrowLeft' ? (at - 1 + options.length) % options.length
        : e.key === 'Home' ? 0
          : e.key === 'End' ? options.length - 1
            : -1
    if (next < 0) return
    e.preventDefault()
    onChange(options[next].value)
    refs.current[next]?.focus()
  }

  return (
    <div role="tablist" aria-label={label} onKeyDown={onKeyDown} className={cn('flex gap-5 border-b border-line-soft', className)}>
      {options.map((o, i) => (
        <button
          key={o.value}
          ref={(el) => { refs.current[i] = el }}
          type="button"
          role="tab"
          id={`${name}-tab-${o.value}`}
          aria-selected={o.value === value}
          aria-controls={`${name}-panel`}
          tabIndex={o.value === value ? 0 : -1}
          onClick={() => onChange(o.value)}
          className="relative h-8.5 cursor-pointer text-base font-semibold text-muted transition-colors duration-120 hover:text-fg aria-selected:text-fg after:absolute after:inset-x-0 after:bottom-0 after:h-0.5 after:scale-x-0 after:rounded-t-xs after:bg-accent after:transition-[scale] after:duration-200 after:ease-out-quint after:content-[''] aria-selected:after:scale-x-100"
        >
          {o.label}
        </button>
      ))}
    </div>
  )
}
