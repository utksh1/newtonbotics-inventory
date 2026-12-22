import type { ReactNode } from 'react'
import { NavLink, Outlet, useNavigate } from 'react-router-dom'
import { LogoMark } from '../components/LogoMark'
import { ThemeToggle } from '../components/ThemeToggle'
import { apiFetch } from '../api'

const links = [
  { label: 'Overview', to: '/admin', end: true },
  { label: 'Inventory', to: '/admin/inventory' },
  { label: 'Members', to: '/admin/members' },
  { label: 'Requests', to: '/admin/requests' },
  { label: 'Returns', to: '/admin/returns' },
  { label: 'Overdue', to: '/admin/overdue' },
  { label: 'Reports', to: '/admin/reports' },
  { label: 'Transactions', to: '/admin/transactions' },
  { label: 'Reconciliation', to: '/admin/reconciliation' },
  { label: 'Settings', to: '/admin/settings' },
]

export function AdminLayout({ children }: { children?: ReactNode }) {
  const navigate = useNavigate()

  async function returnToKiosk() {
    try {
      await apiFetch('/auth/logout', { method: 'POST', body: '{}' })
      navigate('/kiosk', { replace: true })
    } catch {
      window.alert('Your admin session could not be cleared. Check the connection, then try again.')
    }
  }

  return (
    <div className="admin-shell">
      <a className="admin-skip-link" href="#admin-main">Skip to main content</a>
      <aside className="admin-sidebar">
        <LogoMark />
        <div className="admin-sidebar-heading">WORKSPACE</div>
        <nav aria-label="Admin navigation" className="admin-nav">
          {links.map(({ label, to, end }) => (
            <NavLink
              aria-label={label}
              className={({ isActive }) => isActive ? 'admin-nav-link active' : 'admin-nav-link'}
              end={end}
              key={to}
              title={label}
              to={to}
            >
              <span className="admin-nav-indicator" aria-hidden="true">{label.slice(0, 1)}</span>
              <span className="admin-nav-label">{label}</span>
            </NavLink>
          ))}
        </nav>
        <div className="admin-sidebar-bottom"><ThemeToggle /></div>
      </aside>
      <div className="admin-main-column">
        <header className="admin-topbar">
          <span className="admin-topbar-label">LAB OPERATIONS</span>
          <div className="admin-topbar-actions"><span className="admin-live"><span aria-hidden="true" /> Inventory system</span><button className="admin-button compact-admin-button" onClick={() => void returnToKiosk()} type="button">Return to Kiosk</button></div>
        </header>
        <main id="admin-main" className="admin-main">
          {children ?? <Outlet />}
        </main>
      </div>
    </div>
  )
}
