import type { MeetingDetail, Phase } from '../shared/bindings'
import { fmtClock, parseSqliteDate } from '../shared/utils'

const dayFmt = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' })
const weekdayFmt = new Intl.DateTimeFormat(undefined, { weekday: 'short', month: 'short', day: 'numeric' })
const timeFmt = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' })

const DAY_MS = 86_400_000
const startOfDay = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime()

/** "Today", "Yesterday", or "Dec 8". */
export function formatDay(createdAt: string) {
  const date = parseSqliteDate(createdAt)
  const days = Math.round((startOfDay(date) - startOfDay(new Date())) / DAY_MS)
  return days === 0 ? 'Today' : days === -1 ? 'Yesterday' : dayFmt.format(date)
}
/** "Wed, Dec 10". */
export const formatWeekday = (createdAt: string) => weekdayFmt.format(parseSqliteDate(createdAt))
/** "10:02 AM". */
export const formatTime = (createdAt: string) => timeFmt.format(parseSqliteDate(createdAt))
/** A length as `47:12`, or `1:02:03` past an hour. */
export const formatDuration = (ms: number) => fmtClock(ms / 1000)

const clockFmt = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit', second: '2-digit', hour12: true })

/** When a line was said: the time of day for a live meeting, which started at
 *  `createdAt`; the offset into the file for an import, whose recording time is unknown. */
export const lineTime = ({ source, createdAt }: Pick<MeetingDetail, 'source' | 'createdAt'>, startMs: number) =>
  source === 'live'
    ? clockFmt.format(parseSqliteDate(createdAt).getTime() + startMs)
    : fmtClock(startMs / 1000)

/** Colours a speaker's name by its number, from the theme's own tokens. */
const SPEAKER_COLORS = ['text-accent-ink', 'text-accent-2-ink', 'text-success', 'text-warning']
export const speakerColor = (speaker: number) => SPEAKER_COLORS[(speaker - 1) % SPEAKER_COLORS.length]

type Named = Pick<MeetingDetail, 'speakers'>

/** The name given to `speaker`, or "Speaker N". */
export const speakerName = ({ speakers }: Named, speaker: number) =>
  speakers.find(s => s.speaker === speaker)?.name || `Speaker ${speaker}`

/** The transcript as plain "Name: text" lines. */
export const transcriptText = (meeting: Pick<MeetingDetail, 'speakers' | 'segments'>) =>
  meeting.segments.map(s => `${speakerName(meeting, s.speaker)}: ${s.text}`).join('\n')

/** What each step of processing a meeting is called. */
export const PHASE_LABEL: Record<Phase, string> = {
  transcribing: 'Transcribing',
  labelling: 'Identifying speakers',
  summarizing: 'Writing the summary',
}
