import { BASE } from "../api";

export default function Docs() {
  return (
    <>
      <h3>OpenAI-compatible developer API</h3>
      <p>
        Use an API key generated in your account and an enabled model alias.
        This build supports text and tool-call transport; use the TLS endpoint
        inside the approved TDX workload.
      </p>
      <pre>{`from openai import OpenAI\nclient = OpenAI(base_url="${BASE}/v1", api_key="YOUR_3APES_KEY")\nmodels = client.models.list()\nresponse = client.chat.completions.create(\n    model=models.data[0].id,\n    messages=[{"role":"user","content":"Hello"}],\n    max_tokens=128,\n)\nprint(response.choices[0].message.content)`}</pre>
      <p>
        Endpoints: GET /v1/models, POST /v1/chat/completions, GET /v1/usage. Add
        an Idempotency-Key header to prevent duplicate execution.
      </p>
      <p>
        Incomplete or unbilled requests may hold credits until reconciliation.
        No automatic provider retries.
      </p>
    </>
  );
}
