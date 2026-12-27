//! FLAC files of a Plex server reach the engine through the same loopback bridge
//! as Jellyfin and Subsonic, so that what the engine receives can be witnessed
//! (the header of those very bytes, and every fault of the transfer). The bytes
//! are the ones the server sends; anything else keeps its direct address.
use crate::{audio::MediaLocator, navidrome::{api, proxy}};
use std::{collections::HashMap, sync::{Arc, Mutex, OnceLock}, time::Duration};

/// Far above the longest queue; past it a track keeps its direct address.
const MOST: usize = 100_000;

struct Bridge {
    port: u16,
    secret: String,
    client: reqwest::Client,
    stop: Arc<tokio::sync::Notify>,
    /// Address on the server to the number the engine asks for, and back.
    known: Mutex<(HashMap<String, usize>, Vec<String>)>,
}

impl proxy::Upstream for Bridge {
    fn active(&self) -> bool { true }
    fn secret(&self) -> &str { &self.secret }
    fn original(&self, song: &str) -> Result<reqwest::RequestBuilder, String> {
        let index: usize = song.parse().map_err(|_| "PLEX_STREAM_UNKNOWN")?;
        let known = self.known.lock().map_err(|_| "PLEX_STREAM_UNKNOWN")?;
        let address = known.1.get(index).ok_or("PLEX_STREAM_UNKNOWN")?;
        Ok(self.client.get(address))
    }
}

impl Bridge {
    fn open() -> Option<Arc<Self>> {
        // No total deadline: a paused engine holds a transfer for as long as it likes.
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(3))
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(Duration::from_secs(20))
            .no_gzip().no_brotli().no_deflate().no_zstd()
            .build().ok()?;
        let (listener, port) = proxy::bind().ok()?;
        let bridge = Arc::new(Self { port, secret: api::random().ok()?, client,
            stop: Arc::new(tokio::sync::Notify::new()), known: Mutex::default() });
        proxy::start(listener, Arc::downgrade(&bridge), bridge.stop.clone());
        Some(bridge)
    }

    fn address(&self, direct: &str) -> Option<String> {
        let mut known = self.known.lock().ok()?;
        let index = match known.0.get(direct) {
            Some(index) => *index,
            None => {
                let index = known.1.len();
                if index >= MOST { return None; }
                known.1.push(direct.to_owned());
                known.0.insert(direct.to_owned(), index);
                index
            }
        };
        Some(format!("http://127.0.0.1:{}/nav/{}/{}", self.port, self.secret, api::proxy_id(&index.to_string())?))
    }
}

static BRIDGE: OnceLock<Option<Arc<Bridge>>> = OnceLock::new();

/// The address to give the engine for a track resolved as `uri`.
pub(crate) fn for_engine(locator: &MediaLocator, uri: String) -> String {
    let MediaLocator::Plex { part_key, .. } = locator else { return uri };
    let flac = part_key.to_ascii_lowercase().ends_with(".flac");
    // A library mounted on this machine resolves to a path, not to the server.
    if !flac || !(uri.starts_with("http://") || uri.starts_with("https://")) { return uri; }
    BRIDGE.get_or_init(Bridge::open).as_ref().and_then(|bridge| bridge.address(&uri)).unwrap_or(uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_flac_part_of_a_server_goes_through_the_bridge() {
        let part = |key: &str| MediaLocator::Plex { server_id: "s".into(), part_key: key.into(), rating_key: None, file_path: None };
        let direct = "http://server.invalid:32400/library/parts/1/file.flac?X-Plex-Token=TEST";
        let given = for_engine(&part("/library/parts/1/file.FLAC"), direct.into());
        assert!(given.starts_with("http://127.0.0.1:"), "{given}");
        // The engine never sees the server or the token, and asks the same address again.
        assert!(!given.contains("TEST") && !given.contains("server.invalid"));
        assert_eq!(for_engine(&part("/library/parts/1/file.FLAC"), direct.into()), given);
        let song = api::decode_proxy_id(given.rsplit('/').next().unwrap()).unwrap();
        let bridge = BRIDGE.get().unwrap().as_ref().unwrap();
        assert_eq!(proxy::Upstream::original(&**bridge, &song).unwrap().build().unwrap().url().as_str(), direct);
        assert!(proxy::Upstream::original(&**bridge, "999999").is_err());
        // Other formats, a mounted library and other sources keep their address.
        assert_eq!(for_engine(&part("/library/parts/2/file.mp3"), direct.into()), direct);
        assert_eq!(for_engine(&part("/library/parts/1/file.flac"), "/mnt/music/a.flac".into()), "/mnt/music/a.flac");
        assert_eq!(for_engine(&MediaLocator::Local { uri: "a.flac".into() }, "a.flac".into()), "a.flac");
    }
}
