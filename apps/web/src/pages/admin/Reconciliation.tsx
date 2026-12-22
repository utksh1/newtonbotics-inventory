import { useCallback, useEffect, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { apiFetch } from '../../api'

type ComponentOption = { id: string; name: string; active: boolean }
type Reconciliation = {
  componentId: string
  balance: Record<string, number>
  movementTotals: Record<string, number>
  openLoanOutstanding: number
  consistent: boolean
  mismatches: Array<{ bucket: string; balance?: number; movementTotal?: number; openLoanOutstanding?: number }>
}

const bucketNames: Record<string, string> = {
  available: 'Available',
  borrowed: 'Borrowed',
  damaged: 'Damaged',
  otherUnavailable: 'Other unavailable',
  owned: 'Owned',
  open_loan_outstanding: 'Borrowed vs open loans',
}

export default function Reconciliation() {
  const [searchParams] = useSearchParams()
  const [components, setComponents] = useState<ComponentOption[]>([])
  const [componentId, setComponentId] = useState(searchParams.get('componentId') ?? '')
  const [report, setReport] = useState<Reconciliation | null>(null)
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(false)

  useEffect(() => {
    apiFetch<{ components: ComponentOption[] }>('/admin/components')
      .then((result) => setComponents(result.components))
      .catch(() => setError('Component list could not be loaded.'))
  }, [])

  const load = useCallback(async () => {
    if (!componentId) return
    setLoading(true)
    try {
      const result = await apiFetch<Reconciliation>(`/admin/reconciliation/${componentId}`)
      setReport(result)
      setError('')
    } catch {
      setError('Reconciliation could not be loaded for this component.')
      setReport(null)
    } finally {
      setLoading(false)
    }
  }, [componentId])

  useEffect(() => { void load() }, [load])

  return (
    <>
      <header className="admin-page-head"><div><div className="admin-eyebrow">STOCK JOURNAL CHECK</div><h1>Reconciliation</h1><p>Compare each live inventory bucket with its movement journal and outstanding loans.</p></div></header>
      {error && <div className="admin-message error" role="alert">{error}</div>}
      <section className="admin-card reconciliation-selector"><label>Component<select onChange={(event) => setComponentId(event.target.value)} value={componentId}><option value="">Select a component</option>{components.map((component) => <option key={component.id} value={component.id}>{component.name}{component.active ? '' : ' · inactive'}</option>)}</select></label><span className={report?.consistent ? 'admin-pill' : 'admin-pill warning'}>{loading ? 'Checking…' : report ? report.consistent ? 'Consistent' : 'Mismatch found' : 'Not checked'}</span></section>
      {report && <section className="admin-grid two"><article className="admin-card"><h2>Balance and journal totals</h2><div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Bucket</th><th>Live balance</th><th>Movement total</th><th>Status</th></tr></thead><tbody>{['available', 'borrowed', 'damaged', 'otherUnavailable', 'owned'].map((bucket) => <tr key={bucket}><td>{bucketNames[bucket]}</td><td>{report.balance[bucket]}</td><td>{report.movementTotals[bucket]}</td><td>{report.balance[bucket] === report.movementTotals[bucket] ? 'Match' : 'Mismatch'}</td></tr>)}</tbody></table></div></article><article className="admin-card"><h2>Open loan check</h2><p className="admin-muted">Borrowed balance should equal the outstanding quantity in open checkout items.</p><div className="reconciliation-loan-values"><span>Borrowed balance<strong>{report.balance.borrowed}</strong></span><span>Open loan outstanding<strong>{report.openLoanOutstanding}</strong></span></div><h3>Mismatch details</h3>{report.mismatches.length === 0 ? <p className="admin-muted">All balance buckets and open loans reconcile.</p> : <ul className="issue-resolution-list">{report.mismatches.map((item, index) => <li key={`${item.bucket}-${index}`}><strong>{bucketNames[item.bucket] ?? item.bucket.replaceAll('_', ' ')}</strong><span>{item.bucket === 'open_loan_outstanding' ? `Borrowed balance ${item.balance} · open loan outstanding ${item.openLoanOutstanding}` : `Balance ${item.balance} · journal ${item.movementTotal}`}</span></li>)}</ul>}</article></section>}
    </>
  )
}
