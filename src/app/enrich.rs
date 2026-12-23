//! Enrich: a playlist shuffled together with songs from Spotify's radio for
//! it. Spotify's own Smart Shuffle is generated for its clients only, so
//! this mixes the playlist's station into its songs instead. Like it, Enrich
//! is a mode beside Shuffle: while on, every playlist plays enriched. The
//! playlist itself is never changed.
//!
//! This module belongs to the fork. Its few strings are translated here, not
//! in the shared catalogs, so upstream's translations merge untouched.

use super::*;

/// How many of the playlist's own songs play for each recommended one.
const SONGS_PER_RECOMMENDATION: usize = 3;

/// The most of the playlist's own songs one mix holds, leaving room for the
/// recommendations, and a current song from outside, under the player's
/// limit for a list.
const MAX_SONGS: usize =
    (MAX_PLAYED_URIS - 4) * SONGS_PER_RECOMMENDATION / (SONGS_PER_RECOMMENDATION + 1);

/// `english`, or `spanish` in a Spanish interface.
pub(crate) fn text(locale: Locale, english: &'static str, spanish: &'static str) -> &'static str {
    if locale == Locale::Spanish {
        spanish
    } else {
        english
    }
}

/// What the Enrich button does next.
pub(crate) fn tooltip(locale: Locale, on: bool) -> &'static str {
    if on {
        text(locale, "Enrich off", "Desactivar Enriquecer")
    } else {
        text(
            locale,
            "Enrich: add recommended songs",
            "Enriquecer: añadir canciones recomendadas",
        )
    }
}

/// Picks at most `most` of `songs` at random, keeping their order.
fn sample(songs: Vec<String>, most: usize) -> Vec<String> {
    let mut left = songs.len();
    let mut wanted = most.min(left);
    songs
        .into_iter()
        .filter(|_| {
            let keep = rand::random_range(0..left) < wanted;
            left -= 1;
            wanted -= usize::from(keep);
            keep
        })
        .collect()
}

/// The playlist's songs with recommendations spread evenly among them, never
/// more than one for every [`SONGS_PER_RECOMMENDATION`]. Returns the mix and
/// the recommendations it took.
fn mix(songs: &[String], recommended: &[String]) -> (Vec<String>, HashSet<String>) {
    let count = recommended
        .len()
        .min(songs.len().div_ceil(SONGS_PER_RECOMMENDATION));
    let mut mixed = Vec::with_capacity(songs.len() + count);
    let mut taken = 0;
    for (index, song) in songs.iter().enumerate() {
        mixed.push(song.clone());
        // Recommendation n follows the song that ends the n-th equal part.
        while taken < count && (index + 1) * count >= (taken + 1) * songs.len() {
            mixed.push(recommended[taken].clone());
            taken += 1;
        }
    }
    (mixed, recommended[..count].iter().cloned().collect())
}

/// The enriched playlist last started.
pub(super) struct Enriched {
    context: String,
    /// The playlist's own songs in the mix, in its order.
    own: Vec<String>,
    /// Everything in the mix.
    mixed: Vec<String>,
    recommended: HashSet<String>,
}

/// A playlist whose recommendations were asked for.
pub(super) struct Wait {
    serial: u64,
    since: Instant,
    /// The play held until they arrive, or `None` when the playlist already
    /// plays and its current song goes on.
    request: Option<PlayRequest>,
}

fn is_playlist(uri: &str) -> bool {
    uri.starts_with("spotify:playlist:")
}

/// How long a playlist waits for its recommendations, which need this
/// computer's player, before it plays without them.
const PATIENCE: Duration = Duration::from_secs(20);

impl App {
    /// Whether playlists play enriched, as the Enrich button shows.
    pub fn enriching(&self) -> bool {
        self.enrich_on
    }

    /// Whether `uri` is a recommendation of the mix last started.
    pub(crate) fn is_recommendation(&self, uri: &str) -> bool {
        self.enriched
            .as_ref()
            .is_some_and(|mix| mix.recommended.contains(uri))
    }

    /// Turns the mode on, with Shuffle, or off, leaving Shuffle on. The
    /// playlist playing now follows in `sync_enrich`.
    pub(super) fn toggle_enrich(&mut self) {
        self.enrich_on = !self.enrich_on;
        self.enrich_asked = None;
        self.session_dirty = true;
        if self.enrich_on {
            if !self.shuffle_wanted || self.now_playing().is_some_and(|now| !now.shuffle) {
                self.set_shuffle(true);
            }
            if !self
                .playing_context_uri()
                .is_some_and(|uri| is_playlist(&uri))
            {
                self.toast(text(
                    self.locale,
                    "Enrich is on for the next playlist you play",
                    "Enriquecer se aplicará a la próxima playlist que pongas",
                ));
            }
        } else {
            self.leave_enrich();
        }
    }

    /// Ends the mode; a play waiting for its recommendations starts without.
    pub(super) fn leave_enrich(&mut self) {
        self.enrich_on = false;
        if let Some(request) = self.enrich_wait.take().and_then(|wait| wait.request) {
            self.begin_play(request, false);
        }
    }

    /// Holds the play of a playlist while its recommendations are read.
    /// Returns the request when it should start as it is.
    pub(super) fn enrich_play(&mut self, request: PlayRequest) -> Option<PlayRequest> {
        let Some(context) = request
            .context_uri
            .clone()
            .filter(|uri| self.enrich_on && is_playlist(uri))
        else {
            return Some(request);
        };
        let chosen = self.chosen_song(&request);
        // Another song of the mix playing now needs no new one.
        if let Some(chosen) = &chosen
            && self.plays_enriched()
            && let Some(mix) = &self.enriched
            && mix.context == context
            && mix.mixed.contains(chosen)
        {
            let uris = mix.mixed.clone();
            self.play_mix(context, uris, Some(chosen.clone()), request.position_ms);
            return None;
        }
        self.supersede_play_search();
        self.set_play_pending(std::iter::once(context.clone()).chain(chosen).collect());
        self.ask_enrich(context, Some(request));
        None
    }

    /// The song a playlist's play names, by URI or by its row.
    fn chosen_song(&self, request: &PlayRequest) -> Option<String> {
        request.offset_uri.clone().or_else(|| {
            self.playlist_track_at(request.context_uri.as_deref()?, request.offset_position?)
        })
    }

    fn ask_enrich(&mut self, playlist_uri: String, request: Option<PlayRequest>) {
        self.enrich_serial = self.enrich_serial.wrapping_add(1);
        self.enrich_asked = Some(playlist_uri.clone());
        self.enrich_wait = Some(Wait {
            serial: self.enrich_serial,
            since: Instant::now(),
            request,
        });
        self.backend.send(Command::Enrich {
            playlist_uri,
            serial: self.enrich_serial,
        });
    }

    /// Whether the song playing comes from the mix last started.
    fn plays_enriched(&self) -> bool {
        let Some(mix) = &self.enriched else {
            return false;
        };
        self.now_playing_live()
            .is_some_and(|now| mix.mixed.contains(&now.uri))
            && self.playing_context_uri().as_deref() == Some(mix.context.as_str())
    }

    /// Makes the playlist playing now follow the mode: enriched once it is
    /// on, its own songs alone once it is off. The current song goes on from
    /// where it is. A paused one waits until it plays, since loading a list
    /// starts it.
    pub(super) fn sync_enrich(&mut self) {
        if let Some(wait) = self
            .enrich_wait
            .take_if(|wait| wait.since.elapsed() > PATIENCE)
            && let Some(request) = wait.request
        {
            self.begin_play(request, false);
            return;
        }
        if (!self.enrich_on && self.enriched.is_none())
            || self.enrich_wait.is_some()
            || self.queued_play.is_some()
            || self.any_play_pending()
        {
            return;
        }
        let Some(now) = self
            .now_playing_live()
            .filter(|now| now.playing && !now.loading && !now.is_episode)
        else {
            return;
        };
        let enriched = self.plays_enriched();
        if !self.enrich_on {
            if let Some(mix) = self.enriched.take()
                && enriched
            {
                self.play_mix(mix.context, mix.own, Some(now.uri), now.position_ms);
            }
            return;
        }
        if enriched {
            return;
        }
        if let Some(context) = self.playing_context_uri().filter(|uri| is_playlist(uri))
            && self.enrich_asked.as_ref() != Some(&context)
        {
            self.ask_enrich(context, None);
        }
    }

    pub(super) fn receive_enriched(
        &mut self,
        playlist_uri: String,
        serial: u64,
        result: Result<(Vec<String>, Vec<Track>), String>,
    ) {
        let Some(wait) = self.enrich_wait.take_if(|wait| wait.serial == serial) else {
            return;
        };
        let (chosen, position_ms) = match &wait.request {
            Some(request) => (self.chosen_song(request), request.position_ms),
            None => {
                let now = self
                    .now_playing_live()
                    .filter(|now| now.playing && !now.is_episode)
                    .filter(|_| self.playing_context_uri().as_ref() == Some(&playlist_uri));
                let Some(now) = now else {
                    // Paused or changed meanwhile: asked again if it returns.
                    self.enrich_asked = None;
                    return;
                };
                (Some(now.uri), now.position_ms)
            }
        };
        let (songs, tracks) = result.unwrap_or_else(|error| {
            log::warn!("could not enrich {playlist_uri}: {error}");
            Default::default()
        });
        let own: HashSet<&String> = songs.iter().collect();
        let recommended: Vec<String> = tracks
            .iter()
            .filter(|track| track.is_playable != Some(false) && !own.contains(&track.uri))
            .map(|track| track.uri.clone())
            .collect();
        if songs.is_empty() || recommended.is_empty() {
            self.toast_error(text(
                self.locale,
                "No recommendations for this playlist right now",
                "Ahora mismo no hay recomendaciones para esta playlist",
            ));
            // The playlist still plays, without them.
            if let Some(request) = wait.request {
                self.begin_play(request, false);
            }
            return;
        }
        // The queue and the player bar name these before Spotify does.
        for track in &tracks {
            if let Some(id) = &track.id {
                self.track_cache
                    .entry(id.clone())
                    .or_insert_with(|| track.clone());
            }
        }
        let own = sample(songs, MAX_SONGS);
        let (mixed, recommended) = mix(&own, &recommended);
        self.enriched = Some(Enriched {
            context: playlist_uri.clone(),
            own,
            mixed: mixed.clone(),
            recommended,
        });
        self.play_mix(playlist_uri, mixed, chosen, position_ms);
    }

    /// Plays `uris` as `context`, from `first` at `position_ms`, or from a
    /// random song. A `first` outside the list plays before it.
    fn play_mix(
        &mut self,
        context: String,
        mut uris: Vec<String>,
        first: Option<String>,
        position_ms: u32,
    ) {
        if uris.is_empty() {
            return;
        }
        let index = match first {
            Some(first) => uris
                .iter()
                .position(|uri| *uri == first)
                .unwrap_or_else(|| {
                    uris.insert(0, first);
                    0
                }),
            None => rand::random_range(0..uris.len()),
        };
        self.cache_track_from_context(&context, &uris[index]);
        let mut request = PlayRequest::tracks(uris).starting_at_index(index as u32);
        request.position_ms = position_ms;
        self.begin_play(request, false);
        self.note_recent_context(&context);
        self.assumed_context = Some(AssumedContext {
            uri: context,
            shuffle: self.shuffle_wanted.then_some(true),
            at: Instant::now(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(prefix: &str, count: usize) -> Vec<String> {
        (0..count)
            .map(|n| format!("spotify:track:{prefix}{n}"))
            .collect()
    }

    #[test]
    fn a_mix_keeps_every_song_and_spreads_one_recommendation_per_three() {
        let own = songs("own", 9);
        let (mixed, taken) = mix(&own, &songs("new", 50));
        assert_eq!(taken.len(), 3);
        assert_eq!(mixed.len(), 12);
        let places: Vec<usize> = (0..mixed.len())
            .filter(|&at| taken.contains(&mixed[at]))
            .collect();
        assert_eq!(places, [3, 7, 11]);
        let kept: Vec<_> = mixed
            .into_iter()
            .filter(|uri| !taken.contains(uri))
            .collect();
        assert_eq!(kept, own);
    }

    #[test]
    fn few_recommendations_are_spread_over_a_long_playlist() {
        let (mixed, taken) = mix(&songs("own", 100), &songs("new", 2));
        let places: Vec<usize> = (0..mixed.len())
            .filter(|&at| taken.contains(&mixed[at]))
            .collect();
        assert_eq!(places, [50, 101]);
    }

    #[test]
    fn a_long_playlist_is_sampled_in_order_and_fits_the_player() {
        let own = songs("own", 3000);
        let picked = sample(own.clone(), MAX_SONGS);
        assert_eq!(picked.len(), MAX_SONGS);
        let mut rest = own.iter();
        assert!(picked.iter().all(|uri| rest.any(|held| held == uri)));
        assert!(mix(&picked, &songs("new", 500)).0.len() < MAX_PLAYED_URIS);
        assert_eq!(sample(own[..5].to_vec(), MAX_SONGS), own[..5]);
    }
}
