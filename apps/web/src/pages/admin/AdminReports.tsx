import { useCallback, useEffect, useState } from 'react'
import { ApiError, apiFetch } from '../../api'
import { useBasket } from '../../context/BasketContext'

type ResolutionNote = { status: string; note: string; adminId: string; createdAt: string }
type IssueRecord = { id: string; memberName: string; studentId: string; componentName: string; checkoutItemId: string | null; description: string; status: 'OPEN' | 'UNDER_REVIEW' | 'RESOLVED'; resolutionNotes: ResolutionNote[]; createdAt: string; updatedAt: string }
type Draft = { status: IssueRecord['status']; note: string }
type ComponentRecord = { id: string; name: string; unit: string; active: boolean; damaged: number; otherUnavailable: number }
type RepairDraft = { componentId: string; quantity: number; note: string }
type DisposalDraft = { componentId: string; quantity: number; bucket: 'damaged' | 'other_unavailable'; reason: string }

export default function AdminReports() {
  const { idempotencyKey, resetKey } = useBasket()
  const [issues, setIssues] = useState<IssueRecord[]>([])
  const [components, setComponents] = useState<ComponentRecord[]>([])
  const [drafts, setDrafts] = useState<Record<string, Draft>>({})
  const [repair, setRepair] = useState<RepairDraft>({ componentId: '', quantity: 1, note: '' })
  const [disposal, setDisposal] = useState<DisposalDraft>({ componentId: '', quantity: 1, bucket: 'damaged', reason: '' })
  const [busy, setBusy] = useState<string | null>(null)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')

  const load = useCallback(async () => {
    try {
      const [result, inventory] = await Promise.all([
        apiFetch<{ issues: IssueRecord[] }>('/admin/issues'),
        apiFetch<{ components: ComponentRecord[] }>('/admin/components'),
      ])
      setIssues(result.issues)
      setComponents(inventory.components)
      setError('')
    } catch {
      setError('Issue reports could not be loaded. Check your administrator session and try again.')
    }
  }, [])

  useEffect(() => { void load() }, [load])

  function draftFor(issue: IssueRecord): Draft {
    return drafts[issue.id] ?? { status: issue.status, note: '' }
  }

  async function update(issue: IssueRecord) {
    const draft = draftFor(issue)
    if (!draft.note.trim() || busy) return
    setBusy(issue.id)
    setError('')
    setMessage('')
    try {
      await apiFetch(`/admin/issues/${issue.id}/status`, {
        method: 'POST',
        body: JSON.stringify({ status: draft.status, note: draft.note.trim(), idempotencyKey: idempotencyKey('locked', `issue:${issue.id}`) }),
      })
      resetKey('locked', `issue:${issue.id}`)
      setMessage(`Updated the report for ${issue.componentName}.`)
      setDrafts((current) => ({ ...current, [issue.id]: { status: draft.status, note: '' } }))
      await load()
    } catch (reason) {
      setError(reason instanceof ApiError ? `${reason.code}: ${reason.message}` : 'The issue decision could not be saved.')
    } finally {
      setBusy(null)
    }
  }

  function updateRepair(patch: Partial<RepairDraft>) {
    if (repair.componentId) resetKey('locked', `repair:${repair.componentId}`)
    setRepair((current) => ({ ...current, ...patch }))
  }

  function updateDisposal(patch: Partial<DisposalDraft>) {
    if (disposal.componentId) resetKey('locked', `disposal:${disposal.componentId}`)
    setDisposal((current) => ({ ...current, ...patch }))
  }

  async function recordRepair() {
    const component = components.find((item) => item.id === repair.componentId)
    if (!component || repair.quantity < 1 || repair.quantity > component.damaged || !repair.note.trim() || busy) return
    setBusy('repair')
    setError('')
    setMessage('')
    try {
      await apiFetch('/admin/repairs', {
        method: 'POST',
        body: JSON.stringify({ componentId: component.id, quantity: repair.quantity, note: repair.note.trim(), idempotencyKey: idempotencyKey('locked', `repair:${component.id}`) }),
      })
      resetKey('locked', `repair:${component.id}`)
      setMessage(`Recorded repair for ${component.name}.`)
      setRepair((current) => ({ ...current, note: '' }))
      await load()
    } catch (reason) {
      setError(reason instanceof ApiError ? `${reason.code}: ${reason.message}` : 'The repair result is uncertain. Retry without changing the quantity or note.')
    } finally {
      setBusy(null)
    }
  }

  async function recordDisposal() {
    const component = components.find((item) => item.id === disposal.componentId)
    const available = disposal.bucket === 'damaged' ? component?.damaged ?? 0 : component?.otherUnavailable ?? 0
    if (!component || disposal.quantity < 1 || disposal.quantity > available || !disposal.reason.trim() || busy) return
    setBusy('disposal')
    setError('')
    setMessage('')
    try {
      await apiFetch('/admin/disposals', {
        method: 'POST',
        body: JSON.stringify({ componentId: component.id, quantity: disposal.quantity, bucket: disposal.bucket, reason: disposal.reason.trim(), idempotencyKey: idempotencyKey('locked', `disposal:${component.id}`) }),
      })
      resetKey('locked', `disposal:${component.id}`)
      setMessage(`Disposed stock for ${component.name}.`)
      setDisposal((current) => ({ ...current, reason: '' }))
      await load()
    } catch (reason) {
      setError(reason instanceof ApiError ? `${reason.code}: ${reason.message}` : 'The disposal result is uncertain. Retry without changing the quantity or reason.')
    } finally {
      setBusy(null)
    }
  }

  return (
    <>
      <header className="admin-page-head"><div><div className="admin-eyebrow">MEMBER REPORTS</div><h1>Issue follow-up</h1><p>Set the current status and add timestamped notes visible to the reporting member.</p></div></header>
      {message && <div className="admin-message" role="status">{message}</div>}
      {error && <div className="admin-message error" role="alert">{error}</div>}
      <section className="admin-card"><h2>Issue reports</h2>{issues.length === 0 ? <p className="admin-muted">No issue reports have been submitted.</p> : <div className="returns-list">{issues.map((issue) => {
        const draft = draftFor(issue)
        return <article className="return-line-card" key={issue.id}><div className="return-line-heading"><div><span className="admin-eyebrow">{issue.memberName} · {issue.studentId}</span><h2>{issue.componentName}</h2></div><span className={issue.status === 'RESOLVED' ? 'admin-pill' : 'admin-pill warning'}>{issue.status.replace('_', ' ')}</span></div><p>{issue.description}</p><p className="admin-muted">Reported {new Date(issue.createdAt).toLocaleString()} · Updated {new Date(issue.updatedAt).toLocaleString()}</p>{issue.resolutionNotes.length > 0 && <ul className="issue-resolution-list">{issue.resolutionNotes.map((note, index) => <li key={`${issue.id}-${index}`}><strong>{note.status.replace('_', ' ')}</strong><span>{note.note}</span><small>{new Date(note.createdAt).toLocaleString()}</small></li>)}</ul>}<div className="issue-admin-decision"><label>Status<select disabled={busy !== null} onChange={(event) => { resetKey('locked', `issue:${issue.id}`); setDrafts((current) => ({ ...current, [issue.id]: { ...draft, status: event.target.value as Draft['status'] } })) }} value={draft.status}><option value="OPEN">Open</option><option value="UNDER_REVIEW">Under review</option><option value="RESOLVED">Resolved</option></select></label><label>Update note<textarea disabled={busy !== null} maxLength={1000} onChange={(event) => { resetKey('locked', `issue:${issue.id}`); setDrafts((current) => ({ ...current, [issue.id]: { ...draft, note: event.target.value } })) }} placeholder="Add an update visible to the member" rows={2} value={draft.note} /></label><button className="admin-button compact-admin-button primary" disabled={busy !== null || !draft.note.trim()} onClick={() => void update(issue)} type="button">{busy === issue.id ? 'Saving…' : 'Save update'}</button></div></article>
      })}</div>}</section>
      <section className="admin-grid two">
        <article className="admin-card issue-admin-decision"><h2>Record repair</h2><label>Component<select onChange={(event) => updateRepair({ componentId: event.target.value })} value={repair.componentId}><option value="">Select damaged stock</option>{components.filter((component) => component.active && component.damaged > 0).map((component) => <option key={component.id} value={component.id}>{component.name} · {component.damaged} damaged</option>)}</select></label><label>Quantity<input max={components.find((item) => item.id === repair.componentId)?.damaged ?? 1} min="1" onChange={(event) => updateRepair({ quantity: Number(event.target.value) })} type="number" value={repair.quantity} /></label><label>Repair note<input maxLength={500} onChange={(event) => updateRepair({ note: event.target.value })} value={repair.note} /></label><button className="admin-button primary" disabled={busy !== null || !repair.componentId || !repair.note.trim() || repair.quantity < 1 || repair.quantity > (components.find((item) => item.id === repair.componentId)?.damaged ?? 0)} onClick={() => void recordRepair()} type="button">{busy === 'repair' ? 'Saving…' : 'Record repair'}</button></article>
        <article className="admin-card issue-admin-decision"><h2>Dispose stock</h2><label>Component<select onChange={(event) => updateDisposal({ componentId: event.target.value, quantity: 1 })} value={disposal.componentId}><option value="">Select unavailable stock</option>{components.filter((component) => component.active && (component.damaged > 0 || component.otherUnavailable > 0)).map((component) => <option key={component.id} value={component.id}>{component.name} · {component.damaged} damaged · {component.otherUnavailable} unavailable</option>)}</select></label><label>Stock bucket<select onChange={(event) => updateDisposal({ bucket: event.target.value as DisposalDraft['bucket'] })} value={disposal.bucket}><option value="damaged">Damaged</option><option value="other_unavailable">Other unavailable</option></select></label><label>Quantity<input max={disposal.bucket === 'damaged' ? components.find((item) => item.id === disposal.componentId)?.damaged ?? 1 : components.find((item) => item.id === disposal.componentId)?.otherUnavailable ?? 1} min="1" onChange={(event) => updateDisposal({ quantity: Number(event.target.value) })} type="number" value={disposal.quantity} /></label><label>Disposal reason<input maxLength={500} onChange={(event) => updateDisposal({ reason: event.target.value })} value={disposal.reason} /></label><button className="admin-button danger" disabled={busy !== null || !disposal.componentId || !disposal.reason.trim() || disposal.quantity < 1 || disposal.quantity > (disposal.bucket === 'damaged' ? components.find((item) => item.id === disposal.componentId)?.damaged ?? 0 : components.find((item) => item.id === disposal.componentId)?.otherUnavailable ?? 0)} onClick={() => void recordDisposal()} type="button">{busy === 'disposal' ? 'Saving…' : 'Dispose stock'}</button></article>
      </section>
    </>
  )
}
