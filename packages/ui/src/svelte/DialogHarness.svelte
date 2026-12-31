<script lang="ts">
  import Dialog from './Dialog.svelte';
  import DialogCloseButton from './DialogCloseButton.svelte';
  import DialogTitle from './DialogTitle.svelte';

  let {
    onOpenChange,
  }: {
    readonly onOpenChange?: (open: boolean) => void;
  } = $props();

  let open = $state(false);

  function handleOpenChange(next: boolean): void {
    open = next;
    onOpenChange?.(next);
  }
</script>

<button type="button" onclick={() => handleOpenChange(true)}>Open modal</button>

<Dialog
  bind:open
  onOpenChange={handleOpenChange}
  ariaLabel="Test modal"
  overlayClass="custom-overlay"
  positionerClass="custom-pos"
  contentClass="custom-content"
>
  <DialogTitle class="custom-title">Modal Heading</DialogTitle>
  <p>Body copy</p>
  <DialogCloseButton class="custom-close" aria-label="Dismiss modal">Close</DialogCloseButton>
</Dialog>
