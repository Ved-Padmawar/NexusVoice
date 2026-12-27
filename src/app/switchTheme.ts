import { flushSync } from 'react-dom'
import type { ThemeName } from './store/uiSlice'
import { useAppStore } from './store/useAppStore'

/** Crossfades the window as a single picture, so its parts never change at
 *  different times (index.css). */
export function switchTheme(theme: ThemeName) {
  if (useAppStore.getState().theme === theme) return
  const pick = () => flushSync(() => useAppStore.getState().setTheme(theme))
  // Older Linux and macOS webviews have no view transitions.
  if (!('startViewTransition' in document)) { pick(); return }
  // Rejects when a newer pick cuts the fade short.
  document.startViewTransition(pick).ready.catch(() => {})
}
