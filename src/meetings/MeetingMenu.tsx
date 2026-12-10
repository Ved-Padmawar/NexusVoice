import { useRef, useState } from 'react'
import {
  ArrowClockwiseIcon, CaretLeftIcon, CaretRightIcon, CopyIcon, DotsThreeIcon, ExportIcon, FolderOpenIcon, PencilSimpleIcon, TrashIcon,
} from '@phosphor-icons/react'
import type { MeetingExportFormat, MeetingStatus } from '../shared/bindings'
import { MenuItem, Popover } from '../shared/ui/Popover'
import { cn } from '../shared/utils'
import { copyTranscript, exportMeeting, retryMeeting, showMeetingAudio } from './actions'
import { useAskDelete } from './askDelete'
import { useRecordingId } from './queries'

const ITEM = '[&_svg]:text-muted hover:[&_svg]:text-fg-2'
const FORMATS: { format: MeetingExportFormat; label: string }[] = [
  { format: 'md', label: 'Markdown' },
  { format: 'txt', label: 'Text' },
  { format: 'srt', label: 'Subtitles' },
]
/** Keeps the keyboard in the menu when one view replaces the other. */
const focus = (item: HTMLButtonElement | null) => item?.focus()
const DANGER = 'text-danger hover:bg-danger-soft hover:text-danger focus-visible:bg-danger-soft focus-visible:text-danger [&_svg]:text-danger hover:[&_svg]:text-danger'

/** The ⋯ menu of one meeting, in its list row and in its header. Rename is
 *  offered only where the title is on screen to edit. */
export function MeetingMenu({ meeting, hasTranscript, hasAudio, onRename, placement = 'bottom-start', className }: {
  meeting: { id: number; title: string; status: MeetingStatus }
  hasTranscript: boolean
  hasAudio: boolean
  onRename?: () => void
  placement?: 'bottom-start' | 'bottom-end'
  className?: string
}) {
  const [open, setOpenState] = useState(false)
  /** The formats replace the actions in place; `back` marks a return, to refocus Export. */
  const [view, setView] = useState<'actions' | 'export' | 'back'>('actions')
  const setOpen = (next: boolean | ((was: boolean) => boolean)) => {
    setOpenState(next)
    setView('actions')
  }
  const trigger = useRef<HTMLButtonElement>(null)
  const askDelete = useAskDelete()
  const { id, title, status } = meeting
  const discard = useRecordingId() === id
  const exportable = status === 'done' && hasTranscript

  /** Closes the menu, returns focus to its trigger, and does `action`. */
  const pick = (action: () => void) => {
    setOpen(false)
    trigger.current?.focus()
    action()
  }

  return (
    <>
      <button
        ref={trigger}
        type="button"
        aria-label={`More actions for ${title}`}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(o => !o)}
        className={cn('grid size-7 shrink-0 cursor-pointer place-items-center rounded-lg text-muted transition-[color,background-color,opacity] duration-120 hover:bg-surface-hover hover:text-fg aria-expanded:bg-surface-hover aria-expanded:text-fg', className)}
      >
        <DotsThreeIcon size={16} weight="bold" />
      </button>
      <Popover open={open} onOpenChange={setOpen} anchorRef={trigger} placement={placement} role="menu" aria-label="Meeting actions" className="w-51">
        {view === 'export' ? (
          <>
            <MenuItem ref={focus} role="menuitem" className={ITEM} onClick={() => setView('back')}>
              <CaretLeftIcon size={14} />Export
            </MenuItem>
            <div aria-hidden="true" className="h-px bg-line-soft" />
            {FORMATS.map(({ format, label }) => (
              <MenuItem key={format} role="menuitem" className={ITEM} onClick={() => pick(() => void exportMeeting(id, format))}>
                {label}<span className="ml-auto font-mono text-2xs text-muted">.{format}</span>
              </MenuItem>
            ))}
          </>
        ) : (
          <>
            {onRename && (
              <MenuItem role="menuitem" className={ITEM} onClick={() => { setOpen(false); onRename() }}>
                <PencilSimpleIcon size={14} />Rename
              </MenuItem>
            )}
            <MenuItem role="menuitem" className={ITEM} disabled={!exportable} onClick={() => pick(() => void copyTranscript(id))}>
              <CopyIcon size={14} />Copy transcript
            </MenuItem>
            <MenuItem
              role="menuitem"
              aria-haspopup="menu"
              ref={view === 'back' ? focus : undefined}
              className={ITEM}
              disabled={!exportable}
              onClick={() => setView('export')}
            >
              <ExportIcon size={14} />Export<CaretRightIcon size={12} className="ml-auto" />
            </MenuItem>
            {hasAudio && (
              <MenuItem role="menuitem" className={ITEM} onClick={() => pick(() => void showMeetingAudio(id))}>
                <FolderOpenIcon size={14} />Show audio file
              </MenuItem>
            )}
            {status === 'failed' && (
              <MenuItem role="menuitem" className={ITEM} onClick={() => pick(() => void retryMeeting(id))}>
                <ArrowClockwiseIcon size={14} />Retry
              </MenuItem>
            )}
            <div aria-hidden="true" className="h-px bg-line-soft" />
            <MenuItem role="menuitem" className={DANGER} onClick={() => pick(() => askDelete({ id, title }))}>
              <TrashIcon size={14} />{discard ? 'Discard' : 'Delete'}
            </MenuItem>
          </>
        )}
      </Popover>
    </>
  )
}
