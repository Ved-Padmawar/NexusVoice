import type { ReactNode } from 'react'

/** A form control under its label. `as="div"` for a drop-down: a real label
 *  passes its hover and clicks on to the control. */
export function Field({ label, as: Tag = 'label', children }: { label: string; as?: 'label' | 'div'; children: ReactNode }) {
  return (
    <Tag className="flex flex-col gap-1.5">
      <span className="text-xs font-semibold text-fg-2">{label}</span>
      {children}
    </Tag>
  )
}
