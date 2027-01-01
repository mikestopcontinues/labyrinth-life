<script lang="ts">
  import styles from './Badge.module.css';

  interface Props {
    readonly title?: string;
    readonly class?: string;
  }

  let { title = 'Low confidence', class: className }: Props = $props();
</script>

<span class={[styles.lowConf, className]} {title} role="img" aria-label="Low confidence">◌</span>
