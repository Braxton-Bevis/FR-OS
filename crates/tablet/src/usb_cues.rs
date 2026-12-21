//! Read-only check for exported hot cues before placing temporary ones.
//! See crates/export/src/anlz.rs for the writer. A–C can be in the DAT,
//! D–H in the EXT, and extended lists can carry all eight. The 2EX only
//! holds waveforms. Run on the analysis worker using a scan-resolved path.

use std::fs;
use std::io::Read;
use std::path::Path;

const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// An absent optional sibling is fine. An inaccessible primary file, a
/// broken sibling or an invalid cue record must never mean "no cues".
pub(crate) fn has_hot_cues(path: &Path) -> Result<bool, ()> {
    let stem = path.file_stem().ok_or(())?;
    let sibling = match path.extension().and_then(|s| s.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("dat") => "ext",
        Some(ext) if ext.eq_ignore_ascii_case("ext") => "dat",
        _ => return Err(()),
    };
    if read(path)? {
        return Ok(true);
    }
    // Preserve the actual spelling on case-sensitive volumes.
    for item in fs::read_dir(path.parent().ok_or(())?).map_err(|_| ())? {
        let other = item.map_err(|_| ())?.path();
        if other
            .file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case(stem))
            && other
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(sibling))
            && read(&other)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read(path: &Path) -> Result<bool, ()> {
    let meta = path.symlink_metadata().map_err(|_| ())?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(());
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)
        .map_err(|_| ())?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    if data.len() as u64 != meta.len() {
        return Err(());
    }
    parse(&data)
}

fn word(data: &[u8], offset: usize) -> Result<usize, ()> {
    let bytes = data.get(offset..offset + 4).ok_or(())?;
    Ok(u32::from_be_bytes(bytes.try_into().map_err(|_| ())?) as usize)
}

/// Every container, list and cue has the same length-prefixed header.
fn section(data: &[u8]) -> Result<(&[u8], usize), ()> {
    let head = word(data, 4)?;
    let body = data.get(..word(data, 8)?).ok_or(())?;
    if !(12..=body.len()).contains(&head) {
        return Err(());
    }
    Ok((body, head))
}

fn parse(bytes: &[u8]) -> Result<bool, ()> {
    // Some drives pad a file beyond the declared PMAI length.
    let (file, head) = section(bytes)?;
    if !file.starts_with(b"PMAI") || head == file.len() {
        return Err(());
    }
    let mut rest = &file[head..];
    let mut hot = false;
    while !rest.is_empty() {
        let (list, head) = section(rest)?;
        rest = &rest[list.len()..];
        let (count_at, tag, cue_head, min) = match &list[..4] {
            b"PCOB" if head == 24 => (18, b"PCPT", 28, 56),
            b"PCO2" if head == 20 => (16, b"PCP2", 16, 40),
            b"PCOB" | b"PCO2" | b"PCPT" | b"PCP2" => return Err(()),
            _ => continue,
        };
        let numbered = match word(list, 12)? {
            0 => false,
            1 => true,
            _ => return Err(()),
        };
        let count = u16::from_be_bytes([list[count_at], list[count_at + 1]]);
        let mut entries = &list[head..];
        for _ in 0..count {
            let (entry, size) = section(entries)?;
            if !entry.starts_with(tag) || size != cue_head || entry.len() < min {
                return Err(());
            }
            // Number zero is a memory point or memory loop. A numbered
            // loop protects the track just like a numbered point.
            if (word(entry, 12)? != 0) != numbered || !matches!(entry[cue_head], 1 | 2) {
                return Err(());
            }
            // Extended records can have a variable-length UTF-16 comment.
            if tag == b"PCP2" && entry.len() > 40 {
                let len = word(entry, 40)?;
                if !len.is_multiple_of(2) || len > entry.len() - 44 {
                    return Err(());
                }
            }
            hot |= numbered;
            entries = &entries[entry.len()..];
        }
        if !entries.is_empty() {
            return Err(());
        }
    }
    Ok(hot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(tag: &[u8; 4], head: usize, body: &[u8]) -> Vec<u8> {
        let mut b = vec![0; head];
        b[..4].copy_from_slice(tag);
        b[4..8].copy_from_slice(&(head as u32).to_be_bytes());
        b[8..12].copy_from_slice(&((head + body.len()) as u32).to_be_bytes());
        b.extend(body);
        b
    }

    fn list(extended: bool, number: u32, kind: u8) -> Vec<u8> {
        let mut cue = if extended {
            block(b"PCP2", 16, &[0; 72])
        } else {
            block(b"PCPT", 28, &[0; 28])
        };
        cue[12..16].copy_from_slice(&number.to_be_bytes());
        cue[if extended { 16 } else { 28 }] = kind;
        let mut list = if extended {
            block(b"PCO2", 20, &cue)
        } else {
            block(b"PCOB", 24, &cue)
        };
        list[15] = u8::from(number != 0);
        list[if extended { 17 } else { 19 }] = 1;
        list
    }

    #[test]
    fn ignores_memory_points_and_loops_but_protects_both_hot_formats() {
        let mut body = block(b"PCOB", 24, &[]);
        body.extend(list(false, 0, 1));
        body.extend(list(true, 0, 2));
        assert_eq!(parse(&block(b"PMAI", 28, &body)), Ok(false));
        for extended in [false, true] {
            for kind in [1, 2] {
                let mut sections = body.clone();
                sections.extend(list(extended, 8, kind));
                let mut padded = block(b"PMAI", 28, &sections);
                padded.extend([0; 16]);
                assert_eq!(parse(&padded), Ok(true));
            }
        }
    }

    #[test]
    fn invalid_lengths_counts_and_tags_are_never_empty() {
        let file = block(b"PMAI", 28, &list(true, 0, 1));
        for n in 0..file.len() {
            assert!(parse(&file[..n]).is_err());
        }
        for (offset, value) in [
            (4, 255),
            (32, 255),
            (36, 255),
            (43, 1),
            (45, 0),
            (45, 2),
            (48, 0),
            (55, 25),
            (56, 255),
            (64, 0),
            (91, 3),
            (91, 96),
        ] {
            let mut broken = file.clone();
            broken[offset] = value;
            assert!(parse(&broken).is_err(), "offset {offset}");
        }
    }

    #[test]
    fn checks_the_matching_sibling_without_changing_files() {
        let dir = std::env::temp_dir().join(format!("fraz-usb-cues-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dat = dir.join("ANLZ0000.DAT");
        let ext = dir.join("ANLZ0000.ExT");
        let memory = block(b"PMAI", 28, &list(false, 0, 1));
        let hot = block(b"PMAI", 28, &list(true, 7, 2));
        fs::write(dir.join("ANLZ0001.EXT"), &hot).unwrap();
        assert!(has_hot_cues(&dat).is_err());
        fs::write(&dat, &memory).unwrap();
        assert_eq!(has_hot_cues(&dat), Ok(false));
        fs::write(&ext, &hot).unwrap();
        assert_eq!(has_hot_cues(&dat), Ok(true));
        assert_eq!(fs::read(&dat).unwrap(), memory);
        assert_eq!(fs::read(&ext).unwrap(), hot);
        fs::write(&ext, b"broken").unwrap();
        assert!(has_hot_cues(&dat).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
