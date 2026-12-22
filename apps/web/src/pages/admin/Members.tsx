import { useCallback, useEffect, useRef, useState, type FormEvent, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { apiFetch } from '../../api'
import { createKeyboardReader } from '../../reader/keyboardReader'

type Card = { id: string; identifier: string; status: 'ACTIVE' | 'REPLACED' | 'REVOKED'; enrolledAt: string; replacedAt: string | null }
type Member = { id: string; name: string; studentId: string; email: string | null; status: 'ACTIVE' | 'INACTIVE'; createdAt: string; cards: Card[]; openLoans: number }
type HistoryItem = { id: string; component: string; unit: string; checkedOutQuantity: number; outstandingQuantity: number }
type Checkout = { id: string; reference: string; status: string; dueAt: string; createdAt: string; items: HistoryItem[] }
type MemberDetail = { member: Member; cards: Card[]; history: Checkout[] }
type Signup = { id: string; email: string; pendingName: string | null; pendingStudentId: string | null; conflictingMember: { id: string; name: string; studentId: string; email: string | null } | null }
type MemberForm = { name: string; studentId: string; email: string }

const blankForm: MemberForm = { name: '', studentId: '', email: '' }

export default function Members() {
  const [members, setMembers] = useState<Member[]>([])
  const [signups, setSignups] = useState<Signup[]>([])
  const [search, setSearch] = useState('')
  const [selected, setSelected] = useState<MemberDetail | null>(null)
  const [editing, setEditing] = useState<Member | null>(null)
  const [creating, setCreating] = useState(false)
  const [form, setForm] = useState<MemberForm>(blankForm)
  const [cardIdentifier, setCardIdentifier] = useState('')
  const [capturingCard, setCapturingCard] = useState(false)
  const [replacementIdentifier, setReplacementIdentifier] = useState('')
  const [replacementCardId, setReplacementCardId] = useState('')
  const [rejectReasons, setRejectReasons] = useState<Record<string, string>>({})
  const [signupCards, setSignupCards] = useState<Record<string, string>>({})
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const dialogRef = useRef<HTMLElement>(null)
  const dialogReturnFocusRef = useRef<HTMLElement | null>(null)
  const dialogWasOpenRef = useRef(false)
  const dialogOpen = creating || editing !== null || selected !== null

  useEffect(() => {
    if (dialogOpen) {
      if (!dialogWasOpenRef.current) {
        dialogReturnFocusRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null
      }
      dialogWasOpenRef.current = true
      dialogRef.current?.focus()
    } else if (dialogWasOpenRef.current) {
      dialogWasOpenRef.current = false
      if (dialogReturnFocusRef.current?.isConnected) dialogReturnFocusRef.current.focus()
      dialogReturnFocusRef.current = null
    }
  }, [dialogOpen])

  function closeDialog() {
    if (selected) {
      setCapturingCard(false)
      setSelected(null)
    } else {
      setCreating(false)
      setEditing(null)
    }
  }

  function handleDialogKeyDown(event: ReactKeyboardEvent<HTMLElement>) {
    if (event.key === 'Escape') {
      event.preventDefault()
      closeDialog()
      return
    }
    if (event.key !== 'Tab') return

    const focusable = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(
      'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    )).filter((element) => element.getClientRects().length > 0)
    const first = focusable[0]
    const last = focusable[focusable.length - 1]
    const active = document.activeElement

    if (!first || !last) {
      event.preventDefault()
      event.currentTarget.focus()
    } else if (event.shiftKey && (active === first || active === event.currentTarget)) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && (active === last || !event.currentTarget.contains(active))) {
      event.preventDefault()
      first.focus()
    }
  }

  const load = useCallback(async () => {
    try {
      const [memberResult, signupResult] = await Promise.all([
        apiFetch<{ members: Member[] }>(`/admin/members${search.trim() ? `?search=${encodeURIComponent(search.trim())}` : ''}`),
        apiFetch<{ signups: Signup[] }>('/admin/signups'),
      ])
      setMembers(memberResult.members)
      setSignups(signupResult.signups)
      setError('')
    } catch {
      setError('Member records could not be loaded. Check your admin session and try again.')
    }
  }, [search])

  useEffect(() => { void load() }, [load])

  useEffect(() => {
    if (!capturingCard || !selected) return
    const reader = createKeyboardReader({ suffix: 'Enter', debounceMs: 1500, stallTimeoutMs: 120 })
    const unsubscribe = reader.onRead((identifier) => {
      setCardIdentifier(identifier)
      setCapturingCard(false)
      setMessage('Card captured. Submit to link this card.')
    })
    reader.start()
    return () => { unsubscribe(); reader.stop() }
  }, [capturingCard, selected])

  async function showDetails(memberId: string) {
    try {
      setSelected(await apiFetch<MemberDetail>(`/admin/members/${memberId}`))
      setError('')
    } catch {
      setError('Member details could not be loaded.')
    }
  }

  function beginEdit(member: Member) {
    setEditing(member)
    setForm({ name: member.name, studentId: member.studentId, email: member.email ?? '' })
  }

  async function saveMember(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    try {
      if (editing) {
        await apiFetch(`/admin/members/${editing.id}`, { method: 'PATCH', body: JSON.stringify(form) })
        setMessage(`Updated ${form.name}.`)
        setEditing(null)
      } else {
        await apiFetch('/admin/members', { method: 'POST', body: JSON.stringify(form) })
        setMessage(`Enrolled ${form.name}.`)
        setCreating(false)
      }
      setForm(blankForm)
      await load()
      if (selected) await showDetails(selected.member.id)
    } catch {
      setError('Member details could not be saved. Check the student ID and email for duplicates.')
    }
  }

  async function linkCard(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!selected) return
    setCapturingCard(false)
    try {
      await apiFetch(`/admin/members/${selected.member.id}/cards`, { method: 'POST', body: JSON.stringify({ identifier: cardIdentifier }) })
      setCardIdentifier('')
      setMessage('Card linked to member.')
      await showDetails(selected.member.id)
      await load()
    } catch {
      setError('Card could not be linked. It may already belong to an active member.')
    }
  }

  async function replaceCard(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!selected || !replacementCardId) return
    try {
      await apiFetch(`/admin/cards/${replacementCardId}/replace`, { method: 'POST', body: JSON.stringify({ identifier: replacementIdentifier }) })
      setReplacementIdentifier('')
      setReplacementCardId('')
      setMessage('Card replaced. The previous card is now inactive.')
      await showDetails(selected.member.id)
      await load()
    } catch {
      setError('Card replacement failed. Check that the new card is not active on another member.')
    }
  }

  async function revokeCard(card: Card) {
    if (!selected) return
    try {
      await apiFetch(`/admin/cards/${card.id}/revoke`, { method: 'POST', body: '{}' })
      setMessage(`Card ${card.identifier} revoked.`)
      await showDetails(selected.member.id)
      await load()
    } catch {
      setError('This card could not be revoked.')
    }
  }

  async function deactivate(member: Member) {
    if (!window.confirm(`Deactivate ${member.name}? Open loans and pending locked returns must be settled first.`)) return
    try {
      await apiFetch(`/admin/members/${member.id}/deactivate`, { method: 'POST', body: '{}' })
      setMessage(`${member.name} was deactivated and linked access was revoked.`)
      if (selected?.member.id === member.id) setSelected(null)
      await load()
    } catch {
      setError('Member could not be deactivated. Settle open loans and pending locked returns first.')
    }
  }

  async function signupAction(signup: Signup, action: 'create_new' | 'link_existing' | 'reject') {
    try {
      if (action === 'reject') {
        const reason = rejectReasons[signup.id]?.trim()
        if (!reason) {
          setError('Enter a reason before rejecting a signup.')
          return
        }
        await apiFetch(`/admin/signups/${signup.id}/reject`, { method: 'POST', body: JSON.stringify({ reason }) })
        setMessage(`Rejected the signup from ${signup.email}.`)
      } else {
        await apiFetch(`/admin/signups/${signup.id}/approve`, {
          method: 'POST',
          body: JSON.stringify({
            mode: action,
            ...(signupCards[signup.id]?.trim() ? { cardIdentifier: signupCards[signup.id].trim() } : {}),
            ...(action === 'link_existing' && signup.conflictingMember ? { existingMemberId: signup.conflictingMember.id } : {}),
          }),
        })
        setMessage(`Approved ${signup.pendingName || signup.email}.`)
        setSignupCards({ ...signupCards, [signup.id]: '' })
      }
      await load()
    } catch {
      setError(`Signup action failed for ${signup.email}. Refresh the queue and try again.`)
    }
  }

  return (
    <>
      <header className="admin-page-head"><div><div className="admin-eyebrow">PEOPLE & ACCESS</div><h1>Members</h1><p>Manage enrollment, cards, account approvals, and member history.</p></div><button className="admin-button primary" onClick={() => { setForm(blankForm); setEditing(null); setCreating(true) }} type="button">Enroll member</button></header>
      {message && <div className="admin-message" role="status">{message}</div>}
      {error && <div className="admin-message error" role="alert">{error}</div>}

      <section className="admin-card admin-members-list">
        <div className="admin-section-heading"><div><h2>Enrolled members</h2><p className="admin-muted">Active and inactive member records.</p></div><label className="admin-search">Search<input aria-label="Search members" placeholder="Name, student ID, or email" value={search} onChange={(event) => setSearch(event.target.value)} /></label></div>
        <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Member</th><th>Student ID</th><th>Cards</th><th>Open loans</th><th>Status</th><th>Actions</th></tr></thead><tbody>
          {members.map((member) => <tr key={member.id}><td><strong>{member.name}</strong><span className="admin-cell-subtitle">{member.email || 'No email linked'}</span></td><td>{member.studentId}</td><td>{member.cards.filter((card) => card.status === 'ACTIVE').length} active</td><td>{member.openLoans}</td><td><span className={member.status === 'ACTIVE' ? 'admin-pill' : 'admin-pill warning'}>{member.status}</span></td><td><div className="admin-row-actions admin-member-actions"><button className="admin-button compact-admin-button" onClick={() => void showDetails(member.id)} type="button">History & cards</button><button className="admin-button compact-admin-button" disabled={member.status !== 'ACTIVE'} onClick={() => beginEdit(member)} type="button">Edit</button>{member.status === 'ACTIVE' && <button className="admin-button compact-admin-button danger" onClick={() => void deactivate(member)} type="button">Deactivate</button>}</div></td></tr>)}
          {members.length === 0 && <tr><td className="admin-empty-cell" colSpan={6}>No members match this search.</td></tr>}
        </tbody></table></div>
      </section>

      <section className="admin-card admin-signups-queue">
        <div className="admin-section-heading"><div><h2>Pending account approvals</h2><p className="admin-muted">Review submitted student IDs and link existing members only after checking the match.</p></div><span className="admin-pill warning">{signups.length} pending</span></div>
        {signups.length === 0 ? <p className="admin-muted">No account approvals are waiting.</p> : <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Signup</th><th>Student ID</th><th>Review</th></tr></thead><tbody>
          {signups.map((signup) => <tr key={signup.id}><td><strong>{signup.pendingName || 'Name not submitted'}</strong><span className="admin-cell-subtitle">{signup.email}</span></td><td>{signup.pendingStudentId || '—'}</td><td><div className="admin-signup-actions">{signup.conflictingMember && <div className="admin-conflict-note">Matches {signup.conflictingMember.name} · {signup.conflictingMember.studentId}</div>}<div className="admin-inline-actions"><input aria-label={`Optional card identifier for ${signup.email}`} placeholder="Optional card identifier" value={signupCards[signup.id] ?? ''} onChange={(event) => setSignupCards({ ...signupCards, [signup.id]: event.target.value })} /><button className="admin-button compact-admin-button primary" onClick={() => void signupAction(signup, 'create_new')} type="button">Approve as new</button>{signup.conflictingMember && <button className="admin-button compact-admin-button" onClick={() => void signupAction(signup, 'link_existing')} type="button">Link existing</button>}</div><form className="admin-inline-actions" onSubmit={(event) => { event.preventDefault(); void signupAction(signup, 'reject') }}><input aria-label={`Rejection reason for ${signup.email}`} placeholder="Reason for rejection" value={rejectReasons[signup.id] ?? ''} onChange={(event) => setRejectReasons({ ...rejectReasons, [signup.id]: event.target.value })} /><button className="admin-button compact-admin-button danger" type="submit">Reject</button></form></div></td></tr>)}
        </tbody></table></div>}
      </section>

      {(creating || editing) && <div className="admin-modal-backdrop" role="presentation"><section aria-labelledby="member-form-title" aria-modal="true" className="admin-modal" onKeyDown={handleDialogKeyDown} ref={dialogRef} role="dialog" tabIndex={-1}><div className="admin-section-heading"><h2 id="member-form-title">{editing ? 'Edit member' : 'Enroll member'}</h2><button className="admin-button" onClick={closeDialog} type="button">Close</button></div><form className="admin-form" onSubmit={saveMember}><label>Name<input autoComplete="name" maxLength={120} required value={form.name} onChange={(event) => setForm({ ...form, name: event.target.value })} /></label><label>Student ID<input required value={form.studentId} onChange={(event) => setForm({ ...form, studentId: event.target.value })} /></label><label>Email<input autoComplete="email" type="email" value={form.email} onChange={(event) => setForm({ ...form, email: event.target.value })} /></label><button className="admin-button primary" type="submit">{editing ? 'Save changes' : 'Enroll member'}</button></form></section></div>}

      {selected && <div className="admin-drawer-backdrop" role="presentation" onClick={(event) => { if (event.target === event.currentTarget) closeDialog() }}><aside aria-label={`Member details for ${selected.member.name}`} aria-modal="true" className="admin-drawer" onKeyDown={handleDialogKeyDown} ref={dialogRef} role="dialog" tabIndex={-1}><div className="admin-section-heading"><div><div className="admin-eyebrow">MEMBER RECORD</div><h2>{selected.member.name}</h2></div><button aria-label="Close member details" className="admin-button" onClick={closeDialog} type="button">Close</button></div><p className="admin-muted">{selected.member.studentId} · {selected.member.email || 'No email'}</p>
        <section className="admin-card drawer-card"><h3>Cards</h3>{selected.cards.length === 0 ? <p className="admin-muted">No cards linked.</p> : <ul className="admin-card-list">{selected.cards.map((card) => <li key={card.id}><span><strong>{card.identifier}</strong><span className="admin-cell-subtitle">{card.status}</span></span>{card.status === 'ACTIVE' && <div className="admin-inline-actions"><button className="admin-button compact-admin-button" onClick={() => setReplacementCardId(card.id)} type="button">Replace</button><button className="admin-button compact-admin-button danger" onClick={() => void revokeCard(card)} type="button">Revoke</button></div>}</li>)}</ul>}
          <form className="admin-inline-actions admin-card-form" onSubmit={linkCard}><label>Link card<input required placeholder="Card identifier" value={cardIdentifier} onChange={(event) => setCardIdentifier(event.target.value)} /></label><button className="admin-button" onClick={() => setCapturingCard((current) => !current)} type="button">{capturingCard ? 'Cancel scan' : 'Scan card'}</button><button className="admin-button primary" type="submit">Link card</button></form>
          {capturingCard && <p className="admin-muted" role="status">Ready for card scan. Tap the card on the connected reader.</p>}
          {replacementCardId && <form className="admin-inline-actions admin-card-form" onSubmit={replaceCard}><label>Replacement card<input required placeholder="New card identifier" value={replacementIdentifier} onChange={(event) => setReplacementIdentifier(event.target.value)} /></label><button className="admin-button primary" type="submit">Confirm replacement</button><button className="admin-button" onClick={() => setReplacementCardId('')} type="button">Cancel</button></form>}
        </section>
        <section className="admin-card drawer-card"><h3>Borrowing history</h3>{selected.history.length === 0 ? <p className="admin-muted">No checkout history.</p> : <div className="admin-history-list">{selected.history.map((checkout) => <article key={checkout.id}><div><strong>{checkout.reference}</strong><span className="admin-cell-subtitle">{checkout.status} · due {new Date(checkout.dueAt).toLocaleDateString()}</span></div>{checkout.items.map((item) => <p key={item.id}>{item.component}: {item.outstandingQuantity} outstanding of {item.checkedOutQuantity} {item.unit}</p>)}</article>)}</div>}</section>
      </aside></div>}
    </>
  )
}
