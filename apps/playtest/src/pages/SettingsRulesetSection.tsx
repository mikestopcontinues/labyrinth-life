import { getPowerThemeMeta } from '@lablife/contract';
import {
  getEffectiveRulesetValue,
  getOptionDisabledReason,
  getVariationDisabledReason,
  isVariationEnabledOnline,
  ONLINE_RULESET_POLICY,
  POWER_NAMES,
  RULESET_VARIATION_CATALOG,
  RULESET_VARIATION_GROUPS,
  type PowerName,
  type RulesetConfig,
  type RulesetVariationSpec,
  type TunableRulesetKey,
} from '@lablife/engine';
import { Lock, RotateCcw } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import {
  EXPOSED_TUNABLE_RULESET_KEYS,
  resolveSanctuarySlot,
  SANCTUARY_SLOT_OPTIONS,
  type SanctuarySlot,
} from '../lockedRulesetAxes';
import styles from './SettingsPage.module.css';

export type SettingsRulesetSectionProps = {
  readonly ruleset: RulesetConfig;
  readonly diffKeySet: ReadonlySet<TunableRulesetKey>;
  readonly onUpdateRuleKey: (key: TunableRulesetKey, value: unknown) => void;
  readonly onResetRuleKey: (key: TunableRulesetKey) => void;
  readonly onSelectSanctuarySlot: (slot: SanctuarySlot) => void;
};

const renderVariationControl = (
  spec: RulesetVariationSpec,
  getRuleset: () => RulesetConfig,
  onUpdateRuleKey: (key: TunableRulesetKey, value: unknown) => void,
) => {
  const key = spec.key;
  const currentValue = () => getEffectiveRulesetValue(getRuleset(), key);

  if (spec.control === 'boolean') {
    const checked = () => Boolean(currentValue());
    return (
      <label class={styles.switchControl}>
        <input
          type="checkbox"
          aria-label={spec.label}
          checked={checked()}
          onChange={(e) => onUpdateRuleKey(key, e.currentTarget.checked)}
        />
        <span>{checked() ? 'Enabled' : 'Off'}</span>
      </label>
    );
  }

  if (spec.control === 'number') {
    const numVal = () => Number(currentValue());
    return (
      <div class={styles.numberControl}>
        <input
          type="number"
          min={spec.min}
          max={spec.max}
          step={spec.step ?? 1}
          value={numVal()}
          aria-label={spec.label}
          onInput={(e) => {
            const raw = Number(e.currentTarget.value);
            if (Number.isInteger(raw) && raw >= spec.min && raw <= spec.max) {
              onUpdateRuleKey(key, raw);
            }
          }}
        />
        <Show when={spec.unit}>{(u) => <span class={styles.unitTag}>{u()}</span>}</Show>
      </div>
    );
  }

  if (spec.control === 'nullable-number') {
    const val = (): number | null => {
      const raw = currentValue();
      return typeof raw === 'number' ? raw : null;
    };
    return (
      <div class={styles.nullableControl}>
        <label class={styles.nullToggle}>
          <input
            type="checkbox"
            checked={val() !== null}
            onChange={(e) => onUpdateRuleKey(key, e.currentTarget.checked ? spec.min : null)}
          />
          <span>{val() === null ? spec.nullLabel : 'Limit:'}</span>
        </label>
        <Show when={val() !== null}>
          <input
            type="number"
            min={spec.min}
            max={spec.max}
            value={val() ?? spec.min}
            aria-label={spec.label}
            onInput={(e) => {
              const raw = Number(e.currentTarget.value);
              if (Number.isInteger(raw) && raw >= spec.min && raw <= spec.max) {
                onUpdateRuleKey(key, raw);
              }
            }}
          />
          <Show when={spec.unit}>{(u) => <span class={styles.unitTag}>{u()}</span>}</Show>
        </Show>
      </div>
    );
  }

  if (spec.control === 'power-list') {
    const selected = () => {
      const raw = currentValue();
      const items: PowerName[] = [];
      if (Array.isArray(raw)) {
        for (const item of raw) {
          const match = POWER_NAMES.find((p) => p === item);
          if (match) items.push(match);
        }
      }
      return new Set(items);
    };
    return (
      <div class={styles.powerChips} role="group" aria-label={spec.label}>
        <For each={POWER_NAMES}>
          {(power) => {
            const isOff = () => selected().has(power);
            return (
              <button
                type="button"
                class={`${styles.powerChip}${isOff() ? ` ${styles.isDisabledPower}` : ''}`}
                style={{ '--pow-bg': getPowerThemeMeta(power)?.hex ?? '#dddddd' }}
                aria-pressed={isOff() ? 'true' : 'false'}
                onClick={() => {
                  const next = new Set(selected());
                  if (next.has(power)) next.delete(power);
                  else next.add(power);
                  onUpdateRuleKey(key, Array.from(next));
                }}
              >
                {getPowerThemeMeta(power)?.displayName ?? power}
              </button>
            );
          }}
        </For>
      </div>
    );
  }

  // Select control
  const strVal = () => String(currentValue());
  const activeOption = () => spec.options.find((opt) => opt.value === strVal());

  return (
    <div class={styles.selectControl}>
      <select
        aria-label={spec.label}
        value={strVal()}
        onChange={(e) => onUpdateRuleKey(key, e.currentTarget.value)}
      >
        <For each={spec.options}>
          {(opt) => {
            const disabledReason = getOptionDisabledReason(key, opt.value, ONLINE_RULESET_POLICY);
            return (
              <option value={opt.value} disabled={Boolean(disabledReason)}>
                {opt.label}
                {disabledReason ? ' (Unavailable online)' : ''}
              </option>
            );
          }}
        </For>
      </select>
      <Show when={activeOption()}>
        {(opt) => <span class={styles.optionDesc}>{opt().description}</span>}
      </Show>
    </div>
  );
};

const isSanctuarySlotValue = (value: string): value is SanctuarySlot =>
  SANCTUARY_SLOT_OPTIONS.some((opt) => opt.value === value);

export function SettingsRulesetSection(props: SettingsRulesetSectionProps) {
  const currentSanctuarySlot = createMemo(() => resolveSanctuarySlot(props.ruleset));
  const currentSanctuaryOption = createMemo(() =>
    SANCTUARY_SLOT_OPTIONS.find((opt) => opt.value === currentSanctuarySlot()),
  );
  const disabledSpecs = createMemo(() =>
    EXPOSED_TUNABLE_RULESET_KEYS.filter(
      (k) => !isVariationEnabledOnline(k, ONLINE_RULESET_POLICY),
    ).map((k) => ({
      spec: RULESET_VARIATION_CATALOG[k],
      reason: getVariationDisabledReason(k, ONLINE_RULESET_POLICY) ?? 'Unavailable online.',
    })),
  );

  return (
    <>
      {/* Synced Engine Ruleset Variation Groups (locked core axes omitted) */}
      <For each={RULESET_VARIATION_GROUPS}>
        {(group) => {
          const enabledSpecs = createMemo(() =>
            EXPOSED_TUNABLE_RULESET_KEYS.map((k) => RULESET_VARIATION_CATALOG[k]).filter(
              (spec) =>
                spec.group === group.id &&
                isVariationEnabledOnline(spec.key, ONLINE_RULESET_POLICY),
            ),
          );
          const modifiedCount = createMemo(
            () => enabledSpecs().filter((s) => props.diffKeySet.has(s.key)).length,
          );

          return (
            <Show when={enabledSpecs().length > 0}>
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
                  <Show when={group.id === 'powers'}>
                    <div
                      class={`${styles.ruleRow}${currentSanctuarySlot() !== 'deviance' ? ` ${styles.isModified}` : ''}`}
                    >
                      <div class={styles.ruleInfo}>
                        <div class={styles.ruleNameRow}>
                          <strong>Sanctuary replaces</strong>
                          <Show when={currentSanctuarySlot() !== 'deviance'}>
                            <button
                              type="button"
                              class={styles.modifiedPill}
                              title="Reset Sanctuary slot to Deviance"
                              onClick={() => props.onSelectSanctuarySlot('deviance')}
                            >
                              <span>Modified</span>
                              <RotateCcw size={11} />
                            </button>
                          </Show>
                        </div>
                        <p>
                          Choose which power becomes the Sanctuary shield. Non-Sanctuary Know-How
                          stays locked to remove-only.
                        </p>
                      </div>
                      <div class={styles.ruleControl}>
                        <div class={styles.selectControl}>
                          <select
                            aria-label="Sanctuary replaces"
                            value={currentSanctuarySlot()}
                            onChange={(e) => {
                              const next = e.currentTarget.value;
                              if (isSanctuarySlotValue(next)) props.onSelectSanctuarySlot(next);
                            }}
                          >
                            <For each={SANCTUARY_SLOT_OPTIONS}>
                              {(opt) => <option value={opt.value}>{opt.label}</option>}
                            </For>
                          </select>
                          <Show when={currentSanctuaryOption()}>
                            {(opt) => <span class={styles.optionDesc}>{opt().description}</span>}
                          </Show>
                        </div>
                      </div>
                    </div>
                  </Show>
                  <For each={enabledSpecs()}>
                    {(spec) => {
                      const isModified = () => props.diffKeySet.has(spec.key);
                      return (
                        <div
                          class={`${styles.ruleRow}${isModified() ? ` ${styles.isModified}` : ''}`}
                        >
                          <div class={styles.ruleInfo}>
                            <div class={styles.ruleNameRow}>
                              <strong>{spec.label}</strong>
                              <Show when={isModified()}>
                                <button
                                  type="button"
                                  class={styles.modifiedPill}
                                  title={`Reset ${spec.label} to Canonical`}
                                  onClick={() => props.onResetRuleKey(spec.key)}
                                >
                                  <span>Modified</span>
                                  <RotateCcw size={11} />
                                </button>
                              </Show>
                            </div>
                            <p>{spec.description}</p>
                          </div>
                          <div class={styles.ruleControl}>
                            {renderVariationControl(
                              spec,
                              () => props.ruleset,
                              props.onUpdateRuleKey,
                            )}
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </section>
            </Show>
          );
        }}
      </For>

      {/* Transparent collapsed section for variations disabled in the online engine */}
      <Show when={disabledSpecs().length > 0}>
        <details class={styles.disabledDetails}>
          <summary class={styles.disabledSummary}>
            <Lock size={14} />
            <span>Unavailable online ({disabledSpecs().length} engine variations)</span>
          </summary>
          <div class={styles.disabledList}>
            <For each={disabledSpecs()}>
              {(entry) => (
                <div class={styles.disabledRow}>
                  <div>
                    <strong>{entry.spec.label}</strong>
                    <p>{entry.reason}</p>
                  </div>
                  <span class={styles.lockedTag}>Disabled online</span>
                </div>
              )}
            </For>
          </div>
        </details>
      </Show>
    </>
  );
}
