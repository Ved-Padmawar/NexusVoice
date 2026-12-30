/** The host OS, from the webview's user agent. For labels only (e.g. the Super key). */

export type Platform = 'macos' | 'windows' | 'linux'

export function detectPlatform(ua = typeof navigator === 'undefined' ? '' : navigator.userAgent): Platform {
  if (/Mac|iPhone|iPad|iPod/i.test(ua)) return 'macos'
  if (/Win/i.test(ua)) return 'windows'
  return 'linux'
}

const isMac = detectPlatform() === 'macos'
export const isWindows = detectPlatform() === 'windows'
export const isLinux = detectPlatform() === 'linux'

const KEY_LABEL: Record<string, string> = {
  // Super is the Windows logo key on Win/Linux and Command on macOS — the
  // accelerator token stays "Super" everywhere; only the label differs.
  Super: isMac ? 'Cmd' : 'Win', Return: 'Enter', Delete: 'Del',
  ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right',
}

/** What a key's accelerator token is called here: `Super` is `Win`. */
export const keyLabel = (key: string) => KEY_LABEL[key] ?? key
