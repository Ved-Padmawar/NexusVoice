import { useEffect, useState } from 'react'
import { ListBulletsIcon, MicrophoneIcon } from '@phosphor-icons/react'
import { extractErrorMessage } from '../shared/errors'
import { Button } from '../shared/ui/Button'
import { SectionState } from '../shared/ui/SectionState'
import { Tabs, type TabOption } from '../shared/ui/Tabs'
import { cn } from '../shared/utils'
import { stopIfPlaying } from '../features/history/playback'
import { useSlice } from '../app/mirror'
import { State } from '../shared/ui/Placeholder'
import { MeetingHeader, type Tab } from './MeetingHeader'
import { MeetingPlayer } from './MeetingPlayer'
import { MeetingProgress } from './MeetingProgress'
import { Summary } from './Summary'
import { Transcript } from './Transcript'
import { useMeeting } from './queries'

const TABS: TabOption<Tab>[] = [
  { value: 'transcript', label: 'Transcript' },
  { value: 'summary', label: 'Summary' },
]

function NoSummary({ onOpenSettings }: { onOpenSettings: () => void }) {
  const on = useSlice('settings', settings => settings.meetings.summary)
  return (
    <State
      icon={<ListBulletsIcon size={18} />}
      title="No summary"
      hint={on ? 'This meeting was transcribed before summaries were turned on.' : 'Turn on “Write a summary” to get one for new meetings.'}
    >
      <Button variant="secondary" onClick={onOpenSettings}>Meeting settings</Button>
    </State>
  )
}

/** One meeting: its header and tabs, then what it's doing or what it produced.
 *  The header and tabs keep their place in every state, so nothing shifts. */
export function MeetingPane({ id, onOpenSettings }: { id: number; onOpenSettings: () => void }) {
  const [tab, setTab] = useState<Tab>('transcript')
  const { data: meeting, status, error, refetch } = useMeeting(id)
  // The audio goes with the meeting it belongs to, and with the tab that shows it.
  useEffect(() => () => stopIfPlaying(id), [id, tab])

  return (
    <SectionState
      status={status}
      error={error ? extractErrorMessage(error, 'The meeting could not be read.') : null}
      onRetry={() => void refetch()}
      skeleton={null}
      hasData={meeting !== undefined}
    >
      {meeting && (
        <div className="grid h-full grid-rows-[auto_auto_minmax(0,1fr)]">
          <MeetingHeader meeting={meeting} tab={tab} />
          <Tabs
            name="meeting"
            aria-label="Meeting"
            value={tab}
            options={TABS}
            onChange={setTab}
            className={cn('mt-4.5 px-10 max-[959px]:px-7', meeting.status !== 'done' && 'invisible')}
          />
          <div id="meeting-panel" role="tabpanel" aria-labelledby={`meeting-tab-${tab}`} className="relative min-h-0">
            <div className="h-full overflow-y-auto overscroll-none [scrollbar-gutter:stable]">
              {meeting.status !== 'done' ? (
                <MeetingProgress meeting={meeting} />
              ) : tab === 'summary' ? (
                meeting.summary ? <Summary markdown={meeting.summary} /> : <NoSummary onOpenSettings={onOpenSettings} />
              ) : meeting.segments.length > 0 ? (
                <Transcript
                  id={meeting.id}
                  source={meeting.source}
                  createdAt={meeting.createdAt}
                  durationMs={meeting.durationMs}
                  audioPath={meeting.audioPath}
                  segments={meeting.segments}
                  speakers={meeting.speakers}
                />
              ) : (
                <State icon={<MicrophoneIcon size={18} />} title="No speech found" hint="This recording had nothing to transcribe." />
              )}
            </div>
            {meeting.status === 'done' && tab === 'transcript' && <MeetingPlayer meeting={meeting} />}
          </div>
        </div>
      )}
    </SectionState>
  )
}
