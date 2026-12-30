import { useEffect } from 'react'
import { Outlet, useLocation } from 'react-router'
import { Sidebar } from './Sidebar'
import { useAppStore } from './store/useAppStore'
import { TitleBar } from './TitleBar'

export function Layout() {
  const setActiveRoute = useAppStore(s => s.setActiveRoute)
  const { pathname } = useLocation()

  useEffect(() => {
    setActiveRoute(pathname)
  }, [pathname, setActiveRoute])

  return (
    <div className="app-shell grid h-dvh grid-cols-[216px_minmax(0,1fr)] overflow-hidden bg-bg text-base">
      <Sidebar pathname={pathname} />
      <div className="relative grid min-h-0 min-w-0 grid-rows-[32px_minmax(0,1fr)]">
        <TitleBar />
        <main className="grid min-h-0 min-w-0">
          <Outlet />
        </main>
      </div>
    </div>
  )
}
