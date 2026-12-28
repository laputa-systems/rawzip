## v0.7.2 - December 28th, 2026

Port upstream rawzip v0.5.3 reader fixes:

- `ExtraFieldId::WINDOWS_NT_SECURITY_DESCRIPTOR` was `0x4653` instead of `0x4453` ("SD", APPNOTE 4.6.1).
- The default `ReaderAt::read_exact_at` and internal read loops retry `Interrupted` errors.
- `ReaderAt` impls for `&T`, `&mut T`, `Arc<T>`, `Rc<T>`, and `Box<T>` forward `read_exact_at`; `MutexReader` implements it with one lock and one pair of seeks per read; the locator's `Marker` forwards it.
- The locator's comment probe reads from the inner reader so it does not set the mark and force a re-read of the zip64 locator currently in the scan buffer.

## v0.7.1 - December 27th, 2026

Fix a corrupt central directory after a writer entry failed or was not finished. When `ZipFileBuilder::start` or `ZipDirBuilder::create` returned an error, or when a `ZipEntryWriter` was dropped without `finish`, the names and comments of all subsequent entries were written at the wrong positions. The central directory then disagreed with the local headers, and no error was returned. Each entry now records the start position of its name and comment. Ported from upstream rawzip v0.5.3.

## v0.7.0 - December 26th, 2026

ZIP64 boundary conditions now follow the specification's "too small to hold" rule and Git's archive output: a field strictly greater than its 32-bit (or 16-bit entry count) limit triggers ZIP64, while a value at the limit stays in the classic record.

### Breaking change: ZIP64 triggers are strict `>`

- Local and central ZIP64 extra fields and the default "version needed to extract" of `45` now trigger when a compressed size, uncompressed size, or local header offset is greater than `0xFFFFFFFF` (previously at or above). A size of exactly `0xFFFFFFFF` is written as-is with no extra field.
- The ZIP64 end of central directory record and locator are written when the entry count exceeds `0xFFFF`, or the central directory's size or offset exceeds `0xFFFFFFFF`. An archive with exactly 65,535 entries, or entries whose local header offset is exactly `0xFFFFFFFF`, stays classic. Previously any entry needing ZIP64 also wrote the ZIP64 trailer, so a compressible entry over 4 GiB with a small central directory still emitted the trailer; the trailer is now omitted there, matching Git.
- Once a ZIP64 extra field is emitted, its payload still carries every field at or above `0xFFFFFFFF` in order: uncompressed size, compressed size, local header offset.
- The data descriptor still uses 64-bit sizes when either size is at or above `0xFFFFFFFF`.

This supersedes the inclusive (`>=`) thresholds described in v0.6.0.

### Additions

- `utf8_flag(bool)` on `ZipFileBuilder` and `ZipDirBuilder` forces the general purpose UTF-8 flag (bit 11) on or off after path resolution. Combined with `EntryPath::verbatim`, a caller can write exact path bytes that carry the UTF-8 flag.
- `DosDateTime::from_raw(packed_time, packed_date)` constructs an MS-DOS timestamp from raw packed words without validation or clamping, for producers that pack dates outside 1980-2107 arithmetically. `from_components` and `From<&ZipDateTime>` keep their validation and clamping.

## v0.6.0 - December 26th, 2026

Writer and reader additions for callers that must reproduce Git's archive serialization:

- `ZipFileBuilder::known_entry` writes an entry whose CRC32 and sizes are known before the local file header. The local header carries the actual CRC32 and sizes with the data descriptor flag clear, and no trailing data descriptor is written. `ZipEntryWriter::finish` validates the compressed byte count written and the supplied CRC32 and uncompressed size. When the compressed or uncompressed size is at least `0xFFFFFFFF`, the local header stores size sentinels and a local ZIP64 extra field with both 64-bit sizes (uncompressed, then compressed).
- Raw header overrides on file and directory builders: `internal_attributes`, `external_attributes`, `version_made_by`, and `version_needed`.
- Explicit timestamps: `dos_datetime` sets the MS-DOS timestamp in both headers, and `auto_extended_timestamp(false)` disables the automatic 0x5455 Extended Timestamp extra field. By default `last_modified` now writes the Extended Timestamp to both the local and central headers (previously central only).
- `DosDateTime::from_components` constructs an MS-DOS timestamp from wall-clock components, and `DosDateTime` converts from any `ZipDateTime` timezone.
- The ZIP64 end of central directory record's "version made by" is the maximum effective "version made by" across entries, or 0 for an empty archive (previously 45).
- Reader getters: `ZipFileHeaderRecord::version_needed`, `ZipFileHeaderRecord::internal_attributes`, and `ZipLocalFileHeader::version_needed`.

ZIP64 thresholds remain inclusive (`>=`): the writer switches to ZIP64 at `0xFFFF` entries and `0xFFFFFFFF` sizes or offsets, while Git's classic records clamp at strict `>`. Both agree for the boundary cases exercised by Git's archive tests. The central directory ZIP64 extra field carries only fields at or above the threshold, ordered uncompressed size, compressed size, then local header offset.

## v0.5.2 - October 4th, 2026

Fix central directory iteration that did not end after a parse error. The slice `Iterator` and the reader `next_entry` returned the same error forever, so callers that skip errors (for example, `filter_map(Result::ok)`) did not stop. An error now ends iteration, and `ZipSliceEntries` implements `FusedIterator`.

Fix incorrect local header reads stemming from a `u64::MAX` overflow summing a Zip64 local header offset with prelude data. Debug builds panicked and release builds wrapped silently. An `Eof` is now returned.

Fix 32-bit targets (eg: wasm32) with zip data of 4 GiB or more. In a few instances, a `u64` was narrowed to a `usize` in arithmetic.

- Reading an entry with 4 GiB or more remaining returned short reads, or a false EOF at exactly 4 GiB (#198, thanks @MarSoft)
- A local header offset of 4 GiB or more read from the wrong position instead of returning an error
- Central directory iteration with 4 GiB or more remaining returned a false `Eof`
- A `max_search_space` of 4 GiB or more could miss the end of central directory record, or not stop the search

64-bit targets are not affected.

Fix timestamps outside the supported date range. When writing, dates after `2106-02-07 06:28:15 UTC` now use the maximum extended timestamp instead of wrapping to an earlier date. `UtcDateTime::from_unix` also clamps values outside years 1 through 65535. Reading standard ZIP timestamp fields is unchanged.

## v0.5.1 - July 13th, 2026

Additional zip file edge cases are now covered:

- Detect Zip64 end of central directory records even when the classic record omits Zip64 sentinel values
- Yield trailing nameless entries in the central directory reader
- Presence of central directory digital signature record is a successful iteration termination
- Align reader rejection of partial central directory entries with slice iteration

## v0.5.0 - July 11th, 2026

> Oh boy, look how big the changelog is. Surely, this library has lost its way.

The good news is that the breaking changes are minimal or esoteric and rawzip is still the same low-level, lean, BYO-dependencies that you know and love. The goal for 0.5 has been a focus on correctness and exposing the foundation to be built ontop of for years to come. This includes exposing primitives to allow reading and writing encrypted, both ZipCrypto and WinZip AES (again, without dependencies).

The most visible change will be the deprecation of the enum:

```rust
CompressionMethod::Deflate
```

in favor of associated constants:

```rust
CompressionMethod::DEFLATE
```

The reason is to prevent breaking changes in the future by properly modeling unknown compression methods that may be defined in future spec revisions. PR (#132)(<https://github.com/nickbabcock/rawzip/pull/132>)

### Breaking Changes

- Fix incorrect compression methods:
  - 10: Terse -> DclImplode (PKWARE DCL Imploding, old IBM TERSE)
  - 16: add Cmpsc (IBM z/OS CMPSC Compression)
  - 18: Lz77 -> Terse (IBM TERSE new)
  - 19: add Lz77 (IBM LZ77 z Architecture)
- `CompressionMethod` is a newtype over `u16` instead of an enum
- Remove `ReaderAt` type parameter on `ZipVerifier`
- `ZipReader::claim_verifier` borrows self and is infallible
- Remove accidentally exposed (and unused) `StackVecIter`
- Remove redundant getters on `ZipVerification`
- Remove `ZipSliceArchive::as_bytes` as `get_ref` is strictly better
- Undeprecate `ZipSliceArchive::into_reader` as `into_reader_archive`, now constrained to `T: ReaderAt`
- Rename `ZipSliceArchive::into_zip_archive` to `into_cursor_archive`
- Remove `MissingZip64EndOfCentralDirectory` error kind as it is no longer possible to trigger
- Relocate `ZipSliceEntry::{file_path,extra_fields}` behind lifetime accurate `ZipSliceEntry::local_header`
- Seal `TimeZoneMarker` trait
- Remove deprecated `ZipFileBuilder::create`
- Change `ErrorKind::BufferTooSmall` to carry the required buffer capacity
- `ZipEntryWriter::finish` now returns a `WrittenZipEntry` instead of only compressed byte count.
- `ZipDirBuilder::create` now returns a `WrittenZipEntry` instead of `()`.

### Performance

- CRC calculation throughput improvement of 10%
- Improve end of central directory (EOCD) detection by 2-8x with SWAR detection
- Adopt adaptive window scanning for (EOCD) for Read implementations starting at 1 KiB for a 20x speedup

### Features and Changes

- Expose the slice reading APIs under "no std" and "no alloc" cargo feature flags
- Add `EntryFlags` to expose the general purpose bit flags on file entries
- Add `ZipFileHeaderRecord::version_made_by` returning a `VersionMadeBy` with a `CreatorSystem` and zip version
- Add `ZipFileHeaderRecord::external_attributes` to expose the raw external file attributes
- Add `ZipFileHeaderRecord::comment` for zip entry central directory comment
- Allow writing file names encoded as byte verbatim without requiring UTF-8 through `EntryPath` argument
- Add ability to write archive and central directory comments
- Add flags and DOS time accessors after local header is written
- Add `MAX_CENTRAL_DIRECTORY_RECORD_SIZE` to size buffers according to pathologically large central directories
- Built-in CRC/size verification is now central-directory authoritative and never reads the trailing data descriptor to bring rawzip in line with other zip file libraries
- Add functions for extracting zip entry data descriptors for those that want to cross validate values
- Add `ExtraFieldId::AES` and an integration test demonstrating how to read AES encrypted zip files
- Add `ZipFileBuilder::encrypted` to set the encryption general purpose bit (caller is still responsible for actually doing the encryption).
- Add `ZipSliceArchive::get_ref` and  `into_inner` to borrow or recover the underlying data
- Add `Add ZipArchive::get_mut` to mutably access the reader
- Add `DataDescriptorOutput::new` to write compressed content without recompression
- Expose local header crc, uncompressed size, and compressed size
- Expose `Crc32` streaming accumulator
- Preserve trailing slash in directories when normalization required
- Implement ReaderAt for unsized `[u8]` slice, unlocking `ReaderAt` for `Box<[u8]>`, `Arc<[u8]>`, and `Rc<[u8]>`
- Implement ReaderAt for `Cow<[u8]>`
- Verifying readers now unconditionally verify all CRCs values (similar to other zip libraries) instead of treating a CRC value of 0 as special (like go's) signal to skip verification.
- Add `From<ZipSliceArchive<impl ReaderAt>> for ZipArchive<R>`
- Fill out implementation of `rawzip::Error::source`
- Raise minimum supported Rust version (MSRV) to 1.85 and move to the 2024 edition
- Fix classic zip with 65536 entries failure to parse edge case
- Fix failure to parse zip64 files that have a central directory size >= 4 GiB
- Fix zip64 writer detection when central directory size >= 4 GiB
- Fix missing zip64 extra field when writing directory entries past 4 GiB
- Fix trailing slashes present in writer file entries in normalization
- Fix `ZipEntry::local_header` panic if underlying file content changes
- Fix manual `UtcDateTime::from_unix` construction for negative Unix timestamps
- Update display and debug implementations for `CompressionMethod`
- Set the MS-DOS directory attribute in the external file attributes of written directory entries

## v0.4.4 - March 9th, 2026

- Fix reader-backed `verifying_reader` CRC validation for entries without a data descriptor so corrupted data is rejected when the CRC comes from the central directory

## v0.4.3 - December 22nd, 2025

- Update ZipSliceArchive to prefer impl-side `AsRef<[u8]>` constraint
- Include LICENSE.txt, assets, and test code in published package

## v0.4.2 - November 21st, 2025

- Add `ZipSliceArchive::into_zip_archive` that guarantees a `ReaderAt` implementation
- Deprecate `ZipSliceArchive::into_reader` that did not make the same guarantee
- Add `Debug` implementations to public types

## v0.4.1 - August 27nd, 2025

Allow additional zip files to be parsed where the central directory may be relocated or where attempting to auto-correct the central directory location based on the end of the central directory record and size of central directory would lead to an unintended offset.

## v0.4.0 - August 22nd, 2025

### Breaking Changes

#### Removed `base_offset()` method

The base offset method has been removed as it was documented as giving the zip archive start offset. The documentation was misleading, as the calculation represents the difference between expected and actual EOCD location, which, under some circumstances could return the starting offset of the zip archive.

To find the true start of the zip archive, iterate through central directory entries and find the minimum `local_header_offset()`. In the vast majority of cases the first entry should signal the start of the zip file.

```rust
// Before (v0.3.x)
let start = archive.base_offset();

// After (v0.4.0)
let start = archive
    .entries()
    .map(|x| x.expect("<error handling>").local_header_offset())
    .min()
    .unwrap_or(archive.directory_offset())
```

#### `ZipLocator::locate_in_reader`

To allow starting a zip search from an arbitrary offset in a stream, the `ZipLocator::locate_in_reader` has been updated to take a starting offset instead of requiring a `Seek` implementation to calculate the reader length.

```rust
// Before (v0.3.x)
let locator = ZipLocator::new();
let archive = locator.locate_in_reader(reader, &mut buffer)
    .map_err(|(_, e)| e)?;

// After (v0.4.0)
let end_offset = reader.seek(std::io::SeekFrom::End(0))?;
let archive = locator.locate_in_reader(reader, &mut buffer, end_offset)
    .map_err(|(_, e)| e)?;
```

#### `ZipFileBuilder::create` deprecation

`ZipFileBuilder::create()` has been deprecated in favor of `ZipFileBuilder::start()`, which allows propagation of the newly introduced crc32 customization option into the uncompressed data writer, `ZipDataWriter`.

```rust
// Before (v0.3.x)
let file = archive.new_file("file.txt").create()?;
let mut encoder = flate2::write::DeflateEncoder::new(&mut file, flate2::Compression::default());
let mut writer = rawzip::ZipDataWriter::new(encoder);
std::io::copy(&mut &data[..], &mut writer)?;
let _ = file.finish(descriptor)?;

// After (v0.4.0)
let (mut entry, config) = archive.new_file("file.txt").start()?;
let encoder = flate2::write::DeflateEncoder::new(&mut entry, flate2::Compression::default());
let mut writer = config.wrap(encoder);
std::io::copy(&mut &data[..], &mut writer)?;
let _ = entry.finish(descriptor)?;
```

#### `ZipArchive::comment`

`ZipArchive::comment` returns a `RangeReader` instead of `ZipString` in order to achieve zero heap allocation parsing of zip files.

Zip slice archives are unaffected.

Both slice archives and reader archives will validate enough data is present for the comment to be read prior to returning a parsed archive.

```rust
// Before (v0.3.x)
assert_eq!(archive.comment().as_bytes(), b"This is a zipfile comment.");

// After (v0.4.0)
let mut comment_reader = archive.comment();
let comment_len = comment_reader.remaining() as usize;
let mut comment_buffer = vec![0u8; comment_len];
comment_reader.read_exact(&mut comment_buffer).unwrap();
assert_eq!(comment_buffer.as_slice(), b"This is a zipfile comment.");
```

#### Lifetimes

`ZipReader` and `ZipVerifier` no longer have an explicit lifetime parameter that is tied to the reference of the underlying Zip archive.

```rust
// Before (v0.3.x)
rawzip::ZipReader<'_, R>

// After (v0.4.0)
rawzip::ZipReader<&R>
```

### Features and fixes

- Added write API to customize crc32 calculation
- Added extra field API on local and central directory entries
- Added file name API for local file entries
- Added crc32 value on central directory entries
- Added central directory offset on central directory entries
- Added `ZipArchive::into_inner()` to recover underlying reader
- Added method to get current stream offset when creating a zip file
- Added ReaderAt implementations for smart pointers
- Added mechanisms to recover from a false EOCD signature by adding `eocd_offset` on errors and zip archives.
- Added inherent `as_bytes` method for zip file paths to allow easier extraction of underlying byte data
- Added end of central directory offset on zip archives for facilitating false EOCD recovery
- Fixed offset overflow issues in zip slice archives
- Performance optimizations
  - Amortized file name allocations on the write path
  - Added support for creating archive writers with initial capacity
  - Improved Windows file handling by avoiding a mutex

## v0.3.1 - July 13th, 2025

- Fix file name lifetime tied to the archive writer

## v0.3.0 - July 12th, 2025

### Breaking Changes

As an author of several libraries and applications that rely rawzip, breaking changes pain me. Especially as one mantra of rawzip is to be a dependable foundation where one expects long term stability and infrequent releases. I think with this release, the goal is close to being realized.

There are three breaking changes.

The following methods have been replaced:

```rust
ZipFileHeaderRecord::file_safe_path()
ZipFileHeaderRecord::file_raw_path()
```

and consolidated with a single entrypoint:

```rust
ZipFileHeaderRecord::file_path()
```

Getting the raw bytes of the file path becomes:

```rust
let raw = entry.file_path().as_ref();
```

And retrieving the UTF-8 string becomes:

```rust
let s = entry.file_path().try_normalize()?.as_ref();
let owned = String::from(entry.file_path().try_normalize()?);
```

Another breaking change is the writer API. `ZipEntryOptions` has been removed:

```rust
archive.new_dir("my_dir/")?;
archive.new_file(
    "my_dir/file.txt",
    rawzip::ZipEntryOptions::default().compression_method(CompressionMethod::Deflate)
)?;
```

And is replaced with a builder API.

```rust
archive.new_dir("my_dir/").create()?;
archive.new_file("file.txt")
    .compression_method(CompressionMethod::Deflate)
    .create()?;
```

The last breaking change is how the central directory iteration is terminated. Previously, iteration would terminate when an entry would fail to parse and the anticipated number of entries had been encountered. Now, iteration is terminated once the end of central directory marker is reached.

## Additional changes

- Added zip64 write capabilities
- Read and write last modified timestamps and permissions on zip and zip64 files
- Added `ZipEntry::compressed_data_range()` methods for offsets of compressed data to guard against overlapping zip entries
- Improved zip writer's UTF-8 flag handling
- Improved performance of central directory iteration for slice and readers

## v0.2.0 - May 26th, 2025

- Expose `ErrorKind` as part of public API
- Impl Iterator for ZipSliceEntries
- Remove accidental types as part of public API
- Derive `Debug` for `MutexReader`
- Fix slice archive panic on truncated eocd entry
- Fix inconsistent behavior for truncated eocd64 between reader and slice archives
- Fix inconsistent behavior for truncated zip comments between reader and slice archives
- Fix zip archive reader reading zeros instead of EOF
- Fix zip archive reader comment detection

## v0.1.0 - March 1th, 2025

The v0.1.0 release signifies that I'm satisfied with overall APIs for reading and writing. There are still plenty of missing aspects that would be useful for a general purpose zip library reader (like timestamps, permissions, etc) as well as writer (zip64), but these can be incorporated onto the current foundations as time and use cases permits.

- Add `ZipSliceArchive::as_bytes` to get access to the underlying input byte stream
- Add `ZipSliceEntry::claim_verifier`
- Change `ZipLocator::locate_in_slice` to return input ownership when there is an error
- Change `ZipSliceArchive` to be generic over any type that implements `AsRef<&[u8]>`
- Rename `RawZipWriter` to `ZipDataWriter`
- Rename `ZipSliceArchive::into_owned` to `into_reader`

## v0.0.7 - February 18th, 2025

- Update `ZipSliceArchive` to pull compressed data size from central directory instead of local file header

## v0.0.6 - February 14th, 2025

- Add the ability to create Zip files

## v0.0.5 - February 11th, 2025

- Improved support for zips with arbitrary leading data
- Expose base offset of where the zip file begins proper
- Expose inner ReaderAt with `get_ref`

## v0.0.4 - February 8th, 2025

- Add exposure of file local header offset
- Add `Debug` and `Clone` implementations to most structs
- Add `ReaderError` to `ZipLocator` to return file ownership back to caller on failure

## v0.0.3 - February 6th, 2025

- Add an `into_owned` to transform a `ZipSliceArchive` into a `ZipArchive`
- Standardize on "verifying_reader" nomenclature

## v0.0.2 - February 1st, 2025

- Update zip verification API
- Update safe file path to remove drive letters
- ZipVerifier to automatically verify at end of stream
- Expose additional types

## v0.0.1 - January 30th, 2025

- Initial workable, pre-alpha release
