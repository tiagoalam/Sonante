use super::*;

fn flac(comments: &[&str]) -> Vec<u8> {
    let mut block = Vec::new();
    block.extend(0u32.to_le_bytes());
    block.extend((comments.len() as u32).to_le_bytes());
    for comment in comments { block.extend((comment.len() as u32).to_le_bytes()); block.extend(comment.as_bytes()); }
    let mut bytes = b"fLaC".to_vec();
    bytes.extend([0, 0, 0, 34]);
    bytes.extend([0x10, 0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0x0a, 0xc4, 0x42, 0xf0, 0, 0, 0, 0]);
    bytes.extend([0; 16]);
    bytes.push(0x84);
    bytes.extend(&(block.len() as u32).to_be_bytes()[1..]);
    bytes.extend(block);
    bytes
}

#[test]
fn credits_are_read_into_their_own_file_which_can_be_deleted_and_read_again() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    for (album, files) in [("Um", vec![vec!["ALBUM=Um", "LABEL=Elenco", "ORIGINALDATE=1964", "PERFORMER=Ana (piano)"], vec!["ALBUM=Um", "LABEL=Elenco", "PRODUCER=Bia"]]),
        ("Dois", vec![vec!["ALBUM=Dois", "ORIGINALDATE=1970"], vec!["ALBUM=Dois", "ORIGINALDATE=1971"]]), ("Nada", vec![vec!["ALBUM=Nada"]])] {
        std::fs::create_dir_all(root.join(album)).unwrap();
        for (number, comments) in files.iter().enumerate() {
            std::fs::write(root.join(album).join(format!("{number}.flac")), flac(comments)).unwrap();
        }
    }
    let library = SqliteLibraryState::open(temp.path().join("db/catalog.sqlite3")).unwrap();
    library.add_source_for_tests(&root);
    let progress = Progress::default();
    assert!(view(&library, &progress).unwrap().albums.is_empty());
    assert!(!path(&library).exists(), "looking does not create the file");
    let catalog = std::fs::read(library.database_path()).unwrap();
    let listed = library.local_browser_albums().unwrap();

    read(&library, &progress).unwrap();
    assert_eq!((progress.done.load(Ordering::Acquire), progress.total.load(Ordering::Acquire)), (5, 5));
    let shown = view(&library, &progress).unwrap().albums;
    let of = |title: &str| shown.get(&listed.iter().find(|album| album.title == title).unwrap().id);
    let first = of("Um").unwrap();
    assert_eq!((first.labels.clone(), first.original_year, first.producers.clone()), (vec!["Elenco".to_string()], Some(1964), vec!["Bia".to_string()]));
    assert_eq!(first.performers, [("Ana".to_string(), Some("piano".to_string()))]);
    assert!(of("Dois").is_none(), "two different years say nothing");
    assert!(of("Nada").is_none());

    // Nothing is read twice, and the catalog is not written.
    read(&library, &progress).unwrap();
    assert_eq!(progress.total.load(Ordering::Acquire), 0);
    assert_eq!(std::fs::read(library.database_path()).unwrap(), catalog);
    // The files of the album on screen are read first.
    let all = members(&library).unwrap();
    let mut order: Vec<&Member> = all.iter().collect();
    let id = &listed.iter().find(|album| album.title == "Um").unwrap().id;
    bring_forward(&library, id, &mut order).unwrap();
    assert!(order[..2].iter().all(|member| member.relative.starts_with("Um")));
    assert!(order[2..].iter().all(|member| !member.relative.starts_with("Um")));
    // A damaged copy is replaced.
    std::fs::write(path(&library), b"not a database").unwrap();
    for suffix in ["-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{suffix}", path(&library).display())); }
    read(&library, &progress).unwrap();
    assert_eq!(progress.total.load(Ordering::Acquire), 5);
    assert_eq!(view(&library, &progress).unwrap().albums.len(), 1);
}
