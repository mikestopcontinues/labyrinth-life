#!/usr/bin/env -S npx tsx

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  buildRoleHexDistanceFieldPx,
  evaluateSingleRoleAcross5ModelsLive,
  parseAll120Audit,
  parseWritersRoomPayload,
  resolveCustomRoleFormatting,
  upsertEvaluatedCustomOptionIntoPayload,
  writeJsonAtomically,
} from '../customRoleEvaluator';

function resolveDataDir(): string {
  const configured = process.env.LABLIFE_DATA_DIR?.trim() || process.env.LLLAB_DATA_DIR?.trim();
  return configured
    ? path.resolve(configured)
    : path.join(os.homedir(), '.local', 'share', 'lablife');
}

const DEFAULT_DROP_DIR = path.join(resolveDataDir(), 'audience');

function readArg(flag: string): string | undefined {
  const idx = process.argv.indexOf(flag);
  if (idx >= 0 && idx + 1 < process.argv.length) {
    return process.argv[idx + 1];
  }
  return undefined;
}

async function main(): Promise<void> {
  const startedAt = Date.now();
  const rootDir = path.resolve(import.meta.dirname, '../../../..');
  const cardId = readArg('--card')?.trim() ?? '';
  const customText = readArg('--text') ?? '';
  const dryRun = process.argv.includes('--dry-run');

  if (!/^base-\d{3}$/.test(cardId)) {
    throw new Error(`Invalid or missing --card "${cardId}" (expected base-001..base-120).`);
  }
  if (customText.trim().length === 0) {
    throw new Error('Missing or empty --text custom role copy.');
  }

  const dropWrDefault = path.join(DEFAULT_DROP_DIR, 'role-writers-room-32.json');
  const repoWrDefault = path.join(rootDir, 'data/audience/role-writers-room-32.json');
  const primaryWrPath =
    readArg('--wr-path') ?? (fs.existsSync(dropWrDefault) ? dropWrDefault : repoWrDefault);
  const mirrorWrPath =
    readArg('--also-write-path') ??
    (primaryWrPath === dropWrDefault ? repoWrDefault : dropWrDefault);

  const dropAuditDefault = path.join(DEFAULT_DROP_DIR, 'all-120-roles-deck-audit.json');
  const repoAuditDefault = path.join(rootDir, 'data/audience/all-120-roles-deck-audit.json');
  const auditPath =
    readArg('--audit-path') ??
    (fs.existsSync(dropAuditDefault) ? dropAuditDefault : repoAuditDefault);

  const wrPayload = parseWritersRoomPayload(fs.readFileSync(primaryWrPath, 'utf8'));
  const all120Audit = parseAll120Audit(fs.readFileSync(auditPath, 'utf8'));
  const auditCard = all120Audit.ranked120.find((r) => r.id === cardId);
  if (!auditCard) {
    throw new Error(`Card "${cardId}" not found in all-120-roles-deck-audit.json.`);
  }

  const distFieldPx = await buildRoleHexDistanceFieldPx();
  const formatted = await resolveCustomRoleFormatting(customText, distFieldPx);
  const panel = await evaluateSingleRoleAcross5ModelsLive({
    powers: auditCard.powers,
    flatName: formatted.flatName,
  });

  const { updatedPayload, savedOption, updatedCard } = upsertEvaluatedCustomOptionIntoPayload({
    wrPayload,
    all120Audit,
    cardId,
    formatted,
    panel,
  });

  if (!dryRun) {
    writeJsonAtomically(primaryWrPath, updatedPayload);
    if (mirrorWrPath !== primaryWrPath && fs.existsSync(path.dirname(mirrorWrPath))) {
      writeJsonAtomically(mirrorWrPath, updatedPayload);
    }
  }

  process.stdout.write(
    `${JSON.stringify({
      ok: true,
      dryRun,
      cardId,
      elapsedMs: Date.now() - startedAt,
      formatted,
      savedOption,
      optionCountOnCard: updatedCard.options.length,
    })}\n`,
  );
}

main().catch((err: unknown) => {
  const message = err instanceof Error ? err.message : String(err);
  process.stderr.write(`${JSON.stringify({ ok: false, error: message })}\n`);
  process.exitCode = 1;
});
