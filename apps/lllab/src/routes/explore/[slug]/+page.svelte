<script lang="ts">
  import { ArrowLeft } from '@lucide/svelte';
  import DynamicBlock from '$lib/components/DynamicBlock.svelte';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();
</script>

<div class="dyn-page">
  <div class="back-row">
    <a href="/explore" class="btn btn-quiet">
      <ArrowLeft size={13} />
      <span>All peer pages</span>
    </a>
  </div>

  <header class="page-head">
    <span class="eyebrow">
      {data.spec.eyebrow ?? 'Peer Research Plate'}
      {#if data.spec.owner} · {data.spec.owner}{/if}
      {#if data.spec.updatedAt} · {data.spec.updatedAt.slice(0, 10)}{/if}
    </span>
    <h1 class="page-title">{data.spec.title}</h1>
    <p class="prose-muted">{data.spec.lead}</p>
  </header>

  <div class="blocks">
    {#each data.spec.blocks as block, idx (idx)}
      <DynamicBlock {block} index={idx} />
    {/each}
  </div>
</div>

<style>
  .dyn-page {
    display: grid;
    gap: 14px;
  }

  .back-row {
    display: flex;
  }

  .page-head {
    display: grid;
    gap: 6px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-strong);
  }

  .page-title {
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  .blocks {
    display: grid;
    gap: 14px;
  }
</style>
