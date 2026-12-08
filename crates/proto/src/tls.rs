//! TLS 설정과 지문 고정 / TLS configs and fingerprint pinning.
//!
//! 인증 기관 없이 자체 서명 인증서를 쓰고, 페어링 때 서로의 지문(SHA-256)을 저장한다.
//! 페어링 중에는 양쪽 화면에 같은 6자리 코드가 떠야 하며, 중간자가 끼면 코드가 달라진다.
//! No CA: self-signed certs whose SHA-256 fingerprints are pinned at pairing time. During pairing both
//! screens show a 6-digit code derived from both fingerprints; a man-in-the-middle changes it.
use std::sync::Arc;

use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, DistinguishedName, ServerConfig, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 인증서에 넣는 이름. 검증에는 쓰지 않는다 / Name placed in certs; not used for verification.
pub const CERT_NAME: &str = "tossfront";

/// 자기 인증서와 개인키 / Own certificate and private key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Identity {
    #[serde(with = "b64")]
    pub cert_der: Vec<u8>,
    #[serde(with = "b64")]
    pub key_der: Vec<u8>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity").field("fingerprint", &self.fingerprint()).finish_non_exhaustive()
    }
}

impl Identity {
    /// 새 ECDSA P-256 자체 서명 인증서 / New self-signed ECDSA P-256 certificate.
    pub fn generate() -> Result<Self> {
        let ck = rcgen::generate_simple_self_signed(vec![CERT_NAME.to_string()]).context("인증서 생성 실패 / cert generation failed")?;
        Ok(Self { cert_der: ck.cert.der().to_vec(), key_der: ck.key_pair.serialize_der() })
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.cert_der)
    }

    fn cert(&self) -> CertificateDer<'static> {
        CertificateDer::from(self.cert_der.clone())
    }

    fn key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone()))
    }
}

/// SHA-256 지문(소문자 16진수) / SHA-256 fingerprint, lowercase hex.
pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der).iter().map(|b| format!("{b:02x}")).collect()
}

/// 양쪽 화면에 띄우는 6자리 확인 코드 / 6-digit confirmation code shown on both screens.
pub fn pairing_code(hub_fp: &str, connector_fp: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"tossfront-pair-v1\0");
    h.update(hub_fp.as_bytes());
    h.update(b"\0");
    h.update(connector_fp.as_bytes());
    let d = h.finalize();
    let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000;
    format!("{n:06}")
}

// ring 공급자: Windows에서 cmake·NASM 없이 빌드된다 / ring builds on Windows without cmake/NASM.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// 서버 인증서 검사 방식 / How the connector checks the hub certificate.
#[derive(Debug, Clone)]
pub enum HubPin {
    /// 저장된 지문과 같아야 함 / Must equal the stored fingerprint.
    Exact(String),
    /// 페어링 중: 아무 인증서나 받고 나중에 코드로 확인 / Pairing: accept any, confirm by code afterwards.
    Pairing,
}

#[derive(Debug)]
struct PinnedServer {
    pin: HubPin,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedServer {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match &self.pin {
            HubPin::Pairing => Ok(ServerCertVerified::assertion()),
            HubPin::Exact(fp) if fingerprint(end_entity.as_ref()) == *fp => Ok(ServerCertVerified::assertion()),
            HubPin::Exact(_) => Err(rustls::Error::General("hub fingerprint mismatch".into())),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// 클라이언트 인증서는 반드시 요구하되, 누구인지는 연결 후 지문으로 판단
/// Client certs are mandatory; who they belong to is decided after the handshake by fingerprint.
#[derive(Debug)]
struct AnyClient {
    provider: Arc<CryptoProvider>,
}

impl ClientCertVerifier for AnyClient {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// 커넥터(클라이언트) TLS 설정 / Connector (client) TLS config.
pub fn client_config(me: &Identity, pin: HubPin) -> Result<Arc<ClientConfig>> {
    let p = provider();
    let cfg = ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedServer { pin, provider: p }))
        .with_client_auth_cert(vec![me.cert()], me.key())?;
    Ok(Arc::new(cfg))
}

/// 수신기(서버) TLS 설정 / Hub (server) TLS config.
pub fn server_config(me: &Identity) -> Result<Arc<ServerConfig>> {
    let p = provider();
    let cfg = ServerConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(Arc::new(AnyClient { provider: p }))
        .with_single_cert(vec![me.cert()], me.key())?;
    Ok(Arc::new(cfg))
}

pub fn server_name() -> ServerName<'static> {
    ServerName::try_from(CERT_NAME).expect("static name").to_owned()
}

/// 연결 상대 인증서 지문 / Fingerprint of the peer certificate.
pub fn peer_fingerprint(state: &rustls::CommonState) -> Option<String> {
    state.peer_certificates().and_then(|c| c.first()).map(|c| fingerprint(c.as_ref()))
}

mod b64 {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&B64.encode(v))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        B64.decode(s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_six_digits_and_order_sensitive() {
        let a = pairing_code("aa", "bb");
        assert_eq!(a.len(), 6);
        assert!(a.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(a, pairing_code("aa", "bb"));
        assert_ne!(a, pairing_code("bb", "aa"));
    }

    #[test]
    fn identity_serializes() {
        let id = Identity::generate().unwrap();
        let s = serde_json::to_string(&id).unwrap();
        let back: Identity = serde_json::from_str(&s).unwrap();
        assert_eq!(back.fingerprint(), id.fingerprint());
        client_config(&id, HubPin::Pairing).unwrap();
        server_config(&id).unwrap();
    }
}
