import type { BrowseEntry, Verdict } from "./api";

export interface Sifted {
  /** Not gone through yet, in order. */
  rest: BrowseEntry[];
  /** Left out because their source doesn't say whether they are 18+. */
  unsaid: number;
  /** Left out because nobody could find out. */
  failed: BrowseEntry[];
  /** Why it stopped early. */
  error?: unknown;
}

interface Options {
  /** Stop looking once this many have been shown. Titles that need no look don't have to wait. */
  wanted?: number;
  atOnce?: number;
  stopped?: () => boolean;
  /** Whether an error is about the site as a whole, so that trying the next title is pointless. */
  fatal?: (error: unknown) => boolean;
}

/** One title failing is bad luck. This many means that something is wrong. */
const TOO_MANY = 3;

/**
 * Goes through titles and shows the ones that aren't 18+. Several are looked at at the same time, but they come out in their own
 * order, so nothing that is already on screen moves. A title is never shown before its answer is there.
 */
export async function sift(items: BrowseEntry[], look: (item: BrowseEntry) => Promise<Verdict>, show: (item: BrowseEntry) => void, options: Options = {}): Promise<Sifted> {
  const { wanted = Infinity, atOnce = 6, stopped = () => false, fatal = () => false } = options;
  const answers: (Verdict | "failed" | undefined)[] = [];
  const failed: BrowseEntry[] = [];
  let [next, out, shown, unsaid] = [0, 0, 0, 0];
  let error: unknown;
  let halted = false;

  const letOut = () => {
    for (; out < next && answers[out]; out++) {
      if (answers[out] === "fine") {
        shown++;
        show(items[out]);
      } else if (answers[out] === "unsaid") unsaid++;
      else if (answers[out] === "failed") failed.push(items[out]);
    }
  };
  // All that have been started might turn out fine, so no more are started than are wanted.
  const goOn = () => !halted && !stopped() && next < items.length && (!items[next].unknown || shown + next - out < wanted);
  const work = async () => {
    while (goOn()) {
      const n = next++;
      try {
        answers[n] = items[n].unknown ? await look(items[n]) : "fine";
      } catch (e) {
        answers[n] = "failed";
        if (fatal(e) || answers.filter((a) => a === "failed").length >= TOO_MANY) {
          error ??= e;
          halted = true;
        }
      }
      if (stopped() || halted) return;
      letOut();
    }
  };
  await Promise.all(Array.from({ length: atOnce }, work));

  if (!halted) return { rest: items.slice(out), unsaid, failed };
  // Keep what is known already, for when the reader tries again.
  const rest = items.slice(out).flatMap((item, i) => {
    const answer = answers[out + i];
    if (answer === "unsaid") unsaid++;
    return answer === "adult" || answer === "unsaid" ? [] : [answer === "fine" ? { ...item, unknown: false } : item];
  });
  return { rest: [...failed, ...rest], unsaid, failed: [], error };
}
