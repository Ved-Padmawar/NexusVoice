import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { commands, type MeetingListItem } from '../shared/bindings'
import { queryKeys } from '../shared/queryKeys'
import { useRevision, useSlice } from '../app/mirror'
import { AT_REVISION } from '../features/history/queries'

const meetingsQuery = (rev: number) => ({
  ...AT_REVISION,
  queryKey: queryKeys.meetings(rev),
  queryFn: () => commands.listMeetings(),
  placeholderData: keepPreviousData,
})

/** The meetings list, read again each time a meeting changes. */
export function useMeetings() {
  return useQuery(meetingsQuery(useRevision('meetings')))
}

const ids = (list: MeetingListItem[]) => list.map(meeting => meeting.id)

/** The meetings' ids, newest first. The array keeps its identity while only a
 *  meeting's status or title changes, so the window shell doesn't redraw then. */
export function useMeetingIds() {
  return useQuery({ ...meetingsQuery(useRevision('meetings')), select: ids })
}

/** One meeting, read again each time any meeting changes. Another meeting's
 *  data is never shown in its place. */
export function useMeeting(id: number) {
  return useQuery({
    ...AT_REVISION,
    queryKey: queryKeys.meeting(id, useRevision('meetings')),
    queryFn: () => commands.getMeeting(id),
    placeholderData: previous => (previous?.id === id ? previous : undefined),
  })
}

// The session ticks several times a second while recording or processing, so
// each hook reads one primitive and redraws only what shows it.

/** The id of the meeting being recorded. */
export const useRecordingId = () => useSlice('meetingSession', session => session.recording?.id ?? null)
/** Whole seconds the live recording has run: redraws once a second, not four times. */
export const useRecordingSeconds = () => useSlice('meetingSession', session => Math.floor((session.recording?.elapsedMs ?? 0) / 1000))
/** Peak of the live recording's latest quarter second, 0 to 1; for the waveform alone. */
export const useRecordingLevel = () => useSlice('meetingSession', session => session.recording?.level ?? 0)
/** The id of the meeting being processed. */
export const useProcessingId = () => useSlice('meetingSession', session => session.processing?.id ?? null)
/** Meeting `id`'s processing progress, 0 to 1; null when it isn't processing. */
export const useProgress = (id: number) =>
  useSlice('meetingSession', session => (session.processing?.id === id ? session.processing.progress : null))
export const usePhase = (id: number) =>
  useSlice('meetingSession', session => (session.processing?.id === id ? session.processing.phase : null))
export const usePaused = (id: number) =>
  useSlice('meetingSession', session => session.processing?.id === id && session.processing.paused)

/** The speaker models meetings can use; fixed for the life of the app. */
export function useDiarizers() {
  return useQuery({
    queryKey: queryKeys.diarizers,
    queryFn: () => commands.getDiarizerCatalog(),
    staleTime: Infinity,
  })
}
