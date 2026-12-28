import { useEffect, useRef, useState } from "react";
import { api, stream } from "../api";
import type { Model } from "../types";
import Button from "../components/Button";

export default function Playground({
  models,
  fail,
  refreshed,
}: {
  models: Model[];
  fail: (e: unknown) => void;
  refreshed: () => Promise<void>;
}) {
  const [raw, setRaw] = useState(""),
    [output, setOutput] = useState(""),
    [busy, setBusy] = useState(false);
  const ctrl = useRef<AbortController | null>(null);
  useEffect(() => () => ctrl.current?.abort(), []);
  return (
    <>
      <h3>Stateless request playground</h3>
      <p>
        Requests use your shared wallet. Raw prompts and responses are not
        stored. Tool definitions are transported, not executed.
      </p>
      <Button
        onClick={() =>
          setRaw(
            JSON.stringify(
              {
                model: models.find((m) => m.enabled)?.id || "",
                messages: [{ role: "user", content: "Hello" }],
                max_tokens: 128,
                stream: true,
              },
              null,
              2,
            ),
          )
        }
      >
        Load example
      </Button>
      <textarea
        className="codebox"
        value={raw}
        onChange={(e) => setRaw(e.target.value)}
        aria-label="JSON request"
      />
      <div className="inline">
        <Button
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            setOutput("");
            try {
              const body = JSON.parse(raw);
              if (body.stream) {
                ctrl.current = new AbortController();
                await stream(
                  "/api/playground",
                  body,
                  (v) => setOutput((o) => o + JSON.stringify(v) + "\n"),
                  ctrl.current.signal,
                );
              } else {
                setOutput(
                  JSON.stringify(
                    await api("/api/playground", "POST", body),
                    null,
                    2,
                  ),
                );
              }
            } catch (e) {
              fail(e);
            } finally {
              setBusy(false);
              ctrl.current = null;
              refreshed().catch(fail);
            }
          }}
        >
          Run
        </Button>
        {busy && (
          <Button onClick={() => ctrl.current?.abort()}>Stop stream</Button>
        )}
      </div>
      <pre>{output}</pre>
    </>
  );
}
