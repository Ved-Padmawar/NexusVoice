import { useEffect, useState } from 'react'
import { getName } from '@tauri-apps/api/app'

/** "Dev" beside a window's name in the dev build, whose product name ends in "dev". */
export function DevBadge() {
  const [isDev, setIsDev] = useState(false)
  useEffect(() => {
    getName()
      .then(name => setIsDev(name.toLowerCase().endsWith('dev')))
      .catch(() => setIsDev(false))
  }, [])
  if (!isDev) return null
  return (
    <span className="rounded-xs bg-accent-soft px-1.25 py-px text-[9px] leading-none font-bold tracking-[0.06em] text-accent-ink uppercase">Dev</span>
  )
}
