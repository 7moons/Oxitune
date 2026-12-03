/** Why an open "hand over" dialog can no longer be confirmed, or null. */
export function handOverError(
  room: { is_host: boolean; members: { id: string }[] } | null,
  memberId: string
): 'sync.error.noSuchMember' | 'sync.error.notHost' | null {
  if (!room?.members.some((m) => m.id === memberId)) return 'sync.error.noSuchMember';
  return room.is_host ? null : 'sync.error.notHost';
}
