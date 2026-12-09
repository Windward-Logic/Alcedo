import { describe, expect, it } from 'vitest';

import { cssColourToHex } from './theme';

describe('cssColourToHex', () => {
  it('turns computed colours into #rrggbb', () => {
    expect(cssColourToHex('rgb(29, 29, 32)', '#000000')).toBe('#1d1d20');
    expect(cssColourToHex('rgba(255, 255, 255, 0.5)', '#000000')).toBe('#ffffff');
    expect(cssColourToHex(' #1C71D8 ', '#000000')).toBe('#1c71d8');
  });

  it('falls back for anything else, so no stray text reaches the mail CSS', () => {
    expect(cssColourToHex('red; background: url(x)', '#123456')).toBe('#123456');
    expect(cssColourToHex('', '#123456')).toBe('#123456');
  });
});
