import type { AccountChipDto } from '../bindings/AccountChipDto';

/** An account's chip, as libadwaita's avatar: the photo when there is one,
 * else the letters on the account's colour. `size` is its width in pixels;
 * the letters scale with it. */
export function AccountChip({ chip, size }: { chip: AccountChipDto; size: number }) {
  const box = { width: size, height: size, fontSize: Math.round(size * 0.4) };
  if (chip.photo_url) {
    // The photo is the app's own (the alcedo-mail scheme), already a circle.
    return <img className="avatar avatar-photo" src={chip.photo_url} alt="" style={box} draggable={false} />;
  }
  return (
    <span className="avatar" style={{ ...box, background: chip.accent }}>
      {chip.text}
    </span>
  );
}
