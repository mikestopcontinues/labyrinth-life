<script lang="ts">
  import { Dialog as BitsDialog } from 'bits-ui';
  import type { DialogTitleProps } from './types';

  let { class: className = '', children }: DialogTitleProps = $props();
</script>

<BitsDialog.Title>
  {#snippet child({ props })}
    <h2 {...props} class={className}>{@render children?.()}</h2>
  {/snippet}
</BitsDialog.Title>
