import { useEffect } from 'react'
import { resetPartial, setPartial } from '../../pill/livePartial'

const WORDS = 'Let’s move the design review to Thursday and loop in the platform team before Friday.'.split(' ')
/** The newest words stay tentative, as in a real dictation. */
const TENTATIVE = 3
const WORD_MS = 220
/** Ticks the finished sentence holds. */
const HOLD = 12

/** Types a sample sentence for the settings previews. Only the pill window
 *  gets real words, so this window's live-transcript store is free. */
export function useSampleWords() {
  useEffect(() => {
    let tick = 0
    const id = setInterval(() => {
      tick = tick >= WORDS.length + HOLD ? 1 : tick + 1
      const shown = Math.min(tick, WORDS.length)
      const settled = shown < WORDS.length ? Math.max(0, shown - TENTATIVE) : shown
      setPartial({ committed: WORDS.slice(0, settled).join(' '), tentative: WORDS.slice(settled, shown).join(' ') })
    }, WORD_MS)
    return () => {
      clearInterval(id)
      resetPartial()
    }
  }, [])
}
