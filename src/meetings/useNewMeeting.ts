import { open } from '@tauri-apps/plugin-dialog'
import { commands } from '../shared/bindings'
import { useAttempt } from './actions'
import { useRecordingId } from './queries'

const AUDIO_EXTENSIONS = ['wav', 'mp3', 'm4a', 'flac', 'ogg']

/** Starting a meeting and importing a recording, the two ways one begins. A
 *  new meeting is chosen as soon as it exists. */
export function useNewMeeting(onSelect: (id: number) => void) {
  const recording = useRecordingId() !== null
  const [starting, runStart] = useAttempt()
  const [importing, runImport] = useAttempt()

  const start = () => runStart(async () => onSelect(await commands.startMeeting()), 'Could not start the meeting')

  const importAudio = () => runImport(async () => {
    const path = await open({ multiple: false, filters: [{ name: 'Audio', extensions: AUDIO_EXTENSIONS }] })
    if (path) onSelect(await commands.importMeeting(path))
  }, 'Could not import that file')

  return { recording, startDisabled: recording || starting, importDisabled: importing, start: () => void start(), importAudio: () => void importAudio() }
}
