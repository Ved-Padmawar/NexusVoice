import { useLayoutEffect, useRef } from 'react'
import { CheckCircleIcon, CircleNotchIcon, WarningCircleIcon } from '@phosphor-icons/react'
import type { Notice } from './notices'

const ICONS = { good: CheckCircleIcon, warn: WarningCircleIcon, error: WarningCircleIcon, wait: CircleNotchIcon }

/** The narrowest the box can be without another line. CSS leaves a wrapped
 *  text's box at its full width, with dead space beside the lines. */
function snugWidth(box: HTMLElement) {
  box.style.width = ''
  const height = box.offsetHeight
  let [tooNarrow, fits] = [0, box.offsetWidth + 1]
  while (fits - tooNarrow > 1) {
    const middle = Math.floor((tooNarrow + fits) / 2)
    box.style.width = `${middle}px`
    if (box.offsetHeight > height || box.scrollWidth > box.clientWidth) tooNarrow = middle
    else fits = middle
  }
  return fits
}

/** A message above the pill. One box for a wait and its outcome: the spinner
 *  turns into a tick and the box closes in on the shorter text. */
export function NoticeBox({ notice, leaving }: { notice: Notice; leaving: boolean }) {
  const ref = useRef<HTMLDivElement>(null)
  const closing = useRef<Animation>(undefined)
  const measured = useRef(false)
  const Icon = ICONS[notice.tone]

  useLayoutEffect(() => {
    const box = ref.current!
    const from = measured.current ? box.offsetWidth : 0
    measured.current = true
    // One still running would hold the width being measured.
    closing.current?.cancel()
    const width = snugWidth(box)
    box.style.width = `${width}px`
    // Growing would rewrap the text on the way.
    if (from > width && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
      closing.current = box.animate({ width: [`${from}px`, `${width}px`] }, { duration: 220, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' })
    }
  }, [notice.text])

  return (
    <div
      ref={ref}
      className={`pill-notice pill-notice--${notice.tone}`}
      data-leaving={leaving || undefined}
    >
      <Icon key={notice.tone} size={14} weight="bold" aria-hidden="true" />
      <span key={notice.text}>{notice.text}</span>
    </div>
  )
}
