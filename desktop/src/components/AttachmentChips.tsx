// The files attached to the message being written, as GNOME's chips: name, size
// and a button to take the file away. Rust holds the files; this shows names and
// sizes only.
import type { AttachmentChipDto } from '../bindings/AttachmentChipDto';
import { t } from '../i18n/t';
import { Icon } from './Icon';

interface Props {
  attachments: AttachmentChipDto[];
  onRemove(id: number): void;
}

export function AttachmentChips({ attachments, onRemove }: Props) {
  if (attachments.length === 0) return null;
  return (
    <ul className="composer-attachments" aria-label={t('Attachments')}>
      {attachments.map((attachment) => (
        <li
          key={attachment.id}
          className={attachment.is_risky ? 'composer-attachment is-risky' : 'composer-attachment'}
          title={
            attachment.is_risky
              ? t('{filename} ({size}). Some mail programs block or warn about this type of file.', {
                  filename: attachment.name,
                  size: attachment.size_label,
                })
              : t('{filename} ({size})', { filename: attachment.name, size: attachment.size_label })
          }
        >
          <Icon name="file" />
          <span className="composer-attachment-name">{attachment.name}</span>
          <span className="composer-attachment-size">{attachment.size_label}</span>
          <button
            type="button"
            className="composer-attachment-remove"
            aria-label={t('Remove {filename}', { filename: attachment.name })}
            title={t('Remove {filename}', { filename: attachment.name })}
            onClick={() => onRemove(attachment.id)}
          >
            <Icon name="close" />
          </button>
        </li>
      ))}
    </ul>
  );
}
