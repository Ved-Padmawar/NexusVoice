import { create } from 'zustand'
import { persist } from 'zustand/middleware'
import type { PillSettings } from '../../shared/bindings'
import { createAppSlice, type AppSlice } from './appSlice'
import { createCudaSlice, type CudaSlice } from '../../features/models/cudaSlice'
import { createUiSlice, type UiSlice } from './uiSlice'
import { createUpdateSlice, type UpdateSlice } from './updateSlice'
import { stashLegacyPill } from './legacyPill'
import { stashLegacyTheme } from './legacyTheme'

export const STORE_PERSIST_KEY = 'nexus-voice-storage'

/** State the frontend owns. Backend data lives in the query cache. */
export type AppState = AppSlice & UiSlice & UpdateSlice & CudaSlice

export const useAppStore = create<AppState>()(
  persist(
    (...args) => ({
      ...createAppSlice(...args),
      ...createUiSlice(...args),
      ...createUpdateSlice(...args),
      ...createCudaSlice(...args),
    }),
    {
      name: STORE_PERSIST_KEY,
      // Main-window prefs only. The backend owns the model selection and the
      // pill's preferences, which the pill window reads too.
      partialize: (state) => ({ activeRoute: state.activeRoute, activeSettingsTab: state.activeSettingsTab, modelChosen: state.modelChosen, cudaOfferSeen: state.cudaOfferSeen }),
      version: 5,
      migrate: (persisted, from) => {
        // `theme` moved to the backend; it is handed over once, not left in the store unread.
        const { theme, pillTheme, waveformStyle, liveTranscript, ...rest } = (persisted ?? {}) as Record<string, unknown>
        if (from < 2) {
          // `steps` was replaced by `spectrum`.
          const style = waveformStyle === 'steps' ? 'spectrum' : waveformStyle
          const pill = { theme: pillTheme, waveformStyle: style, liveTranscript }
          const set = Object.entries(pill).filter(([, v]) => v !== undefined)
          if (set.length > 0) stashLegacyPill(Object.fromEntries(set) as Partial<PillSettings>)
        }
        stashLegacyTheme(theme)
        if (from < 3) {
          // The pill's themes moved into Appearance; hotkeys into General.
          if (rest.activeSettingsTab === 'pill') rest.activeSettingsTab = 'appearance'
          if (rest.activeSettingsTab === 'shortcuts') rest.activeSettingsTab = 'general'
        }
        return rest as unknown as AppState
      },
    }
  )
)
