// Turns raw connection checks into what the user sees: how stable the
// internet is, whether each calling service answers, and which of the two
// is to blame when something is wrong.
import type { RegState } from "$lib/sip";

export type Level = "good" | "fair" | "bad" | "unknown";

export interface Sample {
  ok: boolean;
  ms: number | null;
}

export interface Summary {
  level: Level;
  /** One or two words: "Good", "Offline", "Not responding". */
  label: string;
  /** Latest round trip, when there is one. */
  ms: number | null;
  /** Share of recent checks that got no answer, 0 to 1. */
  loss: number;
}

/** Seconds between checks, and how many are remembered (two minutes). */
export const INTERVAL = 10;
export const KEEP = 12;

export function push(history: Sample[] | undefined, sample: Sample): Sample[] {
  return [...(history ?? []), sample].slice(-KEEP);
}

const lossOf = (history: Sample[]) => (history.length ? history.filter((s) => !s.ok).length / history.length : 0);
const lastMs = (history: Sample[]) => history.findLast((s) => s.ok)?.ms ?? null;

export function internetSummary(history: Sample[]): Summary {
  if (!history.length) return { level: "unknown", label: "Checking", ms: null, loss: 0 };
  const loss = lossOf(history);
  // One missed check can be a blip; two in a row is an outage.
  if (history.slice(-2).every((s) => !s.ok)) return { level: "bad", label: "Offline", ms: null, loss };
  const times = history.filter((s) => s.ok).map((s) => s.ms ?? 0);
  const average = times.reduce((sum, t) => sum + t, 0) / times.length;
  const swings = times.slice(1).map((t, i) => Math.abs(t - times[i]));
  const jitter = swings.length ? swings.reduce((sum, t) => sum + t, 0) / swings.length : 0;
  const ms = lastMs(history);
  if (!history.at(-1)!.ok || loss >= 0.15 || jitter > 80) return { level: "fair", label: "Unstable", ms, loss };
  if (average > 250) return { level: "fair", label: "Slow", ms, loss };
  return { level: "good", label: "Good", ms, loss };
}

export function serviceSummary(
  reg: RegState,
  history: Sample[],
  resolved: boolean,
  internet: Level,
): Summary {
  const loss = lossOf(history);
  const ms = history.at(-1)?.ok ? lastMs(history) : null;
  if (internet === "bad") return { level: "unknown", label: "No internet", ms: null, loss };
  // Some servers never answer pings, so silence only counts once one has.
  const answers = history.some((s) => s.ok);
  const silent = history.length >= 3 && history.slice(-3).every((s) => !s.ok);
  if (reg === "registered") {
    if (answers && silent) return { level: "bad", label: "Not responding", ms: null, loss };
    return { level: "good", label: "Connected", ms, loss };
  }
  if (reg === "registering") return { level: "fair", label: "Connecting", ms, loss };
  if (reg === "unregistered") return { level: "unknown", label: "Signed out", ms, loss };
  if (history.at(-1)?.ok) return { level: "bad", label: "Sign-in failed", ms, loss };
  if (history.length && !resolved) return { level: "bad", label: "Server not found", ms: null, loss };
  return { level: "bad", label: "Unreachable", ms: null, loss };
}

const RANK: Record<Level, number> = { bad: 0, fair: 1, unknown: 2, good: 3 };
/** The one that most needs attention. */
export const worst = <T extends { summary: Summary }>(items: T[]) =>
  items.reduce<T | null>((a, b) => (a && RANK[a.summary.level] <= RANK[b.summary.level] ? a : b), null);

/** A plain sentence saying where the problem is. */
export function verdict(internet: Summary, services: { server: string; summary: Summary }[]): string {
  if (internet.level === "unknown") return "Checking your connection…";
  if (internet.level === "bad")
    return "Your internet connection is down. Check your Wi-Fi or network cable; calls cannot work until it is back.";
  const broken = worst(services.filter((s) => s.summary.level === "bad"));
  if (broken) {
    const what =
      broken.summary.label === "Sign-in failed"
        ? `${broken.server} is reachable but refused the sign-in. Check the account's username and password.`
        : broken.summary.label === "Server not found"
          ? `the address ${broken.server} does not exist. Check the account's domain.`
          : `${broken.server} is not answering. The problem is with the service provider, not your connection.`;
    return `Your internet is working, but ${what}`;
  }
  if (internet.level === "fair") {
    const lost = Math.round(internet.loss * 100);
    const why = internet.label === "Slow" ? "slow" : lost ? `unstable (${lost}% of checks lost)` : "unstable";
    return `Your internet is ${why}, so calls may break up. The calling service itself is reachable.`;
  }
  if (!services.length) return "Your internet is working. Add an account to check the calling service.";
  if (services.some((s) => s.summary.level !== "good")) return "Your internet is working. Waiting for the calling service…";
  return "Everything is working: your internet and the calling service both respond.";
}
