//! Small central-directory adapter for metadata not exposed by zip's writer.
//! Compression, offsets, CRCs and ZIP64 records remain the zip crate's responsibility.
use anyhow::{ensure, Result};
use std::{
    collections::{HashMap, HashSet},
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

#[derive(Clone)]
pub struct EntryMetadata {
    made_by: [u8; 2],
    internal: [u8; 2],
    external: [u8; 4],
    comment: Vec<u8>,
}
struct CentralEntry {
    header: [u8; 46],
    name: Vec<u8>,
    extra: Vec<u8>,
    comment: Vec<u8>,
}
fn u16_at(bytes: &[u8], offset: usize) -> usize {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize
}
fn read_directory(file: &mut File, start: u64) -> Result<(Vec<CentralEntry>, u64)> {
    file.seek(SeekFrom::Start(start))?;
    let mut out = Vec::new();
    loop {
        let position = file.stream_position()?;
        let mut sig = [0; 4];
        file.read_exact(&mut sig)?;
        if sig != *b"PK\x01\x02" {
            file.seek(SeekFrom::Start(position))?;
            return Ok((out, position));
        }
        let mut header = [0; 46];
        header[..4].copy_from_slice(&sig);
        file.read_exact(&mut header[4..])?;
        let mut name = vec![0; u16_at(&header, 28)];
        let mut extra = vec![0; u16_at(&header, 30)];
        let mut comment = vec![0; u16_at(&header, 32)];
        file.read_exact(&mut name)?;
        file.read_exact(&mut extra)?;
        file.read_exact(&mut comment)?;
        out.push(CentralEntry {
            header,
            name,
            extra,
            comment,
        });
    }
}
/// Scan the original directory rather than ZipArchive's name map, which hides duplicates.
pub fn metadata(path: &Path) -> Result<HashMap<Vec<u8>, EntryMetadata>> {
    let archive = zip::ZipArchive::new(File::open(path)?)?;
    let mut file = File::open(path)?;
    let (entries, _) = read_directory(&mut file, archive.central_directory_start())?;
    let mut out = HashMap::new();
    let mut names = HashSet::new();
    for e in entries {
        ensure!(names.insert(e.name.clone()), "Duplicate archive members");
        out.insert(
            e.name,
            EntryMetadata {
                made_by: e.header[4..6].try_into()?,
                internal: e.header[36..38].try_into()?,
                external: e.header[38..42].try_into()?,
                comment: e.comment,
            },
        );
    }
    Ok(out)
}
/// Rewrite only the temporary archive's central directory, before final CRC validation.
/// Local headers and compressed data never move. ZIP64 tail pointers and central sizes
/// are adjusted if comments change the directory's length.
pub fn restore(path: &Path, metadata: &HashMap<Vec<u8>, EntryMetadata>) -> Result<()> {
    let archive = zip::ZipArchive::new(File::open(path)?)?;
    let start = archive.central_directory_start();
    drop(archive);
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let (entries, end) = read_directory(&mut file, start)?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    let mut directory = Vec::new();
    for mut e in entries {
        if let Some(m) = metadata.get(&e.name) {
            e.header[4..6].copy_from_slice(&m.made_by);
            e.header[36..38].copy_from_slice(&m.internal);
            e.header[38..42].copy_from_slice(&m.external);
            e.comment.clone_from(&m.comment);
            e.header[32..34].copy_from_slice(&(e.comment.len() as u16).to_le_bytes());
        }
        directory.extend(e.header);
        directory.extend(e.name);
        directory.extend(e.extra);
        directory.extend(e.comment);
    }
    let new_end = start + directory.len() as u64;
    // Locate the conventional EOCD using its comment length, avoiding signatures
    // inside archive comments. Only zip-generated tails are accepted here.
    let eocd = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| {
            tail[i..].starts_with(b"PK\x05\x06") && i + 22 + u16_at(&tail, i + 20) == tail.len()
        })
        .ok_or_else(|| anyhow::anyhow!("Missing ZIP end record"))?;
    let size = directory.len() as u64;
    if tail[eocd + 12..eocd + 16] != [255; 4] {
        ensure!(size < u32::MAX as u64, "ZIP directory exceeded 32-bit size");
        tail[eocd + 12..eocd + 16].copy_from_slice(&(size as u32).to_le_bytes());
    }
    if tail.starts_with(b"PK\x06\x06") {
        ensure!(tail.len() >= 56, "Truncated ZIP64 end record");
        tail[40..48].copy_from_slice(&size.to_le_bytes());
        ensure!(
            eocd >= 20 && tail[eocd - 20..].starts_with(b"PK\x06\x07"),
            "Missing ZIP64 locator"
        );
        tail[eocd - 12..eocd - 4].copy_from_slice(&new_end.to_le_bytes());
    } else {
        ensure!(eocd == 0, "Unsupported ZIP end structure");
    }
    file.seek(SeekFrom::Start(start))?;
    file.write_all(&directory)?;
    file.write_all(&tail)?;
    file.set_len(new_end + tail.len() as u64)?;
    file.sync_all()?;
    // The old directory end is intentionally not reused: comments can change its size.
    let _ = end;
    Ok(())
}

/// Preserve the same non-structural extra fields Python's ZipInfo carries to output.
/// ZIP64 size/offset records are regenerated by the writer, never copied stale.
pub fn options<R: Read>(
    entry: &zip::read::ZipFile<'_, R>,
) -> Result<zip::write::FileOptions<'static, zip::write::ExtendedFileOptions>> {
    let compression = if entry.compression() == zip::CompressionMethod::Lzma {
        zip::CompressionMethod::Deflated
    } else {
        entry.compression()
    };
    let mut options = zip::write::FileOptions::default()
        .compression_method(compression)
        .large_file(entry.size().max(entry.compressed_size()) >= u32::MAX as u64);
    if let Some(t) = entry.last_modified() {
        options = options.last_modified_time(t);
    }
    if let Some(mode) = entry.unix_mode() {
        options = options.unix_permissions(mode);
    }
    let extra = entry.extra_data().unwrap_or_default();
    let mut pos = 0;
    while pos < extra.len() {
        ensure!(extra.len() - pos >= 4, "Truncated ZIP extra field header");
        let id = u16_at(extra, pos) as u16;
        let size = u16_at(extra, pos + 2);
        pos += 4;
        ensure!(size <= extra.len() - pos, "Truncated ZIP extra field data");
        if id != 1 {
            options.add_extra_data(
                id,
                extra[pos..pos + size].to_vec().into_boxed_slice(),
                false,
            )?;
        }
        pos += size;
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn restore_preserves_payload_and_ignores_fake_end_signature_in_comment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("metadata.zip");
        let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
        writer.set_raw_comment(b"comment PK\x05\x06 with fake signature".to_vec().into());
        writer
            .start_file("file", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"payload").unwrap();
        writer.finish().unwrap();
        let mut original = metadata(&path).unwrap();
        let entry = original.get_mut(b"file".as_slice()).unwrap();
        entry.comment = b"entry comment".to_vec();
        entry.external = (0o100640u32 << 16).to_le_bytes();
        restore(&path, &original).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
        assert_eq!(archive.comment(), b"comment PK\x05\x06 with fake signature");
        let mut file = archive.by_index(0).unwrap();
        assert_eq!(file.comment(), "entry comment");
        assert_eq!(file.unix_mode().unwrap() & 0o777, 0o640);
        let mut data = String::new();
        file.read_to_string(&mut data).unwrap();
        assert_eq!(data, "payload");
    }

    #[test]
    fn zip64_directory_size_and_locator_follow_restored_comments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("zip64.zip");
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("file", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"payload").unwrap();
        let mut bytes = writer.finish().unwrap().into_inner();
        let archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let start = archive.central_directory_start();
        drop(archive);
        let end = (bytes.len() - 22) as u64;
        let size = end - start;
        let mut eocd = bytes.split_off(end as usize);
        // Valid small ZIP64 archive with sentinel EOCD fields, without allocating 4 GiB.
        bytes.extend(b"PK\x06\x06");
        bytes.extend(44u64.to_le_bytes());
        bytes.extend(45u16.to_le_bytes());
        bytes.extend(45u16.to_le_bytes());
        bytes.extend([0; 8]);
        bytes.extend(1u64.to_le_bytes());
        bytes.extend(1u64.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend(start.to_le_bytes());
        bytes.extend(b"PK\x06\x07");
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(end.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        eocd[8..12].fill(255);
        eocd[12..20].fill(255);
        bytes.extend(eocd);
        std::fs::write(&path, bytes).unwrap();
        let mut entries = metadata(&path).unwrap();
        entries.get_mut(b"file".as_slice()).unwrap().comment =
            b"restored comment grows directory".to_vec();
        restore(&path, &entries).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
        let mut file = archive.by_index(0).unwrap();
        assert_eq!(file.comment(), "restored comment grows directory");
        let mut data = String::new();
        file.read_to_string(&mut data).unwrap();
        assert_eq!(data, "payload");
    }
}
