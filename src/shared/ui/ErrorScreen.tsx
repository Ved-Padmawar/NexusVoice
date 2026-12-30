import { ArrowCounterClockwiseIcon, WarningIcon } from '@phosphor-icons/react'
import { cn } from '../utils'
import { Button } from './Button'

/** What failed, why, and a way to try again, centred in the room it is given. */
export function ErrorScreen({ title, message, retry, className }: { title: string; message?: string | null; retry: () => void; className?: string }) {
  return (
    <div role="alert" className={cn('flex h-full w-full flex-col items-center justify-center gap-3 p-6 text-center', className)}>
      <span className="grid size-11 place-items-center rounded-xl bg-danger-soft text-danger">
        <WarningIcon size={20} weight="bold" />
      </span>
      <div className="flex flex-col gap-1">
        <p className="text-md font-semibold text-fg">{title}</p>
        {message && <p className="max-w-70 text-sm text-balance text-muted">{message}</p>}
      </div>
      <Button onClick={retry}>
        <ArrowCounterClockwiseIcon size={12} weight="bold" />
        Try again
      </Button>
    </div>
  )
}
