/** Exactly these sandbox flags: links may ask for a new window (which Rust
 * turns into "open in the browser"); no scripts, same-origin, forms or top
 * navigation. A mail's frame and an extension's document frame share it. */
export const MAIL_FRAME_SANDBOX = 'allow-popups allow-popups-to-escape-sandbox';
