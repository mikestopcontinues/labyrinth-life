<script lang="ts">
  import {
    applyCompactAxisOverrides,
    CANONICAL_RULESET_SPEC,
    extractRulesetAxisValues,
    type AxisId,
    type RulesetSpec,
  } from '@lablife/contract';
  import {
    ALL_RULESET_FIELD_KEYS,
    RULESET_VARIATION_CATALOG,
    RULESET_VARIATION_GROUPS,
    type RulesetVariationSpec,
  } from '@lablife/engine';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import AxisSelectRow from './AxisSelectRow.svelte';
  import styles from './SettingsPage.module.css';

  const CANONICAL_AXES = extractRulesetAxisValues(CANONICAL_RULESET_SPEC);
  const DEFENSE_AXIS_ORDER: readonly AxisId[] = [
    'sanctuary-slot',
    'sanctuary-mode',
    'luck',
    'philosophy',
  ];

  const AXIS_MAP: Readonly<Partial<Record<RulesetVariationSpec['key'], AxisId>>> = {
    board: 'board',
    hazardMove: 'hazard-move',
    freshHex: 'fresh-hex',
    goalSwap: 'goal-swap',
    command: 'command',
    stealth: 'stealth',
    charm: 'charm',
    chapters: 'chapters',
    sideHustle: 'side-hustle',
  };

  interface Props {
    readonly ruleset: RulesetSpec;
    readonly onUpdateRuleset: (next: RulesetSpec) => void;
  }

  let { ruleset, onUpdateRuleset }: Props = $props();

  const axes = $derived(extractRulesetAxisValues(ruleset));

  function updateAxis(axisId: AxisId, value: string): void {
    onUpdateRuleset(applyCompactAxisOverrides(ruleset, { [axisId]: value }));
  }

  function resetAxis(axisId: AxisId): void {
    onUpdateRuleset(applyCompactAxisOverrides(ruleset, { [axisId]: CANONICAL_AXES[axisId] }));
  }

  function fieldModified(key: RulesetVariationSpec['key']): boolean {
    if (key === 'defense') {
      return DEFENSE_AXIS_ORDER.some((id) => axes[id] !== CANONICAL_AXES[id]);
    }
    return ruleset[key] !== CANONICAL_RULESET_SPEC[key];
  }

  function selectValueFor(key: RulesetVariationSpec['key']): string {
    if (key === 'defense') return '';
    const val = ruleset[key];
    return typeof val === 'string' || typeof val === 'boolean' ? String(val) : '';
  }

  const groupItems = $derived.by(() =>
    RULESET_VARIATION_GROUPS.flatMap((group) => {
      const specs = ALL_RULESET_FIELD_KEYS.map((k) => RULESET_VARIATION_CATALOG[k]).filter(
        (spec) => spec.group === group.id,
      );
      if (specs.length === 0) return [];
      const modifiedCount = specs.filter((s) => fieldModified(s.key)).length;
      return [{ group, specs, modifiedCount }];
    }),
  );
</script>

{#each groupItems as entry (entry.group.id)}
  <section class={styles.section}>
    <div class={styles.sectionHead}>
      <div class={styles.sectionTitleRow}>
        <h2>{entry.group.label}</h2>
        {#if entry.modifiedCount > 0}
          <span class={styles.modCountBadge}>{entry.modifiedCount} modified</span>
        {/if}
      </div>
      <span>{entry.group.description}</span>
    </div>

    <div class={styles.ruleList}>
      {#each entry.specs as spec (spec.key)}
        {#if spec.control === 'defense-slot'}
          <AxisSelectRow
            axisId="sanctuary-slot"
            value={axes['sanctuary-slot']}
            onChange={(val) => updateAxis('sanctuary-slot', val)}
            onReset={() => resetAxis('sanctuary-slot')}
          />
          {#if ruleset.defense.slot !== 'none'}
            <AxisSelectRow
              axisId="sanctuary-mode"
              value={axes['sanctuary-mode']}
              hideWhenValue="none"
              onChange={(val) => updateAxis('sanctuary-mode', val)}
              onReset={() => resetAxis('sanctuary-mode')}
            />
          {/if}
          {#if ruleset.defense.slot !== 'luck'}
            <AxisSelectRow
              axisId="luck"
              value={axes.luck}
              hideWhenValue="sanctuary"
              onChange={(val) => updateAxis('luck', val)}
              onReset={() => resetAxis('luck')}
            />
          {/if}
          {#if ruleset.defense.slot !== 'philosophy'}
            <AxisSelectRow
              axisId="philosophy"
              value={axes.philosophy}
              hideWhenValue="sanctuary"
              onChange={(val) => updateAxis('philosophy', val)}
              onReset={() => resetAxis('philosophy')}
            />
          {/if}
        {:else}
          <div class={[styles.ruleRow, { [styles.isModified ?? '']: fieldModified(spec.key) }]}>
            <div class={styles.ruleInfo}>
              <div class={styles.ruleNameRow}>
                <strong>{spec.label}</strong>
                {#if fieldModified(spec.key)}
                  <button
                    type="button"
                    class={styles.modifiedPill}
                    title={`Reset ${spec.label} to Canonical`}
                    onclick={() => {
                      const k = spec.key;
                      if (k !== 'defense') {
                        onUpdateRuleset({
                          ...ruleset,
                          [k]: CANONICAL_RULESET_SPEC[k],
                        });
                      }
                    }}
                  >
                    <span>Modified</span>
                    <RotateCcw size={11} />
                  </button>
                {/if}
              </div>
              <p>{spec.description}</p>
            </div>
            <div class={styles.ruleControl}>
              {#if spec.control === 'boolean'}
                <label class={styles.switchControl}>
                  <input
                    type="checkbox"
                    aria-label={spec.label}
                    checked={spec.key === 'greedReinvention' ? ruleset.greedReinvention : false}
                    onchange={(e) => {
                      if (spec.key === 'greedReinvention') {
                        onUpdateRuleset({
                          ...ruleset,
                          greedReinvention: e.currentTarget.checked,
                        });
                      }
                    }}
                  />
                  <span>
                    {(spec.key === 'greedReinvention' ? ruleset.greedReinvention : false)
                      ? 'Enabled'
                      : 'Off'}
                  </span>
                </label>
              {:else if spec.control === 'select'}
                <div class={styles.selectControl}>
                  <select
                    aria-label={spec.label}
                    value={selectValueFor(spec.key)}
                    onchange={(e) => {
                      const axisId = AXIS_MAP[spec.key];
                      if (axisId) {
                        onUpdateRuleset(
                          applyCompactAxisOverrides(ruleset, { [axisId]: e.currentTarget.value }),
                        );
                      }
                    }}
                  >
                    {#each spec.options as opt (opt.value)}
                      <option value={opt.value}>{opt.label}</option>
                    {/each}
                  </select>
                  {#if spec.options.find((opt) => opt.value === selectValueFor(spec.key))}
                    <span class={styles.optionDesc}>
                      {
                        spec.options.find((opt) => opt.value === selectValueFor(spec.key))
                          ?.description
                      }
                    </span>
                  {/if}
                </div>
              {/if}
            </div>
          </div>
        {/if}
      {/each}
    </div>
  </section>
{/each}
