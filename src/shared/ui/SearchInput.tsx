import type { ComponentProps, MouseEvent, ReactNode } from 'react'
import { MagnifyingGlassIcon, XIcon } from '@phosphor-icons/react'
import { cn } from '../utils'
import { IconButton } from './IconButton'
import { TextInput } from './TextInput'

type Props = Omit<ComponentProps<typeof TextInput>, 'type' | 'icon' | 'trailing' | 'value' | 'onChange'> & {
  value: string
  onChange: (text: string) => void
  /** The shortcut that gets here. Once there is text, the clear button takes its place. */
  hint?: ReactNode
}

/** Typing goes on in the box after a click on the button. */
const keepFocus = (e: MouseEvent) => e.preventDefault()

/** Every search box. The webview's own clear button can't be styled, so ours replaces it. */
export function SearchInput({ value, onChange, hint, className, ...props }: Props) {
  return (
    <TextInput
      type="search"
      autoComplete="off"
      value={value}
      onChange={e => onChange(e.target.value)}
      icon={<MagnifyingGlassIcon size={14} weight="bold" />}
      trailing={value ? (
        <IconButton tone="danger" size="xs" aria-label="Clear search" onMouseDown={keepFocus} onClick={() => onChange('')} className="pointer-events-auto -mr-1">
          <XIcon size={12} weight="bold" />
        </IconButton>
      ) : hint}
      className={cn('h-8 pr-9 [&::-webkit-search-cancel-button]:hidden', className)}
      {...props}
    />
  )
}
