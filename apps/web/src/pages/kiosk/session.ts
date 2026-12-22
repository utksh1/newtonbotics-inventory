export type KioskMember = { id: string; name: string; studentId: string }

let activeMember: KioskMember | null = null
let activeTimeoutSeconds = 120

export function setKioskMember(member: KioskMember, timeoutSeconds = 120) {
  activeMember = member
  activeTimeoutSeconds = timeoutSeconds
}

export function getKioskMember() {
  return activeMember
}

export function getKioskTimeoutSeconds() {
  return activeTimeoutSeconds
}

export function clearKioskMember() {
  activeMember = null
  activeTimeoutSeconds = 120
}

export function isKioskWorkflowPath(pathname: string) {
  return pathname === '/kiosk'
    || pathname.startsWith('/kiosk/')
    || ['/my', '/browse', '/review', '/requests', '/returns', '/issues'].includes(pathname)
}
