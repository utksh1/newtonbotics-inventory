import { Link, Route, Routes } from 'react-router-dom'
import Login from './pages/auth/Login'
import Register from './pages/auth/Register'
import VerifyEmail from './pages/auth/VerifyEmail'
import MagicLink from './pages/auth/MagicLink'
import ResetPassword from './pages/auth/ResetPassword'
import Profile from './pages/member/Profile'
import Onboarding from './pages/auth/Onboarding'
import PendingApproval from './pages/auth/PendingApproval'

function Home() {
  return (
    <main className="page-shell min-h-screen">
      <header className="topbar">
        <Link className="brand" to="/" aria-label="NewtonBotics home">
          <span className="brand-mark" aria-hidden="true">N</span>
          <span>NewtonBotics<span className="brand-subtitle">LAB INVENTORY</span></span>
        </Link>
        <span className="status-pill"><span /> Foundation online</span>
      </header>
      <section className="welcome-card">
        <div className="eyebrow">INVENTORY SYSTEM · FOUNDATION</div>
        <h1>Build, borrow, <span>make.</span></h1>
        <p>The NewtonBotics lab inventory portal is coming together. This foundation connects the application to its database and cache so the member, kiosk, and admin workflows can be added safely.</p>
        <div className="welcome-actions">
          <Link className="primary-button" to="/browse">Open inventory <span aria-hidden="true">→</span></Link>
          <Link className="quiet-button member-login-link" to="/login">Member sign in</Link>
          <span className="muted-note">Catalog setup is part of the next build task.</span>
        </div>
      </section>
      <footer>NewtonBotics · Lab tools, accounted for.</footer>
    </main>
  )
}

function NotReady() {
  return <main className="page-shell"><p className="eyebrow">COMING NEXT</p><h1>Inventory setup is underway.</h1><Link className="text-link" to="/">Back to home</Link></main>
}

export default function App() {
  return <Routes>
    <Route path="/" element={<Home />} />
    <Route path="/login" element={<Login />} />
    <Route path="/register" element={<Register />} />
    <Route path="/verify-email" element={<VerifyEmail />} />
    <Route path="/auth/magic" element={<MagicLink />} />
    <Route path="/auth/reset-password" element={<ResetPassword />} />
    <Route path="/profile" element={<Profile />} />
    <Route path="/onboarding" element={<Onboarding />} />
    <Route path="/pending" element={<PendingApproval />} />
    <Route path="*" element={<NotReady />} />
  </Routes>
}
