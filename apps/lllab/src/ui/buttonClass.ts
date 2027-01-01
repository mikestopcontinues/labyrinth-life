import { cx } from '~/lib/client/cx';
import styles from './Button.module.css';
import type { ButtonSize, ButtonVariant } from './types';

export function buttonClassName(
  variant?: ButtonVariant,
  size?: ButtonSize,
  active?: boolean,
  extra?: string,
): string {
  const effectiveVariant = active ? 'primary' : (variant ?? 'default');
  return cx(
    styles.btn,
    size === 'sm' && styles.sm,
    effectiveVariant === 'primary' && styles.primary,
    effectiveVariant === 'baseline' && styles.baseline,
    effectiveVariant === 'quiet' && styles.quiet,
    effectiveVariant === 'danger' && styles.danger,
    extra,
  );
}
