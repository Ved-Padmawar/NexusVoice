import { StrictMode, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import { QueryClientProvider } from '@tanstack/react-query'
import { extractErrorMessage } from '../shared/errors'
import { logger, logUncaughtErrors } from '../shared/logger'
import { ErrorBoundary } from './ErrorBoundary'
import { mirrorRust, type SliceName } from '../shared/mirror'
import { queryClient } from '../shared/queryClient'

type Options = {
  loading?: ReactNode
  /** Shown when the window can't sync or crashes; `retry` starts over. */
  fallback: (message: string, retry: () => void) => ReactNode
}

/** Render a window once it mirrors the `slices` of Rust's state it shows. */
export function bootstrapMirror(slices: SliceName[], render: () => ReactNode, { loading = null, fallback }: Options) {
  logUncaughtErrors()
  const root = createRoot(document.getElementById('root')!)

  const start = () => {
    root.render(loading)
    mirrorRust(slices).then(() => root.render(
      <StrictMode>
        <ErrorBoundary fallback={reset => fallback('This window ran into a problem.', reset)}>
          <QueryClientProvider client={queryClient}>{render()}</QueryClientProvider>
        </ErrorBoundary>
      </StrictMode>,
    )).catch((error: unknown) => {
      logger.error('could not mirror the backend state', error)
      root.render(fallback(extractErrorMessage(error, 'This window could not sync with NexusVoice.'), start))
    })
  }

  start()
}
