import { usd } from "../api";
import Button from "../components/Button";
import type { Workspace } from "../hooks/useWorkspace";

type Props = Pick<Workspace, "models" | "loadModels" | "fail">;
export default function Models(props: Props) {
  const { models, loadModels, fail } = props;
  return (
    <>
      <p>
        Customer rates in USD per million tokens. Unreviewed models cannot be
        invoked.
      </p>
      <Button onClick={() => loadModels().catch(fail)}>Refresh catalog</Button>
      <div className="cards">
        {models.map((m) => (
          <div className="panel" key={m.id}>
            <h3>{m.name}</h3>
            <code>{m.id}</code>
            <p>
              {m.capability} ·{" "}
              {m.enabled
                ? "Enabled"
                : (m.status || "Unavailable").replaceAll("_", " ")}
            </p>
            <p>
              Input{" "}
              {m.customer_input == null
                ? "Not published"
                : usd(m.customer_input)}{" "}
              / output{" "}
              {m.customer_output == null
                ? "Not published"
                : usd(m.customer_output)}
            </p>
          </div>
        ))}
      </div>
    </>
  );
}
