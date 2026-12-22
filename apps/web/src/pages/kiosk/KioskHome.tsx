import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { apiFetch } from '../../api'
import { clearKioskMember } from './session'

export type { KioskMember } from './session'
import type { KioskMember } from './session'

export function KioskHome({ initialMember, timeoutSeconds = 120 }: { initialMember: KioskMember; timeoutSeconds?: number }) {
  const navigate = useNavigate()
  const [member, setMember] = useState<KioskMember | null>(initialMember)
  const endingSession = useRef(false)

  useEffect(() => {
    if (!member) return
    let timer: ReturnType<typeof setTimeout>

    async function finishSession() {
      if (endingSession.current) return
      endingSession.current = true
      clearKioskMember()
      setMember(null)
      try {
        await apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' })
      } catch {
        // The local member details are cleared even if Redis is temporarily unavailable.
      } finally {
        navigate('/kiosk', { replace: true, state: null })
      }
    }
    function resetTimer() {
      clearTimeout(timer)
      timer = setTimeout(() => { void finishSession() }, timeoutSeconds * 1000)
    }
    function onPageHide() {
      if (endingSession.current) return
      endingSession.current = true
      clearKioskMember()
      setMember(null)
      void apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' }).catch(() => undefined)
    }
    resetTimer()
    window.addEventListener('pointerdown', resetTimer)
    window.addEventListener('keydown', resetTimer)
    window.addEventListener('touchstart', resetTimer)
    window.addEventListener('pagehide', onPageHide)
    return () => {
      const shouldEndServerSession = !endingSession.current
      endingSession.current = true
      clearTimeout(timer)
      window.removeEventListener('pointerdown', resetTimer)
      window.removeEventListener('keydown', resetTimer)
      window.removeEventListener('touchstart', resetTimer)
      window.removeEventListener('pagehide', onPageHide)
      clearKioskMember()
      if (shouldEndServerSession) {
        void apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' }).catch(() => undefined)
      }
    }
  }, [member, navigate, timeoutSeconds])

  async function endSession() {
    endingSession.current = true
    clearKioskMember()
    setMember(null)
    try {
      await apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' })
    } catch {
      // The local member details are cleared even if Redis is temporarily unavailable.
    } finally {
      navigate('/kiosk', { replace: true, state: null })
    }
  }

  if (!member) return null
  return (
    <main className="kiosk-shell kiosk-member-shell">
      <header className="kiosk-topbar"><div className="kiosk-brand"><span className="brand-mark" aria-hidden="true">N</span><span>NewtonBotics<span className="brand-subtitle">LAB INVENTORY</span></span></div><span className="kiosk-active-pill"><span aria-hidden="true" /> Active walk-up session</span></header>
      <section className="kiosk-member-card">
        <div className="admin-eyebrow">MEMBER SESSION</div>
        <h1>Hello, {member.name}.</h1>
        <p className="kiosk-student-id">Student ID · <strong>{member.studentId}</strong></p>
        <p className="kiosk-timeout-note">This screen clears after {timeoutSeconds} seconds without activity.</p>
        <div className="kiosk-action-grid"><article><span>01</span><strong>Take items</strong><small>Check out open shelf parts</small></article><article><span>02</span><strong>Return items</strong><small>Record a return to the lab</small></article><article><span>03</span><strong>Report an issue</strong><small>Flag damaged or faulty gear</small></article></div>
        <button className="admin-button primary kiosk-end-button" onClick={() => void endSession()} type="button">End session</button>
      </section>
      <footer className="kiosk-footer">Your member details will be removed from this browser when you finish.</footer>
    </main>
  )
}
