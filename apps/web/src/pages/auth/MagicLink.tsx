import { useEffect, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { apiFetch, ApiError } from '../../api'
import { AuthShell } from './Login'

export default function MagicLink() {
  const [search] = useSearchParams()
  const [message, setMessage] = useState('Signing you in…')
  const [error, setError] = useState('')
  const submitted = useRef(false)

  useEffect(() => {
    const token = search.get('token')
    if (!token) {
      setMessage('')
      setError('This sign-in link is missing its token.')
      return
    }
    if (submitted.current) return
    submitted.current = true
    apiFetch('/auth/magic-link/redeem', { method: 'POST', body: JSON.stringify({ token }) })
      .then(() => setMessage('You are signed in. Your member portal is coming next.'))
      .catch((cause: unknown) => setError(cause instanceof ApiError ? cause.message : 'Could not reach the server.'))
  }, [search])

  return <AuthShell eyebrow="MAGIC LINK" title="Back to the lab." intro="This link can be used once and expires after 15 minutes.">{message && <p className="form-notice" role="status">{message}</p>}{error && <p className="form-error" role="alert">{error}</p>}<p className="auth-footnote"><Link to="/">Return home</Link></p></AuthShell>
}
