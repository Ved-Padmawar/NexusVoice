import { ArrowsClockwiseIcon, PushPinIcon } from '@phosphor-icons/react'
import { toastError } from '../../shared/toastError'
import { IconButton } from '../../shared/ui/IconButton'
import { startRetranscribe } from './jobs'
import { setPinned } from './queries'

/** Re-transcribe an entry's audio with the active model. Hidden while the
 *  entry has a job, whose row shows its progress instead. */
export function RetranscribeButton({ id }: { id: number }) {
  return (
    <IconButton
      aria-label="Re-transcribe"
      data-tip="Re-transcribe with the active model"
      onClick={() => void startRetranscribe(id)}
    >
      <ArrowsClockwiseIcon size={15} weight="bold" />
    </IconButton>
  )
}

export function PinButton({ id, pinned }: { id: number; pinned: boolean }) {
  return (
    <IconButton
      aria-label={pinned ? 'Unpin' : 'Pin'}
      data-tip={pinned ? 'Unpin' : 'Pin: keep this audio for good'}
      data-tip-align="end"
      onClick={() => {
        setPinned(id, !pinned).catch((e: unknown) => toastError(e, 'Could not change the pin'))
      }}
      className={pinned ? 'text-accent-ink' : undefined}
    >
      <PushPinIcon size={15} weight={pinned ? 'fill' : 'regular'} />
    </IconButton>
  )
}
