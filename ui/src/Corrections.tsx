import { useEffect, useState } from "react";
import { api } from "./api";
import { Section } from "./components";

type Pair = {
  from: string;
  to: string;
  count: number;
  state: "pending" | "approved" | "ignored";
  eligible: boolean;
};

export function Corrections({
  enabled,
  automatic,
  windows,
  report,
}: {
  enabled: boolean;
  automatic: boolean;
  windows: boolean;
  report: (error: unknown) => void;
}) {
  const [pairs, setPairs] = useState<Pair[]>([]);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [filter, setFilter] = useState("");
  useEffect(() => {
    let alive = true;
    const load = () =>
      api<Pair[]>("corrections", { op: "list" })
        .then((rows) => {
          if (alive) setPairs(rows ?? []);
        })
        .catch(report);
    void load();
    window.addEventListener("focus", load);
    return () => {
      alive = false;
      window.removeEventListener("focus", load);
    };
  }, [report]);
  async function run(op: string, pair?: Pair) {
    setBusy(true);
    try {
      const result = await api<Pair[]>("corrections", {
        op,
        from: pair?.from ?? from,
        to: pair?.to ?? to,
      });
      setPairs(result ?? []);
      if (op === "add") {
        setFrom("");
        setTo("");
      }
      setConfirm(false);
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  const rows = pairs.filter((p) =>
    (p.from + " " + p.to).toLowerCase().includes(filter.trim().toLowerCase()),
  );
  return (
    <Section title="Corrections">
      <div className="voice-hint">
        {windows
          ? "In supported Windows fields, Wispr Broke checks the pasted text for up to 30 seconds. Only short word pairs and counts are saved locally."
          : "Add corrections manually. Automatic edit detection is currently available on Windows."}
        {!enabled && " Corrections are paused."}
      </div>
      <form
        className="voice-custom"
        onSubmit={(e) => {
          e.preventDefault();
          void run("add");
        }}
      >
        <input
          aria-label="Original phrase"
          placeholder="get hub"
          value={from}
          maxLength={96}
          onChange={(e) => setFrom(e.target.value)}
        />
        <input
          aria-label="Corrected phrase"
          placeholder="GitHub"
          value={to}
          maxLength={96}
          onChange={(e) => setTo(e.target.value)}
        />
        <button disabled={busy || !from.trim() || !to.trim()}>
          Add correction
        </button>
      </form>
      <div className="voice-custom">
        <input
          aria-label="Search corrections"
          placeholder={"Search corrections (" + pairs.length + ")"}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <button disabled={busy} onClick={() => void run("list")}>
          Refresh
        </button>
        {pairs.length > 0 && (
          <button
            disabled={busy}
            onClick={() => (confirm ? void run("clear") : setConfirm(true))}
          >
            {confirm ? "Confirm clear all" : "Clear all"}
          </button>
        )}
        {confirm && <button onClick={() => setConfirm(false)}>Cancel</button>}
      </div>
      {rows.map((p) => (
        <div className="voice-custom" key={JSON.stringify([p.from, p.to])}>
          <div style={{ overflowWrap: "anywhere" }}>
            {p.from} → <strong>{p.to}</strong>
            <small>
              {p.state === "ignored"
                ? "Ignored"
                : p.state === "approved" || (automatic && p.eligible)
                  ? enabled
                    ? "Active"
                    : "Paused"
                  : "Suggestion"}
              {p.count > 0 ? " · " + p.count + " observed" : ""}
            </small>
          </div>
          <div style={{ display: "flex", flexWrap: "wrap" }}>
            {p.state !== "approved" && (
              <button disabled={busy} onClick={() => void run("approve", p)}>
                Approve
              </button>
            )}
            {p.state !== "ignored" && (
              <button disabled={busy} onClick={() => void run("ignore", p)}>
                Ignore
              </button>
            )}
          </div>
          <button disabled={busy} onClick={() => void run("delete", p)}>
            Delete
          </button>
        </div>
      ))}
    </Section>
  );
}
