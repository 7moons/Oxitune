import { describe, expect, test } from 'bun:test';
import { existsSync, readFileSync } from 'fs';
import { join } from 'path';
import { boldParts, parseNotes } from '../ui/releaseNotes';

const root = join(import.meta.dir, '..', '..');
const { version } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));

describe("What's new", () => {
  test('this version has release notes to show', () => {
    expect(existsSync(join(root, '.github', 'release-notes', `v${version}.md`))).toBe(true);
  });

  test('headings, lists and paragraphs; the download hint is left out', () => {
    expect(parseNotes('Intro **now**.\r\n\r\n**Changed**\r\n\r\n- one\r\n- two\r\n\r\nDownload the installer for your system below.')).toEqual([
      { kind: 'paragraph', text: 'Intro **now**.' },
      { kind: 'heading', text: 'Changed' },
      { kind: 'list', items: ['one', 'two'] }
    ]);
  });

  test('code spans lose their backticks', () => {
    expect(parseNotes('- codes are `OXI-` plus 52')).toEqual([{ kind: 'list', items: ['codes are OXI- plus 52'] }]);
  });

  test('bold parts sit at odd positions, markup stays text', () => {
    expect(boldParts('**Listen:** <b>x</b>')).toEqual(['', 'Listen:', ' <b>x</b>']);
  });
});
