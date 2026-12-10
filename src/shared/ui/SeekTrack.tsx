import { useRef, type CSSProperties, type KeyboardEvent, type PointerEvent } from 'react'
import { cn } from '../utils'

const KEY_STEP = 0.05

/** A seek line for audio: click or drag to jump, Left and Right to nudge.
 *  `fraction` and what `onSeek` gets are 0 to 1; `onSeek` clamps. Its thumb
 *  shows inside a `.player` that is hovered or loaded (see index.css). */
export function SeekTrack({ fraction, onSeek, className }: {
  fraction: number
  onSeek: (fraction: number) => void
  className?: string
}) {
  const track = useRef<HTMLSpanElement>(null)

  const seekTo = (e: PointerEvent) => {
    const box = track.current?.getBoundingClientRect()
    if (box && box.width > 0) onSeek((e.clientX - box.left) / box.width)
  }
  const onKeyDown = (e: KeyboardEvent) => {
    const step = e.key === 'ArrowRight' ? KEY_STEP : e.key === 'ArrowLeft' ? -KEY_STEP : 0
    if (step) { e.preventDefault(); onSeek(fraction + step) }
  }

  return (
    <span
      ref={track}
      role="slider"
      tabIndex={0}
      aria-label="Seek"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(fraction * 100)}
      className={cn('track', className)}
      style={{ '--p': fraction } as CSSProperties}
      onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); seekTo(e) }}
      onPointerMove={(e) => { if (e.currentTarget.hasPointerCapture(e.pointerId)) seekTo(e) }}
      onKeyDown={onKeyDown}
    >
      <span className="fill" />
      <span className="thumb" />
    </span>
  )
}
