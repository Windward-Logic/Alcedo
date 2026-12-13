import type { AuthBannerDto } from '../bindings/AuthBannerDto';

/** GNOME's sign-in banner over the mail (`adw::Banner`): who must sign in
 * again, and one button for the account Rust chose. While a browser sign-in
 * runs the button waits. */
export function AuthBanner({ banner, onPress }: { banner: AuthBannerDto; onPress(): void }) {
  const { button } = banner;
  return (
    <div className="auth-banner" role="alert">
      <span className="auth-banner-title">{banner.title}</span>
      {button && (
        <button type="button" disabled={button.is_waiting} aria-busy={button.is_waiting || undefined} onClick={onPress}>
          {button.label}
        </button>
      )}
    </div>
  );
}
