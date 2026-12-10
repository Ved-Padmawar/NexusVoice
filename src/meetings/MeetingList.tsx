import { MeetingRow } from './MeetingRow'
import { useMeetings } from './queries'

/** Every meeting, newest first. */
export function MeetingList({ selected, onSelect }: { selected: number | null; onSelect: (id: number) => void }) {
  const meetings = useMeetings().data
  if (!meetings?.length) return null
  return (
    <ul className="flex flex-col gap-0.5" aria-label="Meetings">
      {meetings.map(meeting => (
        <MeetingRow
          key={meeting.id}
          meeting={meeting}
          active={meeting.id === selected}
          onSelect={onSelect}
        />
      ))}
    </ul>
  )
}
