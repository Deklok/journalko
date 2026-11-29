// The top bar's status dot, from the kind of the status: never from its words, which follow the language.
import type { ShellView } from './types';

export function statusDot(shell: Pick<ShellView, 'status' | 'statusKind'> | null): 'busy' | 'problem' | null {
  if (shell?.statusKind === 'gameRunning' || shell?.statusKind === 'fetching') return 'busy';
  if (shell?.statusKind === 'problem') return 'problem';
  return null;
}
