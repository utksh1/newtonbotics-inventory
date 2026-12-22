import { useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { ApiError, apiFetch } from '../../api'
import { useBasket, type BasketGroup, type BasketLine } from '../../context/BasketContext'
import { clearKioskMember, getKioskMember } from '../kiosk/session'

type ReviewReceipt = { kind: 'CHECKOUT' | 'REQUEST'; reference: string; dueAt?: string }

const groups: Array<{ id: BasketGroup; title: string; restriction: 'kiosk' | 'anywhere'; description: string }> = [
  { id: 'open', title: 'Open checkout', restriction: 'kiosk', description: 'Open shelf returnable items can be checked out at the lab PC.' },
  { id: 'locked', title: 'Locked requests', restriction: 'anywhere', description: 'A request does not reserve stock or grant handover until an inventory manager confirms it.' },
  { id: 'consumables', title: 'Consumables', restriction: 'kiosk', description: 'Qualifying consumable takes are recorded at an authorized lab PC.' },
]

function ReviewLine({ line, disabled = false }: { line: BasketLine; disabled?: boolean }) {
  const { remove, setQuantity } = useBasket()
  return <li className="review-basket-line"><span><strong>{line.name}</strong><small>{line.categoryName} · {line.unit}</small></span><label>Quantity<input aria-label={`Quantity for ${line.name}`} disabled={disabled} min="1" onChange={(event) => setQuantity(line.id, Number(event.target.value))} type="number" value={line.quantity} /></label><button className="admin-button compact-admin-button danger" disabled={disabled} onClick={() => remove(line.id)} type="button">Remove</button></li>
}

export default function Review() {
  const navigate = useNavigate()
  const { lines: basketLines, groupLines, idempotencyKey, completeGroup, clear } = useBasket()
  const kioskMember = getKioskMember()
  const [submitting, setSubmitting] = useState(false)
  const [receipt, setReceipt] = useState<ReviewReceipt | null>(null)
  const [error, setError] = useState('')

  async function submitOpenCheckout() {
    const lines = groupLines('open')
    if (!kioskMember || !lines.length || submitting) return
    setSubmitting(true)
    setError('')
    try {
      const result = await apiFetch<{ reference: string; dueAt: string }>('/checkouts', {
        method: 'POST',
        body: JSON.stringify({
          lines: lines.map((line) => ({ componentId: line.id, quantity: line.quantity })),
          idempotencyKey: idempotencyKey('open'),
        }),
      })
      completeGroup('open')
      setReceipt({ kind: 'CHECKOUT', reference: result.reference, dueAt: result.dueAt })
      if (!basketLines.some((line) => line.group !== 'open')) {
        clearKioskMember()
        clear()
        void apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' }).catch(() => undefined)
      }
    } catch (reason) {
      if (reason instanceof ApiError) setError(`${reason.code}: ${reason.message}`)
      else setError('The checkout result is uncertain. Retry with the same basket, or edit a quantity to start a new attempt.')
    } finally {
      setSubmitting(false)
    }
  }

  async function submitLockedRequest() {
    const lines = groupLines('locked')
    if (!lines.length || submitting) return
    setSubmitting(true)
    setError('')
    try {
      const result = await apiFetch<{ reference: string }>('/requests', {
        method: 'POST',
        body: JSON.stringify({
          lines: lines.map((line) => ({ componentId: line.id, quantity: line.quantity })),
          idempotencyKey: idempotencyKey('locked'),
        }),
      })
      completeGroup('locked')
      setReceipt({ kind: 'REQUEST', reference: result.reference })
      if (!basketLines.some((line) => line.group !== 'locked')) {
        if (kioskMember) {
          clearKioskMember()
          void apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' }).catch(() => undefined)
        }
        clear()
      }
    } catch (reason) {
      if (reason instanceof ApiError) setError(`${reason.code}: ${reason.message}`)
      else setError('The request result is uncertain. Retry with the same basket, or edit a quantity to start a new attempt.')
    } finally {
      setSubmitting(false)
    }
  }

  if (receipt && basketLines.length === 0) {
    return <main className="member-page"><section aria-live="polite" className="checkout-receipt-card"><div className="admin-eyebrow">{receipt.kind === 'CHECKOUT' ? 'CHECKOUT RECORDED' : 'REQUEST SUBMITTED'}</div><h1>{receipt.kind === 'CHECKOUT' ? 'Items checked out' : 'Request sent for review'}</h1><p>{receipt.kind === 'CHECKOUT' ? 'Show this receipt to the lab supervisor if you need help.' : 'An inventory manager will review the request before any stock is handed over.'}</p><strong>{receipt.reference}</strong>{receipt.dueAt && <span>Due {new Date(receipt.dueAt).toLocaleDateString()}</span>}<button className="admin-button primary" onClick={() => navigate(receipt.kind === 'CHECKOUT' ? '/kiosk' : '/requests', { replace: true })} type="button">{receipt.kind === 'CHECKOUT' ? 'Return to kiosk' : 'View requests'}</button></section></main>
  }
  return (
    <main className="member-page">
      <header className="member-page-head"><div><div className="admin-eyebrow">BASKET REVIEW</div><h1>Review your items</h1><p>Each item is grouped by the action needed to get it from the lab.</p></div><Link className="admin-button" to="/browse">Back to browse</Link></header>
      {kioskMember && <p className="kiosk-review-status"><span aria-hidden="true" /> Lab session active for {kioskMember.name}</p>}
      {receipt && <p className="admin-message" role="status">{receipt.kind === 'CHECKOUT' ? `Checkout ${receipt.reference} recorded.` : `Request ${receipt.reference} submitted.`} The remaining basket groups are still ready for review.</p>}
      {error && <p className="admin-message error" role="alert">{error}</p>}
      <section className="review-group-grid">{groups.map((group) => {
        const lines = groupLines(group.id)
        const blocked = group.restriction === 'kiosk' && !kioskMember
        return <article className={`admin-card review-group-card${blocked ? ' disabled' : ''}`} key={group.id}>
          <div className="review-group-heading"><div><span className="admin-eyebrow">{group.restriction === 'kiosk' ? 'LAB PC ONLY' : 'AVAILABLE ANYWHERE'}</span><h2>{group.title}</h2></div><span className={blocked ? 'admin-pill warning' : 'admin-pill'}>{lines.length} {lines.length === 1 ? 'item' : 'items'}</span></div>
          <p className="admin-muted">{group.description}</p>
          {blocked && <div className="review-remote-notice">Open checkouts and consumable takes are disabled remotely. Continue on an authorized lab kiosk.</div>}
          {lines.length ? <ul className="review-basket-list">{lines.map((line) => <ReviewLine disabled={submitting} key={line.id} line={line} />)}</ul> : <p className="member-empty-state">No items in this group.</p>}
          {group.id === 'open' && lines.length > 0 && kioskMember && <button className="admin-button primary" disabled={submitting} onClick={() => void submitOpenCheckout()} type="button">{submitting ? 'Submitting checkout…' : 'Submit open checkout'}</button>}
          {group.id === 'locked' && lines.length > 0 && <button className="admin-button primary" disabled={submitting} onClick={() => void submitLockedRequest()} type="button">{submitting ? 'Submitting request…' : 'Submit locked request'}</button>}
          {group.id === 'consumables' && lines.length > 0 && <p className="review-next-step">Consumable takes are recorded at an authorized lab PC.</p>}
        </article>
      })}</section>
    </main>
  )
}
