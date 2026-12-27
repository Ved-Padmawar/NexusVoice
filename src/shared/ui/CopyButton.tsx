import { CheckIcon, CopyIcon } from '@phosphor-icons/react'
import { toast } from 'sonner'
import { cn } from '../utils'
import { IconButton } from './IconButton'

/** Copies `text`; the icon turns into a check for a moment. */
export function CopyButton({ text, label = 'Copy', className }: { text: string; label?: string; className?: string }) {
  const handleCopy = () => {
    navigator.clipboard.writeText(text).catch(() => toast.error('Could not copy to the clipboard'))
  }
  return (
    <IconButton
      aria-label={label}
      onClick={handleCopy}
      className={cn('copy-btn', className)}
    >
      <CopyIcon size={15} weight="bold" className="c-idle" />
      <CheckIcon size={15} weight="bold" className="c-done" />
    </IconButton>
  )
}
