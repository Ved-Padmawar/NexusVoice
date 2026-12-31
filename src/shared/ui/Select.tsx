import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode, type WheelEvent } from 'react'
import { CaretDownIcon, MagnifyingGlassIcon } from '@phosphor-icons/react'
import { cn } from '../utils'
import { Popover } from './Popover'

export type SelectOption<T extends string> = {
  value: T
  label: string
  /** Before the label, and in the trigger once picked. */
  icon?: ReactNode
  /** A small title over this option and those after it. */
  heading?: string
  /** A rule under this option (e.g. after "Default" or "Auto-detect"). */
  dividerAfter?: boolean
}

type Props<T extends string> = {
  value: T | null
  options: readonly SelectOption<T>[]
  onChange: (value: T) => void
  'aria-label': string
  /** The trigger's icon, in place of the picked option's own. */
  icon?: ReactNode
  /** Dimmed, before the picked label, in place of an icon: "Sort:". */
  prefix?: string
  placeholder?: string
  disabled?: boolean
  searchPlaceholder?: string
  /** For the trigger. It fills its parent, which sets the width. */
  className?: string
}

/** The trigger becomes a search field when the list is longer than this. */
const SEARCH_AFTER = 12

/** A listbox in a popover. Arrow keys move, Enter picks, typing searches when
 *  the list is long enough to need it. */
export function Select<T extends string>({
  value, options, onChange, 'aria-label': label, icon: ownIcon, prefix, placeholder = 'Select…', disabled,
  searchPlaceholder = 'Search', className,
}: Props<T>) {
  const listId = useId()
  const boxRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const listRef = useRef<HTMLDivElement>(null)
  /** Where the mouse rests on the list, until a key takes over. */
  const mouseRef = useRef<{ x: number; y: number } | null>(null)
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [active, setActive] = useState(0)
  /** Used with the mouse: the trigger gets focus back without its ring. */
  const [byMouse, setByMouse] = useState(false)

  const searchable = options.length > SEARCH_AFTER
  const searching = open && searchable
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase()
    return q ? options.filter((o) => [o.label, o.value].some((text) => text.toLowerCase().includes(q))) : options
  }, [options, query])
  const current = options.find((o) => o.value === value)
  const icon = prefix ? undefined : ownIcon ?? current?.icon

  const openList = (clicked: boolean) => {
    setByMouse(clicked)
    mouseRef.current = null
    setQuery('')
    setActive(Math.max(0, options.findIndex((o) => o.value === value)))
    setOpen(true)
  }

  useEffect(() => {
    if (!open) return
    const frame = requestAnimationFrame(() => {
      if (!searchable) listRef.current?.focus()
      listRef.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'center' })
    })
    return () => cancelAnimationFrame(frame)
  }, [open, searchable])

  const pick = (v: T) => {
    onChange(v)
    setOpen(false)
    triggerRef.current?.focus()
  }

  const moveTo = (i: number) => {
    mouseRef.current = null
    setActive(i)
    listRef.current?.querySelector(`[data-index="${i}"]`)?.scrollIntoView({ block: 'nearest' })
  }

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); moveTo(Math.min(shown.length - 1, active + 1)) }
    else if (e.key === 'ArrowUp') { e.preventDefault(); moveTo(Math.max(0, active - 1)) }
    else if (e.key === 'Enter') { e.preventDefault(); const o = shown[active]; if (o) pick(o.value) }
  }

  const activate = (target: Element | null) => {
    const row = target?.closest<HTMLElement>('[data-index]')
    if (row && listRef.current?.contains(row)) setActive(Number(row.dataset.index))
  }
  const onMouse = (e: PointerEvent | WheelEvent) => {
    mouseRef.current = { x: e.clientX, y: e.clientY }
    activate(e.target as Element)
  }
  // Scrolling moves the rows under a still mouse, which sends no move of its own.
  const onScroll = () => {
    const mouse = mouseRef.current
    if (mouse) activate(document.elementFromPoint(mouse.x, mouse.y))
  }

  return (
    <div ref={boxRef} className="relative w-full min-w-0">
      <button
        ref={triggerRef}
        type="button"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        disabled={disabled}
        // A key press clicks too, with no `detail`.
        onClick={(e) => (open ? setOpen(false) : openList(e.detail > 0))}
        onFocus={(e) => {
          const from = e.relatedTarget
          if (!boxRef.current?.contains(from) && !listRef.current?.contains(from)) setByMouse(false)
        }}
        onKeyDown={(e) => { if (!open && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) { e.preventDefault(); openList(false) } }}
        className={cn(
          'flex h-9 w-full min-w-0 cursor-pointer items-center gap-2 rounded-lg bg-field px-3 text-left text-sm text-fg shadow-(--shadow-sm) ring-1 ring-line ring-inset squircle-[16px] disabled:cursor-not-allowed disabled:dimmed',
          !open && 'hover:ring-muted focus-visible:ring-line',
          byMouse && 'outline-none',
          className,
        )}
      >
        <span className={cn('flex min-w-0 flex-1 items-center gap-2', searching && 'invisible')}>
          {icon && <span className="flex shrink-0">{icon}</span>}
          {prefix && <span className="shrink-0 text-muted">{prefix}</span>}
          <span className={cn('min-w-0 flex-1 truncate', !current && 'text-muted')}>{current?.label ?? placeholder}</span>
        </span>
        <CaretDownIcon
          size={12}
          weight="bold"
          className={cn('shrink-0 text-fg-2 transition-transform duration-150 ease-out-quint', open && 'rotate-180')}
        />
      </button>
      {searching && (
        <label className="absolute inset-y-0 right-8 left-3 flex items-center gap-2 text-muted">
          <MagnifyingGlassIcon size={14} weight="bold" className="shrink-0" />
          <input
            autoFocus
            autoComplete="off"
            value={query}
            onChange={(e) => { setQuery(e.target.value); setActive(0) }}
            onKeyDown={onKeyDown}
            placeholder={searchPlaceholder}
            aria-label={searchPlaceholder}
            aria-controls={listId}
            className="w-0 flex-1 bg-transparent text-sm text-fg placeholder:text-muted"
          />
        </label>
      )}

      <Popover
        open={open}
        onOpenChange={setOpen}
        anchorRef={boxRef}
        focusRef={triggerRef}
        anchorWidth
        // Opens at once, in place; only closing fades.
        className="translate-y-0 bg-surface shadow-(--shadow-lg) transition-[opacity,display] duration-120 ease-out squircle-[20px] data-open:transition-none"
      >
        <div
          ref={listRef}
          id={listId}
          role="listbox"
          aria-label={label}
          tabIndex={-1}
          onKeyDown={onKeyDown}
          onPointerMove={onMouse}
          onWheel={onMouse}
          onPointerLeave={() => { mouseRef.current = null }}
          onScroll={onScroll}
          className="flex max-h-68 scroll-py-1.25 scrollbar-none flex-col gap-0.5 overflow-y-auto overscroll-none p-1.25 outline-none"
        >
          {shown.map((o, i) => {
            const selected = o.value === value
            return (
              <div key={o.value}>
                {o.heading && !query && <p className="px-2 pt-1.5 pb-1 text-xs text-muted">{o.heading}</p>}
                <div
                  role="option"
                  aria-label={o.label}
                  aria-selected={selected}
                  data-index={i}
                  onClick={() => { setByMouse(true); pick(o.value) }}
                  className={cn(
                    'flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 text-sm squircle-[14px]',
                    i === active ? 'bg-surface-hover text-fg' : 'text-fg-2',
                    selected && 'bg-accent-soft font-medium text-accent-ink',
                    selected && i === active && 'bg-accent-soft-hover',
                  )}
                >
                  {o.icon && <span className={cn('flex shrink-0', !selected && (i === active ? 'text-fg-2' : 'text-muted'))}>{o.icon}</span>}
                  <span className={"min-w-0 flex-1 truncate"}>{o.label}</span>
                </div>
                {o.dividerAfter && !query && i < shown.length - 1 && <hr className="mx-2 mt-1.25 mb-0.75 border-fg/20" />}
              </div>
            )
          })}
          {shown.length === 0 && <p className="px-2 py-1.5 text-sm text-muted">No matches.</p>}
        </div>
      </Popover>
    </div>
  )
}
