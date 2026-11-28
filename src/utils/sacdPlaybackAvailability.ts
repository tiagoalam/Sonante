type SacdAlbumAvailability = {
  media_kind?: string;
  area_slot?: string;
  playback_available?: boolean;
};

export function canPlayLocalAlbum(
  album: SacdAlbumAvailability,
  playbackAvailable: boolean,
): boolean {
  if (!playbackAvailable) return false;
  if (album.media_kind === "sacd_iso") {
    return album.area_slot === "stereo";
  }
  return album.playback_available !== false;
}
