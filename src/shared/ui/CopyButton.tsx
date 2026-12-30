import { CheckIcon, CopyIcon } from '@phosphor-icons/react'
import { copyText } from '../clipboard'
import { IconButton } from './IconButton'

/** Copies `text`; the icon turns into a check for a moment. */
export function CopyButton({ text, label = 'Copy', secret }: { text: string; label?: string; secret?: boolean }) {
  return (
    <IconButton
      aria-label={label}
      onClick={() => copyText(text, { secret })}
      className="copy-btn"
    >
      <CopyIcon size={15} weight="bold" className="c-idle" />
      <CheckIcon size={15} weight="bold" className="c-done" />
    </IconButton>
  )
}
