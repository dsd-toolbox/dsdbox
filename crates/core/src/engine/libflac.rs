//! Safe wrapper around the libFLAC stream encoder (Xiph reference encoder, through `libflac-sys`).
//! Besides `mount::system` this is the only module in the crate with `unsafe` code. The encoder writes through a Rust
//! `File` (callbacks), so paths are never passed to C (non-ASCII paths work on Windows) and every
//! I/O error comes back as an `io::Error`.
//!
//! Rules kept here: every libFLAC return code is checked; the encoder, its metadata blocks and the
//! callback state are freed in the right order in `Drop` on every path (including an abandoned or
//! failed encode); no callback can unwind into C.

use libflac_sys as sys;
use std::ffi::{c_char, c_void, CString};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

/// Compression level used by dsdbox (`flac -8`).
pub const LEVEL: u32 = 8;

/// Most values written for one tag. libFLAC adds up the length of all comments again on every append, so the
/// time grows with the square of the count and a crafted tag of millions of values would hang the job.
const MAX_VALUES: usize = 64;

/// Most bytes of comments in one file. A FLAC metadata block holds less than 16 MiB; the encoder refuses to start with more.
const MAX_COMMENT_BYTES: usize = 1 << 20;

/// File state the C callbacks write through.
struct Sink {
    file: File,
    /// First I/O error seen inside a callback, reported by the call that failed.
    error: Option<std::io::Error>,
}

struct Metadata(*mut sys::FLAC__StreamMetadata);

impl Drop for Metadata {
    fn drop(&mut self) {
        // SAFETY: the pointer came from FLAC__metadata_object_new and is deleted exactly once.
        unsafe { sys::FLAC__metadata_object_delete(self.0) }
    }
}

pub struct Encoder {
    raw: *mut sys::FLAC__StreamEncoder,
    /// Declared after the encoder pointer; both are released in `Drop`, encoder first.
    sink: Box<Sink>,
    /// libFLAC keeps pointers to these until the encoder is deleted.
    metadata: Vec<Metadata>,
    initialized: bool,
}

/// Stream parameters.
pub struct Params {
    pub rate: u32,
    pub bits: u32,
    pub channels: u32,
    /// Exact number of frames when known (0 = unknown).
    pub total_frames: u64,
    pub block_frames: u32,
    /// Ogg FLAC (`.oga`) instead of native FLAC.
    pub ogg: bool,
}

pub struct Picture<'a> {
    pub mime: &'a str,
    pub data: &'a [u8],
}

fn cstr(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| "text contains a NUL byte".to_string())
}

/// The Vorbis comment values for one tag text from the input file. A NUL separates several values of one tag (ID3v2.4
/// stores several artists that way): each becomes a comment of its own. U+FFFE and U+FFFF, which libFLAC refuses, become
/// U+FFFD; a byte order mark at the start of a value (each UTF-16 value may carry one) is dropped, and so are empty values.
/// Values after the first `MAX_VALUES` are left out.
fn comment_values(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split('\0')
        .map(|v| {
            v.trim_start_matches('\u{FEFF}')
                .trim()
                .replace(['\u{FFFE}', '\u{FFFF}'], "\u{FFFD}")
        })
        .filter(|v| !v.is_empty())
        .take(MAX_VALUES)
}

impl Encoder {
    /// Creates the encoder writing to `file` (opened for reading and writing, since the encoder
    /// rewrites the stream header at the end). A comment or cover that FLAC cannot hold is left out.
    pub fn new(file: File, p: &Params, comments: &[(&str, &str)], cover: Option<Picture>) -> Result<Self, String> {
        // SAFETY: plain constructor; null means out of memory.
        let raw = unsafe { sys::FLAC__stream_encoder_new() };
        if raw.is_null() {
            return Err("out of memory".into());
        }
        let mut enc = Encoder {
            raw,
            sink: Box::new(Sink { file, error: None }),
            metadata: Vec::new(),
            initialized: false,
        };
        enc.configure(p)?;
        enc.set_metadata(comments, cover)?;
        enc.init(p.ogg)?;
        Ok(enc)
    }

    fn check(&self, ok: i32, what: &str) -> Result<(), String> {
        if ok != 0 {
            Ok(())
        } else {
            Err(format!("libFLAC rejected {what} ({})", self.state()))
        }
    }

    fn state(&self) -> String {
        // SAFETY: raw is a live encoder; the returned string is static.
        unsafe {
            let s = sys::FLAC__stream_encoder_get_resolved_state_string(self.raw);
            if s.is_null() {
                "unknown state".into()
            } else {
                std::ffi::CStr::from_ptr(s).to_string_lossy().into_owned()
            }
        }
    }

    fn configure(&mut self, p: &Params) -> Result<(), String> {
        // SAFETY (all calls): raw is a live encoder that is not initialised yet.
        unsafe {
            self.check(sys::FLAC__stream_encoder_set_channels(self.raw, p.channels), "the channel count")?;
            self.check(sys::FLAC__stream_encoder_set_bits_per_sample(self.raw, p.bits), "the bit depth")?;
            self.check(sys::FLAC__stream_encoder_set_sample_rate(self.raw, p.rate), "the sample rate")?;
            self.check(
                sys::FLAC__stream_encoder_set_compression_level(self.raw, LEVEL),
                "the compression level",
            )?;
            self.check(sys::FLAC__stream_encoder_set_blocksize(self.raw, p.block_frames), "the block size")?;
            if p.total_frames > 0 {
                self.check(
                    sys::FLAC__stream_encoder_set_total_samples_estimate(self.raw, p.total_frames),
                    "the length",
                )?;
            }
            if p.ogg {
                // Any serial works; it only has to differ between chained streams.
                let serial = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |d| d.subsec_nanos() as i32 ^ d.as_secs() as i32);
                self.check(
                    sys::FLAC__stream_encoder_set_ogg_serial_number(self.raw, serial.into()),
                    "the Ogg serial",
                )?;
            }
        }
        Ok(())
    }

    fn set_metadata(&mut self, comments: &[(&str, &str)], cover: Option<Picture>) -> Result<(), String> {
        if !comments.is_empty() {
            // SAFETY: new object, owned by `Metadata` from here on.
            let obj = unsafe { sys::FLAC__metadata_object_new(sys::FLAC__METADATA_TYPE_VORBIS_COMMENT) };
            if obj.is_null() {
                return Err("out of memory".into());
            }
            let obj = Metadata(obj);
            let mut stored = false;
            let mut room = MAX_COMMENT_BYTES;
            for (k, v) in comments {
                let k = cstr(k)?;
                for v in comment_values(v) {
                    // The block stores each comment as a length of 4 bytes and `NAME=value`.
                    let size = 4 + k.as_bytes().len() + 1 + v.len();
                    if size > room {
                        continue; // left out; a smaller one may still fit
                    }
                    let v = cstr(&v)?;
                    // SAFETY: v is a NUL-terminated string of v.as_bytes().len() bytes, valid for the call.
                    let legal =
                        unsafe { sys::FLAC__format_vorbiscomment_entry_value_is_legal(v.as_ptr().cast(), v.as_bytes().len() as u32) };
                    if legal == 0 {
                        continue; // a tag is never a reason to fail a conversion
                    }
                    // SAFETY: entry is filled by libFLAC (malloc); with copy=true append duplicates it, so we free ours.
                    unsafe {
                        let mut entry: sys::FLAC__StreamMetadata_VorbisComment_Entry = std::mem::zeroed();
                        // The names are our own and the value was checked, so only the allocation can fail here.
                        if sys::FLAC__metadata_object_vorbiscomment_entry_from_name_value_pair(&mut entry, k.as_ptr(), v.as_ptr()) == 0 {
                            return Err("out of memory".into());
                        }
                        let ok = sys::FLAC__metadata_object_vorbiscomment_append_comment(obj.0, entry, 1);
                        libc::free(entry.entry.cast::<c_void>());
                        if ok == 0 {
                            return Err("libFLAC could not store a tag".into());
                        }
                    }
                    room -= size;
                    stored = true;
                }
            }
            if stored {
                self.metadata.push(obj);
            }
        }
        // A MIME type outside printable ASCII is not allowed in a PICTURE block: leave the picture out, keep the audio.
        let cover = cover.filter(|p| p.mime.bytes().all(|b| (0x20..=0x7E).contains(&b)));
        if let Some(pic) = cover {
            let mime = cstr(pic.mime)?;
            let len = u32::try_from(pic.data.len()).map_err(|_| "cover picture is too large".to_string())?;
            // SAFETY: new object, owned by `Metadata`; the setters copy the buffers (copy=1), so the
            // pointers need only be valid for the call.
            unsafe {
                let obj = sys::FLAC__metadata_object_new(sys::FLAC__METADATA_TYPE_PICTURE);
                if obj.is_null() {
                    return Err("out of memory".into());
                }
                let obj = Metadata(obj);
                (*obj.0).data.picture.type_ = sys::FLAC__STREAM_METADATA_PICTURE_TYPE_FRONT_COVER;
                if sys::FLAC__metadata_object_picture_set_mime_type(obj.0, mime.as_ptr() as *mut c_char, 1) == 0 {
                    return Err("libFLAC could not store the picture type".into());
                }
                if sys::FLAC__metadata_object_picture_set_data(obj.0, pic.data.as_ptr() as *mut u8, len, 1) == 0 {
                    return Err("libFLAC could not store the picture".into());
                }
                let mut why: *const c_char = std::ptr::null();
                // A picture libFLAC still refuses is left out (`obj` frees it); the audio is written.
                if sys::FLAC__metadata_object_picture_is_legal(obj.0, &mut why) != 0 {
                    self.metadata.push(obj);
                }
            }
        }
        if !self.metadata.is_empty() {
            let mut ptrs: Vec<*mut sys::FLAC__StreamMetadata> = self.metadata.iter().map(|m| m.0).collect();
            // SAFETY: the pointers stay valid as long as `self.metadata` (until after the encoder is deleted);
            // libFLAC copies the array itself.
            let ok = unsafe { sys::FLAC__stream_encoder_set_metadata(self.raw, ptrs.as_mut_ptr(), ptrs.len() as u32) };
            self.check(ok, "the metadata")?;
        }
        Ok(())
    }

    fn init(&mut self, ogg: bool) -> Result<(), String> {
        let data = (&mut *self.sink as *mut Sink).cast::<c_void>();
        // SAFETY: `sink` is boxed, so the pointer is stable, and it outlives the encoder (see Drop).
        let status = unsafe {
            if ogg {
                sys::FLAC__stream_encoder_init_ogg_stream(self.raw, Some(read_cb), Some(write_cb), Some(seek_cb), Some(tell_cb), None, data)
            } else {
                sys::FLAC__stream_encoder_init_stream(self.raw, Some(write_cb), Some(seek_cb), Some(tell_cb), None, data)
            }
        };
        if status != sys::FLAC__STREAM_ENCODER_INIT_STATUS_OK {
            return Err(format!("libFLAC could not start the encoder: {}", init_status(status)));
        }
        self.initialized = true;
        Ok(())
    }

    fn io_error(&mut self) -> Option<String> {
        self.sink.error.take().map(|e| format!("write failed: {e}"))
    }

    /// Encodes `frames` interleaved frames.
    pub fn write(&mut self, samples: &[i32], frames: usize) -> Result<(), String> {
        let frames = u32::try_from(frames).map_err(|_| "block is too large".to_string())?;
        // SAFETY: the caller guarantees samples.len() >= frames * channels (checked by the caller in flac.rs).
        let ok = unsafe { sys::FLAC__stream_encoder_process_interleaved(self.raw, samples.as_ptr(), frames) };
        if ok == 0 {
            return Err(self.io_error().unwrap_or_else(|| format!("libFLAC failed ({})", self.state())));
        }
        Ok(())
    }

    /// Flushes the last block and rewrites the stream header; consumes the encoder.
    pub fn finish(mut self) -> Result<(), String> {
        // SAFETY: live, initialised encoder.
        let ok = unsafe { sys::FLAC__stream_encoder_finish(self.raw) };
        self.initialized = false;
        if ok == 0 {
            return Err(self
                .io_error()
                .unwrap_or_else(|| format!("libFLAC failed to finish ({})", self.state())));
        }
        if let Some(e) = self.sink.error.take() {
            return Err(format!("write failed: {e}"));
        }
        self.sink.file.flush().map_err(|e| format!("write failed: {e}"))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: delete finishes an initialised encoder itself (it may still call the write callback, so
        // `sink` is still alive here) and frees it; metadata and sink drop afterwards, as fields.
        unsafe { sys::FLAC__stream_encoder_delete(self.raw) }
    }
}

fn init_status(s: sys::FLAC__StreamEncoderInitStatus) -> String {
    // SAFETY: the table is a static array of C strings indexed by status.
    unsafe {
        let table = sys::FLAC__StreamEncoderInitStatusString.as_ptr();
        let p = *table.add(s as usize);
        if p.is_null() {
            format!("status {s}")
        } else {
            std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

// SAFETY (callbacks): `client_data` is the `Sink` that `Encoder::init` registered; libFLAC calls these
// only from inside the encoder calls that `Encoder` makes on its own thread, so there is no aliasing.
// Nothing here panics.
unsafe fn sink<'a>(p: *mut c_void) -> &'a mut Sink {
    &mut *p.cast::<Sink>()
}

unsafe extern "C" fn write_cb(
    _e: *const sys::FLAC__StreamEncoder,
    buffer: *const u8,
    bytes: usize,
    _samples: u32,
    _frame: u32,
    data: *mut c_void,
) -> sys::FLAC__StreamEncoderWriteStatus {
    let s = sink(data);
    let buf = std::slice::from_raw_parts(buffer, bytes);
    match s.file.write_all(buf) {
        Ok(()) => sys::FLAC__STREAM_ENCODER_WRITE_STATUS_OK,
        Err(e) => {
            s.error = Some(e);
            sys::FLAC__STREAM_ENCODER_WRITE_STATUS_FATAL_ERROR
        }
    }
}

unsafe extern "C" fn read_cb(
    _e: *const sys::FLAC__StreamEncoder,
    buffer: *mut u8,
    bytes: *mut usize,
    data: *mut c_void,
) -> sys::FLAC__StreamEncoderReadStatus {
    let s = sink(data);
    let buf = std::slice::from_raw_parts_mut(buffer, *bytes);
    match s.file.read(buf) {
        Ok(0) => {
            *bytes = 0;
            sys::FLAC__STREAM_ENCODER_READ_STATUS_END_OF_STREAM
        }
        Ok(n) => {
            *bytes = n;
            sys::FLAC__STREAM_ENCODER_READ_STATUS_CONTINUE
        }
        Err(e) => {
            s.error = Some(e);
            sys::FLAC__STREAM_ENCODER_READ_STATUS_ABORT
        }
    }
}

unsafe extern "C" fn seek_cb(_e: *const sys::FLAC__StreamEncoder, offset: u64, data: *mut c_void) -> sys::FLAC__StreamEncoderSeekStatus {
    let s = sink(data);
    match s.file.seek(SeekFrom::Start(offset)) {
        Ok(_) => sys::FLAC__STREAM_ENCODER_SEEK_STATUS_OK,
        Err(e) => {
            s.error = Some(e);
            sys::FLAC__STREAM_ENCODER_SEEK_STATUS_ERROR
        }
    }
}

unsafe extern "C" fn tell_cb(
    _e: *const sys::FLAC__StreamEncoder,
    offset: *mut u64,
    data: *mut c_void,
) -> sys::FLAC__StreamEncoderTellStatus {
    let s = sink(data);
    match s.file.stream_position() {
        Ok(p) => {
            *offset = p;
            sys::FLAC__STREAM_ENCODER_TELL_STATUS_OK
        }
        Err(e) => {
            s.error = Some(e);
            sys::FLAC__STREAM_ENCODER_TELL_STATUS_ERROR
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{comment_values, MAX_VALUES};

    #[test]
    fn a_tag_text_becomes_values_libflac_accepts() {
        let v = |t: &str| comment_values(t).collect::<Vec<_>>();
        assert_eq!(v("A"), ["A"]);
        assert_eq!(v("A\0B"), ["A", "B"]);
        assert_eq!(v("A\0\u{FEFF}B\0\0"), ["A", "B"]);
        assert_eq!(v("x\u{FFFF}y\u{FFFE}"), ["x\u{FFFD}y\u{FFFD}"]);
        assert!(v("\0 \0").is_empty());
        // empty values do not count towards the limit
        assert_eq!(v(&"\0a".repeat(MAX_VALUES)).len(), MAX_VALUES);
        assert_eq!(v(&"a\0\0".repeat(MAX_VALUES + 1)).len(), MAX_VALUES);
    }
}
