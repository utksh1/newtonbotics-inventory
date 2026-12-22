import { useCallback, useEffect, useState } from 'react'
import { ApiError, apiFetch } from '../../api'
import { useBasket } from '../../context/BasketContext'

type ContactNote = { note: string; adminId: string; createdAt: string }
type OverdueLine = { checkoutItemId: string; checkoutId: string; memberId: string; memberName: string; studentId: string; email: string | null; checkoutReference: string; componentId: string; componentName: string; unit: string; outstandingQuantity: number; pendingReturnQuantity: number; writableQuantity: number; dueAt: string; daysOverdue: number; contactNotes: ContactNote[] }
type Draft = { quantity: number; reason: string }

export default function Overdue() {
  const { idempotencyKey, resetKey } = useBasket()
  const [lines, setLines] = useState<OverdueLine[]>([])
  const [drafts, setDrafts] = useState<Record<string, Draft>>({})
  const [notes, setNotes] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState<string | null>(null)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')

  const load = useCallback(async () => {
    try {
      const result = await apiFetch<{ lines: OverdueLine[] }>('/admin/overdue')
      setLines(result.lines)
      setError('')
    } catch {
      setError('Overdue loans could not be loaded. Check your administrator session and try again.')
    }
  }, [])

  useEffect(() => { void load() }, [load])

  function draftFor(line: OverdueLine): Draft {
    return drafts[line.checkoutItemId] ?? { quantity: Math.max(1, line.writableQuantity), reason: '' }
  }

  function updateDraft(line: OverdueLine, patch: Partial<Draft>) {
    resetKey('locked', `writeoff:${line.checkoutItemId}`)
    setDrafts((current) => ({ ...current, [line.checkoutItemId]: { ...draftFor(line), ...patch } }))
  }

  async function addNote(memberId: string) {
    const note = notes[memberId]?.trim() ?? ''
    if (!note || busy) return
    setBusy(`note:${memberId}`)
    setError('')
    setMessage('')
    try {
      await apiFetch('/admin/overdue/notes', { method: 'POST', body: JSON.stringify({ memberId, note }) })
      setNotes((current) => ({ ...current, [memberId]: '' }))
      setMessage(`Saved a contact note for ${lines.find((line) => line.memberId === memberId)?.memberName ?? 'the member'}.`)
      await load()
    } catch (reason) {
      setError(reason instanceof ApiError ? `${reason.code}: ${reason.message}` : 'The contact note could not be saved.')
    } finally {
      setBusy(null)
    }
  }

  async function writeOff(line: OverdueLine) {
    const draft = draftFor(line)
    if (draft.quantity < 1 || draft.quantity > line.writableQuantity || !draft.reason.trim() || busy) return
    setBusy(line.checkoutItemId)
    setError('')
    setMessage('')
    try {
      await apiFetch(`/admin/checkouts/${line.checkoutItemId}/write-off`, {
        method: 'POST',
        body: JSON.stringify({ quantity: draft.quantity, reason: draft.reason.trim(), idempotencyKey: idempotencyKey('locked', `writeoff:${line.checkoutItemId}`) }),
      })
      resetKey('locked', `writeoff:${line.checkoutItemId}`)
      setMessage(`Wrote off ${draft.quantity} ${line.unit} of ${line.componentName}.`)
      await load()
    } catch (reason) {
      setError(reason instanceof ApiError ? `${reason.code}: ${reason.message}` : 'The write-off result is uncertain. Retry without changing the quantity or reason.')
    } finally {
      setBusy(null)
    }
  }

  const members = [...new Map(lines.map((line) => [line.studentId, line])).values()]

  return (
    <>
      <header className="admin-page-head"><div><div className="admin-eyebrow">FOLLOW-UP REQUIRED</div><h1>Overdue loans</h1><p>Record contact attempts and write off lost quantities after checking for pending returns.</p></div><a className="admin-button" href="/api/admin/export/overdue.csv">Export overdue CSV</a></header>
      {message && <div className="admin-message" role="status">{message}</div>}
      {error && <div className="admin-message error" role="alert">{error}</div>}
      <section className="admin-grid two overdue-contact-grid">{members.map((member) => <article className="admin-card" key={member.memberId}><div className="return-line-heading"><div><h2>{member.memberName}</h2><span className="admin-cell-subtitle">{member.studentId}{member.email ? ` · ${member.email}` : ''}</span></div><span className="admin-pill warning">{lines.filter((line) => line.memberId === member.memberId).length} overdue lines</span></div>{member.contactNotes.length > 0 && <ul className="issue-resolution-list">{member.contactNotes.slice(0, 3).map((note, index) => <li key={`${member.memberId}-${index}`}><span>{note.note}</span><small>{new Date(note.createdAt).toLocaleString()}</small></li>)}</ul>}<label>Contact note<input maxLength={1000} onChange={(event) => setNotes({ ...notes, [member.memberId]: event.target.value })} placeholder="Call, email, or mentor follow-up" value={notes[member.memberId] ?? ''} /></label><button className="admin-button compact-admin-button" disabled={busy !== null || !notes[member.memberId]?.trim()} onClick={() => void addNote(member.memberId)} type="button">{busy === `note:${member.memberId}` ? 'Saving…' : 'Save contact note'}</button></article>)}</section>
      <section className="admin-card"><h2>Outstanding overdue items</h2>{lines.length === 0 ? <p className="admin-muted">No overdue loan items.</p> : <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Member and checkout</th><th>Component</th><th>Due</th><th>Outstanding</th><th>Write-off</th></tr></thead><tbody>{lines.map((line) => {
        const draft = draftFor(line)
        return <tr key={line.checkoutItemId}><td><strong>{line.memberName}</strong><span className="admin-cell-subtitle">{line.studentId} · {line.checkoutReference}</span><span className="admin-cell-subtitle">{line.daysOverdue} days overdue</span></td><td><strong>{line.componentName}</strong><span className="admin-cell-subtitle">{line.unit}</span></td><td>{new Date(line.dueAt).toLocaleDateString()}</td><td>{line.outstandingQuantity}{line.pendingReturnQuantity > 0 && <span className="admin-cell-subtitle">{line.pendingReturnQuantity} pending return review</span>}</td><td><div className="overdue-writeoff"><label>Quantity<input disabled={busy !== null || line.writableQuantity < 1} max={line.writableQuantity} min="1" onChange={(event) => updateDraft(line, { quantity: Number(event.target.value) })} type="number" value={draft.quantity} /></label><label>Reason<input disabled={busy !== null || line.writableQuantity < 1} maxLength={500} onChange={(event) => updateDraft(line, { reason: event.target.value })} value={draft.reason} /></label><button className="admin-button compact-admin-button danger" disabled={busy !== null || line.writableQuantity < 1 || draft.quantity < 1 || draft.quantity > line.writableQuantity || !draft.reason.trim()} onClick={() => void writeOff(line)} type="button">{busy === line.checkoutItemId ? 'Saving…' : 'Write off'}</button></div></td></tr>
      })}</tbody></table></div>}</section>
    </>
  )
}
