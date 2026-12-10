import { useEffect, useState, type KeyboardEvent } from 'react'
import { ListBulletsIcon, MicrophoneIcon } from '@phosphor-icons/react'
import { extractErrorMessage } from '../shared/errors'
import { Button } from '../shared/ui/Button'
import { SectionState } from '../shared/ui/SectionState'
import { cn } from '../shared/utils'
import { stopIfPlaying } from '../features/history/playback'
import { useSlice } from '../app/mirror'
import { State } from './Center'
import { MeetingHeader, type Tab } from './MeetingHeader'
import { MeetingPlayer } from './MeetingPlayer'
import { MeetingStatus } from './MeetingStatus'
import { Summary } from './Summary'
import { Transcript } from './Transcript'
import { useMeeting } from './queries'

const TABS: { id: Tab; label: string }[] = [
  { id: 'transcript', label: 'Transcript' },
  { id: 'summary', label: 'Summary' },
]

/** Left and Right move between the tabs and open the one they land on. */
function onTabKey(e: KeyboardEvent<HTMLElement>) {
  const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
  if (!step) return
  e.preventDefault()
  const tabs = Array.from(e.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]'))
  const next = tabs[(tabs.indexOf(document.activeElement as HTMLElement) + step + tabs.length) % tabs.length]
  next.focus()
  next.click()
}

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
export function MeetingDetail({ id, onOpenSettings }: { id: number; onOpenSettings: () => void }) {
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
          <div
            role="tablist"
            aria-label="Meeting"
            onKeyDown={onTabKey}
            className={cn('mt-4.5 flex gap-5 border-b border-line-soft px-10 max-[959px]:px-7', meeting.status !== 'done' && 'invisible')}
          >
            {TABS.map(({ id: tabId, label }) => (
              <button
                key={tabId}
                type="button"
                role="tab"
                id={`meeting-tab-${tabId}`}
                aria-selected={tab === tabId}
                aria-controls="meeting-panel"
                tabIndex={tab === tabId ? 0 : -1}
                onClick={() => setTab(tabId)}
                className="relative h-8.5 cursor-pointer text-base font-semibold text-muted transition-colors duration-120 hover:text-fg aria-selected:text-fg after:absolute after:inset-x-0 after:bottom-0 after:h-0.5 after:scale-x-0 after:rounded-t-xs after:bg-accent after:transition-[scale] after:duration-200 after:ease-out-quint after:content-[''] aria-selected:after:scale-x-100"
              >
                {label}
              </button>
            ))}
          </div>
          <div id="meeting-panel" role="tabpanel" aria-labelledby={`meeting-tab-${tab}`} className="relative min-h-0">
            <div className="h-full overflow-y-auto overscroll-none [scrollbar-gutter:stable]">
              {meeting.status !== 'done' ? (
                <MeetingStatus meeting={meeting} />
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
