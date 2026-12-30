import { useCallback } from 'react'
import { useNavigate } from 'react-router'
import { SETTINGS_PAGES, type SettingsPageId } from './pages'

/** Router state that has the opened page point out one setting, by its title. */
export type OpenedSetting = { setting?: string } | null

/** Opens a settings page, at one of its settings if given. */
export function useOpenSettings() {
  const navigate = useNavigate()
  return useCallback((page: SettingsPageId, setting?: string) => {
    void navigate(SETTINGS_PAGES[page].path, { state: { setting } satisfies OpenedSetting })
  }, [navigate])
}
