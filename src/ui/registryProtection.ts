/** How a registry's list and plugins are checked; mirrors
 * `plugins/registry.rs` (`require_pq`, `install_allowed`). */
export type Protection = 'pq' | 'classical' | 'blocked' | 'noOfficialKey';

export function hasPqKey(publicKey: string): boolean {
  return publicKey.split(/\s+/).some((word) => word.startsWith('slh-dsa-sha2-256s:'));
}

export function protectionOf(r: { public_key: string; official: boolean; allow_classical: boolean }): Protection {
  if (hasPqKey(r.public_key)) return 'pq';
  if (r.official) return 'noOfficialKey';
  return r.allow_classical ? 'classical' : 'blocked';
}
