export const MIN_PAIRS = 3;
export const MAX_PAIRS = 6;

export interface PairCandidate<K> {
  key: K;
  headword: string;
  synonyms: readonly string[];
}

export interface Pair<K> {
  key: K;
  headword: string;
  synonym: string;
}

export interface Board<K> {
  pairs: Pair<K>[];
  /** The keys in the order of the synonym column. */
  order: K[];
}

const same = (text: string): string => text.trim().replace(/\s+/gu, " ").toLowerCase();

interface Member<K> {
  candidate: PairCandidate<K>;
  synonym: string;
}

const known = <K>(candidate: PairCandidate<K>): string[] =>
  [candidate.headword, ...candidate.synonyms].map(same);

/** The synonym this card can take without any word of the board matching twice. */
function freeSynonym<K>(members: Member<K>[], candidate: PairCandidate<K>): string | undefined {
  const own = same(candidate.headword);
  const theirs = new Set(members.flatMap((member) => known(member.candidate)));
  const mine = new Set(known(candidate));
  if (
    members.some(
      (member) => same(member.candidate.headword) === own || mine.has(same(member.synonym)),
    )
  ) {
    return undefined;
  }
  return candidate.synonyms.find((synonym) => {
    const text = same(synonym);
    return text !== "" && text !== own && !theirs.has(text);
  });
}

function shuffled<T>(items: readonly T[], random: () => number): T[] {
  const out = [...items];
  for (let at = out.length - 1; at > 0; at -= 1) {
    const other = Math.floor(random() * (at + 1));
    [out[at], out[other]] = [out[other] as T, out[at] as T];
  }
  return out;
}

function toBoard<K>(members: Member<K>[], random: () => number): Board<K> {
  const pairs = members.map(({ candidate, synonym }) => ({
    key: candidate.key,
    headword: candidate.headword,
    synonym,
  }));
  const keys = pairs.map((pair) => pair.key);
  const order = shuffled(keys, random);
  const unmoved = order.every((key, at) => key === keys[at]);
  return { pairs, order: unmoved ? [...order.slice(1), ...order.slice(0, 1)] : order };
}

function fill<K>(candidates: readonly PairCandidate<K>[], sizes: number[]): Member<K>[][] {
  const boards = sizes.map((): Member<K>[] => []);
  for (const candidate of candidates) {
    for (const [at, members] of boards.entries()) {
      if (members.length >= (sizes[at] ?? 0)) {
        continue;
      }
      const synonym = freeSynonym(members, candidate);
      if (synonym !== undefined) {
        members.push({ candidate, synonym });
        break;
      }
    }
  }
  return boards.filter((members) => members.length >= MIN_PAIRS);
}

/** One board of up to six of these cards, or none when fewer than three fit together. */
export function buildBoard<K>(
  candidates: readonly PairCandidate<K>[],
  random: () => number,
): Board<K> | null {
  const [members] = fill(candidates, [MAX_PAIRS]);
  return members === undefined ? null : toBoard(members, random);
}

/** The cards of a round over boards of even size. */
export function buildBoards<K>(
  candidates: readonly PairCandidate<K>[],
  random: () => number,
): Board<K>[] {
  const usable = candidates.filter((candidate) => freeSynonym([], candidate) !== undefined);
  const count = Math.ceil(usable.length / MAX_PAIRS);
  const sizes = Array.from({ length: count }, (_, at) => Math.ceil((usable.length - at) / count));
  return fill(usable, sizes).map((members) => toBoard(members, random));
}
