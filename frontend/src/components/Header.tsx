import { useEffect, useState } from "react";
import { SECURE, localTrust } from "../api";
import type { Workspace } from "../hooks/useWorkspace";
type Props = Pick<
  Workspace,
  "page" | "model" | "models" | "pending" | "loadModels" | "fail" | "setModel"
>;
export default function Header({
  page,
  model,
  models,
  pending,
  loadModels,
  fail,
  setModel,
}: Props) {
  const [verified, setVerified] = useState(() => localTrust().verified_router);
  useEffect(() => {
    const timer = setInterval(
      () => setVerified(localTrust().verified_router),
      1000,
    );
    return () => clearInterval(timer);
  }, []);
  const modelSelect = (
    <select
      aria-label="Choose model"
      value={model}
      onFocus={() => loadModels().catch(fail)}
      onChange={(e) => setModel(e.target.value)}
      disabled={pending}
    >
      <option value="">Select model</option>
      {models
        .filter((m) => m.enabled && m.capability === "chat")
        .map((m) => (
          <option key={m.id} value={m.id}>
            {m.name}
          </option>
        ))}
    </select>
  );
  return (
    <header>
      <h2>{page}</h2>
      {page === "Chat" && modelSelect}
      <span className="status">
        {SECURE
          ? verified
            ? "Router verified"
            : "Verification required"
          : "Local development"}
      </span>
    </header>
  );
}
