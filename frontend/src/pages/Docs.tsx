import { BASE } from "../api";

export default function Docs() {
  return (
    <>
      <h3>OpenAI-compatible developer API</h3>
      <p>
        Use an API key generated in your account and an enabled model alias.
        Use synthetic text only. Keep your API key private. The API requires an approved TLS endpoint and an enabled model.
      </p>
      <pre>{`from openai import OpenAI\nclient = OpenAI(max_retries=0, base_url="${BASE}/v1", api_key="YOUR_3APES_KEY")\nmodels = client.models.list()\nresponse = client.chat.completions.create(\n    model=models.data[0].id,\n    messages=[{"role":"user","content":"Hello"}],\n    max_tokens=128,\n)\nprint(response.choices[0].message.content)`}</pre>
      <p>
        Endpoints: GET /v1/models, POST /v1/chat/completions, GET /v1/usage. Add
        an Idempotency-Key header to prevent duplicate execution.
      </p>
      <p>
        Responses are buffered until receipt verification. Ambiguous charges stay reserved until reconciliation.
        No automatic provider retries.
      </p>
    </>
  );
}
