pub mod chunks;
pub mod profile;
pub mod rapr;
pub mod rsp;

pub use chunks::*;
pub use profile::*;
pub use rapr::*;
pub use rsp::*;

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_targets::temp_fs::PrivateTempDir;
    use std::fs;
    use std::io::{BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn make_rapr_trace(record_count: u32) -> Vec<u8> {
        let mut buf = vec![0u8; RAPR_HEADER_SIZE + (record_count as usize) * RAPR_SPAN_RECORD_SIZE];
        buf[0..4].copy_from_slice(&RAPR_MAGIC);
        buf[4..6].copy_from_slice(&RAPR_VERSION.to_le_bytes());
        buf[8..12].copy_from_slice(&1u32.to_le_bytes()); // TriCore
        buf[12..16].copy_from_slice(&300_000_000u32.to_le_bytes());
        buf[16..20].copy_from_slice(&record_count.to_le_bytes());
        buf[24..28].copy_from_slice(&(RAPR_SPAN_RECORD_SIZE as u32).to_le_bytes());
        for i in 0..(record_count as usize) {
            let off = RAPR_HEADER_SIZE + i * RAPR_SPAN_RECORD_SIZE;
            buf[off..off + 4].copy_from_slice(&(0x8000_0100u32 + (i as u32) * 0x10).to_le_bytes());
            buf[off + 8..off + 16].copy_from_slice(&(100u64 + (i as u64) * 50).to_le_bytes());
            buf[off + 16..off + 24].copy_from_slice(&(140u64 + (i as u64) * 50).to_le_bytes());
        }
        buf
    }

    fn read_client_packet(stream: &mut TcpStream) -> String {
        let mut b = [0u8; 1];
        loop {
            stream.read_exact(&mut b).unwrap();
            if b[0] == b'$' {
                break;
            }
        }
        let mut payload = Vec::new();
        loop {
            stream.read_exact(&mut b).unwrap();
            if b[0] == b'#' {
                break;
            }
            payload.push(b[0]);
        }
        let mut csum = [0u8; 2];
        stream.read_exact(&mut csum).unwrap();
        stream.write_all(b"+").unwrap();
        String::from_utf8(payload).unwrap()
    }

    #[test]
    fn parse_rapr_header_total_len_computes_exact_size_and_rejects_corrupt_headers() {
        let trace = make_rapr_trace(3);
        assert_eq!(parse_rapr_header_total_len(&trace[..32]).unwrap(), 32 + 120);

        let zero_span = make_rapr_trace(0);
        assert_eq!(parse_rapr_header_total_len(&zero_span[..32]).unwrap(), 32);

        let mut bad_magic = trace[..32].to_vec();
        bad_magic[0..4].copy_from_slice(b"NOPE");
        assert!(
            parse_rapr_header_total_len(&bad_magic)
                .unwrap_err()
                .contains("magic")
        );

        let mut bad_ver = trace[..32].to_vec();
        bad_ver[4..6].copy_from_slice(&2u16.to_le_bytes());
        assert!(
            parse_rapr_header_total_len(&bad_ver)
                .unwrap_err()
                .contains("version")
        );

        let mut bad_rec_sz = trace[..32].to_vec();
        bad_rec_sz[24..28].copy_from_slice(&48u32.to_le_bytes());
        assert!(
            parse_rapr_header_total_len(&bad_rec_sz)
                .unwrap_err()
                .contains("record size")
        );
    }

    #[test]
    fn rsp_rapr_header_self_describing_and_bounds_check() {
        let trace = make_rapr_trace(2);
        let trace_clone = trace.clone();
        let buf_addr: u32 = 0x7002_0000;
        let halt_addr: u32 = 0x7010_0020;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            assert_eq!(read_client_packet(&mut s), format!("Z0,{halt_addr:x},2"));
            s.write_all(&encode_rsp_packet("OK")).unwrap();
            assert_eq!(read_client_packet(&mut s), "c");
            s.write_all(&encode_rsp_packet("S05")).unwrap();

            // Header read (32 bytes)
            assert_eq!(read_client_packet(&mut s), format!("m{buf_addr:x},20"));
            s.write_all(&encode_rsp_packet(&encode_hex_lower(&trace_clone[..32])))
                .unwrap();

            // Remaining 80 bytes at buf_addr + 32
            assert_eq!(
                read_client_packet(&mut s),
                format!("m{:x},50", buf_addr + 32)
            );
            s.write_all(&encode_rsp_packet(&encode_hex_lower(&trace_clone[32..])))
                .unwrap();

            assert_eq!(read_client_packet(&mut s), "k");
        });

        let stream = TcpStream::connect(addr).unwrap();
        let mut reader = BufReader::new(stream);
        let captured = run_rsp_session_with_options(
            &mut reader,
            halt_addr,
            buf_addr,
            QemuLenSource::RaprHeader {
                fallback: Some(FallbackLenSource::TriCoreRegD2),
            },
            2,
            None,
            RspSessionOptions {
                allow_hw_breakpoint_fallback: false,
                detach_on_exit: false,
                min_bytes: RAPR_HEADER_SIZE,
                max_bytes: DEFAULT_MAX_CAPTURE_BYTES,
                ram_windows: Some((TC4D9XP_PROFILE.name, TC4D9XP_PROFILE.ram_windows)),
            },
        )
        .unwrap();
        server.join().unwrap();
        assert_eq!(captured, trace);
    }

    #[test]
    fn rsp_rapr_rejects_corrupted_record_count_exceeding_ram_window() {
        // Header claims 10,000 records (~400 KB), exceeding TC4D9XP DSPR0 window
        let mut corrupt_hdr = make_rapr_trace(0);
        corrupt_hdr[16..20].copy_from_slice(&10_000u32.to_le_bytes());

        let buf_addr: u32 = 0x7002_0000;
        let halt_addr: u32 = 0x7010_0020;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = read_client_packet(&mut s);
            s.write_all(&encode_rsp_packet("OK")).unwrap();
            let _ = read_client_packet(&mut s);
            s.write_all(&encode_rsp_packet("S05")).unwrap();
            let _ = read_client_packet(&mut s);
            s.write_all(&encode_rsp_packet(&encode_hex_lower(&corrupt_hdr)))
                .unwrap();
        });

        let stream = TcpStream::connect(addr).unwrap();
        let mut reader = BufReader::new(stream);
        let err = run_rsp_session_with_options(
            &mut reader,
            halt_addr,
            buf_addr,
            QemuLenSource::RaprHeader {
                fallback: Some(FallbackLenSource::TriCoreRegD2),
            },
            2,
            None,
            RspSessionOptions {
                allow_hw_breakpoint_fallback: false,
                detach_on_exit: false,
                min_bytes: RAPR_HEADER_SIZE,
                max_bytes: DEFAULT_MAX_CAPTURE_BYTES,
                ram_windows: Some((TC4D9XP_PROFILE.name, TC4D9XP_PROFILE.ram_windows)),
            },
        )
        .unwrap_err();
        server.join().unwrap();
        assert!(err.contains("refusing non-RAM"), "{err}");
    }

    #[test]
    fn lexical_chunk_reassembly_combines_directory_in_order() {
        let td = PrivateTempDir::new("rustauto-capture-chunks").unwrap();
        fs::write(td.path().join("chunk_02.bin"), b"WORLD").unwrap();
        fs::write(td.path().join("chunk_01.bin"), b"HELLO_").unwrap();
        let combined = read_reassembled_chunks(&[td.path().to_path_buf()]).unwrap();
        assert_eq!(combined, b"HELLO_WORLD");
    }
}
