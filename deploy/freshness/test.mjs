import worker from "./worker.mjs";
import assert from "node:assert/strict";
import { generateKeyPairSync, createHash, verify, sign } from "node:crypto";
const { privateKey, publicKey } = generateKeyPairSync("ed25519");
const root = generateKeyPairSync("ed25519");
const now = Math.floor(Date.now() / 1000);
const url = "https://3apes.ai/.well-known/3apes-revocations.json";
const env = {
  MANIFEST_SHA256: createHash("sha256").update("release").digest("hex"),
  END_UTC: String(now + 3600),
  ACTIVE: "yes",
  FRESHNESS_PKCS8: privateKey
    .export({ type: "pkcs8", format: "der" })
    .toString("base64"),
};
const get = (cfg = env, u = url) => worker.fetch(new Request(u), cfg);
assert.equal((await get({ ...env, ACTIVE: "no" })).status, 503);
assert.equal((await get({ ...env, END_UTC: String(now) })).status, 503);
assert.equal((await get(env, url + "?sign=anything")).status, 404);
const good = await (await get()).json();
const data = Buffer.from(good.payload_hex, "hex");
assert.equal(
  data.toString(),
  ["3apes-freshness-v1", env.MANIFEST_SHA256, now - (now % 900)].join("\n"),
);
assert(verify(null, data, publicKey, Buffer.from(good.signature_hex, "hex")));
assert(
  !verify(null, data, root.publicKey, Buffer.from(good.signature_hex, "hex")),
);
console.log("Worker scope, stop, expiry and signature checks passed");
if (process.argv[2]) {
  const { verifyRevocations } = await import(process.argv[2]);
  const rootDer = new Uint8Array(
    root.publicKey.export({ type: "spki", format: "der" }),
  );
  const m = {
    wireHash: env.MANIFEST_SHA256,
    revocation_epoch: 5,
    not_before: now - 60,
    not_after: now + 3600,
    freshness_key: publicKey
      .export({ type: "spki", format: "der" })
      .toString("hex")
      .slice(-64),
  };
  const cache = new Map();
  Object.defineProperty(globalThis, "localStorage", {
    value: { getItem: (k) => cache.get(k), setItem: (k, v) => cache.set(k, v) },
  });
  globalThis.fetch = async () => Response.json(good);
  assert((await verifyRevocations(m, rootDer, 4)) > now);
  await assert.rejects(
    verifyRevocations({ ...m, wireHash: "f".repeat(64) }, rootDer, 4),
  );
  await assert.rejects(verifyRevocations(m, rootDer, 6));
  const payload = Buffer.from(
    JSON.stringify({
      protocol: "3apes-revocations-v1",
      epoch: 6,
      not_before: now - 60,
      not_after: now + 60,
      revoked_image_digests: [],
    }),
  );
  const override = JSON.stringify({
    payload_hex: payload.toString("hex"),
    signature_hex: sign(null, payload, root.privateKey).toString("hex"),
  });
  globalThis.fetch = () => get({ ...env, SUPERSESSION: override });
  await assert.rejects(verifyRevocations(m, rootDer, 4));
  globalThis.fetch = async () => Response.json(good);
  await assert.rejects(verifyRevocations(m, rootDer, 4));
  console.log("Browser signature, supersession and rollback checks passed");
}
