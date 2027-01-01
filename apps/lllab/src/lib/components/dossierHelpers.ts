export function dossierDeltaClass(val: number | null, lowerGood = false): string {
  if (val === null || Math.abs(val) < 0.005) return 'delta-flat';
  const good = lowerGood ? val < 0 : val > 0;
  return good ? 'delta-pos' : 'delta-neg';
}
