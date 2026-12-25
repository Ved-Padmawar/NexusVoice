import type { ReactNode } from 'react'

/** A form control under its label. */
export function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5">
      <span className="text-xs font-semibold text-fg-2">{label}</span>
      {children}
    </label>
  )
}
