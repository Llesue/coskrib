use base64::Engine;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

pub const B64: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::STANDARD;

/// Encodes the entire document state as a Yjs update (v1), compatible with
/// `Y.encodeStateAsUpdate` / `Y.applyUpdate` in the browser.
pub fn encode_state(doc: &Doc) -> Vec<u8> {
    let txn = doc.transact();
    txn.encode_state_as_update_v1(&StateVector::default())
}

/// Encodes the difference between the document and a client state vector.
/// `None` encodes the full document state.
pub fn encode_diff(doc: &Doc, state_vector: Option<&StateVector>) -> Vec<u8> {
    let txn = doc.transact();
    match state_vector {
        Some(sv) => txn.encode_state_as_update_v1(sv),
        None => txn.encode_state_as_update_v1(&StateVector::default()),
    }
}

/// Encodes the document's state vector as a Yjs v1 state vector blob.
pub fn encode_state_vector(doc: &Doc) -> Vec<u8> {
    doc.transact().state_vector().encode_v1()
}

pub fn decode_state_vector_b64(value: &str) -> Result<StateVector, String> {
    let bytes = decode_b64(value)?;
    StateVector::decode_v1(&bytes).map_err(|err| format!("decode state vector: {err:?}"))
}

pub fn encode_state_vector_b64(doc: &Doc) -> String {
    encode_b64(&encode_state_vector(doc))
}

/// Returns true when `client` has observed every insert known to `server`.
pub fn state_vector_covers(client: &StateVector, server: &StateVector) -> bool {
    server
        .iter()
        .all(|(client_id, clock)| client.get(client_id) >= *clock)
}

/// Decodes the Yjs awareness wire format and returns the client IDs it
/// mentions. The server uses this to bind a subscription to one client ID
/// instead of trusting arbitrary opaque payloads.
pub fn awareness_client_ids(bytes: &[u8]) -> Result<Vec<u64>, String> {
    struct Reader<'a> {
        data: &'a [u8],
        pos: usize,
    }
    impl<'a> Reader<'a> {
        fn read_byte(&mut self) -> Result<u8, String> {
            let byte = *self
                .data
                .get(self.pos)
                .ok_or_else(|| "truncated awareness payload".to_string())?;
            self.pos += 1;
            Ok(byte)
        }
        fn read_var_u64(&mut self) -> Result<u64, String> {
            let mut result: u64 = 0;
            let mut shift = 0u32;
            loop {
                let byte = self.read_byte()?;
                if shift >= 64 {
                    return Err("awareness varint overflow".to_string());
                }
                result |= ((byte & 0x7f) as u64) << shift;
                if byte & 0x80 == 0 {
                    return Ok(result);
                }
                shift += 7;
            }
        }
        fn read_var_string(&mut self) -> Result<(), String> {
            let len = self.read_var_u64()? as usize;
            let end = self
                .pos
                .checked_add(len)
                .ok_or_else(|| "awareness string length overflow".to_string())?;
            if end > self.data.len() {
                return Err("truncated awareness string".to_string());
            }
            self.pos = end;
            Ok(())
        }
    }
    let mut reader = Reader {
        data: bytes,
        pos: 0,
    };
    let count = reader.read_var_u64()?;
    if count > 1024 {
        return Err("too many awareness clients".to_string());
    }
    let mut ids = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let client_id = reader.read_var_u64()?;
        let _clock = reader.read_var_u64()?;
        reader.read_var_string()?;
        ids.push(client_id);
    }
    if reader.pos != bytes.len() {
        return Err("trailing bytes in awareness payload".to_string());
    }
    Ok(ids)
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
    fn diff_state_vector_and_awareness_validation() {
        let full = Doc::new();
        let text = full.get_or_insert_text("board");
        {
            let mut txn = full.transact_mut();
            text.insert(&mut txn, 0, "hello");
        }
        let sv_blob = encode_state_vector(&full);
        let sv = StateVector::decode_v1(&sv_blob).expect("state vector decode");
        assert!(state_vector_covers(&sv, &sv));
        let empty = StateVector::default();
        assert!(!state_vector_covers(&empty, &sv));
        let diff = encode_diff(&full, Some(&StateVector::default()));
        let client = Doc::new();
        apply_update(&client, &diff).expect("apply diff");
        assert_eq!(
            client
                .get_or_insert_text("board")
                .get_string(&client.transact()),
            "hello"
        );

        // A minimal y-protocols awareness update: 1 client, id=7, clock=1, JSON "null".
        let valid = [1u8, 7, 1, 4, b'n', b'u', b'l', b'l'];
        assert_eq!(awareness_client_ids(&valid).unwrap(), vec![7]);
        assert!(awareness_client_ids(&[1, 7, 1, 5, b'n', b'u', b'l', b'l']).is_err());
        assert!(awareness_client_ids(&[1, 7, 1, 4, b'n']).is_err());
        assert!(awareness_client_ids(&[1, 7, 1, 4, b'n', b'u', b'l', b'l', 0]).is_err());
    }

    #[test]
    fn base64_helpers_roundtrip() {
        let encoded = encode_b64(&[0, 1, 2, 250]);
        assert_eq!(decode_b64(&encoded).unwrap(), vec![0, 1, 2, 250]);
        assert!(decode_b64("not base64!!").is_err());
    }
}
