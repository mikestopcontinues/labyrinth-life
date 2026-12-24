import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './Button.module.css';

export type ButtonVariant = 'default' | 'primary' | 'quiet' | 'baseline' | 'danger';
export type ButtonSize = 'sm' | 'md';

function buttonClass(
  variant: ButtonVariant | undefined,
  size: ButtonSize | undefined,
  active: boolean | undefined,
  extra: string | undefined,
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

export interface ButtonProps {
  variant?: ButtonVariant;
  size?: ButtonSize;
  active?: boolean;
  type?: 'button' | 'submit' | 'reset';
  disabled?: boolean;
  title?: string;
  id?: string;
  class?: string;
  'aria-label'?: string;
  'aria-pressed'?: JSX.AriaAttributes['aria-pressed'];
  'aria-expanded'?: JSX.AriaAttributes['aria-expanded'];
  onClick?: JSX.EventHandlerUnion<HTMLButtonElement, MouseEvent>;
  children: JSX.Element;
}

export function Button(props: ButtonProps) {
  return (
    <button
      id={props.id}
      type={props.type ?? 'button'}
      disabled={props.disabled}
      title={props.title}
      aria-label={props['aria-label']}
      aria-pressed={props['aria-pressed']}
      aria-expanded={props['aria-expanded']}
      class={buttonClass(props.variant, props.size, props.active, props.class)}
      onClick={props.onClick}
    >
      {props.children}
    </button>
  );
}

export interface LinkButtonProps {
  href: string;
  variant?: ButtonVariant;
  size?: ButtonSize;
  active?: boolean;
  title?: string;
  target?: string;
  rel?: string;
  class?: string;
  'aria-label'?: string;
  'aria-current'?: JSX.AriaAttributes['aria-current'];
  onClick?: JSX.EventHandlerUnion<HTMLAnchorElement, MouseEvent>;
  children: JSX.Element;
}

export function LinkButton(props: LinkButtonProps) {
  return (
    <a
      href={props.href}
      title={props.title}
      target={props.target}
      rel={props.rel}
      aria-label={props['aria-label']}
      aria-current={props['aria-current']}
      class={buttonClass(props.variant, props.size, props.active, props.class)}
      onClick={props.onClick}
    >
      {props.children}
    </a>
  );
}
