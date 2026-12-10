import { useState } from 'react'
import { toast } from 'sonner'
import { commands, events, type MeetingExportFormat } from '../shared/bindings'
import { copyToClipboard } from '../shared/clipboard'
import { extractErrorMessage } from '../shared/errors'
import { transcriptText } from './format'

/** Renames a meeting; a refusal is said once and thrown on, so an edit restores the old title. */
export const renameMeeting = (id: number) => (title: string) =>
  commands.renameMeeting(id, title).catch((e: unknown) => {
    toast.error(extractErrorMessage(e, 'Could not rename the meeting'))
    throw e
  })

/** Runs a command on a meeting and says why when it fails. */
export async function attempt(run: () => Promise<unknown>, failure: string) {
  try {
    await run()
  } catch (e) {
    toast.error(extractErrorMessage(e, failure))
  }
}

/** `attempt` for a button: `pending` holds it disabled while the command runs. */
export function useAttempt() {
  const [pending, setPending] = useState(false)
  const run = async (command: () => Promise<unknown>, failure: string) => {
    setPending(true)
    try {
      await attempt(command, failure)
    } finally {
      setPending(false)
    }
  }
  return [pending, run] as const
}

export const retryMeeting = (id: number) => attempt(() => commands.retryMeeting(id), 'Could not retry')

/** Copies a meeting's transcript, read fresh so a list row needn't hold it. */
export const copyTranscript = (id: number) =>
  attempt(async () => copyToClipboard(transcriptText(await commands.getMeeting(id)), 'Transcript copied'), 'Could not copy the transcript')

/** Saves a meeting's notes to Downloads, with a way to find the file. */
export const exportMeeting = (id: number, format: MeetingExportFormat) =>
  attempt(async () => {
    const path = await commands.exportMeeting(id, format)
    toast.success('Exported to Downloads', {
      description: path,
      action: { label: 'Show in folder', onClick: () => void attempt(() => commands.revealInFolder(path), 'Could not open the folder') },
    })
  }, 'Export failed')

/** Says why a recording stopped by itself. */
export function listenForRecordingEnded() {
  return events.meetingRecordingEnded.listen(({ payload }) => toast.warning(payload))
}

export const showMeetingAudio =(id: number) => attempt(() => commands.showMeetingAudio(id), 'Could not open the folder')
