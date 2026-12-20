import { useEffect, useRef, type RefObject } from 'react'
import { BARS, ease } from '../../shared/waveform'
import { subscribeWhileVisible } from '../../shared/frameClock'

/**
 * Speech-shaped levels for the preview. The real frames come from the capture
 * thread, which is silent here — random noise would make every style look
 * alike, so this fakes syllables, phonemes and breaths instead.
 */
export function usePreviewLevels(rootRef: RefObject<HTMLElement | null>) {
  const levelsRef = useRef<number[]>(new Array(BARS).fill(0))

  useEffect(() => {
    const smooth = new Array(BARS).fill(0)
    let t = 0
    let phraseEnd = 2.4
    let breathing = false
    let phone = 0
    let phoneEnd = 0
    let vowel = true

    const advance = (dt: number) => {
      t += dt

      if (t > phraseEnd) {
        breathing = !breathing
        phraseEnd = t + (breathing ? 0.45 + Math.random() * 0.35 : 1.8 + Math.random() * 2.2)
      }

      let target: number[]
      if (breathing) {
        target = new Array(BARS).fill(0).map(() => Math.random() * 0.03)
      } else {
        // A vowel loads the low bands, a consonant the highs — that split is
        // what makes the bands move independently.
        if (t > phoneEnd) {
          vowel = Math.random() > 0.42
          phone = Math.random()
          phoneEnd = t + (vowel ? 0.09 + Math.random() * 0.13 : 0.04 + Math.random() * 0.06)
        }
        const centre = vowel ? 0.6 + phone * 1.9 : 4.4 + phone * 2.6
        const width = vowel ? 1.5 : 2.1
        const gain = vowel ? 0.95 : 0.62
        const word = 0.6 + 0.4 * Math.sin(t * 1.7 + 0.8)

        target = Array.from({ length: BARS }, (_, i) => {
          const band = Math.exp(-Math.pow((i - centre) / width, 2))
          const jit = 0.78 + Math.random() * 0.44
          return Math.min(1, band * gain * word * jit * 1.5)
        })
      }

      for (let i = 0; i < BARS; i++) {
        const rising = target[i] > smooth[i]
        smooth[i] += (target[i] - smooth[i]) * ease(rising ? 0.55 : 0.12 + i * 0.008, dt)
      }
      levelsRef.current = smooth.slice()
    }

    const root = rootRef.current
    return root ? subscribeWhileVisible(root, advance) : undefined
  }, [rootRef])

  return levelsRef
}
