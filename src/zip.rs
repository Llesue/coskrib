//! Minimal store-only (uncompressed) ZIP writer used to bundle Markdown and
//! referenced images without pulling in an extra dependency tree.

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[derive(Default)]
pub struct ZipWriter {
    data: Vec<u8>,
    entries: Vec<(String, u32, u32, u32)>, // name, crc, size, local offset
    finished: bool,
}

impl ZipWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_file(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        if self.finished {
            return Err("zip already finished".to_string());
        }
        if name.is_empty()
            || name.starts_with('/')
            || name.contains("..")
            || name.contains('\\')
            || name.contains('\0')
        {
            return Err("invalid zip entry name".to_string());
        }
        let name_bytes = name.as_bytes();
        if name_bytes.len() > u16::MAX as usize || bytes.len() > u32::MAX as usize {
            return Err("zip entry too large".to_string());
        }
        let offset = self.data.len();
        if offset > u32::MAX as usize {
            return Err("zip archive too large".to_string());
        }
        let crc = crc32(bytes);
        let size = bytes.len() as u32;
        // Local file header.
        push_u32(&mut self.data, 0x0403_4b50);
        push_u16(&mut self.data, 20);
        push_u16(&mut self.data, 0x0800); // UTF-8 file names
        push_u16(&mut self.data, 0); // stored
        push_u16(&mut self.data, 0); // DOS time
        push_u16(&mut self.data, 0x0021); // DOS date 1980-01-01
        push_u32(&mut self.data, crc);
        push_u32(&mut self.data, size);
        push_u32(&mut self.data, size);
        push_u16(&mut self.data, name_bytes.len() as u16);
        push_u16(&mut self.data, 0);
        self.data.extend_from_slice(name_bytes);
        self.data.extend_from_slice(bytes);
        self.entries
            .push((name.to_string(), crc, size, offset as u32));
        Ok(())
    }

    pub fn finish(mut self) -> Result<Vec<u8>, String> {
        if self.finished {
            return Err("zip already finished".to_string());
        }
        self.finished = true;
        let cd_offset = self.data.len();
        if cd_offset > u32::MAX as usize || self.entries.len() > u16::MAX as usize {
            return Err("zip archive too large".to_string());
        }
        let entries = std::mem::take(&mut self.entries);
        for (name, crc, size, offset) in &entries {
            let name_bytes = name.as_bytes();
            push_u32(&mut self.data, 0x0201_4b50);
            push_u16(&mut self.data, 20);
            push_u16(&mut self.data, 20);
            push_u16(&mut self.data, 0x0800);
            push_u16(&mut self.data, 0);
            push_u16(&mut self.data, 0);
            push_u16(&mut self.data, 0x0021);
            push_u32(&mut self.data, *crc);
            push_u32(&mut self.data, *size);
            push_u32(&mut self.data, *size);
            push_u16(&mut self.data, name_bytes.len() as u16);
            push_u16(&mut self.data, 0); // extra
            push_u16(&mut self.data, 0); // comment
            push_u16(&mut self.data, 0); // disk start
            push_u16(&mut self.data, 0); // internal attrs
            push_u32(&mut self.data, 0); // external attrs
            push_u32(&mut self.data, *offset);
            self.data.extend_from_slice(name_bytes);
        }
        let cd_size = self.data.len() - cd_offset;
        if cd_size > u32::MAX as usize {
            return Err("zip archive too large".to_string());
        }
        // End of central directory.
        push_u32(&mut self.data, 0x0605_4b50);
        push_u16(&mut self.data, 0);
        push_u16(&mut self.data, 0);
        push_u16(&mut self.data, entries.len() as u16);
        push_u16(&mut self.data, entries.len() as u16);
        push_u32(&mut self.data, cd_size as u32);
        push_u32(&mut self.data, cd_offset as u32);
        push_u16(&mut self.data, 0);
        Ok(self.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn writes_stored_zip_with_entries() {
        let mut zip = ZipWriter::new();
        zip.add_file("doc.md", b"# hello\n").unwrap();
        zip.add_file("images/a.png", &[1, 2, 3, 4]).unwrap();
        let bytes = zip.finish().unwrap();
        assert_eq!(&bytes[..4], &[0x50, 0x4b, 0x03, 0x04]);
        assert!(bytes.windows(6).any(|w| w == b"doc.md"));
        assert!(bytes.windows(12).any(|w| w == b"images/a.png"));
        assert!(bytes.ends_with(&[0, 0, 0, 0, 0]));
        let mut bad = ZipWriter::new();
        assert!(bad.add_file("../evil", b"x").is_err());
    }
}
