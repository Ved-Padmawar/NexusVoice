import type { ReactNode } from 'react'
import { CheckIcon } from '@phosphor-icons/react'

/** A choice you can see: the picture is the button, its name below. It fills
 *  the height it is given. */
export function Tile({ label, checked, onPick, children }: { label: string; checked: boolean; onPick: () => void; children: ReactNode }) {
  return (
    <button type="button" role="radio" aria-checked={checked} onClick={onPick} className="group flex min-w-0 cursor-pointer flex-col rounded-xl text-center">
      {/* The picture keeps off the edge, which then shows beside light and dark ones alike. */}
      <span className="relative grid w-full flex-1 rounded-xl p-1 ring-1 ring-line ring-inset transition-shadow group-hover:ring-2 group-hover:ring-muted group-aria-checked:ring-2 group-aria-checked:ring-accent">
        <span aria-hidden="true" className="grid overflow-hidden rounded-lg">{children}</span>
        <span aria-hidden="true" className="absolute top-1.25 right-1.25 grid size-4.5 scale-50 place-items-center rounded-full bg-accent text-accent-fg opacity-0 shadow-[0_0_0_1px_var(--panel)] transition-[opacity,scale] duration-200 ease-out-quint group-aria-checked:scale-100 group-aria-checked:opacity-100">
          <CheckIcon size={10} weight="bold" />
        </span>
      </span>
      <span className="mt-1.5 block w-full text-sm leading-5 font-medium text-fg-2 transition-colors group-hover:text-fg group-aria-checked:text-fg">{label}</span>
    </button>
  )
}
