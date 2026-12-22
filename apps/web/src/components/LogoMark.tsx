import { Link } from 'react-router-dom'

export function LogoMark() {
  return (
    <Link className="admin-logo" to="/admin">
      <svg aria-hidden="true" className="admin-logo-art" focusable="false" viewBox="0 0 44 44">
        <path d="M22 4v5M19 4h6" />
        <rect x="8" y="10" width="28" height="25" rx="8" />
        <path d="M14 20h.1M30 20h.1M16 28c3.4 3 8.6 3 12 0M4 18v10m36-10v10" />
      </svg>
      <span>NewtonBotics<span className="admin-logo-subtitle">LAB INVENTORY</span></span>
    </Link>
  )
}
