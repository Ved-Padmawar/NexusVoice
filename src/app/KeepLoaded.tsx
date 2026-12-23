import { NO_FILTERS, useDailyWords, useHistoryFeed, useStats, WAVE_DAYS } from '../features/history/queries'
import { useCatalog, useHardwareProfile, useLanguages } from '../features/models/queries'
import { useInputDevices } from '../features/settings/queries'

/** Holds what the pages show, so each opens complete. An unwatched query is
 *  dropped after five minutes, and misses the dictations made while its page
 *  is closed. */
export function KeepLoaded() {
  useHistoryFeed('', NO_FILTERS)
  useStats()
  useDailyWords(WAVE_DAYS)
  useCatalog()
  useLanguages()
  useInputDevices()
  useHardwareProfile()
  return null
}
