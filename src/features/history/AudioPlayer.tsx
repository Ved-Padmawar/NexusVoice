import { useEffect } from 'react'
import { PauseIcon, PlayIcon } from '@phosphor-icons/react'
import { SeekTrack } from '../../shared/ui/SeekTrack'
import { fmtClock as mmss } from '../../shared/utils'
import { seek, stopIfPlaying, toggle, usePlayback } from './playback'

/** Play, pause and seek an entry's saved audio. The seek line's thumb shows on
 *  hover and while the entry is loaded. */
export function AudioPlayer({ id, path, seconds }: { id: number; path: string; seconds: number | null }) {
  const mine = usePlayback(s => s.id === id)
  const playing = usePlayback(s => s.id === id && s.playing)
  const position = usePlayback(s => (s.id === id ? s.position : 0))
  const known = usePlayback(s => (s.id === id ? s.duration : null))
  const total = known ?? seconds
  const fraction = mine && total ? Math.min(position / total, 1) : 0

  // The audio goes with the row: deleting an entry or aging out its file stops it.
  useEffect(() => () => stopIfPlaying(id), [id, path])

  return (
    <span className="player inline-flex items-center gap-2" data-state={mine ? (playing ? 'playing' : 'paused') : 'idle'}>
      <button
        type="button"
        aria-label={playing ? 'Pause' : 'Play'}
        onClick={() => toggle(id, path)}
        className="grid size-6 shrink-0 cursor-pointer place-items-center rounded-md bg-surface text-fg ring-1 ring-line-soft transition-[box-shadow,color] ring-inset hover:ring-line"
      >
        {playing ? <PauseIcon size={10} weight="fill" /> : <PlayIcon size={10} weight="fill" />}
      </button>
      <SeekTrack className="w-36" fraction={fraction} onSeek={f => seek(id, path, f, seconds)} />
      <span className="w-17 text-xs text-muted tabular-nums">
        {mine && total ? `${mmss(position)} / ${mmss(total)}` : total ? mmss(total) : ''}
      </span>
    </span>
  )
}
