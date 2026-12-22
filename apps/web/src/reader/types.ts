export interface CardReader {
  start(): void
  stop(): void
  onRead(callback: (identifier: string) => void): () => void
  onDisconnect(callback: () => void): () => void
}
