//! Shared certificate validation for desktop-only network features.
//! Each client owns its own redirect, DNS, proxy and timeout policies.
use ureq::tls::TlsConfig;

pub(super) fn tls() -> TlsConfig {
    // Use the same provider on every target, including 32-bit x86. Keep
    // rustls' default protocols and WebPKI's certificate verification.
    #[expect(
        deprecated,
        reason = "ring lacks post-quantum key exchange, but supports all our targets"
    )]
    let provider = rustls::crypto::ring::default_provider();
    TlsConfig::builder()
        .unversioned_rustls_crypto_provider(provider.into())
        .build()
}
