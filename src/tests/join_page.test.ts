import { describe, expect, test } from 'bun:test';
import { createHash } from 'crypto';
import { readFileSync } from 'fs';
import { isOldRoomCode } from '../ui/format';

const page = readFileSync('pages/join/index.html', 'utf8');
const rust = readFileSync('src-tauri/src/sync_crypto.rs', 'utf8');
const joinLink = readFileSync('src-tauri/src/join_link.rs', 'utf8');

describe('Discord "Listen along" landing page', () => {
  const alphabet = rust.match(/pub const CODE_ALPHABET: &\[u8\] = b"([A-Z0-9]+)";/)?.[1];
  const length = rust.match(/pub const CODE_LEN: usize = (\d+);/)?.[1];

  test('accepts exactly the room-code alphabet the app generates', () => {
    expect(alphabet).toBeTruthy();
    expect(length).toBe('52');
    expect(page).toContain(`/^OXI-[${alphabet}]{${length}}$/`);
  });

  test('reads the code only from the # part and opens the oxitune:// link', () => {
    expect(page).toContain('location.hash');
    expect(page).not.toContain('location.search');
    expect(page).toContain("'oxitune://join/' + code");
  });

  test('is the page the app links to', () => {
    expect(joinLink).toContain('pub const INVITE_PAGE: &str = "https://7moons.github.io/Oxitune/join/";');
  });

  test('the bad-code message states the current code length', () => {
    const i18n = readFileSync('src/ui/i18n.ts', 'utf8');
    const messages = [...i18n.matchAll(/'sync\.error\.badCode': '(.*)',/g)].map((m) => m[1]);
    expect(messages.length).toBe(2);
    for (const message of messages) expect(message).toContain(` ${length} `);
  });
});

/** Runs the page's script against a fake document. */
function open(hash: string, language = 'en') {
  const elements: Record<string, { hidden: boolean; textContent: string; href: string; addEventListener: () => void }> = {};
  const byId = (id: string) =>
    (elements[id] ??= { hidden: true, textContent: '', href: '', addEventListener: () => {} });
  const location = { hash, href: 'https://example.invalid/join/' };
  const document = { getElementById: byId, querySelectorAll: () => [], documentElement: {}, title: '' };
  const script = page.slice(page.indexOf('<script>') + 8, page.indexOf('</script>'));
  new Function('document', 'location', 'navigator', script)(document, location, { language });
  const shown = Object.keys(elements).filter((id) => !elements[id].hidden && ['ok', 'bad', 'needs-new', 'needs-old'].includes(id));
  return { shown: shown.sort(), code: byId('code').textContent, went: location.href };
}

describe('invite links across versions', () => {
  const now = `OXI-${'A'.repeat(52)}`;
  const before = `OXI-${'B'.repeat(26)}`;

  test('a current code opens the app and names the version it needs', () => {
    expect(open(`#${now}`)).toEqual({ shown: ['needs-new', 'ok'], code: now, went: `oxitune://join/${now}` });
  });

  test('a 0.4.x link still opens a 0.4.x app, unchanged, and says so', () => {
    expect(open(`#${before}`)).toEqual({ shown: ['needs-old', 'ok'], code: before, went: `oxitune://join/${before}` });
    expect(isOldRoomCode(before)).toBe(true);
    expect(isOldRoomCode(now)).toBe(false);
  });

  test('anything else goes nowhere', () => {
    for (const hash of ['', '#OXI-ABC', `#OXI-${'A'.repeat(51)}`, `#${now}?x=1`, '#%']) {
      expect(open(hash)).toEqual({ shown: ['bad'], code: '', went: 'https://example.invalid/join/' });
    }
  });

  test('the page talks to nobody and runs only its own script', () => {
    const script = page.slice(page.indexOf('<script>') + 8, page.indexOf('</script>'));
    const hash = createHash('sha256').update(script).digest('base64');
    expect(page).toContain(`default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-${hash}'`);
    expect(page).not.toMatch(/<(link|img|iframe)\b|<script\s+src|@import|url\(/);
    expect(script).not.toMatch(/fetch\(|XMLHttpRequest|sendBeacon|WebSocket|console\./);
  });
});
