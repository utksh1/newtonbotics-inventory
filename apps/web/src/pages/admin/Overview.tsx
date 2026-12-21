import { useEffect, useState } from 'react'
import { apiFetch } from '../../api'

type OverviewData = {
  totals: { available: number; borrowed: number; damaged: number }
  lowStock: Array<{ componentId: string; name: string; category: string; unit: string; available: number; lowStockThreshold: number }>
  pendingSignups: number
  pendingRequests: number
  pendingReturns: number
  overdueCount: number
  unresolvedIssues: number
  recentActivity: Array<{ id: string; action: string; target: string; createdAt: string; reason?: string | null }>
}

export default function Overview() {
  const [data, setData] = useState<OverviewData | null>(null)
  const [error, setError] = useState('')

  useEffect(() => {
    apiFetch<OverviewData>('/admin/overview')
      .then(setData)
      .catch(() => setError('The overview could not be loaded. Check your admin session and try again.'))
  }, [])

  return (
    <>
      <header className="admin-page-head">
        <div><div className="admin-eyebrow">LAB OPERATIONS</div><h1>Overview</h1><p>A quick read on inventory and work waiting for review.</p></div>
        <span className="admin-pill">Live inventory</span>
      </header>
      {error && <div className="admin-message error" role="alert">{error}</div>}
      {!data && !error && <div className="admin-card" role="status">Loading overview…</div>}
      {data && <>
        <section className="admin-grid stats" aria-label="Inventory totals">
          <Stat label="Available" value={data.totals.available} />
          <Stat label="On loan" value={data.totals.borrowed} />
          <Stat label="Damaged" value={data.totals.damaged} warning={data.totals.damaged > 0} />
        </section>
        <section className="admin-grid stats admin-queue-grid" aria-label="Items waiting for attention">
          <Stat label="Pending signups" value={data.pendingSignups} warning={data.pendingSignups > 0} />
          <Stat label="Pending requests" value={data.pendingRequests} warning={data.pendingRequests > 0} />
          <Stat label="Pending returns" value={data.pendingReturns} warning={data.pendingReturns > 0} />
          <Stat label="Overdue lines" value={data.overdueCount} warning={data.overdueCount > 0} />
          <Stat label="Unresolved issues" value={data.unresolvedIssues} warning={data.unresolvedIssues > 0} />
        </section>
        <section className="admin-grid two admin-overview-lower">
          <div className="admin-card">
            <h2>Low stock</h2>
            {data.lowStock.length === 0 ? <p className="admin-muted">All tracked components are above their low-stock threshold.</p> :
              <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Component</th><th>Category</th><th>Available</th><th>Threshold</th></tr></thead><tbody>
                {data.lowStock.map((item) => <tr key={item.componentId}><td>{item.name}</td><td>{item.category}</td><td><span className="admin-pill warning">{item.available} {item.unit}</span></td><td>{item.lowStockThreshold}</td></tr>)}
              </tbody></table></div>}
          </div>
          <div className="admin-card">
            <h2>Recent activity</h2>
            {data.recentActivity.length === 0 ? <p className="admin-muted">Administrative activity will appear here.</p> :
              <ul className="admin-activity-list">{data.recentActivity.map((item) => <li key={item.id}><span className="admin-activity-dot" aria-hidden="true" /><div><strong>{item.action.replaceAll('_', ' ')}</strong><span>{item.target}{item.reason ? ` · ${item.reason}` : ''}</span></div><time dateTime={item.createdAt}>{new Date(item.createdAt).toLocaleString()}</time></li>)}</ul>}
          </div>
        </section>
      </>}
    </>
  )
}

function Stat({ label, value, warning = false }: { label: string; value: number; warning?: boolean }) {
  return <article className="admin-card"><div className="admin-stat-label">{label}</div><div className="admin-stat-value">{value.toLocaleString()}</div>{warning && <span className="admin-pill warning">Needs attention</span>}</article>
}
