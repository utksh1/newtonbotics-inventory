import { useEffect } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { apiFetch } from '../../api'
import { useBasket } from '../../context/BasketContext'
import { clearKioskMember, getKioskMember, getKioskTimeoutSeconds, isKioskWorkflowPath } from './session'

export function KioskPrivacyBoundary() {
  const location = useLocation()
  const navigate = useNavigate()
  const { clear: clearBasket } = useBasket()
  const kioskMemberId = getKioskMember()?.id ?? null
  const timeoutSeconds = getKioskTimeoutSeconds()

  useEffect(() => {
    const member = getKioskMember()
    if (!member) return
    if (!isKioskWorkflowPath(location.pathname)) {
      clearKioskMember()
      clearBasket()
      void apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' }).catch(() => undefined)
      return
    }

    let timer: ReturnType<typeof setTimeout>
    async function finishSession() {
      if (!getKioskMember()) return
      clearKioskMember()
      clearBasket()
      try {
        await apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' })
      } catch {
        // Member and basket data are cleared even when the kiosk session store is unavailable.
      } finally {
        navigate('/kiosk', { replace: true, state: null })
      }
    }
    function resetTimer() {
      clearTimeout(timer)
      timer = setTimeout(() => { void finishSession() }, timeoutSeconds * 1000)
    }
    resetTimer()
    window.addEventListener('pointerdown', resetTimer)
    window.addEventListener('keydown', resetTimer)
    window.addEventListener('touchstart', resetTimer)
    return () => {
      clearTimeout(timer)
      window.removeEventListener('pointerdown', resetTimer)
      window.removeEventListener('keydown', resetTimer)
      window.removeEventListener('touchstart', resetTimer)
    }
  }, [clearBasket, kioskMemberId, location.pathname, navigate, timeoutSeconds])

  useEffect(() => {
    function clearOnPageHide() {
      if (!getKioskMember()) return
      clearKioskMember()
      clearBasket()
      void apiFetch('/kiosk/session/end', { method: 'POST', body: '{}' }).catch(() => undefined)
    }
    window.addEventListener('pagehide', clearOnPageHide)
    return () => window.removeEventListener('pagehide', clearOnPageHide)
  }, [clearBasket])

  return null
}
