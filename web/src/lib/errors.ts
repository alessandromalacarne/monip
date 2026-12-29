/** Display text for a caught error: its message, or the caller's fallback. */
export function errorMessage(err: unknown, fallback: string): string {
  return err instanceof Error ? err.message : fallback;
}
