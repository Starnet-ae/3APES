import {
  CipherSuite,
  DhkemX25519HkdfSha256,
  HkdfSha256,
  Aes256Gcm,
} from "@hpke/core";
import {
  verifyRevocations,
  verifyEvidence,
  hex,
  unhex,
  te,
  td,
  uuid,
  type Evidence,
  type Manifest,
} from "./attestation";
const suite = new CipherSuite({
  kem: new DhkemX25519HkdfSha256(),
  kdf: new HkdfSha256(),
  aead: new Aes256Gcm(),
});
const INFO = "3apes/hpke/request/v2";
const EXPORT = "3apes/hpke/response/aes256gcm/v2";
export const SECURE = import.meta.env.VITE_SECURE_CHANNEL !== "false";
type Channel = {
  id: string;
  key: Uint8Array;
  expires: number;
  manifest: Manifest;
  count: number;
  freshUntil: number;
};
let channel: Channel | null = null;
let establishing: Promise<Channel> | null = null;
let identity: Promise<CryptoKeyPair> | null = null;
function pin(): Uint8Array {
  const p = import.meta.env.VITE_RELEASE_SIGNER_HEX;
  if (typeof p !== "string" || !/^[0-9a-f]{88}$/.test(p))
    throw new Error(
      "No approved release signer configured. Confidential channel blocked.",
    );
  return unhex(p, 44);
}
export function localTrust() {
  return channel &&
    Math.min(channel.expires, channel.freshUntil) > Date.now() / 1000
    ? {
        verified_router: true,
        image_digest: channel.manifest.image_digest,
        expires: Math.min(channel.expires, channel.freshUntil),
        developer_api: channel.manifest.allow_api,
        revocation_epoch: channel.manifest.revocation_epoch,
      }
    : { verified_router: false };
}
async function establish(base: string): Promise<Channel> {
  if (
    channel &&
    channel.expires > Date.now() / 1000 + 10 &&
    channel.count < 8000
  )
    return channel;
  if (establishing) return establishing;
  establishing = (async () => {
    const signer = pin();
    const epoch = Number(import.meta.env.VITE_MIN_REVOCATION_EPOCH || "0");
    if (!Number.isSafeInteger(epoch) || epoch < 0)
      throw new Error("Invalid release policy");
    if (new URL(base).protocol !== "https:")
      throw new Error("Secure build requires HTTPS");
    const challenge = crypto.getRandomValues(new Uint8Array(32));
    const res = await fetch(`${base}/api/security/attest`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ challenge: hex(challenge) }),
      cache: "no-store",
      redirect: "error",
      credentials: "omit",
    });
    if (!res.ok) throw new Error("Attestation service unavailable");
    const evidence = (await res.json()) as Evidence;
    const manifest = await verifyEvidence(evidence, challenge, signer, epoch);
    const c = {
      id: evidence.channel,
      key: unhex(evidence.server_key, 32),
      expires: evidence.expires,
      manifest,
      count: 0,
      freshUntil: 0,
    };
    channel = c;
    return c;
  })();
  try {
    return await establishing;
  } finally {
    establishing = null;
  }
}
function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const r = indexedDB.open("3apes-browser-identity-v1", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("keys");
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(new Error("Browser key storage unavailable"));
    r.onblocked = () => reject(new Error("Browser key storage blocked"));
  });
}
async function getIdentity(): Promise<CryptoKeyPair> {
  if (identity) return identity;
  identity = (async () => {
    const db = await openDb();
    try {
      const generated = await crypto.subtle.generateKey(
        { name: "ECDSA", namedCurve: "P-256" },
        false,
        ["sign", "verify"],
      );
      return await new Promise<CryptoKeyPair>((resolve, reject) => {
        const tx = db.transaction("keys", "readwrite");
        const store = tx.objectStore("keys");
        const get = store.get("account-pop");
        let key: CryptoKeyPair;
        get.onsuccess = () => {
          key = get.result || generated;
          if (!get.result) store.put(key, "account-pop");
        };
        tx.oncomplete = () => {
          if (!key?.privateKey || key.privateKey.extractable || !key.publicKey)
            reject(new Error("Invalid browser key"));
          else resolve(key);
        };
        tx.onerror = () => reject(new Error("Browser key storage failed"));
        tx.onabort = () => reject(new Error("Browser key storage aborted"));
      });
    } finally {
      db.close();
    }
  })();
  try {
    return await identity;
  } catch (e) {
    identity = null;
    throw e;
  }
}
function nonce(n: number) {
  const a = new Uint8Array(12);
  new DataView(a.buffer).setBigUint64(4, BigInt(n), false);
  return a;
}
async function* decryptFrames(
  response: Response,
  key: CryptoKey,
  channelId: string,
  requestId: string,
): AsyncGenerator<{ kind: number; bytes: Uint8Array }> {
  if (!response.body) throw new Error("Encrypted response missing");
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let buf = "",
    seq = 0,
    terminal = false;
  try {
    for (;;) {
      const r = await reader.read();
      if (r.done) {
        buf += decoder.decode();
        break;
      }
      buf += decoder.decode(r.value, { stream: true });
      let n: number;
      while ((n = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, n);
        buf = buf.slice(n + 1);
        if (terminal || line.length > 140000 || !line)
          throw new Error("Unexpected encrypted frame");
        const f = JSON.parse(line);
        if (
          f.seq !== seq ||
          !Number.isSafeInteger(seq) ||
          seq >= Number.MAX_SAFE_INTEGER ||
          ![0, 1, 2, 3].includes(f.kind) ||
          (seq === 0 ? f.kind !== 0 : f.kind === 0)
        )
          throw new Error("Frame sequence invalid");
        const ct = unhex(f.ct);
        if (ct.length < 16 || ct.length > 65552)
          throw new Error("Encrypted frame length invalid");
        const aad = te.encode(
          `3apes/response/v2/${channelId}/${requestId}/${seq}/${f.kind}`,
        );
        const bytes = new Uint8Array(
          await crypto.subtle.decrypt(
            {
              name: "AES-GCM",
              iv: nonce(seq),
              additionalData: aad,
              tagLength: 128,
            },
            key,
            ct,
          ),
        );
        seq++;
        if (f.kind === 2) {
          if (bytes.length !== 0) throw new Error("Invalid terminal frame");
          terminal = true;
          continue;
        }
        if (f.kind === 3)
          throw new Error("Authenticated router stream failure");
        yield { kind: f.kind, bytes };
      }
      if (buf.length > 140000) throw new Error("Oversized encrypted frame");
    }
    if (buf || !terminal)
      throw new Error("Encrypted stream missing authenticated terminal frame");
  } finally {
    await reader.cancel().catch(() => {});
    reader.releaseLock();
  }
}
export async function secureRequest(
  base: string,
  path: string,
  method: string,
  body?: unknown,
  signal?: AbortSignal,
  idem?: string,
): Promise<Response> {
  if (
    !/^\/api\/[a-zA-Z0-9/_-]+$/.test(path) ||
    path.startsWith("/api/security/") ||
    path.includes("//") ||
    !["GET", "POST", "PATCH", "DELETE"].includes(method) ||
    (idem && !uuid(idem))
  )
    throw new Error("Unsupported protected request");
  const c = await establish(base);
  try {
    c.freshUntil = await verifyRevocations(
      c.manifest,
      pin(),
      Number(import.meta.env.VITE_MIN_REVOCATION_EPOCH || "0"),
    );
  } catch (e) {
    channel = null;
    throw e;
  }
  c.count++;
  const requestId = crypto.randomUUID();
  const keyPair = await getIdentity();
  const rawBody = body === undefined ? null : JSON.stringify(body);
  const hash = hex(
    await crypto.subtle.digest("SHA-256", te.encode(rawBody ?? "")),
  );
  const popMessage = te.encode(
    `3apes/pop/v2\n${c.id}\n${requestId}\n${method}\n${path}\n${idem ?? ""}\n${hash}`,
  );
  const pop_key = hex(await crypto.subtle.exportKey("raw", keyPair.publicKey));
  const pop_sig = hex(
    await crypto.subtle.sign(
      { name: "ECDSA", hash: "SHA-256" },
      keyPair.privateKey,
      popMessage,
    ),
  );
  const aad = te.encode(`${INFO}/${c.id}/${requestId}`);
  const recipientPublicKey = await suite.kem.deserializePublicKey(c.key);
  const ctx = await suite.createSenderContext({
    recipientPublicKey,
    info: aad,
  });
  const ct = await ctx.seal(
    te.encode(
      JSON.stringify({
        method,
        path,
        body: rawBody,
        idempotency_key: idem ?? null,
        pop_key,
        pop_sig,
      }),
    ),
    aad,
  );
  const exported = await ctx.export(te.encode(EXPORT), 32);
  const responseKey = await crypto.subtle.importKey(
    "raw",
    exported,
    { name: "AES-GCM" },
    false,
    ["decrypt"],
  );
  new Uint8Array(exported).fill(0);
  let response: Response;
  try {
    response = await fetch(base + "/api/security/request", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        channel: c.id,
        request_id: requestId,
        enc: hex(ctx.enc),
        ciphertext: hex(ct),
      }),
      credentials: "include",
      cache: "no-store",
      redirect: "error",
      signal,
    });
  } catch (e) {
    throw e;
  }
  if (!response.ok) {
    channel = null;
    throw new Error(
      "Secure request rejected. Retry only as a new operation after checking usage.",
    );
  }
  if (
    !response.headers.get("content-type")?.startsWith("application/x-ndjson")
  ) {
    channel = null;
    throw new Error("Unauthenticated router response rejected");
  }
  const frames = decryptFrames(response, responseKey, c.id, requestId);
  let first: IteratorResult<{ kind: number; bytes: Uint8Array }>;
  try {
    first = await frames.next();
  } catch (e) {
    channel = null;
    throw e;
  }
  if (first.done || first.value.kind !== 0) {
    await frames.return(undefined);
    throw new Error("Missing authenticated response metadata");
  }
  const meta = JSON.parse(td.decode(first.value.bytes));
  if (
    !Number.isInteger(meta.status) ||
    meta.status < 200 ||
    meta.status > 599 ||
    [204, 205, 304].includes(meta.status) ||
    typeof meta.content_type !== "string"
  ) {
    await frames.return(undefined);
    throw new Error("Invalid authenticated response metadata");
  }
  const stream = new ReadableStream<Uint8Array>({
    async pull(controller) {
      try {
        const next = await frames.next();
        if (next.done) controller.close();
        else if (next.value.kind === 1) controller.enqueue(next.value.bytes);
        else throw new Error("Unexpected authenticated response type");
      } catch (e) {
        channel = null;
        controller.error(e);
        await frames.return(undefined).catch(() => {});
      }
    },
    async cancel() {
      await frames.return(undefined).catch(() => {});
    },
  });
  return new Response(stream, {
    status: meta.status,
    headers: { "Content-Type": meta.content_type },
  });
}
