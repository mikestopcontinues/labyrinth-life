<script lang="ts">
  import styles from '../CardSvg.module.css';
  import CardSvgGroup from './CardSvgGroup.svelte';
  import { svgButtonAttrs } from './svgButtonAttrs';
  import type { CardSvgProps } from './types';

  let {
    roleText,
    powers,
    clipId,
    corridors,
    rotation,
    roleSpin,
    iconOverrides,
    titleOverrides,
    blurbOverrides,
    showIcons,
    corridorFill,
    ghost,
    dimmed,
    highlight,
    stackCount,
    ariaLabel,
    onClick,
    shouldIgnoreClick,
    class: className = '',
  }: CardSvgProps = $props();

  const defaultAriaLabel = $derived.by(() => {
    const p0 = (powers[0] ?? 'lust').toLowerCase();
    const p1 = (powers[1] ?? 'deviance').toLowerCase();
    return `${roleText.replaceAll('\n', ' ')} (${p0}, ${p1})`;
  });

  const label = $derived(ariaLabel ?? defaultAriaLabel);
  const svgClass = $derived([styles.cardSvgStandalone, className].filter(Boolean).join(' '));
  const interactiveAttrs = $derived(
    onClick
      ? svgButtonAttrs({
          label,
          onActivate: () => onClick?.(),
          shouldIgnoreClick,
        })
      : null,
  );
</script>

{#snippet body()}
  <CardSvgGroup
    {roleText}
    {powers}
    {clipId}
    {corridors}
    {rotation}
    {roleSpin}
    {iconOverrides}
    {titleOverrides}
    {blurbOverrides}
    {showIcons}
    {corridorFill}
    {ghost}
    {dimmed}
    {highlight}
    {stackCount}
  />
{/snippet}

{#if interactiveAttrs}
  <svg
    class={svgClass}
    viewBox="-106 -94 212 188"
    xmlns="http://www.w3.org/2000/svg"
    {...interactiveAttrs}
  >
    {@render body()}
  </svg>
{:else}
  <svg
    class={svgClass}
    viewBox="-106 -94 212 188"
    xmlns="http://www.w3.org/2000/svg"
    role="img"
    aria-label={label}
  >
    {@render body()}
  </svg>
{/if}
