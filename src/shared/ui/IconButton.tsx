import type { ComponentProps } from 'react'
import { cn } from '../utils'

const TONES = {
  quiet: 'text-fg-2 enabled:hover:bg-surface-hover enabled:hover:text-fg',
  /** Accepts or saves. */
  success: 'text-fg-2 enabled:hover:bg-success enabled:hover:text-panel',
  /** Cancels, closes, removes or deletes. */
  danger: 'text-fg-2 hover-danger',
  outlined: 'bg-panel text-fg-2 ring-1 ring-inset ring-muted/55 enabled:hover:text-fg enabled:hover:ring-muted',
  tinted: 'bg-accent-soft text-accent-ink ring-1 ring-inset ring-accent-line enabled:hover:bg-accent-soft-hover enabled:hover:ring-accent',
} as const

const SIZES = {
  xs: 'size-5 rounded-md',
  sm: 'size-6 rounded-md',
  md: 'size-7 rounded-lg',
  lg: 'size-8 rounded-lg',
} as const

type Props = ComponentProps<'button'> & {
  'aria-label': string
  /** `success` and `danger` show only on hover. */
  tone?: keyof typeof TONES
  size?: keyof typeof SIZES
}

/** Disabled, it fades only the icon and keeps its pointer events, so a
 *  `data-tip` can still say why. */
export function IconButton({ tone = 'quiet', size = 'md', className, ...props }: Props) {
  return (
    <button
      type="button"
      className={cn(
        'grid shrink-0 cursor-pointer place-items-center -outline-offset-2 transition-[color,background-color,box-shadow] duration-120 disabled:cursor-default disabled:text-muted/75',
        TONES[tone],
        SIZES[size],
        className,
      )}
      {...props}
    />
  )
}
