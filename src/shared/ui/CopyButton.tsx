import { CheckIcon, CopyIcon } from '@phosphor-icons/react'
import { copyToClipboard } from '../clipboard'
import { ICON_BUTTON } from './iconButton'
import { cn } from '../utils'

/** Copies `text`; the icon turns into a check for a moment. */
export function CopyButton({ text, label = 'Copy', className }: { text: string; label?: string; className?: string }) {
  return (
    <button
      type="button"
      aria-label={label}
      onClick={() => copyToClipboard(text)}
      className={cn('copy-btn', ICON_BUTTON, className)}
    >
      <CopyIcon size={15} className="c-idle" />
      <CheckIcon size={15} weight="bold" className="c-done" />
    </button>
  )
}
