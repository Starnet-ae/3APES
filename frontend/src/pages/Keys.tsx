import { useEffect, useState } from "react";
import { api } from "../api";
import Button from "../components/Button";
import Table from "../components/Table";

export default function Keys({ fail }: { fail: (e: unknown) => void }) {
  const [rows, setRows] = useState<any[]>([]),
    [name, setName] = useState(""),
    [days, setDays] = useState(""),
    [secret, setSecret] = useState("");
  const load = () => api<any[]>("/api/keys").then(setRows);
  useEffect(() => {
    load().catch(fail);
  }, []);
  return (
    <>
      <h3>Developer credentials</h3>
      <p>
        API keys can access inference, models and usage only. They cannot access
        chats or management.
      </p>
      <form
        className="inline"
        onSubmit={(e) => {
          e.preventDefault();
          setSecret("");
          api("/api/keys", "POST", {
            name,
            expires_days: days ? Number(days) : null,
          })
            .then((v) => {
              setSecret(v.key);
              setName("");
              return load();
            })
            .catch(fail);
        }}
      >
        <input
          required
          placeholder="Key name"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <input
          type="number"
          min="1"
          max="365"
          placeholder="Expiry days (optional)"
          value={days}
          onChange={(e) => setDays(e.target.value)}
        />
        <button className="primary">Create key</button>
      </form>
      {secret && (
        <div className="notice">
          <p>Copy now. This key cannot be shown again.</p>
          <code className="wrap">{secret}</code>
          <Button
            onClick={() => navigator.clipboard.writeText(secret).catch(fail)}
          >
            Copy
          </Button>
          <Button onClick={() => setSecret("")}>Hide</Button>
        </div>
      )}
      <Table
        columns={["Name", "Prefix", "Expires", "Status", "Action"]}
        rows={rows.map((r) => [
          r.name,
          r.prefix,
          r.expires ? new Date(r.expires * 1000).toLocaleDateString() : "Never",
          r.revoked_at
            ? "Revoked"
            : r.expires && r.expires < Date.now() / 1000
              ? "Expired"
              : "Active",
          <Button
            disabled={!!r.revoked_at}
            onClick={() =>
              api(`/api/keys/${r.id}`, "DELETE").then(load).catch(fail)
            }
          >
            Revoke
          </Button>,
        ])}
      />
    </>
  );
}
