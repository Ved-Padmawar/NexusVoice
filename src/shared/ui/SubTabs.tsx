import { cn } from '../utils'
import type { SegmentedOption } from './Segmented'

/** Underlined choices inside a page's tab, so they read apart from the boxed
 *  tabs above them. */
export function SubTabs<T extends string>({ value, options, onChange, 'aria-label': label }: {
  value: T
  options: readonly SegmentedOption<T>[]
  onChange: (value: T) => void
  'aria-label': string
}) {
  return (
    <div role="radiogroup" aria-label={label} className="flex gap-5">
      {options.map((o) => {
        const on = o.value === value
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={on}
            onClick={() => onChange(o.value)}
            className={cn(
              'inline-flex h-8 cursor-pointer items-center gap-1.5 border-b-2 text-sm font-semibold whitespace-nowrap transition-colors select-none',
              on ? 'border-accent text-accent-ink' : 'border-transparent text-muted hover:text-fg',
            )}
          >
            {o.label}
          </button>
        )
      })}
    </div>
  )
}
