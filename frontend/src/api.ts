import { SECURE, secureRequest, localTrust } from "./secure";
export { SECURE, localTrust };
export const BASE = (
  import.meta.env.VITE_API_URL ||
  (SECURE ? "https://api.3apes.ai" : "http://localhost:8080")
).replace(/\/$/, "");
if (!SECURE && !["localhost", "127.0.0.1"].includes(new URL(BASE).hostname))
  throw new Error("Unencrypted development mode requires loopback API");
let session = ""; // Memory only. Refresh signs out in development.
export const setToken = (t: string) => {
  if (!SECURE) session = t || "";
};
export async function api<T = any>(
  path: string,
  method = "GET",
  body?: unknown,
): Promise<T> {
  const res =
    SECURE && path !== "/api/security/status"
      ? await secureRequest(
          BASE,
          path,
          method,
          body,
          undefined,
          path === "/api/playground" && method === "POST"
            ? crypto.randomUUID()
            : undefined,
        )
      : await fetch(BASE + path, {
          method,
          cache: "no-store",
          headers: {
            ...(session ? { Authorization: `Bearer ${session}` } : {}),
            ...(body !== undefined
              ? { "Content-Type": "application/json" }
              : {}),
          },
          ...(body !== undefined ? { body: JSON.stringify(body) } : {}),
        });
  let data;
  try {
    data = await res.json();
  } catch (e) {
    if (SECURE) throw e;
    data = { error: { message: `HTTP ${res.status}` } };
  }
  if (!res.ok) throw new Error(data?.error?.message || `HTTP ${res.status}`);
  return data as T;
}
export async function stream(
  path: string,
  body: unknown,
  onChunk: (v: any) => void,
  signal: AbortSignal,
) {
  const res = SECURE
    ? await secureRequest(BASE, path, "POST", body, signal, crypto.randomUUID())
    : await fetch(BASE + path, {
        method: "POST",
        headers: {
          Authorization: `Bearer ${session}`,
          "Content-Type": "application/json",
          "Idempotency-Key": crypto.randomUUID(),
        },
        body: JSON.stringify(body),
        signal,
        cache: "no-store",
      });
  if (!res.ok) {
    const v = await res.json().catch(() => null);
    throw new Error(v?.error?.message || `HTTP ${res.status}`);
  }
  if (!res.body) throw new Error("No stream");
  const reader = res.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let buf = "",
    data: string[] = [],
    done = false;
  const line = (s: string) => {
    if (s.endsWith("\r")) s = s.slice(0, -1);
    if (s === "") {
      if (data.length) {
        const p = data.join("\n");
        data = [];
        if (done) throw new Error("Unexpected frame after terminal");
        if (p === "[DONE]") {
          done = true;
          return;
        }
        const v = JSON.parse(p);
        if (v.error) throw new Error(v.error.message || "Inference failed");
        onChunk(v);
      }
    } else if (s.startsWith("data:")) {
      data.push(s.slice(5).replace(/^ /, ""));
      if (data.reduce((n, x) => n + x.length, 0) > 2097152)
        throw new Error("Oversized frame");
    }
  };
  try {
    for (;;) {
      const r = await reader.read();
      if (r.done) {
        buf += decoder.decode();
        break;
      }
      buf += decoder.decode(r.value, { stream: true });
      if (buf.length > 2097152) throw new Error("Oversized stream");
      let n;
      while ((n = buf.indexOf("\n")) >= 0) {
        line(buf.slice(0, n));
        buf = buf.slice(n + 1);
      }
    }
    if (buf.length || data.length || !done)
      throw new Error("Incomplete stream; check usage and saved messages.");
  } finally {
    await reader.cancel().catch(() => {});
    reader.releaseLock();
  }
}
export const usd = (v: number | null | undefined) =>
  v == null
    ? "—"
    : `$${(v / 1e9).toFixed(6).replace(/0+$/, "").replace(/\.$/, "")}`;
