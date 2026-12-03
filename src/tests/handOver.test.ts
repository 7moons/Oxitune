import { expect, test } from 'bun:test';
import { handOverError } from '../ui/handOver';

// Regression: confirming a dialog left open while the listener dropped did nothing.
test('a hand-over dialog goes invalid when the room changes under it', () => {
  const room = { is_host: true, members: [{ id: 'host' }, { id: 'guest' }] };
  expect(handOverError(room, 'guest')).toBeNull();
  expect(handOverError({ ...room, members: [{ id: 'host' }] }, 'guest')).toBe('sync.error.noSuchMember');
  expect(handOverError(null, 'guest')).toBe('sync.error.noSuchMember');
  expect(handOverError({ ...room, is_host: false }, 'guest')).toBe('sync.error.notHost');
});
