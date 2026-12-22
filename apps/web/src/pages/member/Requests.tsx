import { useCallback, useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import { ApiError, apiFetch } from '../../api'

type RequestItem = { componentId: string; componentName: string; unit: string; quantity: number }
type RequestRecord = {
  id: string
  reference: string
  status: 'PENDING' | 'CONFIRMED' | 'REJECTED' | 'CANCELLED'
  rejectionReason: string | null
  createdAt: string
  decidedAt: string | null
  linkedCheckoutReference: string | null
  items: RequestItem[]
}

export default function Requests() {
  const [requests, setRequests] = useState<RequestRecord[]>([])
  const [loaded, setLoaded] = useState(false)
  const [busy, setBusy] = useState<string | null>(null)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')

  const load = useCallback(async () => {
    try {
      const result = await apiFetch<{ requests: RequestRecord[] }>('/me/requests')
      setRequests(result.requests)
      setError('')
    } catch {
      setError('Your requests could not be loaded. Sign in with your active club account and try again.')
    } finally {
      setLoaded(true)
    }
  }, [])

  useEffect(() => { void load() }, [load])

  async function cancel(entry: RequestRecord) {
    if (entry.status !== 'PENDING' || busy) return
    setBusy(entry.id)
    setError('')
    setMessage('')
    try {
      await apiFetch(`/requests/${entry.id}/cancel`, { method: 'POST', body: '{}' })
      setMessage(`Request ${entry.reference} was cancelled.`)
      await load()
    } catch (reason) {
      setError(reason instanceof ApiError ? `${reason.code}: ${reason.message}` : 'The cancellation result is uncertain. Refresh your requests before trying again.')
    } finally {
      setBusy(null)
    }
  }

  return (
    <main className="member-page">
      <header className="member-page-head"><div><div className="admin-eyebrow">LOCKED ITEM REQUESTS</div><h1>Your requests</h1><p>Requests do not reserve stock. An inventory manager records the handover at the lab.</p></div><Link className="admin-button" to="/my">Back to your portal</Link></header>
      {message && <p className="admin-message" role="status">{message}</p>}
      {error && <p className="admin-message error" role="alert">{error}</p>}
      <section className="returns-list">
        {!loaded ? <p className="member-empty-state">Loading your requests…</p> : requests.length === 0 ? <article className="admin-card"><p className="member-empty-state">You have not submitted a locked item request.</p><Link className="admin-button primary" to="/browse">Browse inventory</Link></article> : requests.map((entry) => (
          <article className="admin-card return-line-card" key={entry.id}>
            <div className="return-line-heading"><div><span className="admin-eyebrow">{entry.reference}</span><h2>{entry.status === 'PENDING' ? 'Waiting for review' : entry.status === 'CONFIRMED' ? 'Handed over' : entry.status === 'REJECTED' ? 'Not approved' : 'Cancelled'}</h2></div><span className={entry.status === 'PENDING' ? 'admin-pill warning' : 'admin-pill'}>{entry.status}</span></div>
            <p className="admin-muted">Submitted {new Date(entry.createdAt).toLocaleString()}{entry.decidedAt ? ` · Updated ${new Date(entry.decidedAt).toLocaleString()}` : ''}</p>
            <ul className="member-history-list">{entry.items.map((item) => <li key={item.componentId}><strong>{item.componentName}</strong><span className="admin-cell-subtitle">{item.quantity} {item.unit}</span></li>)}</ul>
            {entry.rejectionReason && <p className="admin-message error">Manager note: {entry.rejectionReason}</p>}
            {entry.linkedCheckoutReference && <p className="admin-message">Handed over under checkout {entry.linkedCheckoutReference}. <Link to="/my">View your borrowings</Link></p>}
            {entry.status === 'PENDING' && <button className="admin-button compact-admin-button danger" disabled={busy !== null} onClick={() => void cancel(entry)} type="button">{busy === entry.id ? 'Cancelling…' : 'Cancel request'}</button>}
          </article>
        ))}
      </section>
    </main>
  )
}
