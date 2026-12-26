import { cn } from '../utils'

/** A bar filled to `value` percent. The fill isn't animated: on a fast download
 *  an animation never catches up with the number beside it. */
export const ProgressBar = ({ value, className }: { value: number; className?: string }) => (
  <span className={cn('block h-1 overflow-hidden rounded-full bg-fg/10', className)}>
    <span className="block h-full rounded-full bg-accent" style={{ width: `${value}%` }} />
  </span>
)
