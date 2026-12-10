import { memo } from 'react'
import { GearIcon, MicrophoneIcon, UploadSimpleIcon } from '@phosphor-icons/react'
import logoUrl from '../assets/logo.png'
import { DevBadge } from '../shared/ui/DevBadge'
import { Button } from '../shared/ui/Button'
import { MeetingList } from './MeetingList'
import { useNewMeeting } from './useNewMeeting'

/** Memoized: the list redraws itself from its own query, so the shell
 *  redrawing on a meeting change has nothing new for the rest. */
export const Sidebar = memo(function Sidebar({ selected, onSelect, onOpenSettings }: {
  selected: number | null
  onSelect: (id: number) => void
  onOpenSettings: () => void
}) {
  const { recording, startDisabled, importDisabled, start, importAudio } = useNewMeeting(onSelect)

  return (
    <aside className="relative z-10 flex h-full min-h-0 flex-col border-r border-line bg-sidebar">
      <div className="flex items-center gap-2.25 pt-5.5 pr-3 pb-3.5 pl-3.5" data-tauri-drag-region>
        <img src={logoUrl} alt="NexusVoice" className="size-7.5 shrink-0 rounded-md" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[13px] leading-none font-black tracking-[-0.02em]">
            <span className="text-fg">Nexus</span><span className="text-accent-ink">Meetings</span>
          </span>
          <span className="mt-1 flex items-center gap-1.5 text-2xs tracking-[0.03em] text-fg-2">
            v{__APP_VERSION__}
            <DevBadge />
          </span>
        </span>
        <button
          type="button"
          aria-label="Meeting settings"
          data-tip="Meeting settings"
          data-tip-pos="bottom"
          onClick={onOpenSettings}
          className="no-drag grid size-7 shrink-0 cursor-pointer place-items-center rounded-lg text-muted transition-[color,background-color] duration-120 hover:bg-surface-hover hover:text-fg"
        >
          <GearIcon size={16} />
        </button>
      </div>

      <div className="flex gap-1.5 px-2.5 pb-3">
        {/* The tint sits on the panel colour: on a light theme's darker sidebar it would drop the label below 4.5:1. */}
        <Button variant="tinted" className="flex-1 bg-panel bg-[image:linear-gradient(var(--accent-soft),var(--accent-soft))]" disabled={startDisabled} onClick={start}>
          <MicrophoneIcon size={13} weight="bold" />{recording ? 'Recording…' : 'New meeting'}
        </Button>
        <Button variant="secondary" size="icon" aria-label="Import audio" data-tip="Import audio" data-tip-pos="bottom" disabled={importDisabled} onClick={importAudio}>
          <UploadSimpleIcon size={14} weight="bold" />
        </Button>
      </div>

      <nav className="min-h-0 flex-1 overflow-y-auto overscroll-none px-2 pt-1 pb-3" aria-label="Meetings">
        <MeetingList selected={selected} onSelect={onSelect} />
      </nav>
    </aside>
  )
})
