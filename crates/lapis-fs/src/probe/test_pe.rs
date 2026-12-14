//! Synthetic PE32+ images for tests. Nothing here is a real binary.

const LFANEW: usize = 0x80;
const OPTIONAL: usize = 240;
const TEXT_RAW: usize = 0x200;

#[derive(Default, Clone)]
pub(crate) struct TestPe {
    /// 2 = GUI, 3 = console.
    pub subsystem: u16,
    /// `(file version, ProductName)` of an RT_VERSION resource.
    pub version: Option<([u16; 4], String)>,
    /// Bytes placed in the `.text` section (interface strings and the like).
    pub payload: Vec<u8>,
}

impl TestPe {
    pub(crate) fn gui() -> Self {
        Self {
            subsystem: 2,
            ..Default::default()
        }
    }

    pub(crate) fn console() -> Self {
        Self {
            subsystem: 3,
            ..Default::default()
        }
    }

    pub(crate) fn with_version(mut self, version: [u16; 4], product: &str) -> Self {
        self.version = Some((version, product.to_owned()));
        self
    }

    pub(crate) fn with_payload(mut self, payload: &[u8]) -> Self {
        self.payload = payload.to_vec();
        self
    }

    pub(crate) fn build(&self) -> Vec<u8> {
        let text_raw = self.payload.len().div_ceil(0x200).max(1) * 0x200;
        let rsrc_va = (0x1000 + self.payload.len() + 1).div_ceil(0x1000) * 0x1000;
        let rsrc = self.version.as_ref().map(|(v, p)| resource(rsrc_va, v, p));
        let sections = 1 + usize::from(rsrc.is_some());

        let mut out = vec![0u8; TEXT_RAW + text_raw];
        out[..2].copy_from_slice(b"MZ");
        put32(&mut out, 60, LFANEW as u32);
        out[LFANEW..LFANEW + 4].copy_from_slice(b"PE\0\0");
        put16(&mut out, LFANEW + 4, 0x8664);
        put16(&mut out, LFANEW + 6, sections as u16);
        put16(&mut out, LFANEW + 24 - 4, OPTIONAL as u16);
        let opt = LFANEW + 24;
        put16(&mut out, opt, 0x20b);
        put16(&mut out, opt + 68, self.subsystem);
        put32(&mut out, opt + 108, 16);
        if let Some(r) = &rsrc {
            put32(&mut out, opt + 112 + 16, rsrc_va as u32);
            put32(&mut out, opt + 112 + 20, r.len() as u32);
        }
        let table = opt + OPTIONAL;
        section(
            &mut out,
            table,
            b".text",
            0x1000,
            self.payload.len(),
            TEXT_RAW,
            text_raw,
        );
        out[TEXT_RAW..TEXT_RAW + self.payload.len()].copy_from_slice(&self.payload);
        if let Some(r) = rsrc {
            let raw = out.len();
            section(
                &mut out,
                table + 40,
                b".rsrc",
                rsrc_va,
                r.len(),
                raw,
                r.len(),
            );
            out.extend_from_slice(&r);
        }
        out
    }
}

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn section(
    out: &mut [u8],
    at: usize,
    name: &[u8],
    va: usize,
    vsize: usize,
    raw: usize,
    raw_size: usize,
) {
    out[at..at + name.len()].copy_from_slice(name);
    put32(out, at + 8, vsize as u32);
    put32(out, at + 12, va as u32);
    put32(out, at + 16, raw_size as u32);
    put32(out, at + 20, raw as u32);
}

/// Type 16 -> name 1 -> language 0x409 -> data entry -> version blob.
fn resource(rsrc_va: usize, version: &[u16; 4], product: &str) -> Vec<u8> {
    let blob = version_blob(version, product);
    let mut r = vec![0u8; 88];
    let dir = |r: &mut Vec<u8>, at: usize, id: u32, target: u32| {
        put16(r, at + 14, 1);
        put32(r, at + 16, id);
        put32(r, at + 20, target);
    };
    dir(&mut r, 0, 16, 0x8000_0000 | 24);
    dir(&mut r, 24, 1, 0x8000_0000 | 48);
    dir(&mut r, 48, 0x409, 72);
    put32(&mut r, 72, (rsrc_va + 88) as u32);
    put32(&mut r, 76, blob.len() as u32);
    r.extend_from_slice(&blob);
    r
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// A node: length, value length, type, key, then `body` (already aligned after the key).
fn node(key: &str, value_len: u16, body: &[u8]) -> Vec<u8> {
    let mut n = vec![0u8; 4];
    n.extend_from_slice(&0u16.to_le_bytes());
    n.extend_from_slice(&utf16z(key));
    pad4(&mut n);
    n.extend_from_slice(body);
    let len = n.len() as u16;
    n[..2].copy_from_slice(&len.to_le_bytes());
    n[2..4].copy_from_slice(&value_len.to_le_bytes());
    n
}

fn version_blob(v: &[u16; 4], product: &str) -> Vec<u8> {
    let mut fixed = Vec::new();
    fixed.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes());
    fixed.extend_from_slice(&0x0001_0000u32.to_le_bytes());
    fixed.extend_from_slice(&((u32::from(v[0]) << 16) | u32::from(v[1])).to_le_bytes());
    fixed.extend_from_slice(&((u32::from(v[2]) << 16) | u32::from(v[3])).to_le_bytes());
    fixed.resize(52, 0);

    let mut value = utf16z(product);
    let words = (value.len() / 2) as u16;
    pad4(&mut value);
    let name = node("ProductName", words, &value);
    let mut strings = name;
    pad4(&mut strings);
    let table = node("040904B0", 0, &strings);
    let mut info_body = table;
    pad4(&mut info_body);
    let file_info = node("StringFileInfo", 0, &info_body);

    let mut body = fixed;
    body.extend_from_slice(&file_info);
    node("VS_VERSION_INFO", 52, &body)
}
