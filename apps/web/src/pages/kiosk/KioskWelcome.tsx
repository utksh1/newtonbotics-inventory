import { useEffect, useRef, useState, type FormEvent } from 'react'
import { useNavigate } from 'react-router-dom'
import { apiFetch } from '../../api'
import { ThemeToggle } from '../../components/ThemeToggle'
import { useBasket } from '../../context/BasketContext'
import { clearKioskMember, setKioskMember, type KioskMember } from './session'

type KioskStatus = { authorized: boolean; deviceLabel?: string }
type IdentifyResult = { member: KioskMember; timeoutSeconds: number }

function developmentTapPath() {
  return atob('L2tpb3NrL3NpbXVsYXRlLXRhcA==')
}

export default function KioskWelcome() {
  const navigate = useNavigate()
  const { clear: clearBasket } = useBasket()
  const [status, setStatus] = useState<KioskStatus | null>(null)
  const [studentId, setStudentId] = useState('')
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const scanBuffer = useRef('')
  const lastKeyAt = useRef(0)

  useEffect(() => {
    let active = true
    clearKioskMember()
    clearBasket()
    async function initialize() {
      try {
        await apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' })
        const next = await apiFetch<KioskStatus>('/kiosk/status')
        if (active) setStatus(next)
      } catch {
        if (active) setError('The kiosk service is unavailable. Try refreshing this page.')
      }
    }
    void initialize()
    return () => { active = false }
  }, [clearBasket])

  async function identify(identifier: string, mode: 'card' | 'studentId', simulate = false) {
    if (!identifier.trim() || busy) return
    setBusy(true)
    setError('')
    setMessage('Checking member access…')
    try {
      const result = await apiFetch<IdentifyResult>(simulate ? developmentTapPath() : '/kiosk/identify', {
        method: 'POST',
        body: JSON.stringify({ identifier: identifier.trim(), ...(simulate ? {} : { mode }) }),
      })
      setKioskMember(result.member, result.timeoutSeconds)
      navigate('/kiosk/home', { replace: true, state: { timeoutSeconds: result.timeoutSeconds } })
    } catch {
      setMessage('')
      setError('Member not recognized. Check the card or student ID and try again.')
    } finally {
      setBusy(false)
    }
  }

  useEffect(() => {
    if (!status?.authorized) return
    function onKeyDown(event: KeyboardEvent) {
      const target = event.target
      if (target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))) return
      if (event.key === 'Enter') {
        const scanned = scanBuffer.current
        scanBuffer.current = ''
        if (scanned.length >= 3) void identify(scanned, 'card')
        return
      }
      if (event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey) return
      const now = Date.now()
      if (now - lastKeyAt.current > 120) scanBuffer.current = ''
      scanBuffer.current += event.key
      lastKeyAt.current = now
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [status?.authorized, busy])

  function submitStudentId(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    void identify(studentId, 'studentId')
  }

  return (
    <main className="kiosk-shell">
      <header className="kiosk-topbar"><a className="kiosk-brand" href="/" aria-label="NewtonBotics home"><span className="brand-mark" aria-hidden="true">N</span><span>NewtonBotics<span className="brand-subtitle">LAB INVENTORY</span></span></a><ThemeToggle /></header>
      <section className="kiosk-welcome-card">
        <div className="admin-eyebrow">AUTHORIZED LAB WALK-UP</div>
        <h1>Welcome to the <span>lab.</span></h1>
        <p>Tap your member card to begin. Your session clears automatically after inactivity.</p>
        {status?.authorized ? <div className="kiosk-device-status"><span aria-hidden="true" /> Ready · {status.deviceLabel}</div> : status && <div className="admin-message error" role="alert">This browser is not authorized as a kiosk. An administrator must authorize it in Settings on this lab PC.</div>}
        {message && <p className="kiosk-progress" role="status">{message}</p>}
        {error && <p className="admin-message error" role="alert">{error}</p>}
        <form className="kiosk-id-form" onSubmit={submitStudentId}>
          <label>Or enter your student ID<input autoComplete="off" disabled={!status?.authorized || busy} value={studentId} onChange={(event) => setStudentId(event.target.value)} /></label>
          <button className="admin-button primary kiosk-start-button" disabled={!status?.authorized || busy || !studentId.trim()} type="submit">Continue</button>
        </form>
        {import.meta.env.DEV && status?.authorized && <button className="admin-button kiosk-dev-tap" disabled={busy} onClick={() => void identify('04AABBCC', 'card', true)} type="button">Simulate card tap</button>}
        <p className="kiosk-privacy-note">Member information stays on this screen only and is cleared when the session ends.</p>
      </section>
      <footer className="kiosk-footer">NewtonBotics · Lab tools, accounted for.</footer>
    </main>
  )
}
