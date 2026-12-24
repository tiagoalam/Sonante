//! Used only by scripts/dev/automount_vm.sh, inside its virtual machine.
//! `make DB MUSIC` indexes a small library; `read DB` reads its details the way
//! Sonante does after opening, a few files at a time.
use sonante_sqlite_catalog::Catalog;
use std::path::Path;

fn wav(seed: usize) -> Vec<u8> {
    let data = vec![(seed % 251) as u8; 4410];
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + data.len() as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend(44_100u32.to_le_bytes());
    bytes.extend(88_200u32.to_le_bytes());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(data);
    bytes
}

fn main() {
    let arguments = std::env::args().collect::<Vec<_>>();
    let database = Path::new(&arguments[2]);
    match arguments[1].as_str() {
        "make" => {
            let album = Path::new(&arguments[3]).join("album");
            std::fs::create_dir_all(&album).unwrap();
            for index in 0..40 { std::fs::write(album.join(format!("{index:02}.wav")), wav(index)).unwrap(); }
            Catalog::open(database).unwrap().add_source(Path::new(&arguments[3]), "Music").unwrap();
            rusqlite::Connection::open(database).unwrap().execute_batch("DELETE FROM track_details").unwrap();
        }
        "read" => {
            let mut catalog = Catalog::open(database).unwrap();
            let pending = catalog.pending_details().unwrap();
            let started = std::time::Instant::now();
            let mut written = 0;
            for batch in pending.chunks(16) {
                written += catalog.read_pending_details(batch, &|| true).unwrap().written;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            println!("pending={} written={written} ms={}", pending.len(), started.elapsed().as_millis());
        }
        other => panic!("unknown command {other}"),
    }
}
