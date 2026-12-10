import type { StateCreator } from 'zustand'
import type { AppState } from './useAppStore'
import type { SettingsTab } from '../routes'

export type UiSlice = {
  activeRoute: string
  activeSettingsTab: SettingsTab
  modelChosen: boolean
  setActiveRoute: (route: string) => void
  setActiveSettingsTab: (tab: SettingsTab) => void
  setModelChosen: (chosen: boolean) => void
}

export const createUiSlice: StateCreator<AppState, [], [], UiSlice> = (set) => ({
  activeRoute: '/',
  activeSettingsTab: 'general',
  modelChosen: false,

  setActiveRoute: (route) => set({ activeRoute: route }),
  setActiveSettingsTab: (tab) => set({ activeSettingsTab: tab }),
  setModelChosen: (chosen) => set({ modelChosen: chosen }),
})
