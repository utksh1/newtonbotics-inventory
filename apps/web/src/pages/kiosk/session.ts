export type KioskMember = { id: string; name: string; studentId: string }

let activeMember: KioskMember | null = null

export function setKioskMember(member: KioskMember) {
  activeMember = member
}

export function getKioskMember() {
  return activeMember
}

export function clearKioskMember() {
  activeMember = null
}
