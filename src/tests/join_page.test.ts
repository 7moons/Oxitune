import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'fs';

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
