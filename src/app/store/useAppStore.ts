import { create } from 'zustand'
import { persist } from 'zustand/middleware'
import { createAppSlice, type AppSlice } from './appSlice'
import { createCudaSlice, type CudaSlice } from '../../features/models/cudaSlice'
import { createUiSlice, DEFAULT_THEME, THEME_NAMES, type UiSlice } from './uiSlice'
import { createUpdateSlice, type UpdateSlice } from './updateSlice'

export const STORE_PERSIST_KEY = 'nexus-voice-storage'

export { THEME_NAMES, type ThemeName } from './uiSlice'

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
      partialize: (state) => ({ theme: state.theme, activeRoute: state.activeRoute, activeSettingsTab: state.activeSettingsTab, modelChosen: state.modelChosen, cudaOfferSeen: state.cudaOfferSeen }),
      version: 4,
      migrate: (persisted, from) => {
        const state = { ...(persisted as Record<string, unknown> | undefined) }
        // A retired theme has no stylesheet and would render unthemed.
        if (state.theme !== undefined && !(THEME_NAMES as readonly unknown[]).includes(state.theme)) {
          state.theme = DEFAULT_THEME
        }
        if (from < 3) {
          // The pill's themes moved into Appearance; hotkeys into General.
          if (state.activeSettingsTab === 'pill') state.activeSettingsTab = 'appearance'
          if (state.activeSettingsTab === 'shortcuts') state.activeSettingsTab = 'general'
        }
        return state as unknown as AppState
      },
    }
  )
)
