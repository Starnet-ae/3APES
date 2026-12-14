# PAP / full catalog / existing CVM — operator runbook

Decision date: 2026-12-11. No direct provider fallback, no fixed list of model IDs, and no new CVM required. This is an acceptance candidate; production remains blocked. Actual Phala account access, existing VM details, and provider evidence were not available during authoring.

## What “all models” means

The catalog is retrieved on demand via verified local PAP at `127.0.0.1:4180/v1/models?tee=true&zdr=true`. No unverified endpoint fallback. Every returned entry appears in website Models; entries with explicit non-chat capability are catalog-only. Unknown capability is not assumed to be chat. Developer `/v1/models` exposes only approved enabled chat models. Chat, image/audio generation, embeddings and transcription have different metering semantics; non-chat execution is not part of the agreed launch API. Multimodal input is also not implemented by the text-only request validator. No model count or prices are hardcoded or guessed.

The refresh is transactional. Removed entries are marked absent; failures roll back and do not renew freshness. Inference checks the current snapshot and signed fingerprint, with an on-demand refresh at most five minutes after the previous successful observation. The server checks again before dispatch. This is not a guarantee that prices cannot change during an in-flight request; the signed metering contract must guarantee the billed ceiling and accepted rate. Full metadata hashes deliberately suspend models even after harmless catalog drift. There is no periodic discovery heartbeat.

## Start with a read-only preflight on the existing guest

Run from your authorized CVM shell (or its operator console):

```sh
docker ps --format '{{.Names}}'
bash scripts/existing_cvm_preflight.sh CURRENT_ROUTER_CONTAINER
```

Share only the selected non-secret output if help is needed. Do not share `docker inspect` unfiltered, `.env`, provider credentials, private keys, SQLite files, passwords or chat data. Check the running deployment's actual image digest, schema migration history, TDX quote, volume ownership and ingress setup. The original MVP may have a schema different from this candidate, so do not assume migration compatibility. Take a controlled local copy for migration/rollback tests; no new automated external backup policy has been introduced.

Build the hardware image as in README with reviewed PAP binary and offline signer public key. Current PAP source/docs: https://github.com/Dstack-TEE/private-ai-gateway/blob/main/apps/desktop/docs/cli.md and https://github.com/Dstack-TEE/private-ai-gateway/blob/main/docs/quickstart.md. Pin exact release and digest; PAP's receipt control port is loopback only. PAP may retry once after a TLS identity rotation refused the first connection; 3apes does not retry inference POSTs. Use fixed session pins; do not silently re-derive pins and retry provider requests. The signed policy must approve the measured production OS, compose and key custody, not just a self-asserted image digest.

Use a separate Docker Compose project and new disposable volume on the same CVM. This avoids replacing the running router or accidentally starting two writers on its DB. The existing guest's approved deployment process must measure this candidate compose and image; a Docker container started arbitrarily inside the VM is not proof of measured workload identity. The operator needs an isolated test ingress for the verified browser flow, with origin and signer settings reviewed; don't replace the public domain until approved.

```sh
# Example name; first verify it does not exist and is not mounted by any current container.
docker volume create 3apes_v3_acceptance_data
# Set ACCEPTANCE_VOLUME=3apes_v3_acceptance_data and the other required
# public paths/digest/test admin variables in a local operator env file.
docker compose -p 3apes-v3-acceptance --env-file /path/to/acceptance.env \
  -f deploy/compose.existing-cvm.yaml config --quiet
# Only after reviewed measurements, guest-only secrets, and signed release files:
docker compose -p 3apes-v3-acceptance --env-file /path/to/acceptance.env \
  -f deploy/compose.existing-cvm.yaml up -d
```

`LIVE_PROVIDER=false` is the safe initial value. `LIVE_PROVIDER=true` requires the hardware image with PAP and a signed current provider policy. Developer TLS remains off. No host port is published. The operator must validate dstack socket access and sealed data/secret permissions for UID 10001. Guest release mounts contain public evidence only; guest secrets must be provisioned through the real approved KMS mechanism (not a host-side plaintext secret directory). A volume is not a backup.

## Provider policy v2

Use an offline Ed25519 signer; the same pinned release public key verifies this policy. The following schema is descriptive, not an actual approval. No sample trust hashes or rates are supplied. Top-level fields:

| Field | Meaning |
|---|---|
| `protocol` | `3apes-provider-policy-v2` |
| `not_before`, `not_after` | Unix seconds, current signed window |
| `compose_hash` | Independently reviewed gateway compose hash, 64 lowercase hex |
| `app_id` | Measured gateway app id, 40 lowercase hex without 0x |
| `kms_root` | Approved compressed KMS root key, 66 lowercase hex |
| `session_ids` | Exact approved session IDs, 64 lowercase hex; union of approved model subsets |
| `models` | Object keyed by exact Phala model ID; empty for discovery-only |

Each model entry must contain `capability` (`chat`), `input_ceiling`, `output_ceiling`, `provider_input`, `provider_output` (integer nanodollars per million tokens), `evidence_ref`, `all_billable_units_covered` (true only after review), `catalog_sha256` (copy exact fingerprint from admin export, do not reserialize in another language), and `session_ids` (nonempty approved subset of the global pins). A discovery-only policy can use empty model and session sets, but still requires reviewed gateway anchors. No route can execute in discovery-only mode. V1 policies are rejected because they do not bind the per-model session or metadata.

To populate real approvals, gather catalog export from Admin → All confidential provider models, then inspect upstream evidence using `pap sessions` under the same gateway policy and independently audit each session's actual provider-specific hardware, software and GPU evidence. The provider's ACI specification does not define billing; independently establish maximum input and output billed units, all extra/cached/reasoning/tool charges, exact rate, parameter enforcement, usage counters and receipt binding. Do not mechanically approve everything in the export. Sign only reviewed entries; keep unsupported models visible but unavailable. Phala catalog metadata and provider flags do not establish enforcement or hardware verification.

```sh
python3 scripts/provider_policy.py validate provider-policy.json
# Run only offline with the actual reviewed policy and protected signer:
python3 scripts/provider_policy.py sign provider-policy.json --key offline.pem \
  --signature provider-policy.sig --confirm-reviewed
python3 scripts/provider_policy.py verify provider-policy.json --key release-public.pem \
  --signature provider-policy.sig
```

Deliver both public files atomically to the approved guest release location and restart the isolated candidate. Policy is loaded at startup. Do not put signer private key in VM or CI. Admin → Activate all newly approved chat models asks for explicit markup (basis points; 100 = 1%), creates immutable first revisions in one SQL transaction, and preserves existing pricing/disabled rows. Use the existing per-model publish interface for explicit price changes or fixed overrides. Catalog fingerprint mismatches require a newly signed policy. No default markup selected on the user's behalf.

## Actual acceptance still required

- Real PAP executable CLI/receipt JSON schema and session evidence; full Rust build and browser DCAP/HPKE interoperability.
- Actual model limits and accounting, missing usage, price drift, concurrency, cancellation and live receipt verification with synthetic data. ACI receipt integrity is not proof of billed amounts.
- Real guest secret release, sealed volume, TLS ingress, revocation, measured deployment and safe migration from the exact old database. Release approval must remain independent and offline.
- Model metadata and supported API params need real provider fixtures. Unknown capability, non-token billing and unsupported modalities must not be enabled by guessing. Production startup remains hard-blocked until all release criteria are implemented and verified.
