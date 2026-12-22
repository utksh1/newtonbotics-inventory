import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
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
          <Stat label="Available" value={data.totals.available} detail="Ready on the shelf" to="/admin/inventory" />
          <Stat label="On loan" value={data.totals.borrowed} detail="Currently checked out" to="/admin/transactions" />
          <Stat label="Damaged" value={data.totals.damaged} detail={data.totals.damaged > 0 ? 'Review damaged stock' : 'No damaged stock recorded'} to="/admin/reports" warning={data.totals.damaged > 0} />
        </section>
        <section aria-labelledby="queue-title" className="admin-work-queue">
          <div className="admin-section-heading"><div><div className="admin-eyebrow">WORK TO REVIEW</div><h2 id="queue-title">Queues</h2><p className="admin-muted">Open a queue to review the records waiting for a decision.</p></div><span className="queue-total">{data.pendingSignups + data.pendingRequests + data.pendingReturns + data.overdueCount + data.unresolvedIssues} items</span></div>
          <ul className="admin-queue-list">
            <Queue label="Account approvals" count={data.pendingSignups} detail="Review member details" to="/admin/members" />
            <Queue label="Locked item requests" count={data.pendingRequests} detail="Record a physical handover" to="/admin/requests" />
            <Queue label="Pending returns" count={data.pendingReturns} detail="Confirm condition and quantity" to="/admin/returns" />
            <Queue label="Overdue loans" count={data.overdueCount} detail="Contact members and reconcile" to="/admin/overdue" />
            <Queue label="Issue reports" count={data.unresolvedIssues} detail="Review reported component issues" to="/admin/reports" />
          </ul>
        </section>
        <section className="admin-grid two admin-overview-lower">
          <div className="admin-card">
            <div className="admin-section-heading"><div><div className="admin-eyebrow">STOCK WATCH</div><h2>Low stock</h2></div><Link className="admin-card-link" to="/admin/inventory">Open inventory <span aria-hidden="true">→</span></Link></div>
            {data.lowStock.length === 0 ? <p className="admin-muted">All tracked components are above their low-stock threshold.</p> :
              <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Component</th><th>Category</th><th>Available</th><th>Threshold</th></tr></thead><tbody>
                {data.lowStock.map((item) => <tr key={item.componentId}><td>{item.name}</td><td>{item.category}</td><td><span className="admin-pill warning">{item.available} {item.unit}</span></td><td>{item.lowStockThreshold}</td></tr>)}
              </tbody></table></div>}
          </div>
          <div className="admin-card">
            <div className="admin-section-heading"><div><div className="admin-eyebrow">AUDIT TRAIL</div><h2>Recent activity</h2></div><Link className="admin-card-link" to="/admin/transactions">View transactions <span aria-hidden="true">→</span></Link></div>
            {data.recentActivity.length === 0 ? <p className="admin-muted">Administrative activity will appear here.</p> :
              <ul className="admin-activity-list">{data.recentActivity.map((item) => <li key={item.id}><span className="admin-activity-dot" aria-hidden="true" /><div><strong>{item.action.replaceAll('_', ' ')}</strong><span>{item.target}{item.reason ? ` · ${item.reason}` : ''}</span></div><time dateTime={item.createdAt}>{new Date(item.createdAt).toLocaleString()}</time></li>)}</ul>}
          </div>
        </section>
      </>}
    </>
  )
}

function Queue({ label, count, detail, to }: { label: string; count: number; detail: string; to: string }) {
  return <li><Link className={count > 0 ? 'admin-queue-item has-work' : 'admin-queue-item'} to={to}><span className="queue-count">{count.toLocaleString()}</span><span className="queue-copy"><strong>{label}</strong><small>{detail}</small></span><span aria-hidden="true" className="queue-arrow">↗</span></Link></li>
}

function Stat({ label, value, detail, to, warning = false }: { label: string; value: number; detail: string; to: string; warning?: boolean }) {
  return <Link className={warning ? 'admin-stat-card warning' : 'admin-stat-card'} to={to}><span className="admin-stat-label">{label}</span><strong className="admin-stat-value">{value.toLocaleString()}</strong><span className="admin-stat-detail">{detail}</span><span aria-hidden="true" className="admin-stat-arrow">↗</span></Link>
}
