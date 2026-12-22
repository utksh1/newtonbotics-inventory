import { useCallback, useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { apiFetch } from '../../api'

type Transaction = {
  id: string
  createdAt: string
  componentId: string
  componentName: string | null
  categoryName: string | null
  movementType: string
  availableDelta: number
  borrowedDelta: number
  damagedDelta: number
  otherUnavailableDelta: number
  ownedDelta: number
  memberId: string | null
  memberName: string | null
  overdue: boolean
  reason: string | null
}
type Filters = { memberId: string; componentId: string; status: string; overdue: string; from: string; to: string }
type Page = { transactions: Transaction[]; nextCursor: string | null; limit: number }
type ComponentOption = { id: string; name: string; active: boolean }

const emptyFilters: Filters = { memberId: '', componentId: '', status: '', overdue: '', from: '', to: '' }

function buildParams(filters: Filters, cursor?: string) {
  const params = new URLSearchParams()
  if (filters.memberId.trim()) params.set('memberId', filters.memberId.trim())
  if (filters.componentId) params.set('componentId', filters.componentId)
  if (filters.status) params.set('status', filters.status)
  if (filters.overdue) params.set('overdue', filters.overdue)
  if (filters.from) params.set('from', new Date(`${filters.from}T00:00:00Z`).toISOString())
  if (filters.to) params.set('to', new Date(`${filters.to}T23:59:59Z`).toISOString())
  if (cursor) params.set('cursor', cursor)
  params.set('limit', '50')
  return params
}

export default function Transactions() {
  const [filters, setFilters] = useState<Filters>(emptyFilters)
  const [applied, setApplied] = useState<Filters>(emptyFilters)
  const [components, setComponents] = useState<ComponentOption[]>([])
  const [page, setPage] = useState<Page | null>(null)
  const [cursorStack, setCursorStack] = useState<string[]>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const cursor = cursorStack[cursorStack.length - 1]

  useEffect(() => {
    apiFetch<{ components: ComponentOption[] }>('/admin/components')
      .then((result) => setComponents(result.components))
      .catch(() => setError('Component filters could not be loaded.'))
  }, [])

  const load = useCallback(async () => {
    setLoading(true)
    try {
      const result = await apiFetch<Page>(`/admin/transactions?${buildParams(applied, cursor).toString()}`)
      setPage(result)
      setError('')
    } catch {
      setError('Transactions could not be loaded. Check your administrator session and filters.')
    } finally {
      setLoading(false)
    }
  }, [applied, cursor])

  useEffect(() => { void load() }, [load])

  const exportUrl = useMemo(() => `/api/admin/transactions.csv?${buildParams(applied).toString()}`, [applied])

  function applyFilters() {
    setCursorStack([])
    setApplied({ ...filters })
  }

  return (
    <>
      <header className="admin-page-head"><div><div className="admin-eyebrow">AUDIT JOURNAL</div><h1>Transactions</h1><p>Search every stock movement, including records for deactivated members and components.</p></div><a className="admin-button" href={exportUrl}>Export filtered CSV</a></header>
      {error && <div className="admin-message error" role="alert">{error}</div>}
      <section className="admin-card transaction-filters">
        <label>Member ID<input onChange={(event) => setFilters({ ...filters, memberId: event.target.value })} placeholder="Optional UUID" value={filters.memberId} /></label>
        <label>Component<select onChange={(event) => setFilters({ ...filters, componentId: event.target.value })} value={filters.componentId}><option value="">All components</option>{components.map((component) => <option key={component.id} value={component.id}>{component.name}{component.active ? '' : ' · inactive'}</option>)}</select></label>
        <label>Movement<select onChange={(event) => setFilters({ ...filters, status: event.target.value })} value={filters.status}><option value="">All movements</option>{['RECEIVE', 'RECLASSIFY', 'COUNT_CORRECTION', 'CHECKOUT', 'RETURN', 'CONSUME', 'REPAIR', 'DISPOSAL'].map((movement) => <option key={movement}>{movement}</option>)}</select></label>
        <label>Member overdue<select onChange={(event) => setFilters({ ...filters, overdue: event.target.value })} value={filters.overdue}><option value="">Any</option><option value="true">Yes</option><option value="false">No</option></select></label>
        <label>From<input onChange={(event) => setFilters({ ...filters, from: event.target.value })} type="date" value={filters.from} /></label>
        <label>To<input onChange={(event) => setFilters({ ...filters, to: event.target.value })} type="date" value={filters.to} /></label>
        <button className="admin-button primary" onClick={applyFilters} type="button">Apply filters</button>
      </section>
      <section className="admin-card">
        {loading ? <p className="admin-muted">Loading transactions…</p> : !page?.transactions.length ? <p className="admin-muted">No transactions match these filters.</p> : <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>When</th><th>Member</th><th>Component</th><th>Movement</th><th>Balance deltas</th><th>Reason</th><th>Reconciliation</th></tr></thead><tbody>{page.transactions.map((transaction) => <tr key={transaction.id}><td>{new Date(transaction.createdAt).toLocaleString()}</td><td>{transaction.memberName ?? transaction.memberId ?? '—'}{transaction.overdue && <span className="admin-cell-subtitle">Currently overdue</span>}</td><td><strong>{transaction.componentName ?? 'Unknown component'}</strong><span className="admin-cell-subtitle">{transaction.categoryName ?? ''}</span></td><td>{transaction.movementType}</td><td><span className="admin-cell-subtitle">A {transaction.availableDelta} · B {transaction.borrowedDelta}</span><span className="admin-cell-subtitle">D {transaction.damagedDelta} · O {transaction.otherUnavailableDelta} · Owned {transaction.ownedDelta}</span></td><td>{transaction.reason ?? '—'}</td><td><Link className="text-link" to={`/admin/reconciliation?componentId=${transaction.componentId}`}>Check balances</Link></td></tr>)}</tbody></table></div>}
        {page && <nav aria-label="Transaction pages" className="transaction-pagination"><button className="admin-button compact-admin-button" disabled={cursorStack.length === 0 || loading} onClick={() => setCursorStack((current) => current.slice(0, -1))} type="button">Previous page</button><span className="admin-muted">Page {cursorStack.length + 1}</span><button className="admin-button compact-admin-button" disabled={!page.nextCursor || loading} onClick={() => page.nextCursor && setCursorStack((current) => [...current, page.nextCursor as string])} type="button">Next page</button></nav>}
      </section>
    </>
  )
}
