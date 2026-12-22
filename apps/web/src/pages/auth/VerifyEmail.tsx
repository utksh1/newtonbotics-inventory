import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router-dom'
import { apiFetch, ApiError } from '../../api'
import { AuthShell, navigateForAccount } from './Login'

type VerifyResult = { user: { accountStatus: string; role: string; memberId: string | null } }

export default function VerifyEmail() {
  const navigate = useNavigate()
  const [search] = useSearchParams()
  const [message, setMessage] = useState('Checking your verification link…')
  const [error, setError] = useState('')
  const [needsPassword, setNeedsPassword] = useState(false)
  const [password, setPassword] = useState('')
  const submitted = useRef(false)
  const token = search.get('token')

  async function verify(withPassword?: string) {
    setError('')
    try {
      const body = withPassword === undefined ? { token } : { token, password: withPassword }
      const { user } = await apiFetch<VerifyResult>('/auth/verify-email', { method: 'POST', body: JSON.stringify(body) })
      navigateForAccount(user.accountStatus, user.role, navigate, undefined, user.memberId)
    } catch (cause: unknown) {
      if (cause instanceof ApiError && cause.code === 'PASSWORD_REQUIRED') {
        // Links created by registration are bound to the password chosen then; ask for it again.
        setNeedsPassword(true)
        setMessage('')
        return
      }
      setMessage('')
      setError(cause instanceof ApiError ? cause.message : 'Could not reach the server.')
    }
  }

  useEffect(() => {
    if (!token) {
      setError('This verification link is missing its token.')
      setMessage('')
      return
    }
    if (submitted.current) return
    submitted.current = true
    void verify()
    // `verify` only reads `token`, which is stable for this page load.
  }, [token])

  function submitPassword(event: FormEvent) {
    event.preventDefault()
    void verify(password)
  }

  return (
    <AuthShell eyebrow="EMAIL VERIFICATION" title="One quick check." intro="We are confirming the address you used to register.">
      {message && <p className="form-notice" role="status">{message}</p>}
      {needsPassword && (
        <form className="auth-form" onSubmit={submitPassword}>
          <p className="form-notice" role="status">Enter the password you chose when registering to finish verifying.</p>
          <label>Password<input autoComplete="current-password" required type="password" value={password} onChange={(event) => setPassword(event.target.value)} /></label>
          <button className="primary-button" type="submit">Verify and sign in</button>
        </form>
      )}
      {error && <p className="form-error" role="alert">{error}</p>}
      <p className="auth-footnote"><Link to="/">Return home</Link></p>
    </AuthShell>
  )
}
