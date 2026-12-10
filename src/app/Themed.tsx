import { useLayoutEffect, type ReactNode } from 'react'
import { useSlice } from './mirror'

/** Every window wears the theme Rust holds, set before its first paint. */
export function Themed({ children }: { children: ReactNode }) {
  const theme = useSlice('settings', settings => settings.theme)
  useLayoutEffect(() => { document.documentElement.dataset.theme = theme }, [theme])
  return children
}
