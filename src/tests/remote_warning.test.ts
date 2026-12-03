import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'fs';
import { guardRemoteToggle } from '../ui/remoteWarning';

function fakeToggle() {
  const listeners: Record<string, (e: Event) => void> = {};
  const stopped: string[] = [];
  const toggle = {
    checked: false,
    addEventListener: (type: string, fn: (e: Event) => void) => void (listeners[type] = fn)
  };
  const fire = (type: string) => listeners[type]({ stopPropagation: () => stopped.push(type) } as unknown as Event);
  return { toggle, stopped, click: (on: boolean) => ((toggle.checked = on), fire('input'), fire('change')) };
}

describe('turning the phone remote on', () => {
  const setup = () => {
    const t = fakeToggle();
    const state = { saves: [] as boolean[], enable: null as null | (() => void) };
    guardRemoteToggle(
      t.toggle as unknown as HTMLInputElement,
      (enable) => (state.enable = enable),
      () => state.saves.push(t.toggle.checked)
    );
    return { ...t, state };
  };

  test('nothing is saved until the warning is accepted', () => {
    const t = setup();
    t.click(true);
    expect(t.toggle.checked).toBe(false);
    expect(t.state.saves).toEqual([]);
    expect(t.stopped).toEqual(['input', 'change']); // autosave never sees it
    t.state.enable!();
    expect(t.toggle.checked).toBe(true);
    expect(t.state.saves).toEqual([true]);
  });

  test('turning it off needs no confirmation', () => {
    const t = setup();
    t.click(false);
    expect(t.state.enable).toBeNull();
    expect(t.state.saves).toEqual([false]);
  });

  test('both windows with the switch use it, and the text says the traffic is unencrypted', () => {
    for (const file of ['src/ui/settings.ts', 'src/ui/welcome.ts']) {
      expect(readFileSync(file, 'utf8')).toContain('guardRemoteToggle(');
    }
    const i18n = readFileSync('src/ui/i18n.ts', 'utf8');
    expect(i18n).toMatch(/'settings\.remote\.warnBody': '.*unencrypted HTTP/);
    expect(i18n).toMatch(/'settings\.remote\.warnBody': '.*nieszyfrowanym HTTP/);
  });
});
