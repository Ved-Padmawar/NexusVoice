import type { ReactNode } from 'react'
import { WarningCircleIcon, ArrowsClockwiseIcon } from '@phosphor-icons/react'
import { useDelayedFlag } from '../hooks'
import { Button } from './Button'
import { State } from './Placeholder'

type SectionStatus = 'pending' | 'error' | 'success'

interface Props {
  status: SectionStatus
  error?: string | null
  /** Re-run the section's own fetch. */
  onRetry: () => void
  /** Shown (after a short delay) while loading. */
  skeleton: ReactNode
  /** Shown on success. */
  children: ReactNode
  /** Delay before the skeleton appears, to avoid flashing on fast loads. */
  loaderDelayMs?: number
  /** Content is already on screen: a reload updates it in place instead of
   * unmounting it for the skeleton. */
  hasData?: boolean
}

export function SectionState({ status, error, onRetry, skeleton, children, loaderDelayMs = 250, hasData = false }: Props) {
  const showSkeleton = useDelayedFlag(status === 'pending', loaderDelayMs)

  if (status === 'error' && !hasData) {
    return (
      // `contents`, so the placeholder fills the section as if it had no wrapper.
      <div role="alert" className="contents">
        <State icon={<WarningCircleIcon size={20} weight="bold" />} tone="danger" title="Couldn’t load this section" hint={error ?? ''}>
          <Button onClick={onRetry}>
            <ArrowsClockwiseIcon size={12} weight="bold" />
            Try again
          </Button>
        </State>
      </div>
    )
  }

  if (status === 'pending' && !hasData) {
    return showSkeleton ? <>{skeleton}</> : null
  }

  return <>{children}</>
}
