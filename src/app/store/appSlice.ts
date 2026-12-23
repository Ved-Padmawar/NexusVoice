import { commands } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { logger } from '../../shared/logger'
import { prefetchDailyWords, prefetchStats, prefetchTranscripts } from '../../features/history/queries'
import { prefetchCatalog, prefetchLanguages } from '../../features/models/queries'
import type { StateCreator } from 'zustand'
import type { AppState } from './useAppStore'

export type AppSlice = {
  /** True until the initial page data is ready, or the database has failed. */
  starting: boolean
  startupError: string | null
  startup: () => Promise<void>
}

export const createAppSlice: StateCreator<AppState, [], [], AppSlice> = (set) => {
  let startupInFlight: Promise<void> | null = null
  return {
    starting: true,
    startupError: null,

    startup: () => {
      // StrictMode can start this twice before the first IPC response arrives.
      if (startupInFlight) return startupInFlight
      startupInFlight = (async () => {
        try {
          await commands.waitForAppReady()
        } catch (e) {
          const message = extractErrorMessage(e, 'Database unavailable')
          logger.error('startup failed', message)
          set({ starting: false, startupError: message })
          return
        }
        // Reveal each page with its data together, rather than filling it in
        // after each response. Each query handles its own error state.
        await Promise.all([
          prefetchTranscripts(), prefetchStats(), prefetchDailyWords(), prefetchCatalog(), prefetchLanguages(),
        ])
        set({ starting: false, startupError: null })
      })().finally(() => { startupInFlight = null })
      return startupInFlight
    },
  }
}
