import type { ComponentProps } from 'react'
import { cn } from '../utils'
import { Button } from './Button'

type Props = Omit<ComponentProps<typeof Button>, 'variant' | 'size'> & {
  active?: boolean
}

/** A small rounded button for a state the list is in. */
export function Chip({ active = false, className, ...props }: Props) {
  return <Button variant={active ? 'tinted' : 'chip'} size="xs" className={cn('h-6.5 gap-1.5 rounded-full px-2.5', className)} {...props} />
}
