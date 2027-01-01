import { create } from 'zustand'
import { convertFileSrc } from '@tauri-apps/api/core'
import { toast } from 'sonner'

type Playback = {
  /** The entry whose audio is loaded; `null` when nothing is. */
  id: number | null
  playing: boolean
  /** Seconds. */
  position: number
  /** Seconds; `null` until the file says. */
  duration: number | null
}

const IDLE: Playback = { id: null, playing: false, position: 0, duration: null }

/** One player for the whole page: starting an entry stops the one before it. */
export const usePlayback = create<Playback>(() => IDLE)

/** `loaded` settles once `audio` holds the file. */
type Track = { id: number; path: string; audio: HTMLAudioElement; loaded: Promise<void>; request: number }
let current: Track | null = null
let frame = 0

function release() {
  const track = current
  current = null
  cancelAnimationFrame(frame)
  if (track) {
    track.request += 1
    track.audio.pause()
    URL.revokeObjectURL(track.audio.src)
    track.audio.removeAttribute('src')
  }
  usePlayback.setState(IDLE)
}

function fail(track: Track) {
  if (current !== track) return
  release()
  toast.error('Could not play the saved audio.')
}

function play(track: Track) {
  const request = ++track.request
  track.loaded.then(() => {
    if (track.request === request) return track.audio.play()
  }).catch(() => {
    if (track.request === request) fail(track)
  })
}

/** The whole file: on Linux the webview plays no `asset:` address. */
async function read(path: string) {
  const response = await fetch(convertFileSrc(path))
  if (!response.ok) throw new Error(`reading the audio failed: ${response.status}`)
  return response.blob()
}

function load(id: number, path: string) {
  release()
  const audio = new Audio()
  const loaded = read(path).then(file => {
    if (current === track) audio.src = URL.createObjectURL(file)
  })
  const track: Track = { id, path, audio, loaded, request: 0 }
  const tick = () => {
    if (current !== track) return
    usePlayback.setState({ position: audio.currentTime })
    frame = requestAnimationFrame(tick)
  }
  audio.addEventListener('ended', () => { if (current === track) release() })
  audio.addEventListener('pause', () => {
    if (current !== track || !audio.paused) return
    cancelAnimationFrame(frame)
    usePlayback.setState({ playing: false, position: audio.currentTime })
  })
  audio.addEventListener('play', () => {
    if (current !== track || audio.paused) return
    cancelAnimationFrame(frame)
    usePlayback.setState({ playing: true })
    tick()
  })
  audio.addEventListener('loadedmetadata', () => {
    if (current === track && Number.isFinite(audio.duration)) usePlayback.setState({ duration: audio.duration })
  })
  audio.addEventListener('error', () => fail(track))
  current = track
  usePlayback.setState({ ...IDLE, id })
  return track
}

export function toggle(id: number, path: string) {
  if (current?.id !== id || current.path !== path) {
    play(load(id, path))
    return
  }
  if (current.audio.paused) play(current)
  else {
    current.request += 1
    current.audio.pause()
  }
}

/** Jump to `fraction` (0 to 1) of entry `id`'s audio, starting it when it isn't loaded. */
export function seek(id: number, path: string, fraction: number, fallbackDuration: number | null) {
  if (current?.id !== id || current.path !== path) toggle(id, path)
  const audio = current?.audio
  if (!audio) return
  const duration = Number.isFinite(audio.duration) ? audio.duration : fallbackDuration
  if (duration == null) return
  audio.currentTime = Math.min(Math.max(fraction, 0), 1) * duration
  usePlayback.setState({ position: audio.currentTime })
}

/** Stop if entry `id` is the one playing, e.g. when its audio is deleted. */
export function stopIfPlaying(id: number) {
  if (current?.id === id) release()
}
