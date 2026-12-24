// Only compare explicitly labelled text. Unlabelled roster order is not evidence
// of identity. These temporary word sequences never leave the settings view.
type Turn = { speaker: number; text: string };
function phrases(text: string) {
  const words =
    text
      .normalize("NFKC")
      .toLowerCase()
      .match(/[\p{L}\p{N}\p{M}]+/gu) ?? [];
  const out = new Set<string>();
  for (let i = 0; i + 4 <= words.length; i++)
    out.add(words.slice(i, i + 4).join(" "));
  return out;
}
export function suggestNames(turns: Turn[], captions: string, known: string[]) {
  const phrasesByName = new Map<string, string>();
  // Accept plain transcript lines and WebVTT voice tags.
  for (const line of captions.split(/\r?\n/)) {
    const plain = line
      .trim()
      .replace(/^\[?(?:\d{1,2}:)?\d{1,2}:\d{2}(?:[.,]\d+)?\]?\s+/, "");
    const match =
      plain.match(/^<v\s+([^>]{1,48})>\s*(.+?)(?:<\/v>)?$/i) ??
      plain.match(/^([^:]{1,48}):\s+(.+)$/);
    if (!match) continue;
    const name = match[1].trim();
    if (!/[\p{L}]/u.test(name) || /[<>]/.test(name)) continue;
    for (const p of phrases(match[2])) {
      const old = phrasesByName.get(p);
      phrasesByName.set(p, old === undefined || old === name ? name : "");
    }
  }
  const scores = new Map<number, Map<string, Set<string>>>();
  for (const turn of turns) {
    if (turn.speaker <= 0) continue;
    const votes = scores.get(turn.speaker) ?? new Map<string, Set<string>>();
    for (const p of phrases(turn.text)) {
      const name = phrasesByName.get(p);
      if (!name) continue;
      const seen = votes.get(name) ?? new Set<string>();
      seen.add(p);
      votes.set(name, seen);
    }
    scores.set(turn.speaker, votes);
  }
  const suggestions = new Map<number, string>();
  const taken = new Set(known.map((v) => v.toLowerCase()));
  for (const [id, votes] of scores) {
    const ranked = Array.from(votes).sort((a, b) => b[1].size - a[1].size);
    const best = ranked[0];
    if (
      !best ||
      best[1].size < 4 ||
      best[1].size < 3 * (ranked[1]?.[1].size ?? 0)
    )
      continue;
    const key = best[0].toLowerCase();
    if (taken.has(key)) {
      for (const [k, v] of suggestions)
        if (v.toLowerCase() === key) suggestions.delete(k);
      continue;
    }
    suggestions.set(id, best[0]);
    taken.add(key);
  }
  return suggestions;
}
