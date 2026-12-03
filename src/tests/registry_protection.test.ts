import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'fs';
import { hasPqKey, protectionOf } from '../ui/registryProtection';

describe('registry protection shown to the user', () => {
  const pq = 'RWx slh-dsa-sha2-256s:AAAA';
  const reg = (public_key: string, allow_classical = false, official = false) => ({ public_key, allow_classical, official });

  test('names what is really checked', () => {
    expect(protectionOf(reg(pq))).toBe('pq');
    expect(protectionOf(reg(pq, true))).toBe('pq');
    expect(protectionOf(reg('RWx'))).toBe('blocked');
    expect(protectionOf(reg('RWx', true))).toBe('classical');
    expect(protectionOf(reg('RWx', false, true))).toBe('noOfficialKey');
    expect(hasPqKey('untrusted comment: slh-dsa\nRWx')).toBe(false);
  });

  test('every state and error has a text in both languages', () => {
    const i18n = readFileSync('src/ui/i18n.ts', 'utf8');
    const keys = ['pq', 'classical', 'blocked', 'noOfficialKey'].map((k) => `plugins.registry.protection.${k}`);
    for (const key of [...keys, 'plugins.error.pqRequired', 'plugins.error.keyPinned']) {
      expect(i18n.split(`'${key}':`).length).toBe(3);
    }
  });

  test('uses the same key prefix as the backend', () => {
    expect(readFileSync('src-tauri/src/crypto/software.rs', 'utf8')).toContain('PQ_KEY_PREFIX: &str = "slh-dsa-sha2-256s:"');
  });
});
