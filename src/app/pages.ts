import {
  BookOpenIcon, CubeIcon, InfoIcon, KeyboardIcon, PaletteIcon, SquaresFourIcon, WaveformIcon, type Icon,
} from '@phosphor-icons/react'
import type { CSSProperties } from 'react'

type PageInfo = {
  path: string
  label: string
  Icon: Icon
  /** The oklch hue the page is known by. */
  hue: number
  about?: string
}

export const MAIN_PAGES = {
  dashboard: { path: '/', label: 'Dashboard', Icon: SquaresFourIcon, hue: 285 },
  dictionary: { path: '/dictionary', label: 'Dictionary', Icon: BookOpenIcon, hue: 115, about: 'Names and words to write your way.' },
} satisfies Record<string, PageInfo>

/** In the sidebar's order. */
export const SETTINGS_PAGES = {
  recording: { path: '/settings/recording', label: 'Recording', Icon: KeyboardIcon, hue: 255, about: 'From your voice to the words in your text box.' },
  models: { path: '/settings/models', label: 'Models', Icon: CubeIcon, hue: 155, about: 'What turns your voice into text.' },
  pill: { path: '/settings/pill', label: 'Pill', Icon: WaveformIcon, hue: 200, about: 'The small window that listens with you.' },
  themes: { path: '/settings/themes', label: 'Themes', Icon: PaletteIcon, hue: 320, about: 'The colours of this window and of the pill.' },
  about: { path: '/settings/about', label: 'About', Icon: InfoIcon, hue: 25, about: 'Your version, this PC, and what is on your disk.' },
} satisfies Record<string, PageInfo>

export type SettingsPageId = keyof typeof SETTINGS_PAGES
export const SETTINGS_PAGE_IDS = Object.keys(SETTINGS_PAGES) as SettingsPageId[]

export const PAGES = { ...MAIN_PAGES, ...SETTINGS_PAGES } satisfies Record<string, PageInfo>
export type PageId = keyof typeof PAGES

/** Sets `--page`: the hue at a lightness that reads well in the window's theme. */
export const pageTint = (id: PageId) => {
  const { hue } = PAGES[id]
  return { '--page': `light-dark(oklch(0.45 0.12 ${hue}), oklch(0.79 0.105 ${hue}))` } as CSSProperties
}
