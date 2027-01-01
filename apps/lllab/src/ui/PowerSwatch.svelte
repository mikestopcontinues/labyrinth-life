<script lang="ts">
  import styles from './Badge.module.css';

  interface Props {
    readonly color: string;
    readonly class?: string;
  }

  let { color, class: className }: Props = $props();
</script>

<i class={[styles.swatch, className]} style:background={color} aria-hidden="true"></i>
