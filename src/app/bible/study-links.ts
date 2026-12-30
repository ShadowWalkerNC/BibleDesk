// A dictionary ID is a lookup key only. Never derive it from English verse text.
export function dictionaryId(value: string): string | null {
  const match = /^([GH])0*([1-9]\d{0,3})$/i.exec(value.trim());
  return match ? match[1].toUpperCase() + match[2] : null;
}

export function derivationParts(text: string) {
  return text.split(/(\b[GH]\d{1,5}\b)/g).map((text, index) => ({
    text, code: index % 2 ? dictionaryId(text) : null,
  }));
}

type Target = { book: string; chapter: number; verse: number; edition: string };

export function matchesTarget(a: Target | null, b: Target) {
  return !!a && a.edition === b.edition && a.book === b.book &&
    a.chapter === b.chapter && a.verse === b.verse;
}

type Reference = { reference: string; text: string; connectionReason?: string };

export function mergeReferences(ranked: { target_reference: string }[], local: Reference[]) {
  // Database target_text does not identify its translation. Preserve ranking, never mix its text into previews.
  const previews = new Map(local.map(row => [row.reference, row.text]));
  const targets = ranked.length ? ranked.map(row => row.target_reference) : local.map(row => row.reference);
  return targets.map(reference => ({ reference, text: previews.get(reference) ?? '', connectionReason: 'Cross-reference' }));
}
