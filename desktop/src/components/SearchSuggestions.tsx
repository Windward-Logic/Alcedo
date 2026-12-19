import type { SearchSuggestionDto } from '../bindings/SearchSuggestionDto';
import type { SuggestionKind } from '../bindings/SuggestionKind';
import { t } from '../i18n/t';
import { Icon, type IconName } from './Icon';

export const SUGGESTION_LIST_ID = 'search-suggestions';

export const suggestionId = (index: number) => `${SUGGESTION_LIST_ID}-${index}`;

interface Props {
  items: SearchSuggestionDto[];
  highlighted: number;
  onPick(index: number): void;
}

/** The list under the search field. The field keeps the keyboard. */
export function SearchSuggestions({ items, highlighted, onPick }: Props) {
  return (
    <ul
      id={SUGGESTION_LIST_ID}
      className="search-suggestions"
      data-popup
      role="listbox"
      aria-label={t('Search operator suggestions')}
    >
      {items.map((item, index) => (
        <li
          key={index}
          id={suggestionId(index)}
          role="option"
          aria-selected={index === highlighted}
          // Pressing must not take the focus, which would close the list.
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onPick(index)}
        >
          <Icon name={iconOf(item.kind)} />
          <span className="suggestion-text">
            <span>{item.label.map((part, at) => (part.matched ? <b key={at}>{part.text}</b> : <span key={at}>{part.text}</span>))}</span>
            {item.subtitle && <span className="suggestion-subtitle">{item.subtitle}</span>}
          </span>
        </li>
      ))}
    </ul>
  );
}

const ICONS: Record<Exclude<SuggestionKind['type'], 'folder'>, IconName> = {
  operator: 'search',
  person: 'contacts',
  size: 'size',
  date: 'calendar',
};

function iconOf(kind: SuggestionKind): IconName {
  return kind.type === 'folder' ? kind.folder : ICONS[kind.type];
}
