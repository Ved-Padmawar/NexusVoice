import { memo, useMemo } from 'react'
import { toast } from 'sonner'
import { commands, type MeetingDetail, type MeetingSegment } from '../shared/bindings'
import { extractErrorMessage } from '../shared/errors'
import { cn } from '../shared/utils'
import { seek } from '../features/history/playback'
import { InlineEdit } from './InlineEdit'
import { lineTime, speakerColor, speakerName } from './format'
import { useCurrentSegment } from './playback'

type Turn = { speaker: number; lines: { segment: MeetingSegment; index: number }[] }

/** Consecutive lines by one speaker are one turn. */
function turnsOf(segments: MeetingSegment[]) {
  const turns: Turn[] = []
  segments.forEach((segment, index) => {
    const last = turns.at(-1)
    if (last?.speaker === segment.speaker) last.lines.push({ segment, index })
    else turns.push({ speaker: segment.speaker, lines: [{ segment, index }] })
  })
  return turns
}

type Props = Pick<MeetingDetail, 'id' | 'source' | 'createdAt' | 'durationMs' | 'audioPath' | 'segments' | 'speakers'>

/** Who said what, and when. A speaker's name renames them on every line;
 *  a time or a line jumps the audio there, when it was kept. Takes fields, not
 *  the meeting, so renaming the title or a status change, which keep
 *  `segments` and `speakers` as they were, doesn't redraw every line. */
export const Transcript = memo(function Transcript(meeting: Props) {
  const { id, audioPath, durationMs, segments } = meeting
  const current = useCurrentSegment(meeting)
  const turns = useMemo(() => turnsOf(segments), [segments])
  const play = (index: number) => {
    if (audioPath) seek(id, audioPath, segments[index].startMs / durationMs, durationMs / 1000)
  }
  const renameSpeaker = (speaker: number) => (name: string) =>
    commands.renameSpeaker(id, speaker, name).catch((e: unknown) => {
      toast.error(extractErrorMessage(e, 'Could not rename the speaker'))
      throw e
    })

  return (
    <ol aria-label="Transcript" className="max-w-190 px-10 pt-6 pb-24 max-[959px]:px-7 max-[959px]:pt-5">
      {turns.map(({ speaker, lines }) => {
        const name = speakerName(meeting, speaker)
        const time = lineTime(meeting, lines[0].segment.startMs)
        return (
          <li key={lines[0].index} className="grid grid-cols-[96px_minmax(0,1fr)] gap-4.5 not-first:mt-5.5 min-[960px]:grid-cols-[116px_minmax(0,1fr)] min-[960px]:gap-6">
            <div className="flex min-w-0 flex-col items-start pt-px">
              <InlineEdit
                aria-label={`Rename ${name}`}
                value={name}
                placeholder={`Speaker ${speaker}`}
                allowEmpty
                onSave={renameSpeaker(speaker)}
                className={cn('-ml-1 max-w-full truncate px-1 text-base/5.5 font-semibold', speakerColor(speaker))}
              />
              {audioPath ? (
                <button
                  type="button"
                  aria-label={`Play from ${time}`}
                  data-tip="Play from here"
                  data-tip-align="start"
                  onClick={() => play(lines[0].index)}
                  className="-ml-1 cursor-pointer rounded-xs px-1 text-xs/4.5 text-muted tabular-nums hover:bg-surface-hover hover:text-fg"
                >
                  {time}
                </button>
              ) : (
                <span className="-ml-1 px-1 text-xs/4.5 text-muted tabular-nums">{time}</span>
              )}
            </div>
            <div className="flex flex-col gap-2">
              {lines.map(({ segment, index }) => (
                <p
                  key={index}
                  onClick={audioPath ? () => play(index) : undefined}
                  className={cn(
                    'max-w-[62ch] text-[14px]/[1.7] text-pretty text-fg',
                    audioPath && '-ml-2 cursor-pointer rounded-md px-2 transition-colors duration-120 hover:bg-surface',
                    index === current && 'bg-accent-soft hover:bg-accent-soft',
                  )}
                >
                  {segment.text}
                </p>
              ))}
            </div>
          </li>
        )
      })}
    </ol>
  )
})
