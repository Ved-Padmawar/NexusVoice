/** The pill's shapes, the voices each can draw, and the live-transcript
 *  choices, for the pill window and its settings tab. */

import type {
  DisplayVoice, IslandVoice, OrbVoice, PillLook, TranscriptPlacement, TranscriptSize, WaveformStyle,
} from '../shared/types'

export type PillState = 'idle' | 'recording' | 'dictation' | 'dictation-paused' | 'processing' | 'downloading' | 'error'

/** What a shape's voice draws: `paused` is a paused dictation. */
export type Mode = 'idle' | 'recording' | 'dictation' | 'paused' | 'processing'

export const modeOf = (state: PillState): Mode => {
  switch (state) {
    case 'dictation-paused': return 'paused'
    case 'downloading': return 'processing'
    case 'error': return 'idle'
    default: return state
  }
}

export const isDictation = (state: PillState) => state === 'dictation' || state === 'dictation-paused'

/** The voices drawn as a shape's whole body. */
export type BodyVoice = OrbVoice | IslandVoice | DisplayVoice

export type Option<T> = { id: T; label: string; hint: string }

export const WAVEFORM_STYLES: Option<WaveformStyle>[] = [
  { id: 'bars', label: 'Bars', hint: 'Live level meter' },
  { id: 'memo', label: 'Memo', hint: 'Scrolling voice note' },
  { id: 'eq', label: 'EQ', hint: 'Retro equalizer' },
  { id: 'spectrum', label: 'Spectrum', hint: 'Analyser columns' },
  { id: 'ribbon', label: 'Ribbon', hint: 'Three silky lines' },
  { id: 'scope', label: 'Scope', hint: 'Oscilloscope trace' },
  { id: 'dots', label: 'Dots', hint: 'LED dot matrix' },
  { id: 'radial', label: 'Radial', hint: 'Spokes around a hub' },
  { id: 'blob', label: 'Blob', hint: 'A wobbly droplet' },
  { id: 'bounce', label: 'Bounce', hint: 'Hops to your voice' },
]

export const ORB_VOICES: Option<OrbVoice>[] = [
  { id: 'liquid', label: 'Liquid', hint: 'A droplet that wobbles' },
  { id: 'ripple', label: 'Ripple', hint: 'Rings on every syllable' },
  { id: 'iris', label: 'Iris', hint: 'A dial that lights up' },
  { id: 'core', label: 'Core', hint: 'A speaker cone' },
]

export const ISLAND_VOICES: Option<IslandVoice>[] = [
  { id: 'timeline', label: 'Timeline', hint: 'The shape of the whole take' },
  { id: 'stream', label: 'Stream', hint: 'A filled wave scrolling by' },
  { id: 'beat', label: 'Beat', hint: 'A blip on every syllable' },
  { id: 'analyser', label: 'Analyser', hint: 'Columns from the middle out' },
]

export const DISPLAY_VOICES: Option<DisplayVoice>[] = [
  { id: 'matrix', label: 'Matrix', hint: 'LED columns and words' },
  { id: 'vu', label: 'VU', hint: 'A swinging needle' },
]

/** Each shape's box while it listens. */
export const SHAPE_BOX: Record<PillLook, { w: number; h: number }> = {
  capsule: { w: 80, h: 32 },
  orb: { w: 52, h: 52 },
  island: { w: 280, h: 32 },
  display: { w: 124, h: 36 },
}

/** The capsule's width in each state. */
export const CAPSULE_WIDTH: Record<PillState, number> = {
  idle: 104,
  recording: SHAPE_BOX.capsule.w,
  dictation: 104,
  'dictation-paused': 104,
  processing: 32,
  downloading: 32,
  error: 104,
}

export const PILL_LOOKS: Option<PillLook>[] = [
  { id: 'capsule', label: 'Capsule', hint: 'The classic, ten waveforms' },
  { id: 'orb', label: 'Orb', hint: 'Your voice inside a sphere' },
  { id: 'island', label: 'Island', hint: 'A wide bar with a timer' },
  { id: 'display', label: 'Display', hint: 'A retro hi-fi panel' },
]

export const PLACEMENTS: { value: TranscriptPlacement; label: string }[] = [
  { value: 'card', label: 'Grow the pill' },
  { value: 'bubble', label: 'Bubble' },
]

export const TRANSCRIPT_SIZES: { value: TranscriptSize; label: string }[] = [
  { value: 'small', label: 'Small' },
  { value: 'medium', label: 'Medium' },
  { value: 'large', label: 'Large' },
]
