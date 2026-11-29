//! Fixtures shared by the crate's unit tests.

/// Deterministic bytes that start like a DOCX (ZIP local file header).
pub(crate) fn synthetic_docx(len: usize) -> Vec<u8> {
    let mut bytes = b"PK\x03\x04\x14\x00\x08\x08\x08\x00".to_vec();
    let mut state: u32 = 0x1234_5678;
    while bytes.len() < len {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        bytes.push((state >> 24) as u8);
    }
    bytes.truncate(len);
    bytes
}

/// Base64 wrapped at 76 columns with CRLF, as mailers send it.
pub(crate) fn base64_76(bytes: &[u8]) -> String {
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    encoded
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n")
}
