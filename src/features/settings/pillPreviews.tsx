import { useLayoutEffect, useRef, useState, type RefObject } from 'react'
import type { PillSettings } from '../../shared/types'
import { Capsule } from '../../pill/Capsule'
import { SHAPE_BOX } from '../../pill/looks'
import { Bubble } from '../../pill/parts'
import { Shape } from '../../pill/shapes'
import { CARD_RADIUS, CARD_W, cardHeight } from '../../pill/usePillGeometry'
import '../../pill/pill.css'

type Levels = RefObject<number[]>

/** The pill as it looks while you hold to speak, in any shape. */
export function PillPreview({ pill, levelsRef }: { pill: PillSettings; levelsRef: Levels }) {
  if (pill.look === 'capsule') return <Capsule pill={pill} state="recording" levelsRef={levelsRef} preview />
  return <Shape look={pill.look} pill={pill} state="recording" live={false} levelsRef={levelsRef} preview />
}

/** The most room a row preview takes: a wide shape shrinks to fit. */
const ROW_SLOT = { w: 128, h: 26 }

/** Scaled at its own proportions, so the label follows right after it. */
export function RowPreview({ pill, levelsRef }: { pill: PillSettings; levelsRef: Levels }) {
  const box = SHAPE_BOX[pill.look]
  const scale = Math.min(ROW_SLOT.w / box.w, ROW_SLOT.h / box.h)
  return (
    <span aria-hidden="true" className="relative block shrink-0" style={{ width: box.w * scale, height: box.h * scale }}>
      <span className="absolute top-0 left-0 block origin-top-left" style={{ scale }}>
        <PillPreview pill={pill} levelsRef={levelsRef} />
      </span>
    </span>
  )
}

/** The capsule's transcript card, sized by its words as usePillGeometry
 *  sizes the pill's. */
function CapsuleCard({ pill, levelsRef }: { pill: PillSettings; levelsRef: Levels }) {
  const textRef = useRef<HTMLDivElement>(null)
  const innerRef = useRef<HTMLSpanElement>(null)
  const [height, setHeight] = useState(() => cardHeight(0))

  useLayoutEffect(() => {
    const text = textRef.current
    const inner = innerRef.current
    if (!text || !inner) return
    // Follow the newest line through the card's eased growth, as the pill does.
    const observer = new ResizeObserver((entries) => {
      if (entries.some((e) => e.target === inner)) setHeight(cardHeight(inner.offsetHeight))
      text.scrollTop = text.scrollHeight
    })
    observer.observe(inner)
    observer.observe(text)
    return () => observer.disconnect()
  }, [])

  return (
    <Capsule
      pill={pill}
      state="recording"
      levelsRef={levelsRef}
      frame={{ roomy: true, expanded: true, width: CARD_W, height, radius: CARD_RADIUS }}
      textRef={textRef}
      innerRef={innerRef}
      preview
    />
  )
}

/** The pill listening with the live transcript on, wherever its words show. */
export function LivePreview({ pill, levelsRef }: { pill: PillSettings; levelsRef: Levels }) {
  if (pill.look === 'capsule' && pill.transcriptPlacement === 'card') return <CapsuleCard pill={pill} levelsRef={levelsRef} />
  const shape = pill.look === 'capsule'
    ? <Capsule pill={pill} state="recording" levelsRef={levelsRef} preview />
    : <Shape look={pill.look} pill={pill} state="recording" live levelsRef={levelsRef} preview />
  if (pill.look === 'island') return shape
  return (
    <div className="pill-row">
      <div className="pill-above"><Bubble theme={pill.theme} size={pill.transcriptSize} paused={false} /></div>
      {shape}
    </div>
  )
}
