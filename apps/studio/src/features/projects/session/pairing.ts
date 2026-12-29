import type { SessionSource, useStudioProjects } from '../useStudioProjects';
import type { SessionDocument } from './document';

type Controls = Pick<ReturnType<typeof useStudioProjects>, 'session' | 'setSession' | 'setPendingSession'>;

/** A pending import belongs to the take it was opened against. Accepting a
 * recording, edit or undo must retire it before a later .vxc can repair it. */
export function adoptSession(
  { session, setSession, setPendingSession }: Controls, next: SessionDocument | undefined, origin?: SessionSource,
) {
  if (!next) return false;
  if (next.problem && session && next.original !== session.original) {
    setPendingSession(next);
    return false;
  }
  // Never infer rights from a recording, a filename or a later selection.
  const source = [session?.source, origin].find(asset => asset?.bytes === next.bytes);
  setSession({ ...next, source });
  setPendingSession(undefined);
  return true;
}
