import { useEffect, useState } from 'react'
import type { PillWhenIdle } from '../shared/types'

/** How long `linger` keeps the pill after a recording. */
const LINGER_MS = 3000

/** A returning pill: `blooming` grows it as an empty circle, `opening` widens
 *  it to its state while the contents fade in, so they are never cut off. */
export type PillVisibility = 'hidden' | 'blooming' | 'opening' | 'shown'
type Returning = Exclude<PillVisibility, 'hidden'>

/** Each step of a return, and how long it lasts. `opening` spans the shell's width morph. */
const NEXT: Partial<Record<Returning, [Returning, number]>> = {
  blooming: ['opening', 120],
  opening: ['shown', 280],
}

/** Whether the pill shows. `busy` is anything the pill has to say: a
 *  recording, a download, an error or a message. */
export function usePillVisibility(busy: boolean, whenIdle: PillWhenIdle): PillVisibility {
  const wanted = busy || whenIdle === 'show'
  const [lingering, setLingering] = useState(false)
  const [wasWanted, setWasWanted] = useState(wanted)
  // Adjusted during render, so this pass must read the new value, not the state.
  let lingers = lingering
  if (wanted !== wasWanted) {
    lingers = !wanted && whenIdle === 'linger'
    setWasWanted(wanted)
    setLingering(lingers)
  }
  useEffect(() => {
    if (!lingering) return
    const timer = setTimeout(() => setLingering(false), LINGER_MS)
    return () => clearTimeout(timer)
  }, [lingering])

  const shown = wanted || (lingers && whenIdle === 'linger')
  const [step, setStep] = useState<Returning>('shown')
  const [wasShown, setWasShown] = useState(shown)
  let current = step
  if (shown !== wasShown) {
    setWasShown(shown)
    if (shown) {
      current = 'blooming'
      setStep(current)
    }
  }
  useEffect(() => {
    const next = NEXT[step]
    if (!next) return
    const timer = setTimeout(() => setStep(next[0]), next[1])
    return () => clearTimeout(timer)
  }, [step])

  return shown ? current : 'hidden'
}
