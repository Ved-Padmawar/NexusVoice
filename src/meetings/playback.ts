import { usePlayback } from '../features/history/playback'
import type { MeetingDetail } from '../shared/bindings'

/** The line of `meeting` being played, or -1. A number, so only a change of
 *  line redraws the transcript, not every tick of the audio. */
export const useCurrentSegment = ({ id, segments }: Pick<MeetingDetail, 'id' | 'segments'>) =>
  usePlayback(state => {
    if (state.id !== id) return -1
    const ms = state.position * 1000
    let current = -1
    segments.forEach((segment, index) => { if (segment.startMs <= ms) current = index })
    return current
  })
