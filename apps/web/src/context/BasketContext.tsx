import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from 'react'

export type BasketGroup = 'open' | 'locked' | 'consumables'
export type BasketComponent = {
  id: string
  name: string
  categoryName: string
  unit: string
  trackingMode: 'RETURNABLE' | 'CONSUMABLE'
  storageType: 'OPEN' | 'LOCKED'
  consumptionThreshold: number | null
  available: number
}
export type BasketLine = BasketComponent & { quantity: number; group: BasketGroup }

type BasketValue = {
  lines: BasketLine[]
  add: (component: BasketComponent, quantity: number) => void
  setQuantity: (componentId: string, quantity: number) => void
  remove: (componentId: string) => void
  groupLines: (group: BasketGroup) => BasketLine[]
  idempotencyKey: (group: BasketGroup) => string
  resetKey: (group: BasketGroup) => void
  completeGroup: (group: BasketGroup) => void
  clear: () => void
}

const BasketContext = createContext<BasketValue | null>(null)
const keyStorageName = (group: BasketGroup) => `nb-inflight-${group}`

function lineGroup(component: BasketComponent): BasketGroup {
  if (component.trackingMode === 'CONSUMABLE') return 'consumables'
  return component.storageType === 'LOCKED' ? 'locked' : 'open'
}

function createOpaqueKey() {
  const cryptoApi = globalThis.crypto
  if (typeof cryptoApi.randomUUID === 'function') return cryptoApi.randomUUID()
  const bytes = new Uint8Array(24)
  cryptoApi.getRandomValues(bytes)
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')
}

export function BasketProvider({ children }: { children: ReactNode }) {
  const [lines, setLines] = useState<BasketLine[]>([])
  const linesRef = useRef(lines)
  const [keys, setKeys] = useState<Record<BasketGroup, string>>(() => ({
    open: sessionStorage.getItem(keyStorageName('open')) ?? '',
    locked: sessionStorage.getItem(keyStorageName('locked')) ?? '',
    consumables: sessionStorage.getItem(keyStorageName('consumables')) ?? '',
  }))

  const discardKey = useCallback((group: BasketGroup) => {
    sessionStorage.removeItem(keyStorageName(group))
    setKeys((current) => ({ ...current, [group]: '' }))
  }, [])

  const add = useCallback((component: BasketComponent, quantity: number) => {
    if (!Number.isInteger(quantity) || quantity < 1) return
    const group = lineGroup(component)
    const existing = linesRef.current.find((line) => line.id === component.id)
    if (existing?.quantity === quantity && existing.group === group) return
    if (existing) discardKey(existing.group)
    discardKey(group)
    const next = linesRef.current.filter((line) => line.id !== component.id)
    linesRef.current = [...next, { ...component, quantity, group }]
    setLines(linesRef.current)
  }, [discardKey])

  const setQuantity = useCallback((componentId: string, quantity: number) => {
    const line = linesRef.current.find((item) => item.id === componentId)
    if (!line || !Number.isInteger(quantity) || quantity < 1 || line.quantity === quantity) return
    discardKey(line.group)
    linesRef.current = linesRef.current.map((item) => item.id === componentId ? { ...item, quantity } : item)
    setLines(linesRef.current)
  }, [discardKey])

  const remove = useCallback((componentId: string) => {
    const line = linesRef.current.find((item) => item.id === componentId)
    if (line) discardKey(line.group)
    linesRef.current = linesRef.current.filter((item) => item.id !== componentId)
    setLines(linesRef.current)
  }, [discardKey])

  const groupLines = useCallback((group: BasketGroup) => lines.filter((line) => line.group === group), [lines])

  const idempotencyKey = useCallback((group: BasketGroup) => {
    const current = keys[group]
    if (current) return current
    const next = createOpaqueKey()
    sessionStorage.setItem(keyStorageName(group), next)
    setKeys((previous) => ({ ...previous, [group]: next }))
    return next
  }, [keys])

  const completeGroup = useCallback((group: BasketGroup) => {
    linesRef.current = linesRef.current.filter((line) => line.group !== group)
    setLines(linesRef.current)
    discardKey(group)
  }, [discardKey])

  const clear = useCallback(() => {
    linesRef.current = []
    setLines([])
    for (const group of ['open', 'locked', 'consumables'] as const) sessionStorage.removeItem(keyStorageName(group))
    setKeys({ open: '', locked: '', consumables: '' })
  }, [])

  const value = useMemo(() => ({ lines, add, setQuantity, remove, groupLines, idempotencyKey, resetKey: discardKey, completeGroup, clear }), [lines, add, setQuantity, remove, groupLines, idempotencyKey, discardKey, completeGroup, clear])
  return <BasketContext.Provider value={value}>{children}</BasketContext.Provider>
}

export function useBasket() {
  const value = useContext(BasketContext)
  if (!value) throw new Error('useBasket must be used inside BasketProvider')
  return value
}
