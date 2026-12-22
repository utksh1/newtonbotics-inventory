import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { Link } from 'react-router-dom'
import { ApiError, apiFetch } from '../../api'

type ComponentOption = { id: string; name: string; categoryName: string; unit: string }
type Borrowing = { checkoutItemId: string; checkoutReference: string; componentId: string; componentName: string; unit: string }
type ResolutionNote = { status: string; note: string; adminId: string; createdAt: string }
type IssueRecord = { id: string; componentId: string; componentName: string; checkoutReference: string | null; description: string; status: string; resolutionNotes: ResolutionNote[]; createdAt: string; updatedAt: string }

export default function ReportIssue() {
  const [components, setComponents] = useState<ComponentOption[]>([])
  const [borrowings, setBorrowings] = useState<Borrowing[]>([])
  const [issues, setIssues] = useState<IssueRecord[]>([])
  const [componentId, setComponentId] = useState('')
  const [checkoutItemId, setCheckoutItemId] = useState('')
  const [description, setDescription] = useState('')
  const [loading, setLoading] = useState(true)
  const [submitting, setSubmitting] = useState(false)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')

  const load = useCallback(async () => {
    try {
      const [catalog, current, history] = await Promise.all([
        apiFetch<{ components: ComponentOption[] }>('/components'),
        apiFetch<{ lines: Borrowing[] }>('/me/borrowings'),
        apiFetch<{ issues: IssueRecord[] }>('/me/issues'),
      ])
      setComponents(catalog.components)
      setBorrowings(current.lines)
      setIssues(history.issues)
      setError('')
    } catch {
      setError('Issue reporting could not be loaded. Sign in with your active club account and try again.')
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => { void load() }, [load])

  const linkedBorrowings = borrowings.filter((line) => line.componentId === componentId)

  async function submit(event: FormEvent) {
    event.preventDefault()
    if (!componentId || !description.trim() || submitting) return
    setSubmitting(true)
    setError('')
    setMessage('')
    try {
      const result = await apiFetch<{ id: string; componentName: string }>('/issues', {
        method: 'POST',
        body: JSON.stringify({ componentId, ...(checkoutItemId ? { checkoutItemId } : {}), description: description.trim() }),
      })
      setMessage(`Issue report for ${result.componentName} was submitted.`)
      setDescription('')
      setCheckoutItemId('')
      await load()
    } catch (reason) {
      setError(reason instanceof ApiError ? `${reason.code}: ${reason.message}` : 'The issue could not be submitted. Try again.')
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <main className="member-page">
      <header className="member-page-head"><div><div className="admin-eyebrow">REPORT AN ISSUE</div><h1>Flag a component</h1><p>Describe damage or a fault so an inventory manager can follow up. Reporting does not change stock.</p></div><Link className="admin-button" to="/my">Back to your portal</Link></header>
      {message && <p className="admin-message" role="status">{message}</p>}
      {error && <p className="admin-message error" role="alert">{error}</p>}
      <section className="admin-card issue-form-card">
        <h2>New report</h2>
        {loading ? <p className="admin-muted">Loading components…</p> : <form className="issue-report-form" onSubmit={(event) => void submit(event)}>
          <label>Component<select required onChange={(event) => { setComponentId(event.target.value); setCheckoutItemId('') }} value={componentId}><option value="">Select a component</option>{components.map((item) => <option key={item.id} value={item.id}>{item.name} · {item.categoryName}</option>)}</select></label>
          {linkedBorrowings.length > 0 && <label>Current borrowing<select onChange={(event) => setCheckoutItemId(event.target.value)} value={checkoutItemId}><option value="">Not linked to a borrowing</option>{linkedBorrowings.map((line) => <option key={line.checkoutItemId} value={line.checkoutItemId}>{line.checkoutReference} · {line.componentName}</option>)}</select></label>}
          <label>What happened?<textarea maxLength={2000} onChange={(event) => setDescription(event.target.value)} placeholder="Describe what you observed" required rows={5} value={description} /></label>
          <button className="admin-button primary" disabled={submitting || !componentId || !description.trim()} type="submit">{submitting ? 'Submitting…' : 'Submit report'}</button>
        </form>}
      </section>
      <section className="admin-card member-past-history"><h2>Your issue reports</h2>{issues.length === 0 ? <p className="admin-muted">No issue reports yet.</p> : <div className="returns-list">{issues.map((issue) => <article className="return-line-card" key={issue.id}><div className="return-line-heading"><div><strong>{issue.componentName}</strong>{issue.checkoutReference && <span className="admin-cell-subtitle">{issue.checkoutReference}</span>}</div><span className={issue.status === 'RESOLVED' ? 'admin-pill' : 'admin-pill warning'}>{issue.status.replace('_', ' ')}</span></div><p>{issue.description}</p><p className="admin-muted">Updated {new Date(issue.updatedAt).toLocaleString()}</p>{issue.resolutionNotes.length > 0 && <ul className="issue-resolution-list">{issue.resolutionNotes.map((note, index) => <li key={`${issue.id}-${index}`}><strong>{note.status.replace('_', ' ')}</strong><span>{note.note}</span><small>{new Date(note.createdAt).toLocaleString()}</small></li>)}</ul>}</article>)}</div>}</section>
    </main>
  )
}
