import { useSyncExternalStore } from 'react'
import type { TranscriptionPartial } from '../shared/bindings'

// Partials bypass React state so only the words re-render per frame.
// Clearing keeps the last text so the card's exit fade still shows it.
let livePartial: TranscriptionPartial | null = null
let hasLivePartial = false
const partialSubs = new Set<() => void>()

export function setPartial(p: TranscriptionPartial | null) {
  if (p) livePartial = p
  hasLivePartial = p !== null
  partialSubs.forEach((fn) => fn())
}

/** Forget the kept text too, for a pill window that goes away. */
export function resetPartial() {
  livePartial = null
  setPartial(null)
}

const subscribePartial = (fn: () => void) => {
  partialSubs.add(fn)
  return () => { partialSubs.delete(fn) }
}

export const usePartial = () => useSyncExternalStore(subscribePartial, () => livePartial)
export const useHasPartial = () => useSyncExternalStore(subscribePartial, () => hasLivePartial)
