import type { ReactNode } from 'react'
import { useDelayedFlag } from '../hooks'
import { ErrorScreen } from './ErrorScreen'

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
  /** Content is already on screen: a reload updates it in place instead of
   * unmounting it for the skeleton. */
  hasData?: boolean
}

export function SectionState({ status, error, onRetry, skeleton, children, hasData = false }: Props) {
  const showSkeleton = useDelayedFlag(status === 'pending', 250)

  if (status === 'error' && !hasData) {
    return <ErrorScreen title="Couldn’t load this section" message={error} retry={onRetry} className="py-12" />
  }

  if (status === 'pending' && !hasData) {
    return showSkeleton ? <>{skeleton}</> : null
  }

  return <>{children}</>
}
