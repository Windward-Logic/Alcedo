import type { SourceViewerDto } from '../bindings/SourceViewerDto';

interface Props {
  viewer: SourceViewerDto;
}

/** The "Message Source" dialog. Mounted in the main window and in each message
 * window; task 7.7 draws it (a sandboxed frame on the viewer's address). */
export function SourceViewerDialog({ viewer }: Props) {
  void viewer;
  return null;
}
