import { useState } from 'react'
import { open } from '@tauri-apps/plugin-dialog'
import { toast } from 'sonner'
import { commands } from '../shared/bindings'
import { extractErrorMessage } from '../shared/errors'
import { useRecordingId } from './queries'

const AUDIO_EXTENSIONS = ['wav', 'mp3', 'm4a', 'flac', 'ogg']

/** Starting a meeting and importing a recording, the two ways one begins. A
 *  new meeting is chosen as soon as it exists. */
export function useNewMeeting(onSelect: (id: number) => void) {
  const recording = useRecordingId() !== null
  const [starting, setStarting] = useState(false)
  const [importing, setImporting] = useState(false)

  const start = async () => {
    setStarting(true)
    try {
      onSelect(await commands.startMeeting())
    } catch (e) {
      toast.error(extractErrorMessage(e, 'Could not start the meeting'))
    } finally {
      setStarting(false)
    }
  }

  const importAudio = async () => {
    setImporting(true)
    try {
      const path = await open({ multiple: false, filters: [{ name: 'Audio', extensions: AUDIO_EXTENSIONS }] })
      if (path) onSelect(await commands.importMeeting(path))
    } catch (e) {
      toast.error(extractErrorMessage(e, 'Could not import that file'))
    } finally {
      setImporting(false)
    }
  }

  return { recording, startDisabled: recording || starting, importDisabled: importing, start: () => void start(), importAudio: () => void importAudio() }
}
