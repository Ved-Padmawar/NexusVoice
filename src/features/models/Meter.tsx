import { cn } from '../../shared/utils'
import { accuracyBars, accuracyGrade, formatWait, speedBars } from './models'

const HEIGHT = ['h-1', 'h-1.5', 'h-2.25', 'h-3']

/** Four rising bars, like a phone's signal, `lit` of them filled. */
export function Meter({ lit, tip, className }: { lit: number; tip: string; className?: string }) {
  return (
    <span className={cn('inline-flex h-3 shrink-0 items-end gap-0.5', className)} data-tip={tip}>
      {HEIGHT.map((h, i) => (
        <span key={h} className={cn('w-0.75 rounded-[1px]', h, i < lit ? 'bg-fg-2' : 'bg-line')} />
      ))}
    </span>
  )
}

/** Accuracy in `language` as bars and Handy's grade. `null` is unmeasured,
 *  `undefined` a model that doesn't speak it. */
export function AccuracyMeter({ errorPercent, language }: { errorPercent: number | null | undefined; language: string }) {
  if (errorPercent == null) {
    const tip = errorPercent === null ? `Not measured in ${language}` : `Doesn't support ${language}`
    return <><Meter lit={0} tip={tip} /><span className="text-muted">–</span></>
  }
  return (
    <>
      <Meter lit={accuracyBars(errorPercent)} tip={`${errorPercent.toFixed(1)}% of words wrong in ${language}`} />
      {accuracyGrade(errorPercent)}
    </>
  )
}

/** The wait for a 30 s dictation on this PC, as bars and seconds. */
/** `null` is a wait the backend couldn't work out (NaN never survives JSON). */
export function SpeedMeter({ waitSeconds }: { waitSeconds: number | null }) {
  if (waitSeconds === null) {
    return <><Meter lit={0} tip="Speed unknown on this PC" /><span className="text-muted">–</span></>
  }
  return (
    <>
      <Meter lit={speedBars(waitSeconds)} tip={`About ${formatWait(waitSeconds)} to finish 30 s of speech on this PC`} />
      {formatWait(waitSeconds)}
    </>
  )
}
