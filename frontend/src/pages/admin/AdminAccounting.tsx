import { useEffect, useState } from "react";
import { api } from "../../api";
import Button from "../../components/Button";
import Table from "../../components/Table";

export default function AdminAccounting({
  fail,
  refreshed,
}: {
  fail: (e: unknown) => void;
  refreshed: () => Promise<void>;
}) {
  const [health, setHealth] = useState<any>(null),
    [incidents, setIncidents] = useState<any[]>([]),
    [raw, setRaw] = useState(""),
    [incident, setIncident] = useState(""),
    [evidence, setEvidence] = useState("");
  const load = async () => {
    await Promise.all([
      api("/api/admin/health").then(setHealth),
      api<any[]>("/api/admin/incidents").then(setIncidents),
    ]);
  };
  useEffect(() => {
    load().catch(fail);
  }, []);
  return (
    <>
      <h3>Accounting controls and metering incidents</h3>
      <Button onClick={() => load().catch(fail)}>Refresh controls</Button>
      {health && <pre>{JSON.stringify(health, null, 2)}</pre>}
      <p>
        Append a compensating refund or correction; historical entries are never
        modified. Amounts are integer nanodollars. Refunds require the original
        execution ID.
      </p>
      <Button
        onClick={() =>
          setRaw(
            JSON.stringify(
              {
                user_id: "",
                kind: "refund",
                amount: 1000000,
                reason: "",
                reference: "",
                evidence_ref: "",
                execution_id: "",
              },
              null,
              2,
            ),
          )
        }
      >
        Load adjustment example
      </Button>
      <textarea
        className="codebox"
        value={raw}
        aria-label="Adjustment JSON"
        onChange={(e) => setRaw(e.target.value)}
      />
      <Button
        onClick={() => {
          if (!confirm("Append this financial adjustment?")) return;
          try {
            api("/api/admin/adjustments", "POST", JSON.parse(raw))
              .then(async () => {
                await Promise.all([load(), refreshed()]);
                setRaw("");
              })
              .catch(fail);
          } catch (e) {
            fail(e);
          }
        }}
      >
        Apply adjustment
      </Button>
      <Table
        columns={[
          "Incident",
          "Execution",
          "Model",
          "Input",
          "Output",
          "Status",
        ]}
        rows={incidents.map((i) => [
          i.id,
          i.execution_id,
          i.model,
          i.observed_input,
          i.observed_output,
          i.cleared_at ? "Cleared" : "Open",
        ])}
      />
      <form
        className="inline"
        onSubmit={(e) => {
          e.preventDefault();
          if (
            !confirm(
              "Confirm that approved metering policy and evidence were independently reviewed?",
            )
          )
            return;
          api(`/api/admin/incidents/${incident}`, "POST", {
            evidence_ref: evidence,
          })
            .then(load)
            .catch(fail);
        }}
      >
        <select
          value={incident}
          required
          onChange={(e) => setIncident(e.target.value)}
        >
          <option value="">Select incident</option>
          {incidents
            .filter((i) => !i.cleared_at)
            .map((i) => (
              <option key={i.id} value={i.id}>
                {i.id}
              </option>
            ))}
        </select>
        <input
          required
          value={evidence}
          onChange={(e) => setEvidence(e.target.value)}
          placeholder="Evidence reference"
        />
        <button>Clear incident</button>
      </form>
    </>
  );
}
