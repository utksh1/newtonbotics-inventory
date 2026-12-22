import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { apiFetch } from '../../api'
import { useBasket } from '../../context/BasketContext'
import { clearKioskMember } from './session'
import '../../theme.css'

export type { KioskMember } from './session'
import type { KioskMember } from './session'

type Borrowing = {
  checkoutItemId: string
  checkoutReference: string
  componentName: string
  unit: string
  outstandingQuantity: number
  pendingReturnQuantity: number
  dueAt: string
  overdue: boolean
}
type BorrowingsResponse = { lines: Borrowing[]; hasOverdue: boolean }

export function KioskHome({ initialMember, timeoutSeconds = 120 }: { initialMember: KioskMember; timeoutSeconds?: number }) {
  const navigate = useNavigate()
  const { clear: clearBasket } = useBasket()
  const [member, setMember] = useState<KioskMember | null>(initialMember)
  const [borrowings, setBorrowings] = useState<BorrowingsResponse | null>(null)
  const [borrowingsError, setBorrowingsError] = useState('')

  useEffect(() => {
    if (!member) return
    let active = true
    void apiFetch<BorrowingsResponse>('/me/borrowings')
      .then((result) => { if (active) setBorrowings(result) })
      .catch(() => { if (active) setBorrowingsError('Current rentals could not be loaded. You can still return items at the kiosk.') })
    return () => { active = false }
  }, [member?.id])

  async function endSession() {
    clearKioskMember()
    clearBasket()
    setMember(null)
    try {
      await apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' })
    } catch {
      // The local member details are cleared even if Redis is temporarily unavailable.
    } finally {
      navigate('/kiosk', { replace: true, state: null })
    }
  }

  if (!member) return null
  return (
    <main className="kiosk-shell kiosk-member-shell">
      <header className="kiosk-topbar"><div className="kiosk-brand"><span className="brand-mark" aria-hidden="true">N</span><span>NewtonBotics<span className="brand-subtitle">LAB INVENTORY</span></span></div><span className="kiosk-active-pill"><span aria-hidden="true" /> Active walk-up session</span></header>
      <section className="kiosk-member-card">
        <div className="admin-eyebrow">MEMBER SESSION</div>
        <h1>Hello, {member.name}.</h1>
        <p className="kiosk-student-id">Student ID · <strong>{member.studentId}</strong></p>
        <p className="kiosk-timeout-note">This screen clears after {timeoutSeconds} seconds without activity.</p>
        <section className="kiosk-current-loans" aria-labelledby="kiosk-current-loans-title">
          <div className="kiosk-loans-heading"><h2 id="kiosk-current-loans-title">Current rentals</h2>{borrowings && <span>{borrowings.lines.length} active</span>}</div>
          {borrowings?.hasOverdue && <div className="kiosk-overdue-warning" role="status"><strong>Overdue items need attention.</strong><span>Return overdue items before checking out anything else.</span></div>}
          {borrowingsError ? <p className="admin-message error" role="alert">{borrowingsError}</p> : !borrowings ? <p className="admin-muted">Loading current rentals…</p> : borrowings.lines.length === 0 ? <p className="admin-muted">No items are currently checked out.</p> : <ul className="kiosk-loan-list">{borrowings.lines.map((line) => <li key={line.checkoutItemId}>
            <span><strong>{line.componentName}</strong><small>{line.checkoutReference} · {line.outstandingQuantity} {line.unit}{line.pendingReturnQuantity > 0 ? ` · ${line.pendingReturnQuantity} return pending review` : ''}</small></span>
            <span className={line.overdue ? 'admin-pill warning' : 'admin-pill'}>{line.overdue ? 'OVERDUE' : `Due ${new Date(line.dueAt).toLocaleDateString()}`}</span>
          </li>)}</ul>}
        </section>
        <div className="kiosk-action-grid"><button className="kiosk-action-button" onClick={() => navigate('/browse')} type="button"><span>01</span><strong>Take items</strong><small>Check out open shelf parts</small></button><button className="kiosk-action-button" onClick={() => navigate('/returns')} type="button"><span>02</span><strong>Return items</strong><small>Record a return to the lab</small></button><button className="kiosk-action-button" onClick={() => navigate('/issues')} type="button"><span>03</span><strong>Report an issue</strong><small>Flag damaged or faulty gear</small></button></div>
        <button className="admin-button primary kiosk-end-button" onClick={() => void endSession()} type="button">End session</button>
      </section>
      <footer className="kiosk-footer">Your member details will be removed from this browser when you finish.</footer>
    </main>
  )
}
