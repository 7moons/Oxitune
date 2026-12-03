import { openDialog } from '../preload/ui/kit';
import { tr } from './i18n';

/** The phone remote serves plain HTTP: anyone who can watch the local
 * network can read the pairing token and control playback. There is no TLS a
 * phone would accept without installing a certificate authority, so turning
 * it on takes an explicit yes. */
export function guardRemoteToggle(
  toggle: HTMLInputElement,
  ask: (enable: () => void) => void,
  save: () => void
): void {
  // Keep the page-wide autosave from persisting the unconfirmed state.
  toggle.addEventListener('input', (e) => e.stopPropagation());
  toggle.addEventListener('change', (e) => {
    e.stopPropagation();
    if (!toggle.checked) {
      save();
      return;
    }
    toggle.checked = false;
    ask(() => {
      toggle.checked = true;
      save();
    });
  });
}

export function askToEnableRemote(enable: () => void): void {
  openDialog({
    id: 'oxitune-remote-warning',
    title: tr('settings.remote.warnTitle'),
    body: [document.createTextNode(tr('settings.remote.warnBody'))],
    actions: [
      { label: tr('settings.remote.warnCancel') },
      {
        label: tr('settings.remote.warnEnable'),
        filled: true,
        onClick: (close) => {
          close();
          enable();
        }
      }
    ]
  });
}
