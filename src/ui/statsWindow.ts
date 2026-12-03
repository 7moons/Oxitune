import { tr } from './i18n';
import { initStatsSection } from './stats';
import { initWindowChrome } from './window';

initWindowChrome();
initStatsSection((e) => {
  console.error('[Oxitune] listening stats:', e);
  return tr('common.unknownError');
});
