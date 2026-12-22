import { Link } from 'react-router-dom'
import { useBasket, type BasketGroup, type BasketLine } from '../../context/BasketContext'
import { getKioskMember } from '../kiosk/session'

const groups: Array<{ id: BasketGroup; title: string; restriction: 'kiosk' | 'anywhere'; description: string }> = [
  { id: 'open', title: 'Open checkout', restriction: 'kiosk', description: 'Open shelf returnable items can be checked out at the lab PC.' },
  { id: 'locked', title: 'Locked requests', restriction: 'anywhere', description: 'A request does not reserve stock or grant handover until an inventory manager confirms it.' },
  { id: 'consumables', title: 'Consumables', restriction: 'kiosk', description: 'Qualifying consumable takes are recorded at an authorized lab PC.' },
]

function ReviewLine({ line }: { line: BasketLine }) {
  const { remove, setQuantity } = useBasket()
  return <li className="review-basket-line"><span><strong>{line.name}</strong><small>{line.categoryName} · {line.unit}</small></span><label>Quantity<input aria-label={`Quantity for ${line.name}`} min="1" onChange={(event) => setQuantity(line.id, Number(event.target.value))} type="number" value={line.quantity} /></label><button className="admin-button compact-admin-button danger" onClick={() => remove(line.id)} type="button">Remove</button></li>
}

export default function Review() {
  const { groupLines } = useBasket()
  const kioskMember = getKioskMember()

  return (
    <main className="member-page">
      <header className="member-page-head"><div><div className="admin-eyebrow">BASKET REVIEW</div><h1>Review your items</h1><p>Each item is grouped by the action needed to get it from the lab.</p></div><Link className="admin-button" to="/browse">Back to browse</Link></header>
      {kioskMember && <p className="kiosk-review-status"><span aria-hidden="true" /> Lab session active for {kioskMember.name}</p>}
      <section className="review-group-grid">{groups.map((group) => {
        const lines = groupLines(group.id)
        const blocked = group.restriction === 'kiosk' && !kioskMember
        return <article className={`admin-card review-group-card${blocked ? ' disabled' : ''}`} key={group.id}>
          <div className="review-group-heading"><div><span className="admin-eyebrow">{group.restriction === 'kiosk' ? 'LAB PC ONLY' : 'AVAILABLE ANYWHERE'}</span><h2>{group.title}</h2></div><span className={blocked ? 'admin-pill warning' : 'admin-pill'}>{lines.length} {lines.length === 1 ? 'item' : 'items'}</span></div>
          <p className="admin-muted">{group.description}</p>
          {blocked && <div className="review-remote-notice">Open checkouts and consumable takes are disabled remotely. Continue on an authorized lab kiosk.</div>}
          {lines.length ? <ul className="review-basket-list">{lines.map((line) => <ReviewLine key={line.id} line={line} />)}</ul> : <p className="member-empty-state">No items in this group.</p>}
          {lines.length > 0 && <p className="review-next-step">The submission flow for this group is being added in the next workflow step.</p>}
        </article>
      })}</section>
    </main>
  )
}
