import { useEffect, useState } from "react";
import { api } from "../api";

type Source = "chat" | "api" | "playground" | "unknown";
type Totals = {
  requests: number;
  input_tokens: number;
  output_tokens: number;
  charge: number;
};
type Daily = Totals & {
  day: string;
  model: string;
  model_name: string | null;
  source: Source;
  key_id: string;
  key_name: string | null;
};
type Request = {
  id: string;
  model: string;
  model_name: string;
  source: Source;
  key_id: string | null;
  key_name: string | null;
  status: string;
  input_tokens: number | null;
  output_tokens: number | null;
  charge: number | null;
  receipt: string | null;
  created_at: number;
};
type UsageData = {
  balance: number;
  reserved: number;
  requests: Request[];
  daily_attribution: Daily[];
};
const sources: Source[] = ["chat", "api", "playground", "unknown"];
const labels: Record<Source, string> = {
  chat: "Chat",
  api: "Developer API",
  playground: "Playground",
  unknown: "Unknown (legacy)",
};
// Exact decimal rendering for the integer nanodollar values received from the API.
function money(n: number | null): string {
  if (n === null || !Number.isSafeInteger(n)) return "—";
  const sign = n < 0 ? "-" : "";
  const value = BigInt(Math.abs(n));
  return `${sign}$${value / 1000000000n}.${(value % 1000000000n).toString().padStart(9, "0")}`;
}
function sum(rows: Daily[]): Totals {
  return rows.reduce(
    (t, r) => ({
      requests: t.requests + r.requests,
      input_tokens: t.input_tokens + r.input_tokens,
      output_tokens: t.output_tokens + r.output_tokens,
      charge: t.charge + r.charge,
    }),
    { requests: 0, input_tokens: 0, output_tokens: 0, charge: 0 },
  );
}
function modelLabel(r: { model_name: string | null; model: string }) {
  return r.model_name || r.model;
}
function keyLabel(r: { key_name: string | null; key_id: string | null }) {
  return r.key_id
    ? `${r.key_name || "API key"} (${r.key_id.slice(0, 8)}…)`
    : "—";
}
function ShortId({ id, fail }: { id: string; fail: (e: unknown) => void }) {
  return (
    <button
      type="button"
      title={id}
      onClick={() => navigator.clipboard.writeText(id).catch(fail)}
    >
      {id.slice(0, 8)}… Copy
    </button>
  );
}
export default function Usage({ fail }: { fail: (e: unknown) => void }) {
  const [data, setData] = useState<UsageData | null>(null);
  const [source, setSource] = useState<Source | "">("");
  const [model, setModel] = useState("");
  const [key, setKey] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const load = () => api<UsageData>("/api/usage").then(setData);
  useEffect(() => {
    load().catch(fail);
  }, []);
  if (!data)
    return (
      <button type="button" onClick={() => load().catch(fail)}>
        Refresh usage
      </button>
    );
  const daily = data.daily_attribution;
  const models = new Map(
    [...daily, ...data.requests].map((r) => [r.model, modelLabel(r)]),
  );
  const keys = new Map(
    [...daily, ...data.requests]
      .filter((r) => r.key_id)
      .map((r) => [r.key_id!, keyLabel(r)]),
  );
  const matches = (
    r: { source: Source; model: string; key_id: string | null },
    day: string,
  ) =>
    (!source || source === r.source) &&
    (!model || model === r.model) &&
    (!key || key === r.key_id) &&
    (!from || day >= from) &&
    (!to || day <= to);
  const selected = daily.filter((r) => matches(r, r.day));
  const recent = data.requests.filter((r) =>
    matches(r, new Date(r.created_at * 1000).toISOString().slice(0, 10)),
  );
  const totals = sum(selected);
  const keyTotals = Array.from(keys, ([id, name]) => ({
    id,
    name,
    ...sum(selected.filter((r) => r.source === "api" && r.key_id === id)),
  })).filter((r) => r.requests > 0);
  return (
    <>
      <button type="button" onClick={() => load().catch(fail)}>
        Refresh
      </button>
      <div className="cards">
        <div className="panel">
          <small>Balance</small>
          <h2>{money(data.balance)}</h2>
        </div>
        <div className="panel">
          <small>Reserved</small>
          <h2>{money(data.reserved)}</h2>
        </div>
        <div className="panel">
          <small>Available</small>
          <h2>{money(data.balance - data.reserved)}</h2>
        </div>
      </div>
      <h3>Consumption by source</h3>
      <p>
        Settled inference charges, before refunds or corrections. Daily totals
        cover the last 365 UTC days; recent requests show at most 200 records.
        Unknown includes historical usage that cannot be attributed reliably.
      </p>
      <div className="inline">
        <label>
          Source{" "}
          <select
            value={source}
            onChange={(e) => setSource(e.target.value as Source | "")}
          >
            <option value="">All</option>
            {sources.map((s) => (
              <option key={s} value={s}>
                {labels[s]}
              </option>
            ))}
          </select>
        </label>
        <label>
          Model{" "}
          <select value={model} onChange={(e) => setModel(e.target.value)}>
            <option value="">All</option>
            {Array.from(models, ([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <label>
          API key{" "}
          <select value={key} onChange={(e) => setKey(e.target.value)}>
            <option value="">All</option>
            {Array.from(keys, ([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <label>
          From (UTC){" "}
          <input
            type="date"
            value={from}
            onChange={(e) => setFrom(e.target.value)}
          />
        </label>
        <label>
          To (UTC){" "}
          <input
            type="date"
            value={to}
            onChange={(e) => setTo(e.target.value)}
          />
        </label>
        <button
          type="button"
          onClick={() => {
            setSource("");
            setModel("");
            setKey("");
            setFrom("");
            setTo("");
          }}
        >
          Clear filters
        </button>
      </div>
      <div className="cards">
        {sources.map((s) => {
          const t = sum(selected.filter((r) => r.source === s));
          return (
            <div className="panel" key={s}>
              <small>{labels[s]}</small>
              <h3>{money(t.charge)}</h3>
              <p>
                {t.requests} {t.requests === 1 ? "request" : "requests"} ·{" "}
                {t.input_tokens} input · {t.output_tokens} output
              </p>
            </div>
          );
        })}
      </div>
      <p>
        Filtered total: {money(totals.charge)} · {totals.requests} settled
        requests
      </p>
      <h3>Developer API consumption by key</h3>
      <div className="tablewrap">
        <table>
          <thead>
            <tr>
              <th>Key</th>
              <th>Requests</th>
              <th>Input</th>
              <th>Output</th>
              <th>Charge</th>
            </tr>
          </thead>
          <tbody>
            {keyTotals.map((r) => (
              <tr key={r.id}>
                <td>{r.name}</td>
                <td>{r.requests}</td>
                <td>{r.input_tokens}</td>
                <td>{r.output_tokens}</td>
                <td>{money(r.charge)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {!keyTotals.length && <p>No settled API requests match the filters.</p>}
      </div>
      <h3>Recent requests</h3>
      <div className="tablewrap">
        <table>
          <thead>
            <tr>
              {[
                "Request",
                "Source",
                "Key",
                "Model",
                "Status",
                "Input",
                "Output",
                "Charge",
                "Receipt",
              ].map((c) => (
                <th key={c}>{c}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {recent.map((r) => (
              <tr key={r.id}>
                <td>
                  <ShortId id={r.id} fail={fail} />
                </td>
                <td>{labels[r.source]}</td>
                <td>{keyLabel(r)}</td>
                <td title={r.model}>{modelLabel(r)}</td>
                <td>{r.status}</td>
                <td>{r.input_tokens ?? "—"}</td>
                <td>{r.output_tokens ?? "—"}</td>
                <td>{money(r.charge)}</td>
                <td>
                  {r.receipt ? <ShortId id={r.receipt} fail={fail} /> : "—"}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {!recent.length && <p>No records.</p>}
      </div>
      <h3>Daily totals (UTC)</h3>
      <div className="tablewrap">
        <table>
          <thead>
            <tr>
              {[
                "Day",
                "Source",
                "Key",
                "Model",
                "Requests",
                "Input",
                "Output",
                "Charge",
              ].map((c) => (
                <th key={c}>{c}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {selected.map((r) => (
              <tr key={JSON.stringify([r.day, r.model, r.source, r.key_id])}>
                <td>{r.day}</td>
                <td>{labels[r.source]}</td>
                <td>{keyLabel(r)}</td>
                <td title={r.model}>{modelLabel(r)}</td>
                <td>{r.requests}</td>
                <td>{r.input_tokens}</td>
                <td>{r.output_tokens}</td>
                <td>{money(r.charge)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {!selected.length && <p>No records.</p>}
      </div>
    </>
  );
}
