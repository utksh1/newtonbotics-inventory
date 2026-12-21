import { useEffect, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { apiFetch, ApiError } from '../../api'
import { AuthShell } from './Login'

export default function VerifyEmail() {
  const [search] = useSearchParams()
  const [message, setMessage] = useState('Checking your verification link…')
  const [error, setError] = useState('')
  const submitted = useRef(false)

  useEffect(() => {
    const token = search.get('token')
    if (!token) {
      setError('This verification link is missing its token.')
      setMessage('')
      return
    }
    if (submitted.current) return
    submitted.current = true
    apiFetch<{ user: { accountStatus: string } }>('/auth/verify-email', { method: 'POST', body: JSON.stringify({ token }) })
      .then(({ user }) => setMessage(user.accountStatus === 'ACTIVE' ? 'Email verified. Your account is active.' : 'Email verified. Continue onboarding when that step is ready.'))
      .catch((cause: unknown) => setError(cause instanceof ApiError ? cause.message : 'Could not reach the server.'))
  }, [search])

  return <AuthShell eyebrow="EMAIL VERIFICATION" title="One quick check." intro="We are confirming the address you used to register.">{message && <p className="form-notice" role="status">{message}</p>}{error && <p className="form-error" role="alert">{error}</p>}<p className="auth-footnote"><Link to="/">Return home</Link></p></AuthShell>
}
