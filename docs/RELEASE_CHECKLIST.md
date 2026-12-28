# Manual release acceptance

- [ ] Review source diff against actual GitHub checkout; never overwrite main or a live DB.
- [ ] Generate/review Cargo.lock and package-lock.json; run build, full tests, audits and manual UI flows; pin reviewed dependencies and action/image versions. Test additive migration and rollback on disposable copies.
- [ ] Select exact dstack CVM version, upstream LLM IDs/routes, provider metering terms, PAP release and checksum. Review provider-specific attestation/receipts and contract tests.
- [ ] Generate offline Ed25519 signer; protect private key; pin DER public bytes in builds. Build candidate with reviewed PAP binary; pin immutable image digest and review CVM compose.
- [ ] Establish measured deployment, obtain real quote and verify it independently; approve exact MRTD/RTMRs and image digest. Sign release manifest and current revocation payload. Publish guest and frontend copies. Do not sign arbitrary measurements just because they came from the candidate server.
- [ ] Verify secret release only to approved guest and sealed SQLite storage, credential rotation overlap, revocation and measured in-guest TLS. Confirm no external logging/proxies seeing confidential payloads. Developer TLS disabled until explicitly validated.
- [ ] Validate browser local DCAP and collateral freshness, HPKE interoperability, session PoP, per-tab channels, replay, sequence, truncation, tampered manifest/quote/keys/frames, expired/revoked policy, restart and no plaintext fallback. Independent security review.
- [ ] Validate strict prepaid caps and billable counters, concurrent reservation, settlement and receipt binding, real stream/nonstream/tool-call deltas, provider errors/cancellation, unknown billing holds, admin reconciliation/refunds, crash/rollback, no API prompt persistence, metering suspension. Test with synthetic data and disposable credit.
- [ ] Review monitoring and incident process; verify no prompt or credential logging. Review accepted no-external-backup risk.
- [ ] Only after all blockers closed, independently review enabling production mode in a separately approved commit. This archive does not do so.
