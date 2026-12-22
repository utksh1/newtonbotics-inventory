export function unwrapPublicKeyOptions<T>(challenge: T | { publicKey: T }): T {
  if (typeof challenge === 'object' && challenge !== null && 'publicKey' in challenge) {
    return (challenge as { publicKey: T }).publicKey
  }
  return challenge as T
}
