import { useLayoutEffect, useState, type RefObject } from 'react'
import { SHAPE_BOX } from './looks'

const CAPSULE_H = SHAPE_BOX.capsule.h
export const CARD_W = 332
const CARD_MIN_H = 84
const CARD_MAX_H = 186
export const CARD_RADIUS = 28
const TEXT_AND_STRIP = 69

/** The card's height for words of this height, between its least and most. */
export const cardHeight = (textHeight: number) => Math.min(CARD_MAX_H, Math.max(CARD_MIN_H, textHeight + TEXT_AND_STRIP))

/** The pill window fits these at their largest; its size is in tauri.conf.json. */
export function usePillGeometry(wantsCard: boolean, capsuleWidth: number,
  pillRef: RefObject<HTMLDivElement | null>, innerRef: RefObject<HTMLSpanElement | null>,
  textRef: RefObject<HTMLDivElement | null>) {
  // Laid out as the card, which outlasts `wantsCard` until it has closed.
  const [roomy, setRoomy] = useState(wantsCard)
  if (wantsCard && !roomy) setRoomy(true)
  const [contentHeight, setContentHeight] = useState(CARD_MIN_H)

  useLayoutEffect(() => {
    if (!wantsCard) return
    const inner = innerRef.current
    if (!inner) return
    const measure = () => {
      const measured = inner.offsetHeight
      if (measured > 0) {
        setContentHeight(cardHeight(measured))
      }
      const text = textRef.current
      if (text) text.scrollTop = text.scrollHeight
    }
    measure()
    const observer = new ResizeObserver(entries => {
      if (entries.some(entry => entry.target === inner)) measure()
      // Follow the newest line as CSS changes the transcript viewport's
      // height, without a JS animation loop or React render per frame.
      const text = textRef.current
      if (text) text.scrollTop = text.scrollHeight
    })
    observer.observe(inner)
    if (textRef.current) observer.observe(textRef.current)
    return () => observer.disconnect()
  }, [wantsCard, innerRef, textRef])

  useLayoutEffect(() => {
    if (wantsCard) return
    let cancelled = false
    // getAnimations flushes the new CSS targets. Wait for the shell's actual
    // transitions before dropping the card's layout, including a reversed one.
    // Reduced motion produces no transitions and closes at once.
    const transitions = pillRef.current?.getAnimations().filter(animation =>
      'transitionProperty' in animation && /^(width|height|border-.*-radius)$/.test(animation.transitionProperty as string),
    ) ?? []
    void Promise.allSettled(transitions.map(animation => animation.finished)).then(() => {
      if (!cancelled) setRoomy(false)
    })
    return () => { cancelled = true }
  }, [wantsCard, capsuleWidth, pillRef])

  return {
    roomy, expanded: wantsCard,
    width: wantsCard ? CARD_W : capsuleWidth,
    height: wantsCard ? contentHeight : CAPSULE_H,
    radius: wantsCard ? CARD_RADIUS : CAPSULE_H / 2,
  }
}
