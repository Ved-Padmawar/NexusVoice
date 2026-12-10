import { toast } from 'sonner'
import { commands, type MeetingExportFormat } from '../shared/bindings'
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

export const retryMeeting = (id: number) => attempt(() => commands.retryMeeting(id), 'Could not retry')

export function copyText(text: string, done: string) {
  navigator.clipboard.writeText(text).then(() => toast.success(done), () => toast.error('Could not copy to the clipboard'))
}

/** Copies a meeting's transcript, read fresh so a list row needn't hold it. */
export const copyTranscript = (id: number) =>
  attempt(async () => copyText(transcriptText(await commands.getMeeting(id)), 'Transcript copied'), 'Could not copy the transcript')

/** Saves a meeting's notes to Downloads, with a way to find the file. */
export const exportMeeting = (id: number, format: MeetingExportFormat) =>
  attempt(async () => {
    const path = await commands.exportMeeting(id, format)
    toast.success('Exported to Downloads', {
      description: path,
      action: { label: 'Show in folder', onClick: () => void attempt(() => commands.revealInFolder(path), 'Could not open the folder') },
    })
  }, 'Export failed')

export const showMeetingAudio = (id: number) => attempt(() => commands.showMeetingAudio(id), 'Could not open the folder')
