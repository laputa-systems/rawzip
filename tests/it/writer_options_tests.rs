use rawzip::extra_fields::{ExtraFieldId, ExtraFields};
use rawzip::time::{DosDateTime, UtcDateTime};
use rawzip::{
    CompressionMethod, Crc32Option, DataDescriptorOutput, ErrorKind, Header, KnownEntry, ZipArchive,
    ZipArchiveWriter, ZipLocator,
};
use std::io::{Cursor, Write};

fn extra_field<'a>(mut fields: ExtraFields<'a>, id: ExtraFieldId) -> Option<&'a [u8]> {
    fields
        .find(|(field_id, _)| *field_id == id)
        .map(|(_, data)| data)
}

fn central_header_offset(data: &[u8]) -> usize {
    data.windows(4)
        .position(|window| window == 0x02014b50u32.to_le_bytes())
        .expect("central directory header present")
}

fn ut_payload(mtime: u32) -> Vec<u8> {
    let mut payload = vec![1u8];
    payload.extend_from_slice(&mtime.to_le_bytes());
    payload
}

#[test]
fn known_entry_store_writes_local_header_without_descriptor() {
    let data = b"hello world";
    let crc = rawzip::crc32(data);
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (mut entry, _config) = archive
            .new_file("file.txt")
            .compression_method(CompressionMethod::STORE)
            .known_entry(KnownEntry::new(
                crc,
                data.len() as u64,
                data.len() as u64,
            ))
            .start()
            .unwrap();
        assert!(!entry.flags().has_data_descriptor());
        entry.write_all(data).unwrap();
        let written = entry
            .finish(DataDescriptorOutput::new(crc, data.len() as u64))
            .unwrap();
        assert_eq!(written.compressed_size(), data.len() as u64);
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();

    assert_eq!(u16::from_le_bytes(bytes[6..8].try_into().unwrap()) & 0x08, 0);
    assert_eq!(u16::from_le_bytes(bytes[4..6].try_into().unwrap()), 20);
    assert_eq!(
        u32::from_le_bytes(bytes[14..18].try_into().unwrap()),
        crc
    );
    assert_eq!(
        u32::from_le_bytes(bytes[18..22].try_into().unwrap()),
        data.len() as u32
    );
    assert_eq!(
        u32::from_le_bytes(bytes[22..26].try_into().unwrap()),
        data.len() as u32
    );

    let header_len = 30 + b"file.txt".len();
    assert_eq!(
        central_header_offset(&bytes),
        header_len + data.len(),
        "no data descriptor follows the compressed bytes"
    );

    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let mut entries = archive.entries();
    let entry = entries.next_entry().unwrap().unwrap();
    assert!(!entry.flags().has_data_descriptor());
    assert_eq!(entry.crc32(), crc);
    assert_eq!(entry.compressed_size_hint(), data.len() as u64);
    assert_eq!(entry.uncompressed_size_hint(), data.len() as u64);

    let local = archive.get_entry(entry.wayfinder()).unwrap();
    assert_eq!(local.data(), data);
    assert!(local.data_descriptor().unwrap().is_none());
    let local_header = local.local_header();
    assert!(!local_header.flags().has_data_descriptor());
    assert_eq!(local_header.crc32(), crc);
    assert_eq!(local_header.compressed_size_hint(), data.len() as u64);
    assert_eq!(local_header.uncompressed_size_hint(), data.len() as u64);
}

#[test]
fn known_entry_empty_file_round_trips() {
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (entry, _config) = archive
            .new_file("empty.txt")
            .known_entry(KnownEntry::new(0, 0, 0))
            .start()
            .unwrap();
        assert!(!entry.flags().has_data_descriptor());
        entry.finish(DataDescriptorOutput::new(0, 0)).unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    assert_eq!(central_header_offset(&bytes), 30 + b"empty.txt".len());

    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let entry = archive.entries().next().unwrap().unwrap();
    assert_eq!(entry.crc32(), 0);
    assert_eq!(entry.compressed_size_hint(), 0);
    assert_eq!(entry.uncompressed_size_hint(), 0);
}

#[test]
fn known_entry_deflate_accepts_precompressed_bytes() {
    let data = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let crc = rawzip::crc32(data);
    let mut compressed = Vec::new();
    {
        let mut encoder =
            flate2::write::DeflateEncoder::new(&mut compressed, flate2::Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap();
    }
    assert_ne!(compressed.len(), data.len());

    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (mut entry, _config) = archive
            .new_file("deflated.txt")
            .compression_method(CompressionMethod::DEFLATE)
            .known_entry(KnownEntry::new(
                crc,
                compressed.len() as u64,
                data.len() as u64,
            ))
            .start()
            .unwrap();
        entry.write_all(&compressed).unwrap();
        entry
            .finish(DataDescriptorOutput::new(crc, data.len() as u64))
            .unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let entry = archive.entries().next().unwrap().unwrap();
    assert_eq!(entry.compression_method(), CompressionMethod::DEFLATE);
    assert!(!entry.flags().has_data_descriptor());

    let local = archive.get_entry(entry.wayfinder()).unwrap();
    assert_eq!(local.data(), compressed.as_slice());
    let local_header = local.local_header();
    assert_eq!(local_header.crc32(), crc);
    assert_eq!(
        local_header.compressed_size_hint(),
        compressed.len() as u64
    );
    assert_eq!(local_header.uncompressed_size_hint(), data.len() as u64);
    let mut verifier =
        local.verifying_reader(flate2::bufread::DeflateDecoder::new(local.data()));
    let mut actual = Vec::new();
    std::io::copy(&mut verifier, &mut actual).unwrap();
    assert_eq!(&actual, data);
}

#[test]
fn known_entry_validates_finalize_values() {
    let data = b"12345";
    let crc = rawzip::crc32(data);

    // Fewer compressed bytes than declared.
    let mut output = Cursor::new(Vec::new());
    let mut archive = ZipArchiveWriter::new(&mut output);
    let (mut entry, _config) = archive
        .new_file("short.bin")
        .known_entry(KnownEntry::new(crc, 5, 5))
        .start()
        .unwrap();
    entry.write_all(b"1234").unwrap();
    let err = entry
        .finish(DataDescriptorOutput::new(crc, 5))
        .unwrap_err();
    match err.kind() {
        ErrorKind::InvalidSize { expected, actual } => {
            assert_eq!(*expected, 5);
            assert_eq!(*actual, 4);
        }
        other => panic!("unexpected error: {other:?}"),
    }

    // CRC mismatch.
    let mut output = Cursor::new(Vec::new());
    let mut archive = ZipArchiveWriter::new(&mut output);
    let (mut entry, _config) = archive
        .new_file("crc.bin")
        .known_entry(KnownEntry::new(crc, 5, 5))
        .start()
        .unwrap();
    entry.write_all(data).unwrap();
    let err = entry
        .finish(DataDescriptorOutput::new(crc ^ 1, 5))
        .unwrap_err();
    assert!(matches!(
        err.kind(),
        ErrorKind::InvalidChecksum { expected, actual } if *expected == crc && *actual == crc ^ 1
    ));

    // Uncompressed size mismatch.
    let mut output = Cursor::new(Vec::new());
    let mut archive = ZipArchiveWriter::new(&mut output);
    let (mut entry, _config) = archive
        .new_file("size.bin")
        .known_entry(KnownEntry::new(crc, 5, 5))
        .start()
        .unwrap();
    entry.write_all(data).unwrap();
    let err = entry
        .finish(DataDescriptorOutput::new(crc, 6))
        .unwrap_err();
    match err.kind() {
        ErrorKind::InvalidSize { expected, actual } => {
            assert_eq!(*expected, 5);
            assert_eq!(*actual, 6);
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn raw_header_overrides_round_trip() {
    let dos = DosDateTime::from_components(2024, 3, 5, 7, 9, 11).unwrap();
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);

        let (mut plain, _config) = archive
            .new_file("plain.txt")
            .version_made_by(0)
            .version_needed(10)
            .internal_attributes(1)
            .external_attributes(0)
            .dos_datetime(dos)
            .start()
            .unwrap();
        plain.write_all(b"text").unwrap();
        entry_finish(plain, rawzip::crc32(b"text"), 4);

        let (mut exec, _config) = archive
            .new_file("run.sh")
            .version_made_by(0x0317)
            .version_needed(10)
            .internal_attributes(0)
            .external_attributes(0o100755 << 16)
            .dos_datetime(dos)
            .start()
            .unwrap();
        exec.write_all(b"#!/bin/sh\n").unwrap();
        entry_finish(exec, rawzip::crc32(b"#!/bin/sh\n"), 10);

        let (mut link, _config) = archive
            .new_file("link")
            .version_made_by(0x0317)
            .version_needed(10)
            .external_attributes((0o120777 | 0o777) << 16)
            .dos_datetime(dos)
            .start()
            .unwrap();
        link.write_all(b"plain.txt").unwrap();
        entry_finish(link, rawzip::crc32(b"plain.txt"), 9);

        archive
            .new_dir("dir/")
            .version_made_by(0)
            .version_needed(10)
            .internal_attributes(0)
            .external_attributes(0x10)
            .dos_datetime(dos)
            .create()
            .unwrap();

        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let entries: Vec<_> = archive.entries().collect();

    let expect = [
        (b"plain.txt".as_slice(), 0, 10, 0u32, 1u16),
        (b"run.sh".as_slice(), 0x0317, 10, 0o100755u32 << 16, 0),
        (
            b"link".as_slice(),
            0x0317,
            10,
            (0o120777 | 0o777) << 16,
            0,
        ),
        (b"dir/".as_slice(), 0, 10, 0x10, 0),
    ];
    assert_eq!(entries.len(), expect.len());
    for (entry, (name, made_by, needed, external, internal)) in entries.iter().zip(expect) {
        let entry = entry.as_ref().unwrap();
        assert_eq!(entry.file_path().as_ref(), name);
        assert_eq!(entry.version_made_by().as_u16(), made_by, "{name:?}");
        assert_eq!(entry.version_needed(), needed, "{name:?}");
        assert_eq!(entry.external_attributes(), external, "{name:?}");
        assert_eq!(entry.internal_attributes(), internal, "{name:?}");
        assert_eq!(entry.last_modified_dos(), dos, "{name:?}");
        assert_eq!(entry.last_modified(), rawzip::time::ZipDateTimeKind::Local(
            rawzip::time::LocalDateTime::from_components(2024, 3, 5, 7, 9, 10, 0).unwrap()
        ));

        let local = archive.get_entry(entry.wayfinder()).unwrap();
        let local_header = local.local_header();
        assert_eq!(local_header.version_needed(), needed, "{name:?}");
        assert_eq!(local_header.last_modified_dos(), dos, "{name:?}");
    }
}

fn entry_finish<W: Write>(
    entry: rawzip::ZipEntryWriter<'_, W>,
    crc: u32,
    size: u64,
) -> rawzip::WrittenZipEntry {
    entry
        .finish(DataDescriptorOutput::new(crc, size))
        .unwrap()
}

#[test]
fn dos_datetime_and_extended_timestamp_controls() {
    let utc = UtcDateTime::from_components(2023, 6, 15, 14, 30, 45, 0).unwrap();
    let local_wall_clock = DosDateTime::from_components(2023, 6, 15, 16, 30, 44).unwrap();
    let manual_ut = ut_payload(utc.to_unix() as u32);
    let auto_ut = ut_payload(utc.to_unix() as u32);
    let mut output = Cursor::new(Vec::new());

    {
        let mut archive = ZipArchiveWriter::new(&mut output);

        // Explicit local wall-clock DOS timestamp plus a caller-supplied UT.
        let (mut entry, _config) = archive
            .new_file("manual.txt")
            .last_modified(utc)
            .dos_datetime(local_wall_clock)
            .auto_extended_timestamp(false)
            .extra_field(
                ExtraFieldId::EXTENDED_TIMESTAMP,
                &manual_ut,
                Header::LOCAL | Header::CENTRAL,
            )
            .unwrap()
            .start()
            .unwrap();
        entry.write_all(b"manual").unwrap();
        let written = entry
            .finish(DataDescriptorOutput::new(rawzip::crc32(b"manual"), 6))
            .unwrap();
        assert_eq!(written.compressed_size(), 6);

        // Explicit DOS timestamp, no UT at all.
        let (mut entry, _config) = archive
            .new_file("no-ut.txt")
            .dos_datetime(local_wall_clock)
            .start()
            .unwrap();
        entry.write_all(b"none").unwrap();
        entry
            .finish(DataDescriptorOutput::new(rawzip::crc32(b"none"), 4))
            .unwrap();

        // Default behavior: last_modified writes UT to both headers and
        // derives the DOS timestamp from the UTC value.
        let (mut entry, _config) = archive
            .new_file("default.txt")
            .last_modified(utc)
            .start()
            .unwrap();
        assert_eq!(
            entry.last_modified_dos(),
            DosDateTime::from(&utc)
        );
        entry.write_all(b"auto").unwrap();
        entry
            .finish(DataDescriptorOutput::new(rawzip::crc32(b"auto"), 4))
            .unwrap();

        archive.finish().unwrap();
    }

    let bytes = output.into_inner();
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let entries: Vec<_> = archive.entries().collect();

    let expected_dos = [
        ("manual.txt", true, local_wall_clock),
        ("no-ut.txt", false, local_wall_clock),
        ("default.txt", true, DosDateTime::from(&utc)),
    ];
    for (index, (name, expected_ut, expected_dos)) in expected_dos.into_iter().enumerate() {
        let record = entries[index].as_ref().unwrap();
        assert_eq!(record.file_path().as_ref(), name.as_bytes());
        assert_eq!(record.last_modified_dos(), expected_dos, "{name}");
        let central_ut = extra_field(record.extra_fields(), ExtraFieldId::EXTENDED_TIMESTAMP);
        let local = archive.get_entry(record.wayfinder()).unwrap();
        let local_ut = extra_field(
            local.local_header().extra_fields(),
            ExtraFieldId::EXTENDED_TIMESTAMP,
        );
        if expected_ut {
            let expected: &[u8] = if name == "manual.txt" {
                &manual_ut
            } else {
                &auto_ut
            };
            assert_eq!(central_ut, Some(expected), "{name} central UT");
            assert_eq!(local_ut, Some(expected), "{name} local UT");
        } else {
            assert_eq!(central_ut, None, "{name} central UT");
            assert_eq!(local_ut, None, "{name} local UT");
            assert_eq!(local.local_header().last_modified(), record.last_modified());
        }
        if name == "manual.txt" || name == "default.txt" {
            assert_eq!(
                record.last_modified(),
                rawzip::time::ZipDateTimeKind::Utc(utc),
                "{name}"
            );
        }
    }
}

struct SparseBuffer {
    size: u64,
    spans: Vec<(u64, Vec<u8>)>,
}

impl Default for SparseBuffer {
    fn default() -> Self {
        Self {
            size: 0,
            spans: Vec::new(),
        }
    }
}

fn is_all_zero(buf: &[u8]) -> bool {
    const ZEROS: [u8; 256] = [0u8; 256];
    let mut chunks = buf.chunks_exact(ZEROS.len());
    chunks.all(|chunk| chunk == ZEROS) && chunks.remainder().iter().all(|&b| b == 0)
}

impl Write for SparseBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if !is_all_zero(buf) {
            self.spans.push((self.size, buf.to_vec()));
        }
        self.size += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct SparseReader {
    size: u64,
    spans: Vec<(u64, Vec<u8>)>,
}

impl Clone for SparseReader {
    fn clone(&self) -> Self {
        Self {
            size: self.size,
            spans: self.spans.clone(),
        }
    }
}

struct EntryFacts {
    name: Vec<u8>,
    version_made_by: u16,
    version_needed: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    has_data_descriptor: bool,
    external: u32,
    internal: u16,
    local_offset: u64,
    central_offset: u64,
}

impl SparseReader {
    fn read(&self, offset: u64, len: usize) -> Vec<u8> {
        let mut buf = vec![0u8; len];
        buf.truncate(len);
        let end = (offset + len as u64).min(self.size);
        if offset >= end {
            return buf;
        }
        let n = (end - offset) as usize;
        buf[..n].fill(0);
        for (span_off, data) in &self.spans {
            let span_end = span_off + data.len() as u64;
            if span_end <= offset || *span_off >= end {
                continue;
            }
            let from = (*span_off).max(offset);
            let to = span_end.min(end);
            let dst = (from - offset) as usize..(to - offset) as usize;
            let src = (from - span_off) as usize..(to - span_off) as usize;
            buf[dst].copy_from_slice(&data[src]);
        }
        buf
    }
}

impl rawzip::ReaderAt for SparseReader {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        if offset >= self.size {
            return Ok(0);
        }
        let end = (offset + buf.len() as u64).min(self.size);
        let n = (end - offset) as usize;
        let data = self.read(offset, n);
        buf[..n].copy_from_slice(&data);
        Ok(n)
    }
}

#[test]
fn known_entry_zip64_extras_order_and_eocd_version() {
    let mtime = 1_700_000_000u32;
    let manual_ut = ut_payload(mtime);
    let big_uncompressed: u64 = 0x1_0000_0005;
    let big_compressed: u64 = 0x1_0000_0000;
    let big_crc = 0x1234_5678;

    let mut sink = SparseBuffer::default();
    {
        let mut archive = ZipArchiveWriter::new(&mut sink);
        let (mut entry, _config) = archive
            .new_file("big.bin")
            .compression_method(CompressionMethod::STORE)
            .known_entry(KnownEntry::new(big_crc, big_compressed, big_uncompressed))
            .auto_extended_timestamp(false)
            .extra_field(
                ExtraFieldId::EXTENDED_TIMESTAMP,
                &manual_ut,
                Header::LOCAL | Header::CENTRAL,
            )
            .unwrap()
            .version_made_by(0)
            .version_needed(45)
            .start()
            .unwrap();
        let zeros = vec![0u8; 1 << 20];
        for _ in 0..4096 {
            entry.write_all(&zeros).unwrap();
        }
        entry
            .finish(DataDescriptorOutput::new(big_crc, big_uncompressed))
            .unwrap();

        let (mut small, _config) = archive
            .new_file("run.sh")
            .known_entry(KnownEntry::new(0, 3, 3))
            .auto_extended_timestamp(false)
            .version_made_by(0x0317)
            .version_needed(10)
            .external_attributes(0o100755 << 16)
            .start()
            .unwrap();
        small.write_all(b"abc").unwrap();
        small
            .finish(DataDescriptorOutput::new(0, 3))
            .unwrap();

        archive.finish().unwrap();
    }

    let sparse = SparseReader {
        size: sink.size,
        spans: sink.spans,
    };

    let big_local_header = sparse.read(0, 30);
    assert_eq!(
        u16::from_le_bytes(big_local_header[4..6].try_into().unwrap()),
        45
    );
    assert_eq!(
        u16::from_le_bytes(big_local_header[6..8].try_into().unwrap()) & 0x08,
        0
    );
    assert_eq!(
        u32::from_le_bytes(big_local_header[14..18].try_into().unwrap()),
        big_crc
    );
    assert_eq!(
        u32::from_le_bytes(big_local_header[18..22].try_into().unwrap()),
        u32::MAX
    );
    assert_eq!(
        u32::from_le_bytes(big_local_header[22..26].try_into().unwrap()),
        u32::MAX
    );
    let big_name_len = u16::from_le_bytes(big_local_header[26..28].try_into().unwrap()) as usize;
    let big_extra_len = u16::from_le_bytes(big_local_header[28..30].try_into().unwrap()) as usize;
    assert_eq!(big_name_len, b"big.bin".len());
    assert_eq!(big_extra_len, manual_ut.len() + 4 + 4 + 16);

    let big_local_extra = sparse.read(30 + big_name_len as u64, big_extra_len);
    let mut expected_local_extra = Vec::new();
    expected_local_extra.extend_from_slice(&0x5455u16.to_le_bytes());
    expected_local_extra.extend_from_slice(&(manual_ut.len() as u16).to_le_bytes());
    expected_local_extra.extend_from_slice(&manual_ut);
    expected_local_extra.extend_from_slice(&0x0001u16.to_le_bytes());
    expected_local_extra.extend_from_slice(&16u16.to_le_bytes());
    expected_local_extra.extend_from_slice(&big_uncompressed.to_le_bytes());
    expected_local_extra.extend_from_slice(&big_compressed.to_le_bytes());
    assert_eq!(big_local_extra, expected_local_extra);

    let mut buffer = vec![0u8; rawzip::RECOMMENDED_BUFFER_SIZE];
    let end = sparse.size;
    let archive = ZipLocator::new()
        .locate_in_reader(sparse.clone(), &mut buffer, end)
        .map_err(|(_, e)| e)
        .unwrap();
    let mut records = archive.entries(&mut buffer);
    let mut big_facts = None;
    let mut small_facts = None;
    let mut seen = 0;
    while let Some(record) = records.next_entry().unwrap() {
        seen += 1;
        let facts = EntryFacts {
            name: record.file_path().as_ref().to_vec(),
            version_made_by: record.version_made_by().as_u16(),
            version_needed: record.version_needed(),
            crc32: record.crc32(),
            compressed_size: record.compressed_size_hint(),
            uncompressed_size: record.uncompressed_size_hint(),
            has_data_descriptor: record.flags().has_data_descriptor(),
            external: record.external_attributes(),
            internal: record.internal_attributes(),
            local_offset: record.local_header_offset(),
            central_offset: record.central_directory_offset(),
        };
        if facts.name == b"big.bin" {
            big_facts = Some(facts);
        } else if facts.name == b"run.sh" {
            small_facts = Some(facts);
        }
    }
    assert_eq!(seen, 2);
    let big = big_facts.expect("big.bin entry present");
    let small = small_facts.expect("run.sh entry present");

    assert_eq!(big.name, b"big.bin");
    assert_eq!(big.version_made_by, 0);
    assert_eq!(big.version_needed, 45);
    assert_eq!(big.crc32, big_crc);
    assert_eq!(big.compressed_size, big_compressed);
    assert_eq!(big.uncompressed_size, big_uncompressed);
    assert!(!big.has_data_descriptor);
    assert_eq!(big.external, 0);
    assert_eq!(big.internal, 0);

    let small_offset = small.local_offset;
    assert!(small_offset > u32::MAX as u64);
    assert_eq!(small.name, b"run.sh");
    assert_eq!(small.version_made_by, 0x0317);
    assert_eq!(small.version_needed, 10);
    assert_eq!(small.external, 0o100755 << 16);
    assert_eq!(small.internal, 0);
    let small_local = sparse.read(small_offset, 30);
    assert_eq!(u16::from_le_bytes(small_local[4..6].try_into().unwrap()), 10);
    assert_eq!(u16::from_le_bytes(small_local[6..8].try_into().unwrap()) & 0x08, 0);
    assert_eq!(
        u32::from_le_bytes(small_local[18..22].try_into().unwrap()),
        3
    );
    assert_eq!(
        u32::from_le_bytes(small_local[22..26].try_into().unwrap()),
        3
    );
    let small_extra_len = u16::from_le_bytes(small_local[28..30].try_into().unwrap());
    assert_eq!(small_extra_len, 0);

    // Central directory record for big.bin: UT then ZIP64 with both sizes in
    // uncompressed-then-compressed order.
    let big_central = sparse.read(big.central_offset, 46);
    let big_central_name_len = u16::from_le_bytes(big_central[28..30].try_into().unwrap());
    let big_central_extra_len = u16::from_le_bytes(big_central[30..32].try_into().unwrap());
    assert_eq!(big_central_name_len as usize, b"big.bin".len());
    assert_eq!(big_central_extra_len as usize, manual_ut.len() + 4 + 4 + 16);
    let big_central_extra = sparse.read(
        big.central_offset + 46 + big_central_name_len as u64,
        big_central_extra_len as usize,
    );
    assert_eq!(big_central_extra, expected_local_extra);

    // Central directory record for run.sh: only the offset is carried in its
    // ZIP64 extra field.
    let small_central = sparse.read(small.central_offset, 46);
    assert_eq!(
        u16::from_le_bytes(small_central[4..6].try_into().unwrap()),
        0x0317
    );
    assert_eq!(
        u16::from_le_bytes(small_central[6..8].try_into().unwrap()),
        10
    );
    let small_central_name_len = u16::from_le_bytes(small_central[28..30].try_into().unwrap());
    let small_central_extra_len = u16::from_le_bytes(small_central[30..32].try_into().unwrap());
    assert_eq!(small_central_extra_len, 12);
    let small_central_extra = sparse.read(
        small.central_offset + 46 + small_central_name_len as u64,
        12,
    );
    let mut expected_small_extra = Vec::new();
    expected_small_extra.extend_from_slice(&0x0001u16.to_le_bytes());
    expected_small_extra.extend_from_slice(&8u16.to_le_bytes());
    expected_small_extra.extend_from_slice(&small_offset.to_le_bytes());
    assert_eq!(small_central_extra, expected_small_extra);

    // ZIP64 EOCD record: version made by is the maximum across entries.
    let archive_end = archive.end_offset();
    let zip64_eocd_offset = archive_end - 22 - 20 - 56;
    let eocd = sparse.read(zip64_eocd_offset, 56);
    assert_eq!(
        u32::from_le_bytes(eocd[0..4].try_into().unwrap()),
        0x0606_4b50
    );
    assert_eq!(
        u16::from_le_bytes(eocd[12..14].try_into().unwrap()),
        0x0317
    );
    assert_eq!(u16::from_le_bytes(eocd[14..16].try_into().unwrap()), 45);
    assert_eq!(u64::from_le_bytes(eocd[24..32].try_into().unwrap()), 2);
    let cd_size = archive_end - 22 - 20 - 56 - big.central_offset;
    assert_eq!(u64::from_le_bytes(eocd[40..48].try_into().unwrap()), cd_size);
    assert_eq!(
        u64::from_le_bytes(eocd[48..56].try_into().unwrap()),
        big.central_offset
    );
}

#[test]
fn streaming_defaults_are_unchanged() {
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (mut entry, config) = archive.new_file("stream.txt").start().unwrap();
        assert!(entry.flags().has_data_descriptor());
        let mut writer = config.wrap(&mut entry);
        writer.write_all(b"stream").unwrap();
        let (_, desc) = writer.finish().unwrap();
        entry.finish(desc).unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    assert_eq!(u16::from_le_bytes(bytes[6..8].try_into().unwrap()) & 0x08, 0x08);
    assert_eq!(u16::from_le_bytes(bytes[4..6].try_into().unwrap()), 20);
    assert_eq!(u32::from_le_bytes(bytes[14..18].try_into().unwrap()), 0);

    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let entry = archive.entries().next().unwrap().unwrap();
    assert!(entry.flags().has_data_descriptor());
    assert_eq!(entry.version_made_by().as_u16(), 20);
    assert_eq!(entry.version_needed(), 20);
    let local = archive.get_entry(entry.wayfinder()).unwrap();
    assert!(local.data_descriptor().unwrap().is_some());
}

#[test]
fn known_entry_uncompressed_only_zip64_central_extra() {
    let data = b"12345";
    let crc = rawzip::crc32(data);
    let uncompressed: u64 = 0x1_0000_0000;
    let name = "uncompressed-only.bin";
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (mut entry, _config) = archive
            .new_file(name)
            .known_entry(KnownEntry::new(crc, data.len() as u64, uncompressed))
            .start()
            .unwrap();
        entry.write_all(data).unwrap();
        entry
            .finish(DataDescriptorOutput::new(crc, uncompressed))
            .unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();

    // Local header stores both size sentinels and a ZIP64 extra with both
    // 64-bit sizes in uncompressed-then-compressed order.
    assert_eq!(u16::from_le_bytes(bytes[4..6].try_into().unwrap()), 45);
    assert_eq!(u16::from_le_bytes(bytes[6..8].try_into().unwrap()) & 0x08, 0);
    assert_eq!(u32::from_le_bytes(bytes[18..22].try_into().unwrap()), u32::MAX);
    assert_eq!(u32::from_le_bytes(bytes[22..26].try_into().unwrap()), u32::MAX);
    let local_extra_len = u16::from_le_bytes(bytes[28..30].try_into().unwrap()) as usize;
    assert_eq!(local_extra_len, 20);
    let local_extra = &bytes[30 + name.len()..30 + name.len() + local_extra_len];
    let mut expected_local = Vec::new();
    expected_local.extend_from_slice(&1u16.to_le_bytes());
    expected_local.extend_from_slice(&16u16.to_le_bytes());
    expected_local.extend_from_slice(&uncompressed.to_le_bytes());
    expected_local.extend_from_slice(&(data.len() as u64).to_le_bytes());
    assert_eq!(local_extra, expected_local);

    // Central extra carries only the at-or-above-threshold field.
    let cd = central_header_offset(&bytes);
    assert_eq!(u16::from_le_bytes(bytes[cd + 6..cd + 8].try_into().unwrap()), 45);
    let central_extra_len = u16::from_le_bytes(bytes[cd + 30..cd + 32].try_into().unwrap()) as usize;
    assert_eq!(central_extra_len, 12);
    let central_extra = &bytes[cd + 46 + name.len()..cd + 46 + name.len() + central_extra_len];
    let mut expected_central = Vec::new();
    expected_central.extend_from_slice(&1u16.to_le_bytes());
    expected_central.extend_from_slice(&8u16.to_le_bytes());
    expected_central.extend_from_slice(&uncompressed.to_le_bytes());
    assert_eq!(central_extra, expected_central);

    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let record = archive.entries().next().unwrap().unwrap();
    assert_eq!(record.compressed_size_hint(), data.len() as u64);
    assert_eq!(record.uncompressed_size_hint(), uncompressed);
}

#[test]
fn known_entry_with_data_writer_and_crc_options() {
    let data = b"wrapped known entry";
    let crc = rawzip::crc32(data);

    // config.wrap computes the CRC32 and uncompressed size for a STORE entry.
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (mut entry, config) = archive
            .new_file("wrapped.txt")
            .known_entry(KnownEntry::new(crc, data.len() as u64, data.len() as u64))
            .start()
            .unwrap();
        let mut writer = config.wrap(&mut entry);
        writer.write_all(data).unwrap();
        let (_, desc) = writer.finish().unwrap();
        entry.finish(desc).unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    assert_eq!(
        u32::from_le_bytes(bytes[14..18].try_into().unwrap()),
        crc
    );
    assert_eq!(
        u32::from_le_bytes(bytes[18..22].try_into().unwrap()),
        data.len() as u32
    );
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let local = archive
        .get_entry(archive.entries().next().unwrap().unwrap().wayfinder())
        .unwrap();
    assert_eq!(local.data(), data);

    // Crc32Option::Skip supplies zero, accepted when the known CRC is zero.
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (mut entry, config) = archive
            .new_file("skip.txt")
            .known_entry(KnownEntry::new(0, data.len() as u64, data.len() as u64))
            .crc32(Crc32Option::Skip)
            .start()
            .unwrap();
        let mut writer = config.wrap(&mut entry);
        writer.write_all(data).unwrap();
        let (_, desc) = writer.finish().unwrap();
        entry.finish(desc).unwrap();
        archive.finish().unwrap();
    }

    // A nonzero known CRC rejects the zero Skip result.
    let mut output = Cursor::new(Vec::new());
    let mut archive = ZipArchiveWriter::new(&mut output);
    let (mut entry, config) = archive
        .new_file("skip-bad.txt")
        .known_entry(KnownEntry::new(crc, data.len() as u64, data.len() as u64))
        .crc32(Crc32Option::Skip)
        .start()
        .unwrap();
    let mut writer = config.wrap(&mut entry);
    writer.write_all(data).unwrap();
    let (_, desc) = writer.finish().unwrap();
    let err = entry.finish(desc).unwrap_err();
    assert!(matches!(
        err.kind(),
        ErrorKind::InvalidChecksum { expected, actual } if *expected == crc && *actual == 0
    ));
}

#[test]
fn rejected_known_entry_does_not_corrupt_later_entries() {
    let data = b"12345";
    let crc = rawzip::crc32(data);
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        let (mut bad, _config) = archive
            .new_file("rejected.txt")
            .comment(b"bad comment")
            .known_entry(KnownEntry::new(crc, 5, 5))
            .start()
            .unwrap();
        bad.write_all(data).unwrap();
        assert!(bad.finish(DataDescriptorOutput::new(crc, 6)).is_err());

        let (mut good, _config) = archive
            .new_file("accepted.txt")
            .comment(b"good comment")
            .start()
            .unwrap();
        good.write_all(b"ok").unwrap();
        good.finish(DataDescriptorOutput::new(rawzip::crc32(b"ok"), 2))
            .unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let entries: Vec<_> = archive.entries().collect();
    assert_eq!(entries.len(), 1);
    let record = entries[0].as_ref().unwrap();
    assert_eq!(record.file_path().as_ref(), b"accepted.txt");
    assert_eq!(record.comment().as_bytes(), b"good comment");
    let local = archive.get_entry(record.wayfinder()).unwrap();
    assert_eq!(local.data(), b"ok");
}

#[test]
fn zip64_eocd_version_made_by_empty_and_default_max() {
    // Empty archive past 4 GiB: no entries, so version made by is 0.
    let mut output = Cursor::new(Vec::new());
    let archive = ZipArchiveWriter::builder()
        .with_offset(u32::MAX as u64 + 1)
        .build(&mut output);
    archive.finish().unwrap();
    let bytes = output.into_inner();
    let eocd_start = bytes.len() - 22 - 20 - 56;
    let eocd = &bytes[eocd_start..eocd_start + 56];
    assert_eq!(
        u32::from_le_bytes(eocd[0..4].try_into().unwrap()),
        0x0606_4b50
    );
    assert_eq!(u16::from_le_bytes(eocd[12..14].try_into().unwrap()), 0);
    assert_eq!(u64::from_le_bytes(eocd[24..32].try_into().unwrap()), 0);

    // Default version made by is the maximum across entries: the default
    // UNIX|45 (0x032D) beats the default FAT|45 (0x002D).
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::builder()
            .with_offset(u32::MAX as u64 + 1)
            .build(&mut output);
        let (mut entry, _config) = archive.new_file("plain").start().unwrap();
        entry.write_all(b"x").unwrap();
        entry
            .finish(DataDescriptorOutput::new(rawzip::crc32(b"x"), 1))
            .unwrap();
        let (mut entry, _config) = archive
            .new_file("unix")
            .unix_permissions(0o644)
            .start()
            .unwrap();
        entry.write_all(b"y").unwrap();
        entry
            .finish(DataDescriptorOutput::new(rawzip::crc32(b"y"), 1))
            .unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    // Past 4 GiB both local and central default version needed to 45.
    assert_eq!(u16::from_le_bytes(bytes[4..6].try_into().unwrap()), 45);
    let cd = central_header_offset(&bytes);
    assert_eq!(u16::from_le_bytes(bytes[cd + 6..cd + 8].try_into().unwrap()), 45);
    let pos = bytes
        .windows(4)
        .rposition(|window| window == 0x0606_4b50u32.to_le_bytes())
        .expect("ZIP64 EOCD present");
    let eocd = &bytes[pos..pos + 56];
    assert_eq!(
        u16::from_le_bytes(eocd[12..14].try_into().unwrap()),
        0x032d
    );
}

#[test]
fn directory_extended_timestamp_controls() {
    let utc = UtcDateTime::from_components(2024, 1, 2, 3, 4, 6, 0).unwrap();
    let auto_ut = ut_payload(utc.to_unix() as u32);
    let manual_ut = ut_payload(1_700_000_000);
    let dos = DosDateTime::from_components(2024, 1, 2, 3, 4, 6).unwrap();
    let mut output = Cursor::new(Vec::new());
    {
        let mut archive = ZipArchiveWriter::new(&mut output);
        archive
            .new_dir("auto/")
            .last_modified(utc)
            .create()
            .unwrap();
        archive
            .new_dir("manual/")
            .last_modified(utc)
            .dos_datetime(dos)
            .auto_extended_timestamp(false)
            .extra_field(
                ExtraFieldId::EXTENDED_TIMESTAMP,
                &manual_ut,
                Header::LOCAL | Header::CENTRAL,
            )
            .unwrap()
            .create()
            .unwrap();
        archive.finish().unwrap();
    }
    let bytes = output.into_inner();
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let records: Vec<_> = archive.entries().collect();

    let auto_record = records[0].as_ref().unwrap();
    assert_eq!(auto_record.file_path().as_ref(), b"auto/");
    assert_eq!(auto_record.last_modified_dos(), DosDateTime::from(&utc));
    assert_eq!(
        extra_field(auto_record.extra_fields(), ExtraFieldId::EXTENDED_TIMESTAMP),
        Some(auto_ut.as_slice())
    );
    let local = archive.get_entry(auto_record.wayfinder()).unwrap();
    assert_eq!(
        extra_field(
            local.local_header().extra_fields(),
            ExtraFieldId::EXTENDED_TIMESTAMP
        ),
        Some(auto_ut.as_slice())
    );

    let manual_record = records[1].as_ref().unwrap();
    assert_eq!(manual_record.file_path().as_ref(), b"manual/");
    assert_eq!(manual_record.last_modified_dos(), dos);
    assert_eq!(
        extra_field(manual_record.extra_fields(), ExtraFieldId::EXTENDED_TIMESTAMP),
        Some(manual_ut.as_slice())
    );
    let local = archive.get_entry(manual_record.wayfinder()).unwrap();
    assert_eq!(
        extra_field(
            local.local_header().extra_fields(),
            ExtraFieldId::EXTENDED_TIMESTAMP
        ),
        Some(manual_ut.as_slice())
    );
    assert_eq!(
        manual_record.last_modified(),
        rawzip::time::ZipDateTimeKind::Utc(UtcDateTime::from_unix(1_700_000_000))
    );
}
