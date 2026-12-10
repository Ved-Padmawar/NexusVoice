const CACHE_KEY = 'nexus-voice-theme'

/** Paints the last theme Rust sent, for the renders before the mirror is ready. */
export function applyCachedTheme() {
  try {
    const theme = localStorage.getItem(CACHE_KEY)
    if (theme) document.documentElement.dataset.theme = theme
  } catch { /* storage can be blocked; the default palette shows until Rust answers */ }
}

export function cacheTheme(theme: string) {
  try { localStorage.setItem(CACHE_KEY, theme) } catch { /* cache only */ }
}
