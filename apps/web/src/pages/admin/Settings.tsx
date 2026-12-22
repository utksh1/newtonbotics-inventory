import { useEffect, useState, type FormEvent } from 'react'
import { apiFetch } from '../../api'

type SettingsData = { defaultLoanDays: number; kioskTimeoutSeconds: number }
type AdminUser = { id: string; email: string; name: string; role: 'ADMIN' | 'USER'; accountStatus: string; createdAt: string }
type KioskDevice = { id: string; label: string; createdAt: string; lastSeenAt: string | null; revokedAt: string | null; active: boolean }

export default function Settings() {
  const [settings, setSettings] = useState<SettingsData | null>(null)
  const [users, setUsers] = useState<AdminUser[]>([])
  const [devices, setDevices] = useState<KioskDevice[]>([])
  const [defaultLoanDays, setDefaultLoanDays] = useState('14')
  const [kioskTimeoutSeconds, setKioskTimeoutSeconds] = useState('120')
  const [email, setEmail] = useState('')
  const [name, setName] = useState('')
  const [role, setRole] = useState<'ADMIN' | 'USER'>('USER')
  const [roleDrafts, setRoleDrafts] = useState<Record<string, 'ADMIN' | 'USER'>>({})
  const [testEmail, setTestEmail] = useState('')
  const [deviceLabel, setDeviceLabel] = useState('Lab PC')
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')

  async function load() {
    try {
      const [current, accountList, deviceList] = await Promise.all([
        apiFetch<SettingsData>('/admin/settings'),
        apiFetch<{ users: AdminUser[] }>('/admin/users'),
        apiFetch<{ devices: KioskDevice[] }>('/admin/kiosk-devices'),
      ])
      setSettings(current)
      setDefaultLoanDays(String(current.defaultLoanDays))
      setKioskTimeoutSeconds(String(current.kioskTimeoutSeconds))
      setUsers(accountList.users)
      setDevices(deviceList.devices)
      setError('')
    } catch {
      setError('Settings could not be loaded. Check your admin session and try again.')
    }
  }

  async function authorizeDevice(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    try {
      await apiFetch('/admin/kiosk-devices', { method: 'POST', body: JSON.stringify({ label: deviceLabel }) })
      setMessage(`This browser is now authorized as ${deviceLabel.trim()}.`)
      await load()
    } catch {
      setError('This browser could not be authorized. Check the device label and admin session.')
    }
  }

  async function revokeDevice(device: KioskDevice) {
    if (!window.confirm(`Revoke ${device.label}? It will no longer work as a lab kiosk.`)) return
    try {
      await apiFetch(`/admin/kiosk-devices/${device.id}`, { method: 'DELETE' })
      setMessage(`${device.label} was revoked.`)
      await load()
    } catch {
      setError(`Could not revoke ${device.label}.`)
    }
  }

  useEffect(() => { void load() }, [])

  async function saveSettings(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    try {
      const updated = await apiFetch<SettingsData>('/admin/settings', {
        method: 'PATCH',
        body: JSON.stringify({ defaultLoanDays: Number(defaultLoanDays), kioskTimeoutSeconds: Number(kioskTimeoutSeconds) }),
      })
      setSettings(updated)
      setMessage('Settings saved.')
      setError('')
    } catch {
      setError('Loan days must be 1–365 and kiosk timeout must be 30–600 seconds.')
    }
  }

  async function inviteUser(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    try {
      await apiFetch('/admin/users', { method: 'POST', body: JSON.stringify({ email, name, role }) })
      setMessage(`Invitation sent to ${email}.`)
      setEmail('')
      setName('')
      await load()
    } catch {
      setError('Invitation could not be sent. Check the address and try again.')
    }
  }

  async function sendTestEmail(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    try {
      await apiFetch('/admin/test-email', { method: 'POST', body: JSON.stringify({ to: testEmail }) })
      setMessage(`Test email sent to ${testEmail}.`)
      setError('')
    } catch {
      setError('The test email could not be sent.')
    }
  }

  async function userAction(user: AdminUser, action: 'resend' | 'cancel' | 'disable') {
    try {
      if (action === 'disable' && !window.confirm(`Disable ${user.name || user.email}?`)) return
      if (action === 'disable') {
        await apiFetch(`/admin/users/${user.id}`, { method: 'PATCH', body: JSON.stringify({ disabled: true }) })
      } else {
        await apiFetch(`/admin/users/${user.id}/invite/${action}`, { method: 'POST', body: '{}' })
      }
      setMessage(action === 'resend' ? `Invitation resent to ${user.email}.` : action === 'cancel' ? `Invitation cancelled for ${user.email}.` : `Account disabled for ${user.email}.`)
      await load()
    } catch {
      setError(`Could not ${action} this account.`)
    }
  }

  async function saveRole(user: AdminUser) {
    const nextRole = roleDrafts[user.id] ?? user.role
    try {
      await apiFetch(`/admin/users/${user.id}`, { method: 'PATCH', body: JSON.stringify({ role: nextRole }) })
      setMessage(`${user.name || user.email} is now ${nextRole === 'ADMIN' ? 'an administrator' : 'a staff user'}.`)
      await load()
    } catch {
      setError(`Could not change the role for ${user.email}.`)
    }
  }

  return (
    <>
      <header className="admin-page-head"><div><div className="admin-eyebrow">WORKSPACE CONTROL</div><h1>Settings</h1><p>Manage borrowing defaults, authorized users, and email delivery.</p></div></header>
      {message && <div className="admin-message" role="status">{message}</div>}
      {error && <div className="admin-message error" role="alert">{error}</div>}
      <section className="admin-card admin-kiosk-settings">
        <div className="admin-section-heading"><div><h2>Authorized lab kiosk browsers</h2><p className="admin-muted">Authorize this browser from the lab PC, then revoke devices that should no longer allow physical custody.</p></div></div>
        <form className="admin-form admin-inline-form" onSubmit={authorizeDevice}><label>Device label<input maxLength={120} required value={deviceLabel} onChange={(event) => setDeviceLabel(event.target.value)} /></label><button className="admin-button primary" type="submit">Authorize this browser</button></form>
        {devices.length === 0 ? <p className="admin-muted admin-device-empty">No kiosk browsers have been authorized.</p> : <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Device</th><th>Last seen</th><th>Status</th><th>Action</th></tr></thead><tbody>{devices.map((device) => <tr key={device.id}><td><strong>{device.label}</strong><span className="admin-cell-subtitle">Authorized {new Date(device.createdAt).toLocaleDateString()}</span></td><td>{device.lastSeenAt ? new Date(device.lastSeenAt).toLocaleString() : 'Not used yet'}</td><td><span className={device.active ? 'admin-pill' : 'admin-pill warning'}>{device.active ? 'ACTIVE' : 'REVOKED'}</span></td><td>{device.active && <button className="admin-button compact-admin-button danger" onClick={() => void revokeDevice(device)} type="button">Revoke</button>}</td></tr>)}</tbody></table></div>}
      </section>
      <section className="admin-grid two">
        <div className="admin-card">
          <h2>Lab defaults</h2>
          <p className="admin-muted">These values are used by checkout and shared-kiosk flows.</p>
          <form className="admin-form admin-settings-form" onSubmit={saveSettings}>
            <label>Default loan days<input max="365" min="1" required type="number" value={defaultLoanDays} onChange={(event) => setDefaultLoanDays(event.target.value)} /></label>
            <label>Kiosk inactivity timeout (seconds)<input max="600" min="30" required type="number" value={kioskTimeoutSeconds} onChange={(event) => setKioskTimeoutSeconds(event.target.value)} /></label>
            <button className="admin-button primary" type="submit">Save settings</button>
            {settings && <span className="admin-muted">Current settings were last loaded from the server.</span>}
          </form>
        </div>
        <div className="admin-card">
          <h2>Send a test email</h2>
          <p className="admin-muted">Check that the lab email service can deliver messages.</p>
          <form className="admin-form admin-settings-form" onSubmit={sendTestEmail}>
            <label>Recipient email<input autoComplete="email" required type="email" value={testEmail} onChange={(event) => setTestEmail(event.target.value)} /></label>
            <button className="admin-button primary" type="submit">Send test email</button>
          </form>
        </div>
      </section>

      <section className="admin-grid two admin-user-settings">
        <div className="admin-card">
          <h2>Invite an administrator or staff user</h2>
          <p className="admin-muted">The invitation link is single-use and expires after 24 hours.</p>
          <form className="admin-form" onSubmit={inviteUser}>
            <label>Name<input autoComplete="name" maxLength={120} required value={name} onChange={(event) => setName(event.target.value)} /></label>
            <label>Email<input autoComplete="email" required type="email" value={email} onChange={(event) => setEmail(event.target.value)} /></label>
            <label>Role<select value={role} onChange={(event) => setRole(event.target.value as 'ADMIN' | 'USER')}><option value="USER">Staff user</option><option value="ADMIN">Administrator</option></select></label>
            <button className="admin-button primary" type="submit">Send invitation</button>
          </form>
        </div>
        <div className="admin-card">
          <h2>Admin and staff accounts</h2>
          {users.length === 0 ? <p className="admin-muted">No admin or staff accounts found.</p> : <div className="admin-table-wrap"><table className="admin-table"><thead><tr><th>Name</th><th>Role</th><th>Status</th><th>Actions</th></tr></thead><tbody>
            {users.map((user) => <tr key={user.id}><td><strong>{user.name}</strong><span className="admin-cell-subtitle">{user.email}</span></td><td><div className="admin-role-control"><select aria-label={`Role for ${user.email}`} value={roleDrafts[user.id] ?? user.role} onChange={(event) => setRoleDrafts({ ...roleDrafts, [user.id]: event.target.value as 'ADMIN' | 'USER' })}><option value="USER">USER</option><option value="ADMIN">ADMIN</option></select><button className="admin-button compact-admin-button" onClick={() => void saveRole(user)} type="button">Save</button></div></td><td><span className={user.accountStatus === 'ACTIVE' ? 'admin-pill' : 'admin-pill warning'}>{user.accountStatus}</span></td><td><div className="admin-row-actions">{user.accountStatus === 'INVITED' && <><button className="admin-button compact-admin-button" onClick={() => void userAction(user, 'resend')} type="button">Resend</button><button className="admin-button compact-admin-button danger" onClick={() => void userAction(user, 'cancel')} type="button">Cancel</button></>}{user.accountStatus === 'ACTIVE' && <button className="admin-button compact-admin-button danger" onClick={() => void userAction(user, 'disable')} type="button">Disable</button>}</div></td></tr>)}
          </tbody></table></div>}
        </div>
      </section>
    </>
  )
}
