/** Pill theme values for JS (settings previews, canvas waveforms). Keep in
 *  sync with `.pill[data-pill-theme=…]` in `pill.css`. */

import type { PillTheme } from '../shared/types'

type PillThemeDef = {
  id: PillTheme
  label: string
  /** Mic icon and waveform colour, "#rrggbb". */
  accent: string
  /** `accent` as "r,g,b", derived — canvas fills need the channels separately. */
  accentRgb: string
  /** Backdrop for the settings previews. */
  stage: string
}

/** "#rrggbb" to the "r,g,b" triple a `rgba()` fill needs. */
function accentChannels(hex: string): string {
  const h = hex.replace('#', '')
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)).join(',')
}

export const PILL_THEMES: PillThemeDef[] = ([
  { id: 'steel', label: 'Steel', accent: '#b8cce0', stage: 'color-mix(in srgb, #141820 60%, #111)' },
  { id: 'midnight', label: 'Midnight', accent: '#22d3d3', stage: 'color-mix(in srgb, #0a0d14 60%, #111)' },
  { id: 'aurora', label: 'Aurora', accent: '#ffffff', stage: 'color-mix(in srgb, #3a2f7a 60%, #111)' },
  { id: 'canvas', label: 'Canvas', accent: '#3456d6', stage: '#e8eaf0' },
  { id: 'dawn', label: 'Dawn', accent: '#c2410c', stage: '#efe4da' },
  { id: 'glass', label: 'Glass', accent: '#ffffff', stage: '#3a4150' },
] satisfies Omit<PillThemeDef, 'accentRgb'>[]).map((t) => ({ ...t, accentRgb: accentChannels(t.accent) }))

export function pillThemeDef(id: PillTheme): PillThemeDef {
  return PILL_THEMES.find((t) => t.id === id) ?? PILL_THEMES[0]
}
