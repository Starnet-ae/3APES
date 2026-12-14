import { useEffect, useState } from "react";
import { api, localTrust } from "../api";
import type { User } from "../types";

export default function Settings({
  user,
  fail,
}: {
  user: User;
  fail: (e: unknown) => void;
}) {
  const [status, setStatus] = useState<any>(null);
  useEffect(() => {
    api("/api/security/status").then(setStatus).catch(fail);
  }, []);
  return (
    <>
      <h3>Account</h3>
      <p>{user.email}</p>
      <h3>Security status</h3>
      <div className="notice">
        Local quote and release validation is required in secure mode. The
        production release gate is still closed. Do not send confidential
        information.
      </div>
      <pre>
        {JSON.stringify(
          {
            local_browser_verification: localTrust(),
            server_diagnostics: status,
          },
          null,
          2,
        )}
      </pre>
      <p>
        Secure website sessions use a proof-of-possession browser key and an
        HttpOnly cookie; development tokens are memory-only. API keys must be
        stored securely by developers.
      </p>
    </>
  );
}
