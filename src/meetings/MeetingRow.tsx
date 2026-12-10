import { memo, useState, type ReactNode } from 'react'
import { XIcon } from '@phosphor-icons/react'
import type { MeetingListItem } from '../shared/bindings'
import { cn, fmtClock } from '../shared/utils'
import { navItem } from '../shared/ui/navItem'
import { renameMeeting } from './actions'
import { InlineEdit } from './InlineEdit'
import { MeetingMenu } from './MeetingMenu'
import { PHASE_LABEL, formatDay, formatDuration, formatTime } from './format'
import { usePhase, useProgress, useRecordingSeconds } from './queries'

/** One anatomy for every unfinished state: a dot and a word, in the meta line's
 *  place. The word, not the dot's colour, says which. */
function Status({ className, dot, children }: { className: string; dot: string; children: ReactNode }) {
  return (
    <span className={cn('inline-flex items-center gap-1.5 font-semibold', className)}>
      <span aria-hidden="true" className={cn('size-1.5 shrink-0 bg-current', dot)} />
      {children}
    </span>
  )
}

// The plain danger colour falls just short of 4.5:1 on the light themes' darker sidebar.
const DANGER_INK = 'text-[color-mix(in_oklab,var(--fg)_12%,var(--danger))]'

function RecordingStatus() {
  return <Status className={DANGER_INK} dot="animate-pulse rounded-full">Recording {fmtClock(useRecordingSeconds())}</Status>
}

function ProcessingStatus({ id }: { id: number }) {
  const phase = usePhase(id)
  const progress = useProgress(id) ?? 0
  return (
    <Status className="text-accent-ink" dot="rounded-full">
      {phase ? PHASE_LABEL[phase] : 'Processing'}{progress > 0 && ` ${Math.floor(progress * 100)}%`}
    </Status>
  )
}

/** The thin bar along a processing row's foot. */
function RowBar({ id }: { id: number }) {
  const progress = useProgress(id) ?? 0
  return (
    <span aria-hidden="true" className="absolute inset-x-3 bottom-0.75 h-0.5 overflow-hidden rounded-xs bg-line-soft">
      <span className="absolute inset-0 origin-left bg-accent transition-transform duration-200 ease-linear" style={{ transform: `scaleX(${progress})` }} />
    </span>
  )
}

function Meta({ meeting }: { meeting: MeetingListItem }) {
  switch (meeting.status) {
    case 'recording': return <RecordingStatus />
    case 'queued': return <Status className="text-muted" dot="rounded-full bg-transparent ring-[1.5px] ring-current ring-inset">Queued</Status>
    case 'processing': return <ProcessingStatus id={meeting.id} />
    case 'failed': return <Status className={DANGER_INK} dot="size-1.25 rotate-45 rounded-[1.5px]">Failed</Status>
    case 'done': return `${formatDay(meeting.createdAt)}, ${formatTime(meeting.createdAt)} · ${formatDuration(meeting.durationMs)}`
  }
}

const SHOW_DOTS = 'opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 aria-expanded:opacity-100'

/** One meeting in the sidebar. The whole row selects it; ⋯ opens its menu. */
export const MeetingRow = memo(function MeetingRow({ meeting, active, onSelect }: {
  meeting: MeetingListItem
  active: boolean
  onSelect: (id: number) => void
}) {
  const [renaming, setRenaming] = useState(false)
  const { id, title, status } = meeting
  const titleClass = cn('block h-5 text-base/5', active ? 'font-semibold text-fg' : 'font-medium text-fg-2 group-hover:text-fg')
  const body = (
    <>
      {renaming ? (
        <span className={cn(titleClass, 'relative')}>
          <InlineEdit
            aria-label="Meeting name"
            value={title}
            editing
            onEditingChange={setRenaming}
            onSave={renameMeeting(id)}
            className="absolute inset-0 h-5 w-full field-sizing-fixed bg-transparent px-0 font-[inherit]"
          />
        </span>
      ) : (
        <span className={cn(titleClass, 'truncate')}>{title}</span>
      )}
      <span className="block h-4 truncate text-xs/4 font-normal text-muted tabular-nums">
        <Meta meeting={meeting} />
      </span>
    </>
  )

  return (
    <li className={cn(navItem(active), 'group flex-col items-stretch gap-0 overflow-hidden py-2 pr-8.5 pl-3')}>
      {renaming ? (
        <div>{body}</div>
      ) : (
        <button
          type="button"
          aria-current={active ? 'true' : undefined}
          onClick={() => onSelect(id)}
          className="block w-full min-w-0 cursor-pointer text-left outline-none after:absolute after:inset-0 after:rounded-md after:content-[''] focus-visible:after:ring-2 focus-visible:after:ring-accent focus-visible:after:ring-inset"
        >
          {body}
        </button>
      )}
      {renaming ? (
        <button
          type="button"
          aria-label="Cancel rename"
          onMouseDown={e => e.preventDefault()}
          onClick={() => setRenaming(false)}
          className="absolute top-1/2 right-1.5 grid size-7 -translate-y-1/2 cursor-pointer place-items-center rounded-lg text-muted hover:bg-surface-hover hover:text-fg"
        >
          <XIcon size={14} weight="bold" />
        </button>
      ) : (
        <MeetingMenu
          meeting={meeting}
          hasTranscript={meeting.hasTranscript}
          hasAudio={meeting.hasAudio}
          onRename={() => setRenaming(true)}
          className={cn('absolute top-1/2 right-1.5 -translate-y-1/2', active ? 'opacity-100' : SHOW_DOTS)}
        />
      )}
      {status === 'processing' && <RowBar id={id} />}
    </li>
  )
})
