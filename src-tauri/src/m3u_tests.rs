use super::*;

fn file(path: &Path, uri: &str, title: &str) -> LibraryFile {
    LibraryFile { path: path.to_owned(), item: NewPlaylistItem {
        media_locator: MediaLocator::Local { uri: uri.to_owned() },
        metadata: PlaylistItemMetadata { title: title.to_owned(), artist: "Banda".into(), album: "Disco".into(), duration: Some(61.4) },
    } }
}

#[test]
fn reads_bom_latin1_crlf_and_comments() {
    assert_eq!(entries(b"\xef\xbb\xbf#EXTM3U\r\n#EXTINF:1,x\r\n  Can\xc3\xa7\xc3\xa3o.flac \r\n\r\n"), ["Canção.flac"]);
    assert_eq!(entries(b"Can\xe7\xe3o.flac\n"), ["Canção.flac"]);
    assert_eq!(entries(b"a.flac\rb.flac"), ["a.flac", "b.flac"]);
}

#[test]
fn matches_only_library_files_and_lists_urls_without_secrets() {
    let root = Path::new("/music");
    let library = [file(&root.join("A/um.flac"), "sqlite-track://1/a", "Um"), file(&root.join("B/dois.flac"), "sqlite-track://1/b", "Dois")];
    let text = b"um.flac\n..\\B\\dois.flac\n/music/A/um.flac\nsumiu.flac\n../../etc/passwd\nhttp://user:pw@host:32400/a.flac?X-Plex-Token=SEGREDO\n";
    let found = matching(text, &root.join("A"), &library);
    assert_eq!(found.items.iter().map(|i| i.metadata.title.as_str()).collect::<Vec<_>>(), ["Um", "Dois", "Um"]);
    assert_eq!(found.not_found, ["sumiu.flac", "../../etc/passwd"]);
    assert_eq!(found.urls, ["http://host:32400/a.flac"]);
}

#[test]
fn follows_a_linked_folder_to_the_library_file() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().canonicalize().unwrap().join("real");
    std::fs::create_dir(&real).unwrap();
    std::fs::write(real.join("um.flac"), b"x").unwrap();
    std::os::unix::fs::symlink(&real, temp.path().join("link")).unwrap();
    let library = [file(&real.join("um.flac"), "sqlite-track://1/a", "Um")];
    assert_eq!(matching(b"link/um.flac", temp.path(), &library).items.len(), 1);
}

#[test]
fn a_repeated_name_is_numbered_and_never_replaced() {
    let taken = ["mix".to_owned(), "Mix (2)".to_owned()];
    assert_eq!(free_name(Path::new("/x/Mix.m3u8"), &taken), "Mix (3)");
    assert_eq!(free_name(Path::new("/x/Outra.m3u"), &taken), "Outra");
}

#[test]
fn export_writes_local_files_only_and_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let library = [file(&root.join("A/um.flac"), "sqlite-track://1/a", "Um"),
        file(&root.join("#2.flac"), "sqlite-track://1/b", "Dois")];
    let meta = |title: &str| PlaylistItemMetadata { title: title.into(), artist: "Banda".into(), album: "Disco".into(), duration: None };
    let items = vec![
        (library[0].item.media_locator.clone(), library[0].item.metadata.clone()),
        (MediaLocator::Plex { server_id: "s".into(), part_key: "/library/parts/1/a.flac".into(), rating_key: None, file_path: None }, meta("Plex")),
        (MediaLocator::Navidrome { connection_id: "c".into(), song_id: "s".into(), account_id: None }, meta("Navi")),
        (MediaLocator::Local { uri: "sqlite-cue://1/x/2".into() }, meta("Cue")),
        (MediaLocator::Local { uri: "sqlite-sacd://1/x".into() }, meta("Sacd")),
        (library[1].item.media_locator.clone(), library[1].item.metadata.clone()),
    ];
    let (text, report) = render(&items, &root, &library);
    assert_eq!(report.exported, 2);
    assert_eq!(report.not_exported, ["Banda - Plex", "Banda - Navi", "Banda - Cue", "Banda - Sacd"]);
    assert_eq!(text, "#EXTM3U\n#EXTINF:61,Banda - Um\nA/um.flac\n#EXTINF:61,Banda - Dois\n./#2.flac\n");
    assert!(!text.contains("://"));
    let back = matching(text.as_bytes(), &root, &library);
    assert_eq!(back.items, [library[0].item.clone(), library[1].item.clone()]);
    // Outside the export folder the path is absolute.
    let (elsewhere, _) = render(&items[..1], Path::new("/elsewhere"), &library);
    assert!(elsewhere.contains(&format!("\n{}\n", root.join("A/um.flac").display())));
}

#[test]
fn oversized_and_non_regular_files_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let big = temp.path().join("big.m3u");
    std::fs::File::create(&big).unwrap().set_len(MAX_BYTES + 1).unwrap();
    assert_eq!(read(&big).unwrap_err(), "M3U_TOO_LARGE");
    assert_eq!(read(temp.path()).unwrap_err(), "M3U_READ_FAILED");
}
