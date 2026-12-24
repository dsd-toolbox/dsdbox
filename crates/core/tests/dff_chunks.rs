//! The DFF reader of the vendored audioproof crate against chunk sizes that lie. The vendored crate's own tests do
//! not run here, so these check each new snapshot (vendor/VENDORED.md).

use audioproof::dsd::{write_file, DsdFile, Kind};
use std::sync::mpsc;
use std::time::Duration;

/// `12 + size` wraps to 0 in 64 bits: the unchecked walk came back to the same chunk for ever.
const WRAPS: u64 = 0xFFFF_FFFF_FFFF_FFF4;

fn chunk(id: &[u8; 4], size: u64, body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.extend_from_slice(&size.to_be_bytes());
    v.extend_from_slice(body);
    v
}

fn dff(chunks: &[u8]) -> Vec<u8> {
    let mut body = b"DSD ".to_vec();
    body.extend_from_slice(chunks);
    chunk(b"FRM8", body.len() as u64, &body)
}

/// Open `bytes` as a file on another thread, so that an endless loop fails the test instead of hanging it.
fn open_error(bytes: Vec<u8>) -> String {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crafted.dff");
        std::fs::write(&path, bytes).unwrap();
        let _ = tx.send(DsdFile::open(&path).err().map(|e| e.to_string()));
    });
    rx.recv_timeout(Duration::from_secs(20))
        .expect("the reader did not return")
        .expect("the crafted file was accepted")
}

#[test]
fn a_top_level_chunk_size_that_wraps_is_an_error() {
    let e = open_error(dff(&chunk(b"JUNK", WRAPS, &[0; 16])));
    assert!(e.contains("missing data"), "{e}");
}

#[test]
fn a_chunk_size_that_wraps_inside_prop_is_an_error() {
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"JUNK", WRAPS, &[0; 16]));
    let e = open_error(dff(&chunk(b"PROP", prop.len() as u64, &prop)));
    assert!(e.contains("missing data"), "{e}");
}

/// `analyse_file` calls `validate` after `open`, so a file that lost its end is refused there.
#[test]
fn a_file_with_less_audio_than_its_data_chunk_says_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cut.dff");
    write_file(&path, Kind::Dff, &[vec![1i8; 24]], 2_822_400).unwrap();
    let whole = std::fs::read(&path).unwrap();
    std::fs::write(&path, &whole[..whole.len() - 2]).unwrap(); // the pad byte and one byte of audio
    let e = DsdFile::open(&path).unwrap().validate().unwrap_err().to_string();
    assert!(e.contains("shorter than its header says"), "{e}");
}

/// Odd chunk sizes have a pad byte; some writers leave out the last one of the file.
#[test]
fn a_plain_file_with_an_odd_data_chunk_still_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plain.dff");
    write_file(&path, Kind::Dff, &[vec![1i8; 24]], 2_822_400).unwrap();
    let whole = std::fs::read(&path).unwrap();
    for bytes in [&whole[..], &whole[..whole.len() - 1]] {
        std::fs::write(&path, bytes).unwrap();
        let f = DsdFile::open(&path).unwrap();
        f.validate().unwrap();
        assert_eq!((f.channels, f.rate, f.samples, f.data_bytes), (1, 2_822_400, 24, 3));
    }
}
