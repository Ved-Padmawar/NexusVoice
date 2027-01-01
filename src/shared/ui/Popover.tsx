import {
  useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState,
  type ComponentProps, type CSSProperties, type ReactNode, type RefObject,
} from 'react'
import { createPortal } from 'react-dom'
import { cn } from '../utils'
import { insideNewerLayer, layerCount, registerLayer, type Layer } from './dismissLayers'

/** `side` opens beside the anchor (left, or right without room), top-aligned. */
type Placement = 'bottom-start' | 'bottom-end' | 'side'

type Props = {
  open: boolean
  onOpenChange: (open: boolean) => void
  anchorRef: RefObject<HTMLElement | null>
  /** The trigger, when the panel uses a different element for positioning. */
  focusRef?: RefObject<HTMLElement | null>
  placement?: Placement
  /** Exactly as wide as the anchor. */
  anchorWidth?: boolean
  /** Gap between anchor and panel. */
  offset?: number
  'aria-label'?: string
  className?: string
  children: ReactNode
}

type Position = { top: number; left: number; width?: number; maxHeight?: number; above: boolean }

const MARGIN = 8
/** Clear of the title bar (32px), whose buttons must stay in reach. */
const TOP = 32 + MARGIN

/** A panel anchored to its trigger, in a portal so no scroller clips it. It
 *  opens where it fits, below first, and scrolls when it fits nowhere. Closes
 *  on Escape or a click outside it and any popover opened from it. */
export function Popover({
  open, onOpenChange, anchorRef, focusRef = anchorRef, placement = 'bottom-start', anchorWidth = false, offset = 6,
  'aria-label': label, className, children,
}: Props) {
  const panelRef = useRef<HTMLDivElement>(null)
  const layerRef = useRef<Layer | null>(null)
  /** Picked on opening and kept, so a resize never flips the panel. */
  const aboveRef = useRef<boolean | null>(null)
  const [pos, setPos] = useState<Position | null>(null)
  const dismiss = useEffectEvent(() => {
    onOpenChange(false)
    focusRef.current?.focus()
  })
  const onPointer = useEffectEvent((e: PointerEvent) => {
    const target = e.target as Node
    const inside = [panelRef, anchorRef].some(r => r.current?.contains(target))
      || (layerRef.current !== null && insideNewerLayer(layerRef.current, target))
    if (!inside) onOpenChange(false)
  })

  const place = useCallback(() => {
    const anchor = anchorRef.current
    const panel = panelRef.current
    if (!anchor || !panel) return
    const a = anchor.getBoundingClientRect()
    const w = anchorWidth ? a.width : panel.offsetWidth
    const h = panel.scrollHeight
    if (placement === 'side') {
      const left = a.left - offset - w >= MARGIN ? a.left - offset - w : a.right + offset
      const top = Math.max(TOP, Math.min(a.top, window.innerHeight - h - MARGIN))
      setPos({ top, left, above: false })
      return
    }
    const below = window.innerHeight - a.bottom - offset - MARGIN
    const over = a.top - offset - TOP
    const above = aboveRef.current ??= h > below && over > below
    const maxHeight = Math.max(0, above ? over : below)
    const top = above ? a.top - offset - Math.min(h, maxHeight) : a.bottom + offset
    let left = placement === 'bottom-end' ? a.right - w : a.left
    left = Math.min(Math.max(MARGIN, left), window.innerWidth - w - MARGIN)
    setPos({ top, left, width: anchorWidth ? a.width : undefined, maxHeight, above })
  }, [anchorRef, anchorWidth, offset, placement])

  useLayoutEffect(() => {
    if (!open) return
    aboveRef.current = null
    place()
  }, [open, place])

  useLayoutEffect(() => {
    if (!open) return
    const layer: Layer = { escape: () => dismiss(), contains: node => !!panelRef.current?.contains(node) }
    layerRef.current = layer
    const unregister = registerLayer(layer)
    // A list opened from this panel is mounted before it, so DOM order would put it underneath.
    panelRef.current!.style.zIndex = String(50 + layerCount())
    return () => {
      layerRef.current = null
      unregister()
    }
  }, [open])

  useEffect(() => {
    if (!open) return
    const pointer = (event: PointerEvent) => onPointer(event)
    const observer = new ResizeObserver(place)
    if (panelRef.current) observer.observe(panelRef.current)
    document.addEventListener('pointerdown', pointer, true)
    window.addEventListener('resize', place)
    window.addEventListener('scroll', place, true)
    return () => {
      observer.disconnect()
      document.removeEventListener('pointerdown', pointer, true)
      window.removeEventListener('resize', place)
      window.removeEventListener('scroll', place, true)
    }
  }, [open, place])

  // Always mounted: CSS fades it in and out, holding `display` until the fade ends.
  return createPortal(
    <div
      ref={panelRef}
      aria-label={label}
      data-open={open || undefined}
      aria-hidden={!open}
      inert={!open}
      className={cn(
        // Never wider than the window (MARGIN each side).
        'fixed hidden max-w-[calc(100vw-16px)] translate-y-(--dy) overflow-x-hidden overflow-y-auto rounded-xl bg-panel text-fg opacity-0 shadow-(--shadow-md) outline outline-line -outline-offset-1',
        'transition-[opacity,translate,display] transition-discrete duration-200 ease-out-quint',
        'data-open:block data-open:translate-y-0 data-open:opacity-100',
        'starting:data-open:translate-y-(--dy) starting:data-open:opacity-0',
        className,
      )}
      // Hidden until first placed (before paint), so it never shows in the wrong place.
      style={{
        ...(pos ? { top: pos.top, left: pos.left, width: pos.width, maxHeight: pos.maxHeight } : { top: 0, left: 0, visibility: 'hidden' }),
        ['--dy' as string]: pos?.above ? '4px' : '-4px',
      } satisfies CSSProperties}
    >
      {children}
    </div>,
    document.body,
  )
}

/** A full-width row in a menu: options touch the menu's edges. */
export function MenuItem({ className, type = 'button', ...props }: ComponentProps<'button'>) {
  return (
    <button
      type={type}
      className={cn(
        'flex h-9 w-full cursor-pointer items-center gap-2.5 px-3.5 text-left text-sm text-fg-2 outline-none hover:bg-surface-hover hover:text-fg focus-visible:bg-surface-hover focus-visible:text-fg disabled:pointer-events-none disabled:dimmed',
        className,
      )}
      {...props}
    />
  )
}
