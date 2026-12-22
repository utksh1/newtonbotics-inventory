import { useCallback, useEffect, useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { apiFetch, ApiError } from '../../api'
import { AuthShell, navigateForAccount } from './Login'

type PendingProfile = {
  user: { accountStatus: string; role: string; memberId: string | null; rejectionReason: string | null }
}

export default function PendingApproval() {
  const navigate = useNavigate()
  const [status, setStatus] = useState('')
  const [reason, setReason] = useState<string | null>(null)
  const [error, setError] = useState('')

  const loadProfile = useCallback(async () => {
    try {
      const profile = await apiFetch<PendingProfile>('/auth/me')
      setStatus(profile.user.accountStatus)
      setReason(profile.user.rejectionReason)
      if (profile.user.accountStatus === 'ACTIVE') navigateForAccount(profile.user.accountStatus, profile.user.role, navigate, undefined, profile.user.memberId)
      if (profile.user.accountStatus === 'ONBOARDING') navigate('/onboarding', { replace: true })
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : 'Could not load your account status.')
    }
  }, [navigate])

  useEffect(() => { void loadProfile() }, [loadProfile])

  const rejected = status === 'REJECTED'
  return <AuthShell
    eyebrow={rejected ? 'UPDATE NEEDED' : 'ACCOUNT REVIEW'}
    title={rejected ? 'Please update your details.' : 'Your request is in review.'}
    intro={rejected ? 'The administrator left a note so you can correct your onboarding request.' : 'Your account will be activated after an administrator reviews your membership details.'}
  >
    {rejected && reason && <p className="form-error">{reason}</p>}
    {status === 'PENDING_APPROVAL' && <p className="form-notice" role="status">You can sign in again any time to check this page.</p>}
    {error && <p className="form-error" role="alert">{error}</p>}
    {rejected && <Link className="primary-button onboarding-edit-link" to="/onboarding">Edit and resubmit</Link>}
    <p className="auth-footnote"><Link to="/">Return home</Link></p>
  </AuthShell>
}
