import { useState, type FormEvent } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { apiFetch, ApiError } from '../../api'
import { AuthShell } from './Login'

export default function ResetPassword() {
  const [search] = useSearchParams()
  const token = search.get('token')
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')

  async function submit(event: FormEvent) {
    event.preventDefault()
    setError('')
    try {
      if (token) {
        await apiFetch('/auth/reset-password', { method: 'POST', body: JSON.stringify({ token, newPassword: password }) })
        setNotice('Password updated. Sign in with your new password.')
      } else {
        await apiFetch('/auth/forgot-password', { method: 'POST', body: JSON.stringify({ email }) })
        setNotice('If an account matches that email, a reset link is on its way.')
      }
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Could not reach the server.')
    }
  }

  return (
    <AuthShell eyebrow="PASSWORD RESET" title={token ? 'Choose a new password.' : 'Reset your password.'} intro={token ? 'The reset link is single-use and expires after 15 minutes.' : 'Enter your account email and we will send a reset link if it matches an account.'}>
      <form className="auth-form" onSubmit={submit}>
        {token
          ? <label>New password<input type="password" autoComplete="new-password" minLength={8} required value={password} onChange={(event) => setPassword(event.target.value)} /></label>
          : <label>Email address<input type="email" autoComplete="email" required value={email} onChange={(event) => setEmail(event.target.value)} /></label>}
        <button className="primary-button" type="submit">{token ? 'Update password' : 'Send reset link'} <span aria-hidden="true">→</span></button>
      </form>
      {notice && <p className="form-notice" role="status">{notice}</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
      <p className="auth-footnote"><Link to="/login">Back to sign in</Link></p>
    </AuthShell>
  )
}
