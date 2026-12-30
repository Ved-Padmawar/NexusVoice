import type { ReactNode } from 'react'
import { PAGES, pageTint, type PageId } from './pages'

export function PageTitle({ id, note, action }: { id: Exclude<PageId, 'dashboard'>; note?: ReactNode; action?: ReactNode }) {
  const { Icon, label, about } = PAGES[id]
  return (
    <div className="flex h-12 items-center gap-3.5" style={pageTint(id)}>
      <span aria-hidden="true" className="grid size-11 shrink-0 place-items-center rounded-xl bg-[color-mix(in_oklab,var(--page)_13%,transparent)] text-(--page)">
        <Icon size={22} weight="bold" />
      </span>
      <div className="min-w-0 flex-1">
        <h1 className="flex items-center gap-2.5 text-[22px] leading-6.5 font-bold tracking-tight text-fg">{label}{note}</h1>
        <p className="truncate text-sm text-muted">{about}</p>
      </div>
      {action}
    </div>
  )
}
