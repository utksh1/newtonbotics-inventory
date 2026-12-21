export function LogoMark() {
  return (
    <div className="admin-logo" aria-label="NewtonBotics lab inventory">
      <svg className="admin-logo-art" viewBox="0 0 44 44" role="img" aria-label="NewtonBotics robot mark">
        <path d="M22 4v5M19 4h6" />
        <rect x="8" y="10" width="28" height="25" rx="8" />
        <path d="M14 20h.1M30 20h.1M16 28c3.4 3 8.6 3 12 0M4 18v10m36-10v10" />
      </svg>
      <span>NewtonBotics<span className="admin-logo-subtitle">LAB INVENTORY</span></span>
    </div>
  )
}
