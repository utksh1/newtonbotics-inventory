import { useState, type FormEvent, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { apiFetch, ApiError } from '../../api'

export default function Login() {
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')

  async function signIn(event: FormEvent) {
    event.preventDefault()
    setError('')
    setNotice('')
    try {
      await apiFetch('/auth/login', { method: 'POST', body: JSON.stringify({ email, password }) })
      setNotice('You are signed in. Your member portal is coming next.')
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
      {notice && <p className="form-notice" role="status">{notice}</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
      <p className="auth-footnote">New to NewtonBotics? <Link to="/register">Create an account</Link></p>
      <p className="auth-footnote"><Link to="/auth/reset-password">Forgot your password?</Link></p>
      <p className="auth-footnote dim">Google sign-in and passkeys will be added in the next auth task.</p>
    </AuthShell>
  )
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
