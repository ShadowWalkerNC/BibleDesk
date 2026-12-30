//! Exact unsigned release draft. No signing keys, downloads, or release upload.
use super::*;

pub(crate) struct PrivateManifestRequest<'a> {
    pub trusted_parent: &'a Path,
    pub public_key: &'a [u8; 32],
    pub channel: core::Channel,
    pub prior_version: &'a str,
    pub target_version: &'a str,
    pub profile_format: u32,
}

// Return the exact canonical JSON body for an independently controlled signer.
// An unsigned draft is NOT an update envelope. The host later requires a
// genuine Ed25519 envelope and independently approved digest.
#[allow(dead_code)]
pub(crate) fn draft_private_manifest(request: PrivateManifestRequest<'_>) -> io::Result<String> {
    files::directory(request.trusted_parent)?;
    let root = request.trusted_parent.join(format!("BD transaction {}", &hash(request.public_key)[..12]));
    files::directory(&root)?;
    let plan = Plan {
        protocol: 2, app_id: core::APP_ID.into(), platform: "windows-x64".into(),
        channel: request.channel.label().into(),
        from: request.prior_version.into(), to: request.target_version.into(),
        prior_format: request.profile_format, target_format: request.profile_format,
        installer: inspect(&root.join("setup.bin"))?,
        prior: scan(&root.join("installed"))?,
        proposed: scan(&root.join("proposed"))?,
    };
    let shape = Consent { approved_sha: "", public_key: request.public_key,
        channel: request.channel, prior_version: request.prior_version,
        profile_format: request.profile_format };
    plan.validate(&shape)?;
    let body = serde_json::to_string(&plan)?;
    // Enforce the verifier's envelope limit including JSON escaping and an
    // Ed25519 signature field of exactly 128 hex characters. No fake envelope
    // is returned or written.
    let size = serde_json::to_vec(&serde_json::json!({
        "manifest": body, "signature": "0".repeat(128),
    }))?.len();
    check(size as u64 <= core::MAX_MANIFEST)?;
    verify_source(&root, &plan)?;
    Ok(body)
}
