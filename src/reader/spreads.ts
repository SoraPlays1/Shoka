/** Pairs pages up the way a printed manga does: the first page alone, then two at a time, with wide pages always alone. */
export function spreads(count: number, double: boolean, wide: ReadonlySet<number>): number[][] {
  if (!double) return Array.from({ length: count }, (_, i) => [i]);
  const out: number[][] = [];
  for (let i = 0; i < count; ) {
    const alone = i === 0 || wide.has(i) || i + 1 >= count || wide.has(i + 1);
    out.push(alone ? [i] : [i, i + 1]);
    i += alone ? 1 : 2;
  }
  return out;
}
