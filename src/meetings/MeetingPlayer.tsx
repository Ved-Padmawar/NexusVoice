import { PauseIcon, PlayIcon, XIcon } from '@phosphor-icons/react'
import type { MeetingDetail } from '../shared/bindings'
import { Button } from '../shared/ui/Button'
import { ICON_BUTTON } from '../shared/ui/iconButton'
import { SeekTrack } from '../shared/ui/SeekTrack'
import { seek, stopIfPlaying, toggle, usePlayback } from '../features/history/playback'
import { lineTime, speakerName } from './format'
import { useCurrentSegment } from './playback'

/** Floats over the room the transcript keeps at its foot, so nothing reflows
 *  when it appears. Shown while this meeting's audio is loaded. */
export function MeetingPlayer({ meeting }: { meeting: MeetingDetail }) {
  const { id, audioPath, durationMs } = meeting
  const loaded = usePlayback(state => state.id === id)
  const playing = usePlayback(state => state.id === id && state.playing)
  const position = usePlayback(state => (state.id === id ? state.position : 0))
  const current = useCurrentSegment(meeting)
  if (!loaded || !audioPath) return null

  const speaker = meeting.segments[Math.max(current, 0)]?.speaker ?? 1
  const fraction = durationMs > 0 ? Math.min(position * 1000 / durationMs, 1) : 0
  return (
    <div role="group" aria-label="Audio player" data-state={playing ? 'playing' : 'paused'} className="player absolute inset-x-0 bottom-4.5 mx-auto flex h-11 w-[min(440px,calc(100%-48px))] animate-[page-in_220ms_var(--ease-out-quint)_both] items-center gap-3 rounded-[14px] bg-panel px-1.5 shadow-(--shadow-md) ring-1 ring-line ring-inset">
      <Button variant="tinted" size="icon" aria-label={playing ? 'Pause' : 'Play'} onClick={() => toggle(id, audioPath)}>
        {playing ? <PauseIcon size={12} weight="fill" /> : <PlayIcon size={12} weight="fill" />}
      </Button>
      <p className="w-33 min-w-0 truncate text-sm font-semibold">
        {speakerName(meeting, speaker)} <span className="font-medium text-muted tabular-nums">{lineTime(meeting, position * 1000)}</span>
      </p>
      <SeekTrack className="flex-1" fraction={fraction} onSeek={f => seek(id, audioPath, f, durationMs / 1000)} />
      <button
        type="button"
        aria-label="Close player"
        onClick={() => stopIfPlaying(id)}
        className={ICON_BUTTON}
      >
        <XIcon size={14} />
      </button>
    </div>
  )
}
