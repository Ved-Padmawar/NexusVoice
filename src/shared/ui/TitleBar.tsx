import { MinusIcon, SquareIcon, XIcon } from '@phosphor-icons/react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { cn } from '../utils'

const WINDOW_BUTTON = 'grid h-8 w-11.5 cursor-pointer place-items-center text-muted transition-colors'

/** Drag region and window controls, over the content column only. The fade
 *  under it grows as the page scrolls (index.css). */
export function TitleBar() {
  const win = getCurrentWindow()
  return (
    <header className="topbar relative z-20 flex items-stretch justify-end bg-bg" data-tauri-drag-region>
      <button type="button" aria-label="Minimize" onClick={() => win.minimize()} className={cn(WINDOW_BUTTON, 'no-drag hover:bg-surface-hover hover:text-fg')}>
        <MinusIcon size={13} />
      </button>
      <button type="button" aria-label="Maximize" onClick={() => win.toggleMaximize()} className={cn(WINDOW_BUTTON, 'no-drag hover:bg-surface-hover hover:text-fg')}>
        <SquareIcon size={12} />
      </button>
      <button type="button" aria-label="Close" onClick={() => win.close()} className={cn(WINDOW_BUTTON, 'no-drag hover:bg-close hover:text-white')}>
        <XIcon size={13} />
      </button>
    </header>
  )
}
