import { useState } from "react";
import { api } from "../../api";
import Button from "../../components/Button";
import Table from "../../components/Table";

export default function CatalogAdmin({
  fail,
  refreshed,
}: {
  fail: (e: unknown) => void;
  refreshed: () => Promise<void>;
}) {
  const [catalog, setCatalog] = useState<any[]>([]),
    [markup, setMarkup] = useState(""),
    [busy, setBusy] = useState(false),
    [result, setResult] = useState<any[]>([]);
  const refresh = async () => {
    setCatalog(await api<any[]>("/api/admin/catalog"));
  };
  return (
    <>
      <h3>All confidential provider models</h3>
      <p>
        Discovery does not authorize inference. Compare fingerprints and review
        metering and session evidence offline before signing a provider policy.
        Existing price revisions and disabled models are preserved.
      </p>
      <Button disabled={busy} onClick={() => refresh().catch(fail)}>
        Refresh full catalog
      </Button>
      <Table
        columns={["Provider ID", "Alias", "Present", "Policy", "Fingerprint"]}
        rows={catalog.map((m) => [
          m.provider_id,
          m.alias,
          m.present ? "Yes" : "No",
          m.approved ? "Approved" : "Review required",
          <code>{m.fingerprint}</code>,
        ])}
      />
      <Button
        disabled={!catalog.length}
        onClick={() => {
          const u = URL.createObjectURL(
            new Blob([JSON.stringify(catalog, null, 2)], {
              type: "application/json",
            }),
          );
          const a = document.createElement("a");
          a.href = u;
          a.download = "3apes-catalog-review.json";
          a.click();
          setTimeout(() => URL.revokeObjectURL(u), 1000);
        }}
      >
        Export catalog review JSON
      </Button>
      <form
        className="inline"
        onSubmit={async (e) => {
          e.preventDefault();
          const n = Number(markup);
          if (
            markup.trim() === "" ||
            !Number.isInteger(n) ||
            n < 0 ||
            n > 100000
          ) {
            fail("Enter explicit markup in basis points");
            return;
          }
          if (
            !confirm(
              `Activate newly signed and approved chat models with ${n / 100}% markup? Existing models will not change.`,
            )
          )
            return;
          setBusy(true);
          try {
            const v = await api<{ data: any[] }>(
              "/api/admin/catalog/activate",
              "POST",
              {
                markup_bps: n,
                confirmation: "activate-new-approved-chat-models",
              },
            );
            setResult(v.data);
            await Promise.all([refresh(), refreshed()]);
          } catch (e) {
            fail(e);
          } finally {
            setBusy(false);
          }
        }}
      >
        <input
          type="number"
          min="0"
          max="100000"
          step="1"
          value={markup}
          onChange={(e) => setMarkup(e.target.value)}
          required
          placeholder="Markup bps (100 = 1%)"
        />
        <button className="primary" disabled={busy}>
          Activate all newly approved chat models
        </button>
      </form>
      {result.length > 0 && (
        <Table
          columns={["Alias", "Outcome"]}
          rows={result.map((m) => [m.id, m.status])}
        />
      )}
    </>
  );
}
