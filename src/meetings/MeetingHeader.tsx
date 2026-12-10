import { useState } from 'react'
import { CopyIcon, PencilSimpleIcon } from '@phosphor-icons/react'
import type { MeetingDetail } from '../shared/bindings'
import { Button } from '../shared/ui/Button'
import { ICON_BUTTON } from '../shared/ui/iconButton'
import { plural } from '../shared/utils'
import { copyToClipboard } from '../shared/clipboard'
import { renameMeeting } from './actions'
import { InlineEdit } from './InlineEdit'
import { MeetingMenu } from './MeetingMenu'
import { formatDay, formatDuration, formatTime, formatWeekday, transcriptText } from './format'

export type Tab = 'transcript' | 'summary'

function facts(meeting: MeetingDetail) {
  const { source, createdAt, durationMs, status, segments } = meeting
  const list = source === 'file'
    ? ['Imported file', `${formatDay(createdAt)}, ${formatTime(createdAt)}`]
    : [formatWeekday(createdAt), formatTime(createdAt)]
  list.push(formatDuration(durationMs))
  const speakers = new Set(segments.map(s => s.speaker)).size
  if (status === 'done' && speakers > 0) list.push(plural(speakers, 'speaker'))
  return list
}

/** The title (renamed with the pencil), what the meeting is, and what can be
 *  done with it. Its place is kept in every state, so nothing moves between them. */
export function MeetingHeader({ meeting, tab }: { meeting: MeetingDetail; tab: Tab }) {
  const [renaming, setRenaming] = useState(false)
  const summary = tab === 'summary'
  const text = summary ? meeting.summary : transcriptText(meeting)
  const canCopy = meeting.status === 'done' && !!text

  return (
    <header className="flex items-start gap-4 px-10 pt-1.5 max-[959px]:px-7">
      <div className="min-w-0 flex-1">
        <h1 className="flex h-8 items-center gap-1.5 text-xl/8 font-semibold tracking-[-0.015em] text-fg">
          {renaming ? (
            <InlineEdit
              aria-label="Meeting name"
              value={meeting.title}
              editing
              onEditingChange={setRenaming}
              withButtons
              onSave={renameMeeting(meeting.id)}
              className="h-8 max-w-[calc(100%-68px)] px-0"
            />
          ) : (
            <span className="min-w-0 truncate">{meeting.title}</span>
          )}
          {!renaming && (
            <button
              type="button"
              aria-label="Rename meeting"
              data-tip="Rename"
              onClick={() => setRenaming(true)}
              className={ICON_BUTTON}
            >
              <PencilSimpleIcon size={14} />
            </button>
          )}
        </h1>
        <p className="mt-0.5 truncate text-sm text-muted tabular-nums">{facts(meeting).join(' · ')}</p>
      </div>
      <div className="flex items-center gap-1 pt-0.5">
        <Button
          variant="secondary"
          size="sm"
          aria-label={summary ? 'Copy summary' : 'Copy transcript'}
          className={canCopy ? undefined : 'invisible'}
          onClick={() => text && copyToClipboard(text, summary ? 'Summary copied' : 'Transcript copied')}
        >
          <CopyIcon size={13} />Copy
        </Button>
        <MeetingMenu meeting={meeting} hasTranscript={meeting.segments.length > 0} hasAudio={meeting.audioPath !== null} placement="bottom-end" className="size-7.5" />
      </div>
    </header>
  )
}
