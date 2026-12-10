import type { ReactNode } from 'react'
import { cn } from '../shared/utils'

/** Fills the pane and centres what it holds, whichever state the pane is in. */
export function Center({ children }: { children: ReactNode }) {
  return <div className="grid h-full min-h-0 place-items-center overflow-y-auto overscroll-none px-8 pt-6 pb-14">{children}</div>
}

const TONE = {
  accent: 'bg-accent-soft text-accent-ink ring-accent-line',
  danger: 'bg-danger-soft text-danger ring-danger/30',
}

/** An icon tile over a title and a hint, with its actions below: one anatomy
 *  for every pane that has nothing to list. */
export function State({ icon, tone = 'accent', title, hint, children }: {
  icon: ReactNode
  tone?: keyof typeof TONE
  title: string
  hint: string
  children?: ReactNode
}) {
  return (
    <Center>
      <div className="flex w-80 flex-col items-center text-center">
        <span className={cn('mb-4 grid size-11 place-items-center rounded-[14px] ring-1 ring-inset', TONE[tone])}>{icon}</span>
        <h2 className="text-md font-semibold tracking-tight text-fg">{title}</h2>
        <p className="mt-1.5 min-h-5 text-sm/relaxed text-balance text-muted">{hint}</p>
        {children && <div className="mt-5.5 flex gap-2">{children}</div>}
      </div>
    </Center>
  )
}
