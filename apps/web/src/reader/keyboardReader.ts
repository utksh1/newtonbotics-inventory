import { normalizeIdentifier } from './normalize'
import type { CardReader } from './types'

export type KeyboardReaderOptions = {
  suffix?: string
  debounceMs?: number
  stallTimeoutMs?: number
}

export function createKeyboardReader(options: KeyboardReaderOptions = {}): CardReader {
  const suffix = options.suffix ?? 'Enter'
  const debounceMs = options.debounceMs ?? 1500
  const stallTimeoutMs = options.stallTimeoutMs ?? 120
  const readCallbacks = new Set<(identifier: string) => void>()
  let buffer = ''
  let stallTimer: ReturnType<typeof setTimeout> | undefined
  let lastIdentifier = ''
  let lastReadAt = Number.NEGATIVE_INFINITY
  let started = false

  function clearStallTimer() {
    if (stallTimer !== undefined) clearTimeout(stallTimer)
    stallTimer = undefined
  }

  function resetBuffer() {
    buffer = ''
    clearStallTimer()
  }

  function onKeyDown(event: KeyboardEvent) {
    const target = event.target
    if (target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))) {
      resetBuffer()
      return
    }
    if (event.key === suffix) {
      if (buffer) event.preventDefault()
      const raw = buffer
      resetBuffer()
      if (!raw) return
      try {
        const identifier = normalizeIdentifier(raw)
        const now = Date.now()
        if (identifier === lastIdentifier && now - lastReadAt < debounceMs) return
        lastIdentifier = identifier
        lastReadAt = now
        for (const callback of readCallbacks) callback(identifier)
      } catch {
        // Invalid or empty scan data is discarded; the manual ID field remains available.
      }
      return
    }
    if (event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey) return

    buffer += event.key
    clearStallTimer()
    stallTimer = setTimeout(resetBuffer, stallTimeoutMs)
  }

  return {
    start() {
      if (started) return
      started = true
      window.addEventListener('keydown', onKeyDown)
    },
    stop() {
      if (!started) return
      started = false
      window.removeEventListener('keydown', onKeyDown)
      resetBuffer()
    },
    onRead(callback) {
      readCallbacks.add(callback)
      return () => readCallbacks.delete(callback)
    },
    onDisconnect(_callback) {
      return () => undefined
    },
  }
}
