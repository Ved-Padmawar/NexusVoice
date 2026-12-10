import { cn } from '../utils'

/** A sidebar entry: the accent tick on the left edge grows in on the active one. */
export const navItem = (active: boolean) => cn(
  'group relative flex items-center gap-2.25 rounded-md px-2.5 py-1.75 text-[13px] transition-[color,background-color] duration-120',
  "before:absolute before:top-1/2 before:left-0 before:h-4 before:w-0.75 before:-translate-y-1/2 before:rounded-r-[3px] before:bg-accent before:transition-[scale] before:duration-200 before:ease-out-quint before:content-['']",
  active
    ? 'bg-surface font-semibold text-fg before:scale-y-100'
    : 'font-medium text-muted before:scale-y-0 hover:bg-surface hover:text-fg',
)
