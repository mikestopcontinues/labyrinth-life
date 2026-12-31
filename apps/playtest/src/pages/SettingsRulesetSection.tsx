import {
  applyCompactAxisOverrides,
  AXIS_BY_ID,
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
import { RotateCcw } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import styles from './SettingsPage.module.css';

export type SettingsRulesetSectionProps = {
  readonly ruleset: RulesetSpec;
  readonly onUpdateRuleset: (next: RulesetSpec) => void;
};

const CANONICAL_AXES = extractRulesetAxisValues(CANONICAL_RULESET_SPEC);

const DEFENSE_AXIS_ORDER: readonly AxisId[] = [
  'sanctuary-slot',
  'sanctuary-mode',
  'luck',
  'philosophy',
];

function AxisSelectRow(props: {
  readonly axisId: AxisId;
  readonly value: string;
  readonly onChange: (value: string) => void;
  readonly onReset: () => void;
  readonly hideWhenValue?: string;
}) {
  const axis = () => AXIS_BY_ID[props.axisId]!;
  const isModified = () => props.value !== CANONICAL_AXES[props.axisId];
  const visibleOptions = () =>
    props.hideWhenValue
      ? axis().options.filter((opt) => opt.value !== props.hideWhenValue)
      : axis().options;
  const activeOption = () => axis().options.find((opt) => opt.value === props.value);

  return (
    <div class={`${styles.ruleRow}${isModified() ? ` ${styles.isModified}` : ''}`}>
      <div class={styles.ruleInfo}>
        <div class={styles.ruleNameRow}>
          <strong>{axis().label}</strong>
          <Show when={isModified()}>
            <button
              type="button"
              class={styles.modifiedPill}
              title={`Reset ${axis().label} to Canonical`}
              onClick={props.onReset}
            >
              <span>Modified</span>
              <RotateCcw size={11} />
            </button>
          </Show>
        </div>
        <p>{axis().description}</p>
      </div>
      <div class={styles.ruleControl}>
        <div class={styles.selectControl}>
          <select
            aria-label={axis().label}
            value={props.value}
            onChange={(e) => props.onChange(e.currentTarget.value)}
          >
            <For each={visibleOptions()}>
              {(opt) => <option value={opt.value}>{opt.label}</option>}
            </For>
          </select>
          <Show when={activeOption()}>
            {(opt) => <span class={styles.optionDesc}>{opt().description}</span>}
          </Show>
        </div>
      </div>
    </div>
  );
}

const renderFieldControl = (
  spec: RulesetVariationSpec,
  getRuleset: () => RulesetSpec,
  onUpdateRuleset: (next: RulesetSpec) => void,
) => {
  const key = spec.key;

  if (spec.control === 'boolean') {
    const checked = () => (key === 'greedReinvention' ? getRuleset().greedReinvention : false);
    return (
      <label class={styles.switchControl}>
        <input
          type="checkbox"
          aria-label={spec.label}
          checked={checked()}
          onChange={(e) => {
            if (key === 'greedReinvention') {
              onUpdateRuleset({ ...getRuleset(), greedReinvention: e.currentTarget.checked });
            }
          }}
        />
        <span>{checked() ? 'Enabled' : 'Off'}</span>
      </label>
    );
  }

  if (spec.control !== 'select') return null;

  const strVal = () => {
    const val = getRuleset()[key];
    return typeof val === 'string' || typeof val === 'boolean' ? String(val) : '';
  };
  const activeOption = () => spec.options.find((opt) => opt.value === strVal());

  return (
    <div class={styles.selectControl}>
      <select
        aria-label={spec.label}
        value={strVal()}
        onChange={(e) => {
          const val = e.currentTarget.value;
          const axisMap: Partial<Record<typeof key, AxisId>> = {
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
          const axisId = axisMap[key];
          if (axisId) {
            onUpdateRuleset(applyCompactAxisOverrides(getRuleset(), { [axisId]: val }));
          }
        }}
      >
        <For each={spec.options}>{(opt) => <option value={opt.value}>{opt.label}</option>}</For>
      </select>
      <Show when={activeOption()}>
        {(opt) => <span class={styles.optionDesc}>{opt().description}</span>}
      </Show>
    </div>
  );
};

export function SettingsRulesetSection(props: SettingsRulesetSectionProps) {
  const axes = createMemo(() => extractRulesetAxisValues(props.ruleset));

  const updateAxis = (axisId: AxisId, value: string) => {
    props.onUpdateRuleset(applyCompactAxisOverrides(props.ruleset, { [axisId]: value }));
  };

  const resetAxis = (axisId: AxisId) => {
    props.onUpdateRuleset(
      applyCompactAxisOverrides(props.ruleset, { [axisId]: CANONICAL_AXES[axisId] }),
    );
  };

  const fieldModified = (key: RulesetVariationSpec['key']): boolean => {
    if (key === 'defense') {
      return DEFENSE_AXIS_ORDER.some((id) => axes()[id] !== CANONICAL_AXES[id]);
    }
    return props.ruleset[key] !== CANONICAL_RULESET_SPEC[key];
  };

  return (
    <For each={RULESET_VARIATION_GROUPS}>
      {(group) => {
        const groupSpecs = createMemo(() =>
          ALL_RULESET_FIELD_KEYS.map((k) => RULESET_VARIATION_CATALOG[k]).filter(
            (spec) => spec.group === group.id,
          ),
        );
        const modifiedCount = createMemo(
          () => groupSpecs().filter((s) => fieldModified(s.key)).length,
        );

        return (
          <Show when={groupSpecs().length > 0}>
            <section class={styles.section}>
              <div class={styles.sectionHead}>
                <div class={styles.sectionTitleRow}>
                  <h2>{group.label}</h2>
                  <Show when={modifiedCount() > 0}>
                    <span class={styles.modCountBadge}>{modifiedCount()} modified</span>
                  </Show>
                </div>
                <span>{group.description}</span>
              </div>

              <div class={styles.ruleList}>
                <For each={groupSpecs()}>
                  {(spec) => (
                    <Show
                      when={spec.control === 'defense-slot'}
                      fallback={
                        <div
                          class={`${styles.ruleRow}${fieldModified(spec.key) ? ` ${styles.isModified}` : ''}`}
                        >
                          <div class={styles.ruleInfo}>
                            <div class={styles.ruleNameRow}>
                              <strong>{spec.label}</strong>
                              <Show when={fieldModified(spec.key)}>
                                <button
                                  type="button"
                                  class={styles.modifiedPill}
                                  title={`Reset ${spec.label} to Canonical`}
                                  onClick={() => {
                                    const k = spec.key;
                                    if (k !== 'defense') {
                                      props.onUpdateRuleset({
                                        ...props.ruleset,
                                        [k]: CANONICAL_RULESET_SPEC[k],
                                      });
                                    }
                                  }}
                                >
                                  <span>Modified</span>
                                  <RotateCcw size={11} />
                                </button>
                              </Show>
                            </div>
                            <p>{spec.description}</p>
                          </div>
                          <div class={styles.ruleControl}>
                            {renderFieldControl(spec, () => props.ruleset, props.onUpdateRuleset)}
                          </div>
                        </div>
                      }
                    >
                      <>
                        <AxisSelectRow
                          axisId="sanctuary-slot"
                          value={axes()['sanctuary-slot']}
                          onChange={(val) => updateAxis('sanctuary-slot', val)}
                          onReset={() => resetAxis('sanctuary-slot')}
                        />
                        <Show when={props.ruleset.defense.slot !== 'none'}>
                          <AxisSelectRow
                            axisId="sanctuary-mode"
                            value={axes()['sanctuary-mode']}
                            hideWhenValue="none"
                            onChange={(val) => updateAxis('sanctuary-mode', val)}
                            onReset={() => resetAxis('sanctuary-mode')}
                          />
                        </Show>
                        <Show when={props.ruleset.defense.slot !== 'luck'}>
                          <AxisSelectRow
                            axisId="luck"
                            value={axes().luck}
                            hideWhenValue="sanctuary"
                            onChange={(val) => updateAxis('luck', val)}
                            onReset={() => resetAxis('luck')}
                          />
                        </Show>
                        <Show when={props.ruleset.defense.slot !== 'philosophy'}>
                          <AxisSelectRow
                            axisId="philosophy"
                            value={axes().philosophy}
                            hideWhenValue="sanctuary"
                            onChange={(val) => updateAxis('philosophy', val)}
                            onReset={() => resetAxis('philosophy')}
                          />
                        </Show>
                      </>
                    </Show>
                  )}
                </For>
              </div>
            </section>
          </Show>
        );
      }}
    </For>
  );
}
