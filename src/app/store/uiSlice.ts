import type { StateCreator } from 'zustand'
import type { AppState } from './useAppStore'

export const THEME_NAMES = ['steel', 'midnight', 'mocha', 'crimson', 'canvas', 'dawn', 'breeze', 'blossom'] as const
export type ThemeName = typeof THEME_NAMES[number]
export const DEFAULT_THEME: ThemeName = 'steel'

export type UiSlice = {
  theme: ThemeName
  activeRoute: string
  modelChosen: boolean
  setTheme: (theme: ThemeName) => void
  setActiveRoute: (route: string) => void
  setModelChosen: (chosen: boolean) => void
}

export const createUiSlice: StateCreator<AppState, [], [], UiSlice> = (set) => ({
  theme: DEFAULT_THEME,
  activeRoute: '/',
  modelChosen: false,

  setTheme: (theme) => set({ theme }),
  setActiveRoute: (route) => set({ activeRoute: route }),
  setModelChosen: (chosen) => set({ modelChosen: chosen }),
})
