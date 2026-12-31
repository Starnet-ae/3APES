// The browser verifies the signed release and hardware quote locally. Never trust a server flag.
import { getCollateralAndVerify } from "@phala/dcap-qvl";
export const te = new TextEncoder();
export const td = new TextDecoder("utf-8", { fatal: true });
export const hex = (a: ArrayBuffer | Uint8Array) =>
  Array.from(a instanceof Uint8Array ? a : new Uint8Array(a), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
export function unhex(s: unknown, n?: number): Uint8Array {
  if (
    typeof s !== "string" ||
    s.length % 2 !== 0 ||
    !/^[0-9a-f]*$/.test(s) ||
    (n !== undefined && s.length !== n * 2)
  )
    throw new Error("Invalid evidence encoding");
  return Uint8Array.from(s.match(/../g) || [], (v) => parseInt(v, 16));
}
export const cat = (...a: Uint8Array[]) => {
  const b = new Uint8Array(a.reduce((n, x) => n + x.length, 0));
  let i = 0;
  for (const x of a) {
    b.set(x, i);
    i += x.length;
  }
  return b;
};
export interface Manifest {
  protocol: "3apes-release-v2";
  freshness_key: string;
  provider_policy_sha256: string;
  allow_signup: boolean;
  allow_api: boolean;
  wireHash: string;
  image_digest: string;
  mrtd: string;
  rtmr0: string;
  rtmr1: string;
  rtmr2: string;
  rtmr3: string;
  not_before: number;
  not_after: number;
  debug_allowed: false;
  tcb_status: "UpToDate";
  revocation_epoch: number;
}
export interface Evidence {
  channel: string;
  server_key: string;
  quote: string;
  manifest: string;
  signature: string;
  expires: number;
}
export const uuid = (s: unknown): s is string =>
  typeof s === "string" &&
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(s);
export async function verifyEvidence(
  e: Evidence,
  challenge: Uint8Array,
  pinnedSigner: Uint8Array,
  minEpoch: number,
): Promise<Manifest> {
  if (
    !uuid(e.channel) ||
    challenge.length !== 32 ||
    pinnedSigner.length !== 44 ||
    !Number.isSafeInteger(e.expires) ||
    typeof e.quote !== "string" ||
    e.quote.length > 131072 ||
    typeof e.manifest !== "string" ||
    e.manifest.length > 65536
  )
    throw new Error("Bad evidence sizes");
  const wireQuote = unhex(e.quote),
    manifest = unhex(e.manifest),
    signature = unhex(e.signature, 64),
    serverKey = unhex(e.server_key, 32);
  const signer = await crypto.subtle.importKey(
    "spki",
    pinnedSigner,
    { name: "Ed25519" },
    false,
    ["verify"],
  );
  if (!(await crypto.subtle.verify("Ed25519", signer, signature, manifest)))
    throw new Error("Release signature invalid");
  const m = JSON.parse(td.decode(manifest)) as Manifest;
  const now = Math.floor(Date.now() / 1000);
  if (
    m.protocol !== "3apes-release-v2" ||
    !/^[0-9a-f]{64}$/.test(m.freshness_key) ||
    !/^[0-9a-f]{64}$/.test(m.provider_policy_sha256) ||
    m.freshness_key === hex(pinnedSigner.slice(-32)) ||
    typeof m.allow_signup !== "boolean" ||
    typeof m.allow_api !== "boolean" ||
    m.not_after - m.not_before > 31 * 86400 ||
    m.revocation_epoch < 4 ||
    m.debug_allowed !== false ||
    m.tcb_status !== "UpToDate" ||
    !Number.isSafeInteger(m.not_before) ||
    !Number.isSafeInteger(m.not_after) ||
    now < m.not_before ||
    now >= m.not_after ||
    !Number.isSafeInteger(m.revocation_epoch) ||
    m.revocation_epoch < minEpoch ||
    !/^sha256:[0-9a-f]{64}$/.test(m.image_digest) ||
    e.expires <= now ||
    e.expires > Math.min(m.not_after, now + 86400 + 60)
  )
    throw new Error("Expired or unapproved release");
  if (wireQuote.length < 636) throw new Error("Quote too short");
  const v = new DataView(
    wireQuote.buffer,
    wireQuote.byteOffset,
    wireQuote.byteLength,
  );
  if (
    v.getUint16(0, true) !== 4 ||
    v.getUint16(2, true) !== 2 ||
    v.getUint32(4, true) !== 0x81
  )
    throw new Error("Unsupported TDX quote format");
  // This dstack deployment returned a 4940-byte quote in a 5010-byte
  // buffer. Permit only that exact zero-filled suffix or exact framing.
  const size = 636 + v.getUint32(632, true);
  if (
    size !== wireQuote.length &&
    !(
      size === 4940 &&
      wireQuote.length === 5010 &&
      wireQuote.subarray(size).every((byte) => byte === 0)
    )
  )
    throw new Error("Invalid TDX quote length or padding");
  const quote = wireQuote.slice(0, size);
  // The dependency verifies the Intel trust chain, signatures and revocation collateral. Only UpToDate accepted.
  const report = await getCollateralAndVerify(quote);
  if (report.status !== "UpToDate")
    throw new Error("TDX security status not current");
  const b = quote.subarray(48, 632);
  if ((b[120] & 1) !== 0) throw new Error("Debug-enabled TDX rejected");
  for (const [k, offset] of [
    ["mrtd", 136],
    ["rtmr0", 328],
    ["rtmr1", 376],
    ["rtmr2", 424],
    ["rtmr3", 472],
  ] as const) {
    if (
      !/^[0-9a-f]{96}$/.test(m[k]) ||
      hex(b.subarray(offset, offset + 48)) !== m[k]
    )
      throw new Error("Unapproved workload measurement");
  }
  const digest = new Uint8Array(
    await crypto.subtle.digest("SHA-256", manifest),
  );
  const binding = await crypto.subtle.digest(
    "SHA-512",
    cat(
      te.encode("3apes/quote/v2\0"),
      challenge,
      serverKey,
      te.encode(e.channel),
      digest,
    ),
  );
  if (hex(binding) !== hex(b.subarray(520, 584)))
    throw new Error("Quote/key/challenge/manifest binding failed");
  return { ...m, wireHash: hex(digest) };
}

// Independent signed revocation document, delivered with the pinned frontend trust root.
export async function verifyRevocations(
  m: Manifest,
  pinnedSigner: Uint8Array,
  minEpoch: number,
) {
  const res = await fetch("/.well-known/3apes-revocations.json", {
    cache: "no-store",
    redirect: "error",
    credentials: "omit",
  });
  if (!res.ok) throw new Error("Revocation document unavailable");
  const raw = await res.text();
  if (raw.length > 262144) throw new Error("Revocation document too large");
  const e = JSON.parse(raw);
  const payload = unhex(e.payload_hex),
    sig = unhex(e.signature_hex, 64);
  const signer = await crypto.subtle.importKey(
    "spki",
    pinnedSigner,
    { name: "Ed25519" },
    false,
    ["verify"],
  );
  const now = Math.floor(Date.now() / 1000);
  const key = "3apes.revocation.high." + hex(pinnedSigner);
  const high = Number(localStorage.getItem(key) || "0");
  if (
    !Number.isSafeInteger(high) ||
    m.revocation_epoch < Math.max(high, minEpoch) ||
    now < m.not_before ||
    now >= m.not_after
  )
    throw new Error("Expired or superseded release");
  if (await crypto.subtle.verify("Ed25519", signer, sig, payload)) {
    const r = JSON.parse(td.decode(payload));
    if (
      r.protocol === "3apes-revocations-v1" &&
      Number.isSafeInteger(r.epoch) &&
      r.epoch > m.revocation_epoch &&
      Number.isSafeInteger(r.not_before) &&
      Number.isSafeInteger(r.not_after) &&
      r.not_before <= now &&
      r.not_after > r.not_before &&
      r.not_after - r.not_before <= 86400
    )
      localStorage.setItem(key, String(r.epoch));
    throw new Error("Release freshness suspended");
  }
  const refresh = await crypto.subtle.importKey(
    "raw",
    unhex(m.freshness_key, 32),
    "Ed25519",
    false,
    ["verify"],
  );
  if (!(await crypto.subtle.verify("Ed25519", refresh, sig, payload)))
    throw new Error("Invalid freshness signature");
  const slot = Math.floor(now / 900) * 900;
  for (const start of [slot, slot - 900]) {
    const expected = te.encode(
      ["3apes-freshness-v1", m.wireHash, String(start)].join("\n"),
    );
    if (hex(expected) === hex(payload)) {
      const floor = Number(localStorage.getItem(key) || "0");
      if (!Number.isSafeInteger(floor) || floor > m.revocation_epoch)
        throw new Error("Superseded release");
      localStorage.setItem(key, String(m.revocation_epoch));
      return Math.min(m.not_after, start + 1800);
    }
  }
  throw new Error("Expired freshness response or different release");
}
