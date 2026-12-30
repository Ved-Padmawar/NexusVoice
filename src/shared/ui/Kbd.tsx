import type { ReactNode } from 'react'
import { keyLabel } from '../platform'

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-grid h-5.25 min-w-5.5 place-items-center rounded-sm bg-[light-dark(var(--surface-hover),var(--panel))] px-1.5 pb-0.5 font-mono text-xs leading-none font-semibold text-fg tabular-nums slashed-zero shadow-[inset_0_0_0_1px_var(--border),inset_0_-2px_0_var(--border)]">
      {children}
    </kbd>
  )
}

/** A shortcut's keys, by their accelerator tokens (`['Ctrl', 'Super']`), as labelled keycaps. */
export function HotkeyKeys({ keys }: { keys: readonly string[] }) {
  return (
    <span className="inline-flex items-center gap-1 align-middle">
      {keys.map((k, i) => <Kbd key={`${k}-${i}`}>{keyLabel(k)}</Kbd>)}
    </span>
  )
}
