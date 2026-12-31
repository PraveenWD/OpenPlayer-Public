//! In-memory artwork for the catalog and desktop tests.

/// Produce a decodable 16 × 16 grayscale JPEG without a file or a codec dependency.
pub(crate) fn jpeg() -> Vec<u8> {
    let mut image = vec![0xff, 0xd8];
    let mut segment = |marker: u8, payload: &[u8]| {
        image.extend([0xff, marker]);
        image.extend(((payload.len() + 2) as u16).to_be_bytes());
        image.extend_from_slice(payload);
    };

    let mut quantization = [1; 65];
    quantization[0] = 0;
    segment(0xdb, &quantization);
    segment(0xc0, &[8, 0, 16, 0, 16, 1, 1, 0x11, 0]);
    // Each Huffman table needs just one one-bit code, for zero DC and end-of-block.
    for table in [0, 0x10] {
        let mut codes = [0; 18];
        codes[0] = table;
        codes[1] = 1;
        segment(0xc4, &codes);
    }
    segment(0xda, &[1, 1, 0, 0, 63, 0]);
    // Four constant 8 × 8 blocks take eight zero bits, followed by the end marker.
    image.extend([0, 0xff, 0xd9]);
    image
}
