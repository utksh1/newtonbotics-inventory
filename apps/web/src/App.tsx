import { Link, Navigate, Route, Routes, useLocation } from 'react-router-dom'
import Login from './pages/auth/Login'
import Register from './pages/auth/Register'
import VerifyEmail from './pages/auth/VerifyEmail'
import MagicLink from './pages/auth/MagicLink'
import ResetPassword from './pages/auth/ResetPassword'
import Profile from './pages/member/Profile'
import Onboarding from './pages/auth/Onboarding'
import PendingApproval from './pages/auth/PendingApproval'
import InviteAccept from './pages/auth/InviteAccept'
import { AdminLayout } from './layouts/AdminLayout'
import Overview from './pages/admin/Overview'
import Inventory from './pages/admin/Inventory'
import Settings from './pages/admin/Settings'
import Members from './pages/admin/Members'
import KioskWelcome from './pages/kiosk/KioskWelcome'
import { KioskHome } from './pages/kiosk/KioskHome'
import { getKioskMember, getKioskTimeoutSeconds } from './pages/kiosk/session'
import { BasketProvider } from './context/BasketContext'
import Browse from './pages/member/Browse'
import MemberPortal from './pages/member/MemberPortal'
import Review from './pages/member/Review'
import { KioskPrivacyBoundary } from './pages/kiosk/KioskPrivacyBoundary'
import Returns from './pages/member/Returns'
import AdminReturns from './pages/admin/AdminReturns'
import Requests from './pages/member/Requests'
import AdminRequests from './pages/admin/AdminRequests'
import ReportIssue from './pages/member/ReportIssue'
import AdminReports from './pages/admin/AdminReports'

function KioskHomeRoute() {
  const location = useLocation()
  const state = location.state as { timeoutSeconds?: number } | null
  const member = getKioskMember()
  if (!member) return <Navigate replace to="/kiosk" />
  return <KioskHome initialMember={member} timeoutSeconds={state?.timeoutSeconds ?? getKioskTimeoutSeconds()} />
}

function Home() {
  return (
    <main className="page-shell min-h-screen">
      <header className="topbar">
        <Link className="brand" to="/" aria-label="NewtonBotics home">
          <span className="brand-mark" aria-hidden="true">N</span>
          <span>NewtonBotics<span className="brand-subtitle">LAB INVENTORY</span></span>
        </Link>
        <span className="status-pill"><span /> Lab inventory</span>
      </header>
      <section className="welcome-card">
        <div className="eyebrow">NEWTONBOTICS LAB</div>
        <h1>Build, borrow, <span>make.</span></h1>
        <p>Find the tools and parts available in the lab, check your current loans, and keep your project moving.</p>
        <div className="welcome-actions">
          <Link className="primary-button" to="/browse">Open inventory <span aria-hidden="true">→</span></Link>
          <Link className="quiet-button member-login-link" to="/login">Member sign in</Link>
          <span className="muted-note">Browse by category, storage area, or item type.</span>
        </div>
      </section>
      <footer>NewtonBotics · Lab tools, accounted for.</footer>
    </main>
  )
}

function NotReady() {
  return <main className="page-shell"><p className="eyebrow">COMING NEXT</p><h1>Inventory setup is underway.</h1><Link className="text-link" to="/">Back to home</Link></main>
}

function AdminComingSoon({ title }: { title: string }) {
  return <section className="admin-placeholder"><div className="admin-eyebrow">COMING NEXT</div><h1>{title}</h1><p>This admin workspace is part of the next build task.</p></section>
}

export default function App() {
  return <BasketProvider><KioskPrivacyBoundary /><Routes>
    <Route path="/" element={<Home />} />
    <Route path="/login" element={<Login />} />
    <Route path="/register" element={<Register />} />
    <Route path="/verify-email" element={<VerifyEmail />} />
    <Route path="/auth/magic" element={<MagicLink />} />
    <Route path="/auth/reset-password" element={<ResetPassword />} />
    <Route path="/auth/invite" element={<InviteAccept />} />
    <Route path="/profile" element={<Profile />} />
    <Route path="/my" element={<MemberPortal />} />
    <Route path="/browse" element={<Browse />} />
    <Route path="/review" element={<Review />} />
    <Route path="/returns" element={<Returns />} />
    <Route path="/requests" element={<Requests />} />
    <Route path="/issues" element={<ReportIssue />} />
    <Route path="/kiosk" element={<KioskWelcome />} />
    <Route path="/kiosk/home" element={<KioskHomeRoute />} />
    <Route path="/onboarding" element={<Onboarding />} />
    <Route path="/pending" element={<PendingApproval />} />
    <Route path="/admin" element={<AdminLayout />}>
      <Route index element={<Overview />} />
      <Route path="inventory" element={<Inventory />} />
      <Route path="members" element={<Members />} />
      <Route path="requests" element={<AdminRequests />} />
      <Route path="returns" element={<AdminReturns />} />
      <Route path="overdue" element={<AdminComingSoon title="Overdue" />} />
      <Route path="reports" element={<AdminReports />} />
      <Route path="transactions" element={<AdminComingSoon title="Transactions" />} />
      <Route path="reconciliation" element={<AdminComingSoon title="Reconciliation" />} />
      <Route path="settings" element={<Settings />} />
    </Route>
    <Route path="*" element={<NotReady />} />
  </Routes></BasketProvider>
}
