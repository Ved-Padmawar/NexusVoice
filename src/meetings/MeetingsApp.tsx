import { useCallback, useEffect, useState } from 'react'
import { MicrophoneIcon, UploadSimpleIcon, UsersThreeIcon } from '@phosphor-icons/react'
import { Toaster } from 'sonner'
import { extractErrorMessage } from '../shared/errors'
import { Button } from '../shared/ui/Button'
import { SectionState } from '../shared/ui/SectionState'
import { TitleBar } from '../shared/ui/TitleBar'
import { State } from '../shared/ui/Placeholder'
import { listenForRecordingEnded } from './actions'
import { DeleteMeeting } from './DeleteMeeting'
import { MeetingPane } from './MeetingPane'
import { MeetingSettings } from './MeetingSettings'
import { RecordingPanel } from './RecordingPanel'
import { Sidebar } from './Sidebar'
import { useMeetingIds, useRecordingId } from './queries'
import { useNewMeeting } from './useNewMeeting'

function NoMeetings({ onSelect }: { onSelect: (id: number) => void }) {
  const { startDisabled, importDisabled, start, importAudio } = useNewMeeting(onSelect)
  return (
    <State
      icon={<UsersThreeIcon size={20} />}
      title="No meetings yet"
      hint="Record a meeting, or import a recording to transcribe it. Everything stays on this PC."
    >
      <Button variant="tinted" disabled={startDisabled} onClick={start}>
        <MicrophoneIcon size={13} weight="bold" />New meeting
      </Button>
      <Button variant="secondary" disabled={importDisabled} onClick={importAudio}>
        <UploadSimpleIcon size={13} weight="bold" />Import audio
      </Button>
    </State>
  )
}

/** The Meetings window: the list on the left, the selected meeting or the
 *  one being recorded on the right. */
export function MeetingsApp() {
  const [selected, setSelected] = useState<number | null>(null)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const recordingId = useRecordingId()
  const meetings = useMeetingIds()
  const openSettings = useCallback(() => setSettingsOpen(true), [])
  const closeSettings = useCallback(() => setSettingsOpen(false), [])

  useEffect(() => {
    const listening = listenForRecordingEnded()
    return () => { listening.then(stop => stop()).catch(() => {}) }
  }, [])

  // Nothing chosen shows the recording, else the newest meeting.
  const shownId = selected ?? recordingId ?? meetings.data?.[0] ?? null

  // The next one down takes the place of one that went, as in any list.
  const onRemoved = (id: number) => {
    if (id !== shownId) return
    const list = meetings.data ?? []
    const at = list.indexOf(id)
    setSelected(list[at + 1] ?? list[at - 1] ?? null)
  }

  return (
    <>
      <DeleteMeeting onRemoved={onRemoved}>
        <div className="app-shell grid h-dvh grid-cols-[208px_minmax(0,1fr)] overflow-hidden bg-bg text-base min-[960px]:grid-cols-[232px_minmax(0,1fr)]">
          <Sidebar selected={shownId} onSelect={setSelected} onOpenSettings={openSettings} />
          <div className="relative grid min-h-0 min-w-0 grid-rows-[32px_minmax(0,1fr)]">
            <TitleBar />
            <main className="min-h-0">
              <SectionState
                status={meetings.status}
                error={meetings.error ? extractErrorMessage(meetings.error, 'The meetings could not be read.') : null}
                onRetry={() => void meetings.refetch()}
                skeleton={null}
                hasData={meetings.data !== undefined}
              >
                {shownId === null ? (
                  <NoMeetings onSelect={setSelected} />
                ) : shownId === recordingId ? (
                  <RecordingPanel id={shownId} onStopped={setSelected} />
                ) : (
                  <MeetingPane key={shownId} id={shownId} onOpenSettings={openSettings} />
                )}
              </SectionState>
            </main>
          </div>
          <MeetingSettings open={settingsOpen} onClose={closeSettings} />
        </div>
      </DeleteMeeting>
      <Toaster position="bottom-right" />
    </>
  )
}
