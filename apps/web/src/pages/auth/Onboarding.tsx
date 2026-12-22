import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { startRegistration } from '@simplewebauthn/browser'
import { apiFetch, ApiError } from '../../api'
import { unwrapPublicKeyOptions } from '../../auth/webauthn'
import { AuthShell, navigateForAccount } from './Login'

type OnboardingProfile = {
  user: {
    name: string
    accountStatus: string
    role: string
    memberId: string | null
    pendingName: string | null
    pendingStudentId: string | null
  }
}

export default function Onboarding() {
  const navigate = useNavigate()
  const [name, setName] = useState('')
  const [studentId, setStudentId] = useState('')
  const [submitted, setSubmitted] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  const loadProfile = useCallback(async () => {
    try {
      const profile = await apiFetch<OnboardingProfile>('/auth/me')
      if (profile.user.accountStatus === 'ACTIVE') {
        navigateForAccount(profile.user.accountStatus, profile.user.role, navigate, undefined, profile.user.memberId)
      } else if (profile.user.accountStatus === 'PENDING_APPROVAL') {
        navigate('/pending', { replace: true })
      } else if (profile.user.accountStatus !== 'ONBOARDING' && profile.user.accountStatus !== 'REJECTED') {
        setError('This account cannot submit onboarding details.')
      }
      setName(profile.user.pendingName || profile.user.name)
      setStudentId(profile.user.pendingStudentId || '')
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Could not load your account.')
    }
  }, [navigate])

  useEffect(() => { void loadProfile() }, [loadProfile])

  async function submit(event: FormEvent) {
    event.preventDefault()
    setError('')
    try {
      await apiFetch('/onboarding', { method: 'POST', body: JSON.stringify({ name, studentId }) })
      setSubmitted(true)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Could not submit your details.')
    }
  }

  async function addPasskey() {
    setBusy(true)
    setError('')
    try {
      const start = await apiFetch<{ ceremonyId: string; challenge: object }>('/auth/passkey/register/start', {
        method: 'POST',
        body: JSON.stringify({ label: 'This device' }),
      })
      const credential = await startRegistration({
        optionsJSON: unwrapPublicKeyOptions(start.challenge) as Parameters<typeof startRegistration>[0]['optionsJSON'],
      })
      await apiFetch('/auth/passkey/register/finish', {
        method: 'POST',
        body: JSON.stringify({ ceremonyId: start.ceremonyId, credential, label: 'This device' }),
      })
      navigate('/pending', { replace: true })
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Passkey setup was cancelled or could not be completed.')
    } finally {
      setBusy(false)
    }
  }

  return <AuthShell eyebrow="MEMBER ONBOARDING" title={submitted ? 'Request submitted.' : 'Join your lab.'} intro={submitted ? 'An administrator will review your details. You can add a passkey now or continue.' : 'Enter the name and student ID the lab can use to verify your membership.'}>
    {submitted ? <div className="auth-form">
      <button className="primary-button" type="button" onClick={addPasskey} disabled={busy}>{busy ? 'Waiting for device…' : 'Add a passkey (optional)'}</button>
      <button className="quiet-button" type="button" onClick={() => navigate('/pending', { replace: true })}>Continue without a passkey</button>
    </div> : <form className="auth-form" onSubmit={submit}>
      <label>Full name<input autoComplete="name" maxLength={120} required value={name} onChange={(event) => setName(event.target.value)} /></label>
      <label>Student ID<input autoComplete="off" maxLength={128} required value={studentId} onChange={(event) => setStudentId(event.target.value)} /></label>
      <button className="primary-button" type="submit">Send for review <span aria-hidden="true">→</span></button>
    </form>}
    {error && <p className="form-error" role="alert">{error}</p>}
    <p className="auth-footnote"><Link to="/">Return home</Link></p>
  </AuthShell>
}
