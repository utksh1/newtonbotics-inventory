import { useState, type FormEvent, type ReactNode } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { startAuthentication } from '@simplewebauthn/browser'
import { apiFetch, ApiError } from '../../api'
import { unwrapPublicKeyOptions } from '../../auth/webauthn'

export default function Login() {
  const navigate = useNavigate()
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')

  async function signIn(event: FormEvent) {
    event.preventDefault()
    setError('')
    setNotice('')
    try {
      const result = await apiFetch<{ user: { accountStatus: string; role: string } }>('/auth/login', { method: 'POST', body: JSON.stringify({ email, password }) })
      navigateForAccount(result.user.accountStatus, result.user.role, navigate)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Could not reach the server.')
    }
  }

  async function requestMagicLink(event: FormEvent) {
    event.preventDefault()
    setError('')
    try {
      await apiFetch('/auth/magic-link', { method: 'POST', body: JSON.stringify({ email }) })
      setNotice('If this email can sign in, a link is on its way.')
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Could not reach the server.')
    }
  }

  async function signInWithPasskey() {
    setError('')
    setNotice('')
    try {
      const start = await apiFetch<{ ceremonyId: string; challenge: object }>('/auth/passkey/login/start', {
        method: 'POST',
        body: JSON.stringify({ email }),
      })
      const credential = await startAuthentication({
        optionsJSON: unwrapPublicKeyOptions(start.challenge) as Parameters<typeof startAuthentication>[0]['optionsJSON'],
      })
      await apiFetch('/auth/passkey/login/finish', {
        method: 'POST',
        body: JSON.stringify({ ceremonyId: start.ceremonyId, credential }),
      })
      const result = await apiFetch<{ user: { accountStatus: string; role: string } }>('/auth/me')
      navigateForAccount(result.user.accountStatus, result.user.role, navigate)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Passkey sign-in was cancelled or could not be completed.')
    }
  }

  return (
    <AuthShell eyebrow="MEMBER ACCESS" title="Welcome back." intro="Sign in to check your lab rentals and requests.">
      <form className="auth-form" onSubmit={signIn}>
        <label>Email address<input type="email" autoComplete="email" required value={email} onChange={(event) => setEmail(event.target.value)} /></label>
        <label>Password<input type="password" autoComplete="current-password" required value={password} onChange={(event) => setPassword(event.target.value)} /></label>
        <button className="primary-button" type="submit">Sign in <span aria-hidden="true">→</span></button>
      </form>
      <form className="magic-form" onSubmit={requestMagicLink}>
        <button className="quiet-button" type="submit" disabled={!email}>Email me a sign-in link</button>
      </form>
      <button className="quiet-button" type="button" onClick={signInWithPasskey} disabled={!email}>Sign in with a passkey</button>
      <a className="quiet-button google-sign-in" href="/api/auth/google/start">Continue with Google</a>
      {notice && <p className="form-notice" role="status">{notice}</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
      <p className="auth-footnote">New to NewtonBotics? <Link to="/register">Create an account</Link></p>
      <p className="auth-footnote"><Link to="/auth/reset-password">Forgot your password?</Link></p>
    </AuthShell>
  )
}

export function navigateForAccount(
  accountStatus: string,
  role: string,
  navigate: ReturnType<typeof useNavigate>,
) {
  if (accountStatus === 'ACTIVE') {
    navigate(role === 'ADMIN' ? '/admin' : '/profile', { replace: true })
  } else if (accountStatus === 'ONBOARDING') {
    navigate('/onboarding', { replace: true })
  } else if (accountStatus === 'PENDING_APPROVAL' || accountStatus === 'REJECTED') {
    navigate('/pending', { replace: true })
  }
}

export function AuthShell({ eyebrow, title, intro, children }: { eyebrow: string; title: string; intro: string; children: ReactNode }) {
  return (
    <main className="auth-page">
      <Link className="auth-brand" to="/"><span className="brand-mark" aria-hidden="true">N</span><span>NewtonBotics<span className="brand-subtitle">LAB INVENTORY</span></span></Link>
      <section className="auth-card">
        <div className="eyebrow">{eyebrow}</div>
        <h1>{title}</h1>
        <p className="auth-intro">{intro}</p>
        {children}
      </section>
    </main>
  )
}
