import type { ComponentProps } from 'react'
import { cn } from '../utils'

const VARIANTS = {
  primary: 'bg-accent text-accent-fg hover:bg-accent-hover focus-visible:outline-accent-fg',
  secondary: 'bg-field text-fg-2 ring-1 ring-inset ring-line-soft hover:text-fg hover:ring-muted',
  tinted: 'bg-accent-soft text-accent-ink ring-1 ring-inset ring-accent-line hover:bg-accent-soft-hover hover:ring-accent',
  outline: 'text-fg ring-1 ring-inset ring-muted/55 hover:bg-surface-hover hover:ring-muted',
  chip: 'bg-panel text-fg ring-1 ring-inset ring-muted/55 hover:ring-muted',
  ghost: 'text-fg-2 hover:bg-surface-hover hover:text-fg',
  success: 'bg-success-soft text-success ring-1 ring-inset ring-success/30 hover:bg-success-soft-hover hover:ring-success/60',
  danger: 'text-danger ring-1 ring-inset ring-danger/30 hover:bg-danger-soft hover:ring-danger',
  /** The second click of a delete. Focused as it appears, its edge is its focus ring. */
  'danger-confirm': 'bg-danger-soft text-danger ring-1 ring-inset ring-danger/40 hover:bg-danger-soft-hover hover:ring-danger focus-visible:outline-none focus-visible:ring-danger',
} as const

const SIZES = {
  xs: 'h-6 rounded-md px-2 text-xs',
  sm: 'h-7.5 px-3 text-xs',
  md: 'h-8 px-3.5 text-xs',
  lg: 'h-9 px-5 text-sm',
} as const

type ButtonVariant = keyof typeof VARIANTS
type ButtonSize = keyof typeof SIZES

type Props = ComponentProps<'button'> & { variant?: ButtonVariant; size?: ButtonSize }

export function Button({ variant = 'outline', size = 'md', type = 'button', className, ...props }: Props) {
  return (
    <button
      type={type}
      className={cn(
        'inline-flex shrink-0 cursor-pointer items-center justify-center gap-1.5 rounded-lg font-semibold whitespace-nowrap -outline-offset-2 transition-[color,background-color,box-shadow] duration-120 disabled:pointer-events-none disabled:dimmed',
        VARIANTS[variant],
        SIZES[size],
        className,
      )}
      {...props}
    />
  )
}
