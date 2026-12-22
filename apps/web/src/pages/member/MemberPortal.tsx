import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import { apiFetch } from '../../api'

type Borrowing = { checkoutItemId: string; checkoutReference: string; componentName: string; storageType: 'OPEN' | 'LOCKED'; unit: string; checkedOutQuantity: number; pendingReturnQuantity: number; outstandingQuantity: number; dueAt: string; overdue: boolean }
type HistoryEntry = { id: string; reference?: string; component?: string; componentName?: string; description?: string; status?: string; rejectionReason?: string | null; quantity?: number; createdAt: string }
type History = { checkouts: Array<HistoryEntry & { items: Array<{ component: string; checkedOutQuantity: number }> }>; requests: Array<HistoryEntry>; consumptions: Array<HistoryEntry>; issues: Array<HistoryEntry> }
type RequestRecord = { id: string; reference: string; status: string; rejectionReason: string | null; linkedCheckoutReference: string | null; items: Array<{ componentId: string; componentName: string; quantity: number; unit: string }> }
type IssueRecord = { id: string; componentName: string; description: string; status: string; resolutionNotes: Array<{ status: string; note: string; createdAt: string }>; updatedAt: string }
type PortalData = { lines: Borrowing[]; hasOverdue: boolean }

export default function MemberPortal() {
  const [borrowings, setBorrowings] = useState<PortalData | null>(null)
  const [history, setHistory] = useState<History | null>(null)
  const [requests, setRequests] = useState<RequestRecord[] | null>(null)
  const [issues, setIssues] = useState<IssueRecord[] | null>(null)
  const [error, setError] = useState('')

  useEffect(() => {
    let active = true
    Promise.all([
      apiFetch<PortalData>('/me/borrowings'),
      apiFetch<History>('/me/history'),
      apiFetch<{ requests: RequestRecord[] }>('/me/requests'),
      apiFetch<{ issues: IssueRecord[] }>('/me/issues'),
    ]).then(([current, previous, requestData, issueData]) => {
      if (!active) return
      setBorrowings(current)
      setHistory(previous)
      setRequests(requestData.requests)
      setIssues(issueData.issues)
    }).catch(() => {
      if (active) setError('Your member portal could not be loaded. Sign in with your active club account and try again.')
    })
    return () => { active = false }
  }, [])

  const checkoutCount = borrowings?.lines.length ?? 0
  return (
    <main className="member-page">
      <header className="member-page-head"><div><div className="admin-eyebrow">MEMBER PORTAL</div><h1>Your lab activity</h1><p>Keep track of borrowed parts, requests, and recent history.</p></div><Link className="admin-button primary" to="/browse">Browse inventory</Link></header>
      {error && <div className="admin-message error" role="alert">{error}</div>}
      {borrowings?.hasOverdue && <div className="member-overdue-banner" role="status"><strong>Overdue items need attention.</strong><span>Please return them at the lab before starting another checkout.</span></div>}
      <section className="member-summary-grid"><article className="member-summary-card"><span>ACTIVE LOAN LINES</span><strong>{borrowings ? checkoutCount : '—'}</strong></article><article className={borrowings?.hasOverdue ? 'member-summary-card overdue' : 'member-summary-card'}><span>OVERDUE</span><strong>{borrowings ? (borrowings.hasOverdue ? 'Review' : 'None') : '—'}</strong></article><article className="member-summary-card"><span>OPEN REQUESTS</span><strong>{requests ? requests.filter((item) => item.status === 'PENDING').length : '—'}</strong></article></section>
      <section className="admin-card member-loans-card"><div className="admin-section-heading"><div><h2>Current borrowings</h2><p className="admin-muted">Outstanding quantities include items waiting for a locked return decision.</p></div><Link className="text-link" to="/returns">Start a return</Link></div>
        {!borrowings ? <p className="member-empty-state">Loading your borrowings…</p> : borrowings.lines.length === 0 ? <p className="member-empty-state">You have no open loans.</p> : <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Component</th><th>Checkout</th><th>Outstanding</th><th>Due</th><th>Status</th></tr></thead><tbody>{borrowings.lines.map((line) => <tr key={line.checkoutItemId}><td><strong>{line.componentName}</strong><span className="admin-cell-subtitle">{line.storageType === 'LOCKED' ? 'Locked cabinet' : 'Open shelf'}</span></td><td>{line.checkoutReference}</td><td>{line.outstandingQuantity} {line.unit}{line.pendingReturnQuantity > 0 && <span className="admin-cell-subtitle">{line.pendingReturnQuantity} awaiting return review</span>}</td><td>{new Date(line.dueAt).toLocaleDateString()}</td><td><span className={line.overdue ? 'admin-pill warning' : 'admin-pill'}>{line.overdue ? 'OVERDUE' : 'ACTIVE'}</span></td></tr>)}</tbody></table></div>}
      </section>
      <section className="admin-grid two member-history-grid">
        <article className="admin-card"><h2>Locked requests</h2>{requests?.length ? <ul className="member-history-list">{requests.slice(0, 5).map((item) => <li key={item.id}><strong>{item.reference}</strong><span className="admin-cell-subtitle">{item.items.map((line) => `${line.quantity} ${line.unit} ${line.componentName}`).join(', ')}</span><span className="admin-cell-subtitle">{item.status}{item.rejectionReason ? ` · ${item.rejectionReason}` : ''}{item.linkedCheckoutReference ? ` · Checkout ${item.linkedCheckoutReference}` : ''}</span></li>)}</ul> : <p className="admin-muted">{requests ? 'No request history yet.' : 'Loading requests…'}</p>}<Link className="text-link" to="/requests">View requests</Link></article>
        <article className="admin-card"><h2>Issue reports</h2>{issues?.length ? <ul className="member-history-list">{issues.slice(0, 5).map((item) => <li key={item.id}><strong>{item.componentName}</strong><span className="admin-cell-subtitle">{item.status.replace('_', ' ')} · {item.description}</span>{item.resolutionNotes.length > 0 && <span className="admin-cell-subtitle">Latest update: {item.resolutionNotes[item.resolutionNotes.length - 1].note}</span>}</li>)}</ul> : <p className="admin-muted">{issues ? 'No issue reports yet.' : 'Loading issue reports…'}</p>}<Link className="text-link" to="/issues">Report an issue / view updates</Link></article>
      </section>
      {history && <section className="admin-card member-past-history"><h2>Recent activity</h2><div className="member-history-columns"><div><h3>Closed checkouts</h3>{history.checkouts.length ? history.checkouts.map((item) => <p key={item.id}><strong>{item.reference}</strong> · {item.items.map((line) => line.component).join(', ')}</p>) : <p className="admin-muted">None yet.</p>}</div><div><h3>Consumables</h3>{history.consumptions.length ? history.consumptions.map((item) => <p key={item.id}>{item.quantity} · {item.component}</p>) : <p className="admin-muted">None yet.</p>}</div></div></section>}
      <nav aria-label="Member shortcuts" className="member-shortcuts"><Link to="/review">Review basket</Link><Link to="/profile">Profile and passkeys</Link></nav>
    </main>
  )
}
