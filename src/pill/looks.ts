/** The pill's shapes, the voices each can draw, and the live-transcript
 *  choices, for the pill window and its settings page. */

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

export type Option<T> = { value: T; label: string }

export const WAVEFORM_STYLES: Option<WaveformStyle>[] = [
  { value: 'bars', label: 'Bars' },
  { value: 'memo', label: 'Memo' },
  { value: 'eq', label: 'EQ' },
  { value: 'spectrum', label: 'Spectrum' },
  { value: 'ribbon', label: 'Ribbon' },
  { value: 'scope', label: 'Scope' },
  { value: 'dots', label: 'Dots' },
  { value: 'radial', label: 'Radial' },
  { value: 'blob', label: 'Blob' },
  { value: 'bounce', label: 'Bounce' },
]

export const ORB_VOICES: Option<OrbVoice>[] = [
  { value: 'liquid', label: 'Liquid' },
  { value: 'ripple', label: 'Ripple' },
  { value: 'iris', label: 'Iris' },
  { value: 'core', label: 'Core' },
]

export const ISLAND_VOICES: Option<IslandVoice>[] = [
  { value: 'timeline', label: 'Timeline' },
  { value: 'stream', label: 'Stream' },
  { value: 'beat', label: 'Beat' },
  { value: 'analyser', label: 'Analyser' },
]

export const DISPLAY_VOICES: Option<DisplayVoice>[] = [
  { value: 'matrix', label: 'Matrix' },
  { value: 'vu', label: 'VU' },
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
  { value: 'capsule', label: 'Capsule' },
  { value: 'orb', label: 'Orb' },
  { value: 'island', label: 'Island' },
  { value: 'display', label: 'Display' },
]

export const PLACEMENTS: Option<TranscriptPlacement>[] = [
  { value: 'card', label: 'Grow the pill' },
  { value: 'bubble', label: 'Bubble' },
]

export const TRANSCRIPT_SIZES: Option<TranscriptSize>[] = [
  { value: 'small', label: 'Small' },
  { value: 'medium', label: 'Medium' },
  { value: 'large', label: 'Large' },
]
