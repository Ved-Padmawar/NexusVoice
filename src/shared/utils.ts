import { clsx, type ClassValue } from "clsx"
import { twMerge } from "tailwind-merge"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

export const capitalize = (word: string) => word[0].toUpperCase() + word.slice(1)

export function fmtTime(s: number): string {
  if (s < 60) return `${s}s`
  const m = Math.floor(s / 60), rem = s % 60
  if (m < 60) return rem > 0 ? `${m}m ${rem}s` : `${m}m`
  const h = Math.floor(m / 60), rm = m % 60
  return rm > 0 ? `${h}h ${rm}m` : `${h}h`
}

/** A file's size: `24 KB`, `3.4 MB`. */
export const formatBytes = (bytes: number) =>
  bytes >= 1_048_576 ? `${(bytes / 1_048_576).toFixed(1)} MB` : `${Math.ceil(bytes / 1024)} KB`

/** `1 word`, `1,204 words`. */
export const plural = (n: number, word: string) => `${n.toLocaleString()} ${word}${n === 1 ? '' : 's'}`

const SQLITE_UTC = /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/

export function localDateKey(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

/** Playback time: `1:05`, or `1:02:03` past an hour. */
export function fmtClock(seconds: number): string {
  const s = Math.max(0, Math.round(seconds))
  const sec = String(s % 60).padStart(2, '0')
  if (s < 3600) return `${Math.floor(s / 60)}:${sec}`
  return `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, '0')}:${sec}`
}

/** SQLite's CURRENT_TIMESTAMP is UTC with no zone, which `new Date` reads as
 *  local time. Fixed here, not in Rust: the raw string is also the pagination cursor. */
export function parseSqliteDate(d: string): Date {
  return new Date(SQLITE_UTC.test(d) ? `${d.replace(' ', 'T')}Z` : d)
}
