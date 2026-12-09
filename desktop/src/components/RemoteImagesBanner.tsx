import { t } from '../i18n/t';

interface Props {
  onLoad(): void;
  onAlwaysLoad(): void;
}

/** Shown while a mail's remote images are blocked. Loading them tells the
 * sender your IP address and that you opened the mail. */
export function RemoteImagesBanner({ onLoad, onAlwaysLoad }: Props) {
  return (
    <div className="banner" role="status">
      <span>{t('Remote images are blocked to protect your privacy.')}</span>
      <span className="banner-actions">
        <button type="button" onClick={onLoad}>
          {t('Load remote images')}
        </button>
        <button type="button" onClick={onAlwaysLoad}>
          {t('Always from this sender')}
        </button>
      </span>
    </div>
  );
}
