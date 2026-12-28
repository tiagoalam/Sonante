# Sonante LAN remote — API v1 (beta)

The desktop application remains the player. The web controller sends commands;
no audio is streamed to the browser. The Sonante Remote Android app opens this web UI,
and app and page are updated separately: app 0.1.0 and 0.2.0 both work with Sonante
0.9.0 to 0.9.6. The web UI has artwork and poster layouts, transport, seeking,
supported volume control, a paginated playback queue, and library browsing by source,
artist, genre, year, folder, playlist and collection.
Audio-reactive visualizers are not included.

## Enable and pair

In Sonante, enable **Sonante Remote** in Preferences → Network & Services and apply an unprivileged port (default 8787). Open the displayed IPv4 address from a device on the same trusted local network. Sonante must remain running.

Generate a pairing code on the desktop. It lasts 120 seconds, permits one pairing,
and closes after five incorrect guesses. The QR code contains the access URL and
temporary code in the URL fragment; it contains no persistent bearer token.
Up to eight authorized devices can connect. Pairing survives restarts and ends after 30 days without use; in the Appliance interface it only ends when it is revoked. While a device is in use
its expiry is written at most once a day; the date of the last use is that expiry minus
30 days. A clock that starts in the past, or jumps while Sonante is open, neither extends
nor ends an access. Only token hashes, device
names and absolute expiry times are saved in a private credentials file; bearer
tokens remain in the browser. Revocation and disabling the listener clear saved
credentials. Changing the port retains authorization, but browser storage belongs
to its original IP/port origin. Pairing codes and command replay results remain
runtime-only.

This first phase uses HTTP on a trusted local network, without transport
encryption. It accepts only private/link-local/loopback IPv4 peers and literal-IP
Host headers matching the accepted socket. It is not an Internet-facing service.
There is no router configuration, public discovery, or external QR service.

## Requests

Use relative paths with the displayed IP/port as origin. JSON POST requests must
have `Content-Type: application/json`. After pairing, send
`Authorization: Bearer <token>` in a header, never in a URL. Browser requests must
be same-origin; cookies and CORS authentication are not supported. Native Android
clients can omit Origin. All responses are `Cache-Control: no-store`.

- `POST /api/v1/pair` — `{ "code": "<six digits>", "name": "My phone" }`.
  Returns `{ "schema": 1, "token": "<64 hex characters>", "expires_in": 2592000 }`.
- `GET /api/v1/state` — cached native telemetry with `schema`, `available`,
  `state` (`play`/`pause`/`stop`), `elapsed`, `duration`, opaque `media` key,
  `title`, `artist`, `album`, `source`, `audio_format`, nullable queue `index`,
  `volume`, `muted`, and `volume_writable`. Seconds are numeric. The cache becomes
  unavailable after six seconds without confirmed desktop telemetry. HTTP reads
  do not add an audio-engine polling loop.
- `GET /api/v1/queue?offset=0` — `{ "revision", "offset", "total", "tracks" }`.
  Up to 60 tracks per page; each has `index`, `title`, `artist`, `album`, and nullable
  duration in seconds. Restart paging if the revision changes.
- `GET /api/v1/artwork/<media>` — authenticated PNG/JPEG/WebP for the current
  opaque media key, at most 2 MiB. Never accepts file paths or external URLs.
- `POST /api/v1/control` — `{ "request_id": "<unique 8–64 character ID>",
  "command": { ... } }`. An accepted command returns `{ "accepted": true }`.

Commands are discriminated by `action`:

| Action | Additional fields |
| --- | --- |
| `play`, `pause`, `next`, `previous` | `media`: last observed media key |
| `seek` | `media`, `seconds`: finite nonnegative position |
| `volume` | `value`: integer 0–100; only when writable |
| `queue_play` | `index`, `revision`: observed queue revision |

Commands use existing native playback/configuration admission and source guards.
They cannot resolve arbitrary music URLs or edit preferences. The audio output
changes only through `output` (below), which runs the computer's own operations
and needs the person's confirmation on the phone; unavailable equipment volume is disabled in the controller. Queue play
checks the revision under the native audio lock before selecting the index.

A request ID belongs to a paired client. The last 32 mutation results are retained
in memory. Repeating the same ID/payload returns the original result; changing
its payload is refused. The web client does not automatically retry mutations.

Failures return `{ "error": "<safe code>" }`: `unauthorized`, `origin`, `invalid`,
`pairing_closed`, `pairing_failed`, `device_limit`, `busy`, `changed`,
`desktop_required`, `unavailable`, or `artwork_missing`. Never show raw response
or transport internals to users. Refresh after `changed`.

`unauthorized` (401) means only that the token was refused: missing, revoked or
expired. While Sonante closes, restarts or changes network, a request with a valid
token gets `unavailable` (503) instead. Because Sonante 0.9.0 and earlier could
answer 401 at those moments, the web client confirms a 401 with one
`GET /api/v1/state` before it erases the token, and never sends the command again.
Pair again only after a confirmed `unauthorized`.

After a lost connection the web client asks for the state again at growing
intervals, and at once when the network or the page returns. After eight seconds
without a state it gives up the reads that are stuck and asks again. It loads the
page again only if a plain request to the computer answers and the state still
does not arrive.

A source that does not answer is named instead of being hidden: `GET /api/v1/library/sources`
and the favorites lists carry `unavailable`, and `GET /api/v1/library/capabilities` carries
`unavailableSources`. Clients must ignore fields that they do not know.

A source that fails has its own code: `source_offline` (no answer in time),
`source_session` (the server refused the saved session; sign in again on the computer),
`busy` (the server is slow and two reads are already waiting), `track_unavailable` and
`nothing_playable` (no track of the playlist can play now). The other sources keep answering.

Jellyfin is a library source like Subsonic, listed only while it is enabled. Its orders are
`recent`, `name`, `artist` and `year`. Covers, lists and errors pass through Sonante: the
server address, its token, user and item IDs are never sent to the client, only opaque IDs.

A playlist starts with the tracks that can play. `skippedCount` in the reply says how many
were left out, and each unavailable track is marked in the list.

Personal collections hold Local, Plex, Subsonic and Jellyfin albums. While `collectionEdit` is
true, `POST /api/v1/library/personal-collections/edit` accepts `{ "action": "add",
"collection", "album" }` (`added` is false when it was already there), `{ "action": "move",
"collection", "revision", "item", "target" }` (the item takes the place of the target) and
`{ "action": "remove", "collection", "revision", "item", "confirmed": true }`. An old
`revision` gets `changed`; read the collection again and do not repeat the command. An album
opened from a collection is not accepted by `add`. Collections are created, renamed and
deleted on the computer.

An artist reference may carry `credit`: the text of the album credit when it joins several
artists with "/" (Local only). Open the artist by its ID; show `credit` as the text.

`audio_controls` carries `headphone` (in use) and `lastHeadphone` (the last one released while
Sonante is open), each with `headphone`, `tune` and `preset`. Applying a preset releases the
headphone; its saved tune is kept. `{ "action": "audio_headphone", "revision" }` returns to
`lastHeadphone`. `revision` is refused with `changed` if the equalizer changed meanwhile.

`GET /api/v1/state` carries `sleep` (`revision`, `phase`: `idle`, `armed`, `expired` or `failed`,
and `remaining_ms`), the same timer as on the computer. `{ "action": "sleep_timer",
"minutes": 15 | 30 | 60 | null, "revision" }` changes it; `null` cancels, and an old
`revision` gets `changed`.

It carries `power` (`ticket`, `actions`: `power_off`, `restart`) only when the option is on in
Preferences (off by default) and the system allows the action without a password, through
logind. `{ "action": "power", "operation", "ticket" }` works once: the ticket is discarded
before the system is called and changes when Sonante opens again, so a command that arrives
twice, or after the device is back, does nothing. Clients must ask for confirmation with the
name of the device and never send it again by themselves.

`GET /api/v1/output` answers `revision`, `mode` (`shared`, `equalizer`, `direct` or null),
`device` and `devices` (opaque `key` and `name`), `playing`, `confirmPending`, `bypassDb`,
`refusal`, `phase` (`idle`, `switching`, `done`, `failed`) and `reason`. `{ "action":
"output", "target": "direct" | "shared" | "equalizer" | "confirm_direct", "device",
"revision" }` asks for a change; `device` is a key from that answer and only goes with
`direct`. An old `revision` gets `changed`.

`GET /api/v1/lyrics` answers the lyrics of the current Local or Plex track: `kind` is
`chosen` (picked on the computer), `local`, `online`, `not_found`, `offline`, `service`,
`read_error`, `changed`, `none` or `unsupported`.

While the computer's screen shows the bit-perfect badge, `GET /api/v1/state` carries `bit_perfect`
(`server`, `bits`, `rate`, `output_format`, `device_model`, `usb_controller`, `engine`). The computer
decides; the phone only repeats it. The field is absent when the screen does not show the badge, when its
last report is older than four seconds, or when the report does not match the frame being sent (track,
format, playing, full volume). Sonante before 0.9.5 never sends it.

While a music folder cannot be used, `GET /api/v1/state` carries `folder_problems`.
`{ "action": "music_folder", "key", "operation": "use" | "remove" }` acts on one of them
after a confirmation; the phone never sends a path.

`GET /api/v1/library/explore?source=local` and `source=plex` answer the recently added
albums of all folders or libraries. For Plex the computer keeps the last result in memory;
`pending: true` means it is still reading, and the client asks again. On the favorites list,
`source=desktop` is local and Plex together, in the computer's order.

A successful mutation is an acknowledgement, not an optimistic
playback snapshot; observe the next confirmed state.

The listener uses bounded request sizes, deadlines, four request workers and
per-peer request budgets. Closing/disabling joins its workers. The remote has no
catalog scanner, analyser lease, microphone, or separate playback engine.
