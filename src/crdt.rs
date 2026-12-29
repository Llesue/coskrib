use base64::Engine;
use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

pub const B64: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::STANDARD;

/// Encodes the entire document state as a Yjs update (v1), compatible with
/// `Y.encodeStateAsUpdate` / `Y.applyUpdate` in the browser.
pub fn encode_state(doc: &Doc) -> Vec<u8> {
    let txn = doc.transact();
    txn.encode_state_as_update_v1(&StateVector::default())
}

/// Decodes and merges a Yjs update (v1) into the document.
pub fn apply_update(doc: &Doc, bytes: &[u8]) -> Result<(), String> {
    let update = Update::decode_v1(bytes).map_err(|err| format!("decode update: {err:?}"))?;
    let mut txn = doc.transact_mut();
    txn.apply_update(update)
        .map_err(|err| format!("apply update: {err:?}"))
}

/// Rebuilds a Yjs document from the persisted state blob.
pub fn doc_from_state(bytes: &[u8]) -> Result<Doc, String> {
    let doc = Doc::new();
    if !bytes.is_empty() && bytes != [0, 0] {
        apply_update(&doc, bytes)?;
    }
    Ok(doc)
}

pub fn encode_b64(bytes: &[u8]) -> String {
    B64.encode(bytes)
}

pub fn decode_b64(value: &str) -> Result<Vec<u8>, String> {
    B64.decode(value)
        .map_err(|err| format!("invalid base64: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{GetString, Text};

    #[test]
    fn apply_update_and_roundtrip_state() {
        let client = Doc::new();
        let text = client.get_or_insert_text("board");
        {
            let mut txn = client.transact_mut();
            text.insert(&mut txn, 0, "hello");
        }
        let update = encode_state(&client);

        let server = Doc::new();
        apply_update(&server, &update).expect("apply");
        let text_ref = server.get_or_insert_text("board");
        assert_eq!(text_ref.get_string(&server.transact()), "hello");

        let blob = encode_state(&server);
        let restored = doc_from_state(&blob).expect("restore");
        let restored_text = restored.get_or_insert_text("board");
        assert_eq!(restored_text.get_string(&restored.transact()), "hello");
        assert!(doc_from_state(&[]).is_ok());
        assert!(doc_from_state(&[0, 0]).is_ok());
    }

    #[test]
    fn base64_helpers_roundtrip() {
        let encoded = encode_b64(&[0, 1, 2, 250]);
        assert_eq!(decode_b64(&encoded).unwrap(), vec![0, 1, 2, 250]);
        assert!(decode_b64("not base64!!").is_err());
    }
}
