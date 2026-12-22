import { useState } from 'react'
import { Link } from 'react-router-dom'
import { ApiError, apiFetch } from '../../api'
import { useBasket, type BasketGroup, type BasketLine } from '../../context/BasketContext'
import { clearKioskMember, getKioskMember } from '../kiosk/session'

type SubmittedReceipt = { group: BasketGroup; reference: string; dueAt?: string }

const groups: Array<{ id: BasketGroup; title: string; restriction: 'kiosk' | 'anywhere'; description: string }> = [
  { id: 'open', title: 'Open checkout', restriction: 'kiosk', description: 'Open shelf returnable items can be checked out at the lab PC.' },
  { id: 'locked', title: 'Locked requests', restriction: 'anywhere', description: 'A request does not reserve stock or grant handover until an inventory manager confirms it.' },
  { id: 'consumables', title: 'Consumables', restriction: 'kiosk', description: 'Qualifying consumable takes are recorded at an authorized lab PC.' },
]

function ReviewLine({ line, disabled = false }: { line: BasketLine; disabled?: boolean }) {
  const { remove, setQuantity } = useBasket()
  return <li className="review-basket-line"><span><strong>{line.name}</strong><small>{line.categoryName} · {line.unit}</small></span><label>Quantity<input aria-label={`Quantity for ${line.name}`} disabled={disabled} min="1" onChange={(event) => setQuantity(line.id, Number(event.target.value))} type="number" value={line.quantity} /></label><button className="admin-button compact-admin-button danger" disabled={disabled} onClick={() => remove(line.id)} type="button">Remove</button></li>
}

function errorMessage(reason: unknown, label: string) {
  if (reason instanceof ApiError) return `${reason.code}: ${reason.message}`
  return `The ${label} result is uncertain. Retry without changing its quantity, or edit it to start a new attempt.`
}

export default function Review() {
  const { lines: basketLines, groupLines, idempotencyKey, completeGroup, remove, clear } = useBasket()
  const kioskMember = getKioskMember()
  const [submitting, setSubmitting] = useState(false)
  const [receipts, setReceipts] = useState<SubmittedReceipt[]>([])
  const [groupErrors, setGroupErrors] = useState<Partial<Record<BasketGroup, string>>>({})

  async function submitAll() {
    if (submitting) return
    const byGroup: Record<BasketGroup, BasketLine[]> = {
      open: groupLines('open'),
      locked: groupLines('locked'),
      consumables: groupLines('consumables'),
    }
    if (!byGroup.open.length && !byGroup.locked.length && !byGroup.consumables.length) return
    setSubmitting(true)
    setGroupErrors({})
    const newReceipts: SubmittedReceipt[] = []
    const errors: Partial<Record<BasketGroup, string>> = {}
    let remaining = false

    if (byGroup.open.length) {
      if (!kioskMember) {
        errors.open = 'Open checkouts require an authorized lab PC. This group is still in your basket.'
        remaining = true
      } else {
        try {
          const result = await apiFetch<{ reference: string; dueAt: string }>('/checkouts', {
            method: 'POST',
            body: JSON.stringify({
              lines: byGroup.open.map((line) => ({ componentId: line.id, quantity: line.quantity })),
              idempotencyKey: idempotencyKey('open'),
            }),
          })
          completeGroup('open')
          newReceipts.push({ group: 'open', reference: result.reference, dueAt: result.dueAt })
        } catch (reason) {
          errors.open = errorMessage(reason, 'checkout')
          remaining = true
        }
      }
    }

    if (byGroup.locked.length) {
      try {
        const result = await apiFetch<{ reference: string }>('/requests', {
          method: 'POST',
          body: JSON.stringify({
            lines: byGroup.locked.map((line) => ({ componentId: line.id, quantity: line.quantity })),
            idempotencyKey: idempotencyKey('locked'),
          }),
        })
        completeGroup('locked')
        newReceipts.push({ group: 'locked', reference: result.reference })
      } catch (reason) {
        errors.locked = errorMessage(reason, 'request')
        remaining = true
      }
    }

    if (byGroup.consumables.length) {
      if (!kioskMember) {
        errors.consumables = 'Consumable takes require an authorized lab PC. This group is still in your basket.'
        remaining = true
      } else {
        const failedItems: string[] = []
        for (const line of byGroup.consumables) {
          try {
            const result = await apiFetch<{ reference: string }>('/consumption', {
              method: 'POST',
              body: JSON.stringify({
                componentId: line.id,
                quantity: line.quantity,
                idempotencyKey: idempotencyKey('consumables', line.id),
              }),
            })
            remove(line.id)
            newReceipts.push({ group: 'consumables', reference: result.reference })
          } catch (reason) {
            failedItems.push(`${line.name}: ${errorMessage(reason, 'consumption')}`)
          }
        }
        if (failedItems.length) {
          errors.consumables = failedItems.join(' · ')
          remaining = true
        }
      }
    }

    if (newReceipts.length) setReceipts((current) => [...current, ...newReceipts])
    setGroupErrors(errors)
    if (!remaining) {
      if (kioskMember) {
        clearKioskMember()
        void apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' }).catch(() => undefined)
      }
      clear()
    }
    setSubmitting(false)
  }

  if (receipts.length > 0 && basketLines.length === 0) {
    const onlyOpenCheckout = receipts.length === 1 && receipts[0].group === 'open'
    return <main className="member-page"><section aria-live="polite" className="checkout-receipt-card"><div className="admin-eyebrow">LAB ACTIVITY RECORDED</div><h1>{onlyOpenCheckout ? 'Items checked out' : 'Your items are submitted'}</h1><p>Keep these references if you need help from the lab team.</p><ul className="review-receipt-list">{receipts.map((receipt, index) => <li key={`${receipt.reference}-${index}`}><span>{receipt.group === 'open' ? 'Open checkout' : receipt.group === 'locked' ? 'Locked request' : 'Consumable take'}</span><strong>{receipt.reference}</strong>{receipt.dueAt && <small>Due {new Date(receipt.dueAt).toLocaleDateString()}</small>}</li>)}</ul><Link className="admin-button primary" to="/my">View member portal</Link></section></main>
  }

  const canSubmit = groupLines('locked').length > 0 || (Boolean(kioskMember) && (groupLines('open').length > 0 || groupLines('consumables').length > 0))
  return (
    <main className="member-page">
      <header className="member-page-head"><div><div className="admin-eyebrow">BASKET REVIEW</div><h1>Review your items</h1><p>Available groups submit in order: open checkout, locked request, then consumable takes.</p></div><Link className="admin-button" to="/browse">Back to browse</Link></header>
      {kioskMember && <p className="kiosk-review-status"><span aria-hidden="true" /> Lab session active for {kioskMember.name}</p>}
      {receipts.length > 0 && <section aria-live="polite" className="admin-message"><strong>Completed groups</strong><ul>{receipts.map((receipt, index) => <li key={`${receipt.reference}-${index}`}>{receipt.group === 'open' ? 'Checkout' : receipt.group === 'locked' ? 'Request' : 'Consumable'} · {receipt.reference}</li>)}</ul></section>}
      <section className="review-group-grid">{groups.map((group) => {
        const lines = groupLines(group.id)
        const blocked = group.restriction === 'kiosk' && !kioskMember
        return <article className={`admin-card review-group-card${blocked ? ' disabled' : ''}`} key={group.id}>
          <div className="review-group-heading"><div><span className="admin-eyebrow">{group.restriction === 'kiosk' ? 'LAB PC ONLY' : 'AVAILABLE ANYWHERE'}</span><h2>{group.title}</h2></div><span className={blocked ? 'admin-pill warning' : 'admin-pill'}>{lines.length} {lines.length === 1 ? 'item' : 'items'}</span></div>
          <p className="admin-muted">{group.description}</p>
          {blocked && lines.length > 0 && <div className="review-remote-notice">This group stays in your basket until you continue from an authorized lab PC.</div>}
          {lines.length ? <ul className="review-basket-list">{lines.map((line) => <ReviewLine disabled={submitting} key={line.id} line={line} />)}</ul> : <p className="member-empty-state">No items in this group.</p>}
          {groupErrors[group.id] && <p className="admin-message error" role="alert">{groupErrors[group.id]}</p>}
        </article>
      })}</section>
      <button className="admin-button primary" disabled={!canSubmit || submitting} onClick={() => void submitAll()} type="button">{submitting ? 'Submitting available groups…' : groupLines('open').length > 0 && groupLines('locked').length === 0 && groupLines('consumables').length === 0 ? 'Submit open checkout' : 'Submit available groups'}</button>
    </main>
  )
}
