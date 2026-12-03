/// <reference types="vite/client" />
/** The "What's new" window: this version's release notes, built in. */
import { tr } from './i18n';
import { parseNotes, renderNotes } from './releaseNotes';
import { initWindowChrome } from './window';

const NOTES = import.meta.glob('../../.github/release-notes/*.md', { query: '?raw', import: 'default', eager: true }) as Record<
  string,
  string
>;

async function show(): Promise<void> {
  const title = document.getElementById('whats-new-version');
  const body = document.getElementById('whats-new-body');
  if (!title || !body) return;
  const version = (await window.__TAURI__?.core.invoke('get_app_version')) as string;
  title.textContent = `Oxitune ${version}`;
  const notes = NOTES[`../../.github/release-notes/v${version}.md`];
  if (notes) renderNotes(body, parseNotes(notes));
  else body.textContent = tr('whatsNew.none');
}

initWindowChrome();
void show().catch((e: unknown) => console.error("[Oxitune] couldn't show what's new:", e));
