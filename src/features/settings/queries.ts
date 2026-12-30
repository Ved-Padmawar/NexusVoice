import { useCallback } from 'react'
import { useQuery } from '@tanstack/react-query'
import {
  commands,
  type Committed,
  type PillSetting,
  type RecordingInput,
  type SettingsView_Serialize as SettingsView,
} from '../../shared/bindings'
import { toastError } from '../../shared/toastError'
import { useSlice } from '../../shared/mirror'
import { useChoice } from '../../shared/useChoice'
import { isLinux } from '../../shared/platform'
import { queryKeys } from '../../shared/queryKeys'
import type { PillSettings } from '../../shared/types'

/** Devices come and go with no announcement, so each visit enumerates them again. */
export function useInputDevices() {
  return useQuery({
    queryKey: queryKeys.inputDevices,
    queryFn: () => commands.listInputDevices(),
    refetchOnMount: 'always',
  })
}

/** What types transcripts on Linux. Looking spawns a process per tool, and the
 *  tools change only when the user installs one, so it looks again only on request.
 *  Looking can also open the desktop's permission prompt: without `look`, this
 *  is only what was already found. */
export const useInjectionStatus = ({ look }: { look: boolean }) => useQuery({
  queryKey: queryKeys.injectionStatus,
  queryFn: () => commands.getInjectionStatus(),
  staleTime: Infinity,
  enabled: isLinux && look,
})

/** A saved preference, and how to change it: a pick shows until it is saved. */
export function useSetting<K extends keyof SettingsView>(
  key: K,
  save: (value: SettingsView[K]) => Promise<Committed>,
  onError: (error: unknown) => void,
) {
  const saved = useSlice('settings', settings => settings[key])
  const { pending, choose } = useChoice('settings', key, save, onError)
  return [pending ? pending.value : saved, choose] as const
}

/** True while the recording in progress keeps its previous `input`. */
export function useKeptByRecording(input: RecordingInput) {
  return useSlice('recording', recording => recording.deferred.includes(input))
}

/** The pill's saved preferences, which the pill window also follows. */
export function usePillSettings() {
  return useSlice('settings', settings => settings.pill)
}

type PillKind = PillSetting['kind']
export type PillValue<K extends PillKind> = Extract<PillSetting, { kind: K }>['value']

const savePillSetting = (change: PillSetting) => commands.setPillSetting(change)

const pillSaveFailed = (e: unknown) => toastError(e, 'Could not save the pill setting')

/** One pill preference: the pick shows at once, then the saved value. */
export function usePillSetting<K extends PillKind>(kind: K) {
  const saved = useSlice('settings', settings => settings.pill[kind]) as PillValue<K>
  const save = useCallback((value: PillValue<K>) => savePillSetting({ kind, value } as PillSetting), [kind])
  const { pending, choose } = useChoice('settings', `pill.${kind}`, save, pillSaveFailed)
  return [pending ? pending.value : saved, choose] as const
}

/** The pill's preferences with picks still saving already applied. */
export function usePillShown(): PillSettings {
  const saved = usePillSettings()
  const [theme] = usePillSetting('theme')
  const [look] = usePillSetting('look')
  const [waveformStyle] = usePillSetting('waveformStyle')
  const [orbVoice] = usePillSetting('orbVoice')
  const [islandVoice] = usePillSetting('islandVoice')
  const [displayVoice] = usePillSetting('displayVoice')
  const [liveTranscript] = usePillSetting('liveTranscript')
  const [transcriptPlacement] = usePillSetting('transcriptPlacement')
  const [transcriptSize] = usePillSetting('transcriptSize')
  return { ...saved, theme, look, waveformStyle, orbVoice, islandVoice, displayVoice, liveTranscript, transcriptPlacement, transcriptSize }
}
