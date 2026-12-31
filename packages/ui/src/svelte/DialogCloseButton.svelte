<script lang="ts">
  import { Dialog as BitsDialog } from 'bits-ui';
  import type { DialogCloseButtonProps } from './types';

  let {
    class: className = '',
    'aria-label': ariaLabel,
    children,
  }: DialogCloseButtonProps = $props();
</script>

<BitsDialog.Close class={className} aria-label={ariaLabel}>
  {@render children?.()}
</BitsDialog.Close>
