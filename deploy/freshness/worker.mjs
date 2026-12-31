// Mount ONLY on 3apes.ai/.well-known/3apes-revocations.json.
// No request data is signed. Offline release and provider keys never enter this service.
function hex(data) {
  return Array.from(new Uint8Array(data), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}
export default {
  async fetch(request, env) {
    const headers = {
      "Cache-Control": "no-store, max-age=0",
      "Content-Type": "application/json",
      "X-Content-Type-Options": "nosniff",
    };
    const stop = () => new Response("{}", { status: 503, headers });
    if (
      request.method !== "GET" ||
      request.url !== "https://3apes.ai/.well-known/3apes-revocations.json"
    )
      return new Response(null, { status: 404, headers });
    try {
      // An offline-signed higher epoch supersedes the configured release.
      if (env.SUPERSESSION) {
        const { payload_hex, signature_hex } = JSON.parse(env.SUPERSESSION);
        if (
          !/^[0-9a-f]{2,240000}$/.test(payload_hex) ||
          !/^[0-9a-f]{128}$/.test(signature_hex)
        )
          return stop();
        return Response.json({ payload_hex, signature_hex }, { headers });
      }
      const now = Math.floor(Date.now() / 1000);
      const digest = env.MANIFEST_SHA256;
      if (
        env.ACTIVE !== "yes" ||
        !/^[0-9a-f]{64}$/.test(digest) ||
        !Number.isSafeInteger(Number(env.END_UTC)) ||
        Number(env.END_UTC) <= now
      )
        return stop();
      const key = await crypto.subtle.importKey(
        "pkcs8",
        Uint8Array.from(atob(env.FRESHNESS_PKCS8), (c) => c.charCodeAt(0)),
        "Ed25519",
        false,
        ["sign"],
      );
      const payload = new TextEncoder().encode(
        ["3apes-freshness-v1", digest, String(now - (now % 900))].join("\n"),
      );
      const sig = await crypto.subtle.sign("Ed25519", key, payload);
      return Response.json(
        { payload_hex: hex(payload), signature_hex: hex(sig) },
        { headers },
      );
    } catch {
      return stop();
    }
  },
};
