import './SandboxedTextFrame.css';

interface Props {
  title: string;
  src: string;
}

/** A frame for a plain-text page the app itself serves (a message's source, the
 * licence notice): every sandbox right is off, so nothing in the text can run,
 * and the page never reads the text. The server's `default-src 'none'` is the
 * second wall. */
export function SandboxedTextFrame({ title, src }: Props) {
  return <iframe key={src} className="source-frame" title={title} src={src} sandbox="" referrerPolicy="no-referrer" />;
}
