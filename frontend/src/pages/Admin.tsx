import Invite from "./Invite";
import { useEffect, useState } from "react";
import { api, usd } from "../api";
import Button from "../components/Button";
import Table from "../components/Table";
import AdminAccounting from "./admin/AdminAccounting";
import CatalogAdmin from "./admin/CatalogAdmin";

export default function Admin({
  fail,
  refreshed,
}: {
  fail: (e: unknown) => void;
  refreshed: () => Promise<void>;
}) {
  const [users, setUsers] = useState<any[]>([]),
    [mods, setMods] = useState<any[]>([]),
    [recs, setRecs] = useState<any[]>([]),
    [discovery, setDiscovery] = useState<any[]>([]),
    [uid, setUid] = useState(""),
    [amount, setAmount] = useState(""),
    [reason, setReason] = useState(""),
    [reference, setReference] = useState(""),
    [raw, setRaw] = useState(""),
    [recId, setRecId] = useState(""),
    [recInput, setRecInput] = useState("0"),
    [recOutput, setRecOutput] = useState("0"),
    [recReason, setRecReason] = useState(""),
    [evidence, setEvidence] = useState("");
  const load = () =>
    Promise.all([
      api<any[]>("/api/admin/users").then(setUsers),
      api<any[]>("/api/admin/models").then(setMods),
      api<any[]>("/api/admin/reconciliation").then(setRecs),
    ]);
  useEffect(() => {
    load().catch(fail);
  }, []);
  return (
    <>
      <Invite fail={fail}/><details><summary>Accounting and catalog tools</summary><p>Wallet grants are test records. Use Tester access above to allocate actual beta requests.</p><h3>Wallet grants</h3>
      <form
        className="inline"
        onSubmit={(e) => {
          e.preventDefault();
          const n = Number(amount) * 1e9;
          if (!Number.isSafeInteger(Math.round(n)) || n <= 0) {
            fail("Invalid USD amount");
            return;
          }
          api("/api/admin/grants", "POST", {
            user_id: uid,
            amount: Math.round(n),
            reason,
            reference,
          })
            .then(() => {
              setAmount("");
              setReason("");
              setReference("");
              return Promise.all([load(), refreshed()]);
            })
            .catch(fail);
        }}
      >
        <select required value={uid} onChange={(e) => setUid(e.target.value)}>
          <option value="">Choose user</option>
          {users.map((u) => (
            <option key={u.id} value={u.id}>
              {u.email}
            </option>
          ))}
        </select>
        <input
          required
          type="number"
          min="0.000001"
          step="0.000001"
          placeholder="USD"
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
        />
        <input
          required
          placeholder="Reason"
          value={reason}
          onChange={(e) => setReason(e.target.value)}
        />
        <input
          required
          placeholder="Unique grant reference"
          value={reference}
          onChange={(e) => setReference(e.target.value)}
        />
        <button className="primary">Grant credit</button>
      </form>
      <Table
        columns={["Account", "Role", "Balance", "Reserved"]}
        rows={users.map((u) => [
          u.email,
          u.role,
          usd(u.balance),
          usd(u.reserved),
        ])}
      />
      <CatalogAdmin
        fail={fail}
        refreshed={async () => {
          await load();
        }}
      />
      <h3>Model registry and price revisions</h3>
      <p>
        All price fields use nanodollars per million tokens. Live models require
        a signed metering policy and verified provider proxy.
      </p>
      <Button
        onClick={() =>
          api<any[]>("/api/admin/discovery").then(setDiscovery).catch(fail)
        }
      >
        Discover provider models
      </Button>
      {discovery.length > 0 && <pre>{JSON.stringify(discovery, null, 2)}</pre>}
      <Button
        onClick={() =>
          setRaw(
            JSON.stringify(
              {
                provider_id: "mock/chat",
                name: "Mock chat (development)",
                capability: "chat",
                enabled: true,
                input_ceiling: 8192,
                output_ceiling: 2048,
                provider_input: 100000000,
                provider_output: 200000000,
                markup_bps: 2000,
                customer_input: null,
                customer_output: null,
              },
              null,
              2,
            ),
          )
        }
      >
        Load mock pricing example
      </Button>
      <textarea
        className="codebox"
        aria-label="Model price revision JSON"
        value={raw}
        onChange={(e) => setRaw(e.target.value)}
      />
      <Button
        onClick={() => {
          try {
            api("/api/admin/models", "POST", JSON.parse(raw))
              .then(load)
              .catch(fail);
          } catch (e) {
            fail(e);
          }
        }}
      >
        Publish price revision
      </Button>
      <Table
        columns={[
          "Alias",
          "Provider",
          "Enabled",
          "Price revision",
          "Input",
          "Output",
        ]}
        rows={mods.map((m) => [
          m.alias,
          m.provider_id,
          String(m.enabled),
          m.price_revision,
          usd(m.customer_input),
          usd(m.customer_output),
        ])}
      />
      <AdminAccounting
        fail={fail}
        refreshed={async () => {
          await Promise.all([load(), refreshed()]);
        }}
      />
      <h3>Reconciliation</h3>
      <p>
        Resolve only using independently reviewed usage evidence. A zero-token
        settlement needs evidence that the provider did not bill.
      </p>
      <Table
        columns={["Request", "User", "Reserved", "Receipt"]}
        rows={recs.map((r) => [
          r.id,
          r.user_id,
          usd(r.reserved),
          r.receipt ?? "—",
        ])}
      />
      <form
        className="inline"
        onSubmit={(e) => {
          e.preventDefault();
          if (!confirm("Finalize this request with the reviewed usage?"))
            return;
          api(`/api/admin/reconciliation/${recId}`, "POST", {
            input_tokens: Number(recInput),
            output_tokens: Number(recOutput),
            reason: recReason,
            evidence_ref: evidence,
          })
            .then(() => Promise.all([load(), refreshed()]))
            .catch(fail);
        }}
      >
        <select
          required
          value={recId}
          onChange={(e) => setRecId(e.target.value)}
        >
          <option value="">Choose request</option>
          {recs.map((r) => (
            <option key={r.id}>{r.id}</option>
          ))}
        </select>
        <input
          required
          type="number"
          min="0"
          value={recInput}
          onChange={(e) => setRecInput(e.target.value)}
          aria-label="Input tokens"
        />
        <input
          required
          type="number"
          min="0"
          value={recOutput}
          onChange={(e) => setRecOutput(e.target.value)}
          aria-label="Output tokens"
        />
        <input
          required
          placeholder="Reason"
          value={recReason}
          onChange={(e) => setRecReason(e.target.value)}
        />
        <input
          required
          placeholder="Evidence reference"
          value={evidence}
          onChange={(e) => setEvidence(e.target.value)}
        />
        <button>Settle</button>
      </form>
    </details></>
  );
}
