//! Small, read-only ANLZ previews. The only inputs are the paths
//! resolved under a picked folder during the scan.
use std::io::Read;
use std::path::Path;

type Bins = Vec<[u8; 4]>;
const MAX_BYTES: u64 = 8 * 1024 * 1024;

pub fn exported(path: &Path) -> Option<Bins> {
    // Only open regular siblings of the already validated analysis path.
    // Prefer three-band and RGB previews to the original monochrome DAT.
    for ext in ["2EX", "EXT", "DAT", "2ex", "ext", "dat"] {
        let file = path.with_extension(ext);
        if !file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES)
        {
            continue;
        }
        let Ok(f) = std::fs::File::open(file) else {
            continue;
        };
        let mut data = Vec::new();
        if f.take(MAX_BYTES).read_to_end(&mut data).is_ok() {
            if let Some(bins) = parse(&data) {
                return Some(bins);
            }
        }
    }
    None
}

fn word(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn parse(data: &[u8]) -> Option<Bins> {
    if !data.starts_with(b"PMAI") {
        return None;
    }
    let mut pos = word(data, 4)?;
    let data = data.get(..word(data, 8)?)?;
    if pos < 12 {
        return None;
    }
    while pos < data.len() {
        let section = &data[pos..];
        let head = word(section, 4)?;
        let size = word(section, 8)?;
        if head < 12 || head > size || size > section.len() {
            return None;
        }
        pos += size;
        let section = &section[..size];
        let (width, count) = match &section[..4] {
            b"PWV6" if head >= 20 => (3, word(section, 16)?),
            b"PWV4" if head >= 20 => (6, word(section, 16)?),
            b"PWAV" if head >= 16 => (1, word(section, 12)?),
            _ => continue,
        };
        if !(1..=8192).contains(&count) || count * width > size - head {
            continue;
        }
        let mut bins = Vec::with_capacity(count);
        for bytes in section[head..head + count * width].chunks_exact(width) {
            if width == 1 {
                let level = (bytes[0] & 31) * 8;
                let white = bytes[0] >> 5;
                bins.push([level, level, 60, white * 15]);
            } else {
                let rgb = &bytes[width - 3..];
                let sum = rgb.iter().map(|&n| n as u32).sum::<u32>().max(1);
                let peak = (*rgb.iter().max()?).saturating_mul(2);
                bins.push([
                    peak,
                    sum.min(255) as u8,
                    (rgb[1] as u32 * 255 / sum) as u8,
                    (rgb[2] as u32 * 255 / sum) as u8,
                ]);
            }
        }
        if bins.iter().any(|b| b[0] != 0) {
            return Some(bins);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(tag: &[u8; 4], width: u32, entries: &[u8]) -> Vec<u8> {
        let count = entries.len() as u32 / width;
        let mut body = tag.to_vec();
        let head = if width == 1 { 20u32 } else { 24 };
        let total = head + entries.len() as u32;
        body.extend(head.to_be_bytes());
        body.extend(total.to_be_bytes());
        if width != 1 {
            body.extend(width.to_be_bytes());
        }
        body.extend(count.to_be_bytes());
        body.extend([0; 4]);
        body.extend(entries);
        let mut data = b"PMAI".to_vec();
        data.extend(12u32.to_be_bytes());
        data.extend((total + 12).to_be_bytes());
        data.extend(body);
        data
    }
    #[test]
    fn reads_exported_peaks_and_three_bands() {
        let dat = fixture(b"PWAV", 1, &[0xff, 0x52]);
        assert_eq!(
            parse(&dat).unwrap(),
            [[248, 248, 60, 105], [144, 144, 60, 30]]
        );
        let bands = fixture(b"PWV6", 3, &[64, 0, 0, 0, 0, 95]);
        assert_eq!(parse(&bands).unwrap(), [[128, 64, 0, 0], [190, 95, 0, 255]]);
        let ext = fixture(b"PWV4", 6, &[0, 0, 0, 0, 117, 0]);
        assert_eq!(parse(&ext).unwrap(), [[234, 117, 255, 0]]);
    }
    #[test]
    fn malformed_exports_fail_closed() {
        let mut dat = fixture(b"PWAV", 1, &[0xfa; 400]);
        for n in 0..dat.len() {
            assert!(parse(&dat[..n]).is_none());
        }
        dat[24..28].fill(255);
        assert!(parse(&dat).is_none());
        dat[20..24].fill(0);
        assert!(parse(&dat).is_none());
        dat[4..8].fill(255);
        assert!(parse(&dat).is_none());
    }
}
