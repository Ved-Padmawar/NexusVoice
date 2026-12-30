import { useLayoutEffect, useRef } from 'react'
import { setHitbox } from './hitbox'

export function PillRecovery({ message, retry }: { message: string; retry: () => void }) {
  const button = useRef<HTMLButtonElement>(null)
  useLayoutEffect(() => {
    setHitbox(button.current)
    return () => setHitbox(null)
  }, [])
  return (
    <div role="alert">
      <button ref={button} type="button" title={message} aria-label={`${message} Try again`} onClick={retry}
        className="h-8 w-26 cursor-pointer rounded-full bg-[#0f0f18] text-xs font-semibold text-white ring-1 ring-white/15 ring-inset">
        Try again
      </button>
    </div>
  )
}
