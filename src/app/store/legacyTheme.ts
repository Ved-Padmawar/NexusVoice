import type { AppTheme } from '../../shared/bindings'

const THEMES: Record<AppTheme, true> = { steel: true, midnight: true, mocha: true, crimson: true, canvas: true, dawn: true, breeze: true, blossom: true }

/** The window theme that persisted-store version 4 kept; handed to the backend once. */
let legacyTheme: AppTheme | null = null

export function stashLegacyTheme(theme: unknown) {
  if (typeof theme === 'string' && Object.hasOwn(THEMES, theme)) legacyTheme = theme as AppTheme
}

export function takeLegacyTheme(): AppTheme | null {
  const theme = legacyTheme
  legacyTheme = null
  return theme
}
