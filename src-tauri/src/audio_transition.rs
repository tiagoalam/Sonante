//! Shared internal context for an admitted audio-route change.
//!
//! This module owns no process, device, or admission coordinator. It binds an
//! existing coordinator transaction to its confirmed source/target and carries
//! the playback reservation while legacy callers run their existing phases.

use crate::{
    audio::AudioTransitionPlayback,
    audio_route::{AudioAccess, AudioProcessing, AudioRoute, RouteOperationState},
    config_save_operation::{AudioTransitionHandle, Transaction},
    signal_processing::{OutputTransport, TransportKind},
    supervisor::AudioRouteObservation,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransitionResult {
    InProgress,
    DestinationConfirmed,
    OriginRestoredPaused,
    OriginRestoredStopped,
    PartiallyRecovered,
    FailedBeforeMutation,
    Uncertain,
}

/// The borrowed transaction remains alive in the async caller while blocking
/// workers receive only the generation-fenced handle and playback reservation.
pub(crate) struct AudioTransitionSession<'tx, 'coordinator> {
    transaction: &'tx mut Transaction<'coordinator>,
    route: AudioTransitionHandle,
    origin: AudioRoute,
    destination: AudioRoute,
    confirmed_route: Option<AudioRoute>,
    playback: Option<AudioTransitionPlayback>,
    result: TransitionResult,
}

impl<'tx, 'coordinator> AudioTransitionSession<'tx, 'coordinator> {
    pub(crate) fn new(
        transaction: &'tx mut Transaction<'coordinator>,
        route: AudioTransitionHandle,
        origin: AudioRoute,
        destination: AudioRoute,
    ) -> Result<Self, String> {
        origin
            .validate()
            .map_err(|_| "A rota de origem não é válida.")?;
        destination
            .validate()
            .map_err(|_| "A rota de destino não é válida.")?;
        if transaction.transition_id() != Some(route.generation()) {
            return Err("A sessão não pertence à admissão da transição.".into());
        }
        Ok(Self {
            transaction,
            route,
            confirmed_route: Some(origin.clone()),
            origin,
            destination,
            playback: None,
            result: TransitionResult::InProgress,
        })
    }

    pub(crate) fn origin(&self) -> &AudioRoute {
        &self.origin
    }

    pub(crate) fn destination(&self) -> &AudioRoute {
        &self.destination
    }

    pub(crate) fn transaction(&self) -> &Transaction<'coordinator> {
        self.transaction
    }

    pub(crate) fn route_handle(&self) -> AudioTransitionHandle {
        self.route.clone()
    }

    pub(crate) fn generation(&self) -> u64 {
        self.route.generation()
    }

    pub(crate) fn attach_playback(
        &mut self,
        playback: AudioTransitionPlayback,
    ) -> Result<(), String> {
        if self.playback.is_some() {
            return Err("A sessão já possui uma reserva de reprodução.".into());
        }
        self.playback = Some(playback);
        Ok(())
    }

    pub(crate) fn playback(&self) -> Option<&AudioTransitionPlayback> {
        self.playback.as_ref()
    }

    pub(crate) fn playback_mut(&mut self) -> Option<&mut AudioTransitionPlayback> {
        self.playback.as_mut()
    }

    pub(crate) fn take_playback(&mut self) -> Result<AudioTransitionPlayback, String> {
        self.playback
            .take()
            .ok_or_else(|| "A reserva de reprodução da transição não está disponível.".into())
    }

    pub(crate) fn restore_playback(
        &mut self,
        playback: AudioTransitionPlayback,
    ) -> Result<(), String> {
        if self.playback.is_some() {
            return Err("A sessão já possui uma reserva de reprodução.".into());
        }
        self.playback = Some(playback);
        Ok(())
    }

    pub(crate) fn watch(&self) -> Option<&crate::audio::EqTransitionWatch> {
        self.playback
            .as_ref()
            .and_then(AudioTransitionPlayback::watch)
    }

    pub(crate) fn mark_uncertain(&mut self) {
        if let Some(playback) = self.playback.as_mut() {
            playback.mark_resources_mutating();
        }
        self.transaction.mark_audio_transition_uncertain();
        self.confirmed_route = None;
        self.result = TransitionResult::Uncertain;
    }

    pub(crate) fn confirm_destination(&mut self) {
        self.transaction.confirm_audio_transition();
        self.confirmed_route = Some(self.destination.clone());
        if let Some(playback) = self.playback.as_mut() {
            playback.release_queue_after_confirmed_state();
        }
        self.result = TransitionResult::DestinationConfirmed;
    }

    pub(crate) fn confirm_origin_restored(&mut self, state: crate::audio::PlaybackState) {
        self.transaction.fail_audio_transition_after_rollback();
        self.confirmed_route = Some(self.origin.clone());
        if let Some(playback) = self.playback.as_mut() {
            playback.release_queue_after_confirmed_state();
        }
        self.result = if state == crate::audio::PlaybackState::Stopped {
            TransitionResult::OriginRestoredStopped
        } else {
            TransitionResult::OriginRestoredPaused
        };
    }

    pub(crate) fn mark_partial_recovery(&mut self) {
        if let Some(playback) = self.playback.as_mut() {
            playback.mark_resources_mutating();
        }
        self.transaction.mark_audio_transition_uncertain();
        self.confirmed_route = None;
        self.result = TransitionResult::PartiallyRecovered;
    }

    pub(crate) fn fail_before_mutation(&mut self) {
        self.route.fail();
        self.confirmed_route = Some(self.origin.clone());
        if let Some(playback) = self.playback.as_mut() {
            playback.release_queue_after_confirmed_state();
        }
        self.result = TransitionResult::FailedBeforeMutation;
    }

    pub(crate) fn result(&self) -> TransitionResult {
        self.result
    }

    pub(crate) fn confirmed_route(&self) -> Option<&AudioRoute> {
        match self.result {
            TransitionResult::PartiallyRecovered | TransitionResult::Uncertain => None,
            _ => self.confirmed_route.as_ref(),
        }
    }

    pub(crate) fn cancellation_requested(&self) -> bool {
        self.transaction.shutdown_requested() || self.watch().is_some_and(|watch| !watch.current())
    }
}

/// Derive the actual route from owned-supervisor and DSP evidence. Persisted
/// configuration by itself cannot establish the origin of a rollback.
pub(crate) fn confirmed_effective_route(
    observation: &AudioRouteObservation,
    dsp: &crate::shared_dsp::Snapshot,
) -> Result<AudioRoute, String> {
    if observation.operation != RouteOperationState::Stable || observation.null_output_test {
        return Err("A rota de áudio atual não está confirmada.".into());
    }
    let mut route = observation
        .applied
        .clone()
        .ok_or_else(|| "O supervisor não confirmou a rota de origem.".to_string())?;
    if observation.eq_pipe_configured {
        // Ready is the expected confirmed state while playback is paused or
        // stopped. `in_path` is not a reliable confirmation signal here: the
        // DSP actor reports a prepared, health-checked pipeline before MPD is
        // allowed to resume, and the route must not start audio merely to
        // prove that preparation succeeded.
        let dsp_prepared = dsp.verified
            && dsp.applied.is_some()
            && dsp.comparison.is_none()
            && dsp.error.is_none()
            && matches!(dsp.phase, crate::shared_dsp::Phase::Ready | crate::shared_dsp::Phase::Active);
        if route.access != AudioAccess::Shared || !dsp_prepared {
            return Err("A rota EQ de origem não está confirmada.".into());
        }
        route.processing = AudioProcessing::Equalizer;
    } else {
        // After a failure Sonante falls back to Shared and keeps the error for the screen. That
        // old error only stops counting when the equalizer is proven off and cleaned up.
        let no_live_error = dsp.error.is_none() || (dsp.cleanup_proven && !dsp.verified);
        let dsp_off = dsp.phase == crate::shared_dsp::Phase::Off
            && dsp.applied.is_none()
            && dsp.comparison.is_none()
            && no_live_error
            && dsp.in_path != Some(true);
        if !dsp_off {
            return Err("O estado do DSP não corresponde à rota de origem.".into());
        }
        route.processing = AudioProcessing::Off;
    }
    route
        .validate()
        .map_err(|_| String::from("A observação da rota de origem é inválida."))?;
    Ok(route)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EqInputCompatibility {
    Pcm,
    NativeDsd,
    Dop,
    NoSelectedTrack,
    Unknown,
}

/// Inspect the MPD source format and confirmed main-output transport. A PCM
/// source string alone does not rule out DoP or a transport mismatch.
pub(crate) fn classify_eq_input(
    state: crate::audio::PlaybackState,
    has_current_track: bool,
    source_format: &str,
    transport: Option<&OutputTransport>,
) -> EqInputCompatibility {
    // No selected item has no format to validate. A later Play request must
    // validate its selected track before it can enter an EQ pipeline.
    if !has_current_track && state == crate::audio::PlaybackState::Stopped {
        return EqInputCompatibility::NoSelectedTrack;
    }
    if !has_current_track {
        return EqInputCompatibility::Unknown;
    }
    if transport.is_some_and(|value| value.kind == TransportKind::Dop)
        || source_format.to_ascii_lowercase().contains("dop")
    {
        return EqInputCompatibility::Dop;
    }
    if transport.is_some_and(|value| value.kind == TransportKind::NativeDsd)
        || source_format.to_ascii_lowercase().contains("dsd")
    {
        return EqInputCompatibility::NativeDsd;
    }
    let fields: Vec<_> = source_format.split(':').collect();
    if fields.len() == 3
        && fields[0].parse::<u32>().is_ok_and(|value| value > 0)
        && matches!(fields[1], "8" | "16" | "24" | "32" | "f")
        && fields[2].parse::<u8>().is_ok_and(|value| value > 0)
        && transport.is_some_and(|value| value.kind == TransportKind::Pcm)
    {
        EqInputCompatibility::Pcm
    } else {
        EqInputCompatibility::Unknown
    }
}

pub(crate) fn require_eq_compatible_input(
    state: crate::audio::PlaybackState,
    has_current_track: bool,
    source_format: &str,
    transport: Option<&OutputTransport>,
) -> Result<(), &'static str> {
    match classify_eq_input(state, has_current_track, source_format, transport) {
        EqInputCompatibility::Pcm | EqInputCompatibility::NoSelectedTrack => Ok(()),
        EqInputCompatibility::NativeDsd => Err("EQ_UNSUPPORTED_DSD"),
        EqInputCompatibility::Dop => Err("EQ_UNSUPPORTED_DOP"),
        EqInputCompatibility::Unknown => Err("EQ_SOURCE_FORMAT_UNCONFIRMED"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        audio_route::{AudioDestination, AudioRoute},
        config_save_operation::{AudioTransitionKind, Coordinator},
        signal_processing::OutputTransport,
    };
    use std::sync::Arc;

    fn route(access: AudioAccess, processing: AudioProcessing) -> AudioRoute {
        AudioRoute {
            destination: if access == AudioAccess::Exclusive {
                AudioDestination::Device("alsa:test".into())
            } else {
                AudioDestination::SystemDefault
            },
            access,
            processing,
        }
    }

    #[test]
    fn session_requires_the_matching_admission_generation_and_retains_both_routes() {
        let origin = route(AudioAccess::Exclusive, AudioProcessing::Off);
        let destination = route(AudioAccess::Shared, AudioProcessing::Equalizer);
        let coordinator = Arc::new(Coordinator::new());
        let mut transaction = coordinator.begin().unwrap();
        let generation = transaction
            .begin_audio_transition(destination.clone(), AudioTransitionKind::Configuration)
            .unwrap();
        let handle = coordinator.audio_transition_handle(generation);
        let stale = coordinator.audio_transition_handle(generation + 1);
        assert!(AudioTransitionSession::new(
            &mut transaction,
            stale,
            origin.clone(),
            destination.clone(),
        )
        .is_err());
        let mut session = AudioTransitionSession::new(
            &mut transaction,
            handle,
            origin.clone(),
            destination.clone(),
        )
        .unwrap();
        assert_eq!(session.origin(), &origin);
        assert_eq!(session.destination(), &destination);
        assert_eq!(session.result(), TransitionResult::InProgress);
        assert!(!session.cancellation_requested());
        assert_eq!(session.generation(), generation);
        assert_eq!(session.confirmed_route(), Some(&origin));
        session.confirm_destination();
        assert_eq!(session.confirmed_route(), Some(&destination));
    }

    #[test]
    fn explicit_recovery_result_preserves_direct_shared_and_eq_origins() {
        for origin in [
            route(AudioAccess::Exclusive, AudioProcessing::Off),
            route(AudioAccess::Shared, AudioProcessing::Off),
            route(AudioAccess::Shared, AudioProcessing::Equalizer),
        ] {
            let destination = route(AudioAccess::Exclusive, AudioProcessing::Off);
            let coordinator = Arc::new(Coordinator::new());
            let mut transaction = coordinator.begin().unwrap();
            let generation = transaction
                .begin_audio_transition(destination.clone(), AudioTransitionKind::Configuration)
                .unwrap();
            let handle = coordinator.audio_transition_handle(generation);
            let mut session =
                AudioTransitionSession::new(&mut transaction, handle, origin.clone(), destination)
                    .unwrap();
            session.mark_uncertain();
            session.confirm_origin_restored(crate::audio::PlaybackState::Paused);
            assert_eq!(session.origin(), &origin);
            assert_eq!(session.result(), TransitionResult::OriginRestoredPaused);
            assert_eq!(session.confirmed_route(), Some(&origin));
        }
    }

    #[test]
    fn stopped_origin_has_distinct_recovery_result() {
        let origin = route(AudioAccess::Shared, AudioProcessing::Off);
        let destination = route(AudioAccess::Shared, AudioProcessing::Equalizer);
        let coordinator = Arc::new(Coordinator::new());
        let mut transaction = coordinator.begin().unwrap();
        let generation = transaction
            .begin_audio_transition(destination.clone(), AudioTransitionKind::Equalizer)
            .unwrap();
        let handle = coordinator.audio_transition_handle(generation);
        let mut session =
            AudioTransitionSession::new(&mut transaction, handle, origin.clone(), destination)
                .unwrap();
        assert_eq!(session.result(), TransitionResult::InProgress);
        session.mark_uncertain();
        session.confirm_origin_restored(crate::audio::PlaybackState::Stopped);
        assert_eq!(session.result(), TransitionResult::OriginRestoredStopped);
        assert_eq!(session.confirmed_route(), Some(&origin));
    }

    /// An error with no finished cleanup behind it still refuses every coordinated change. The
    /// case of 24/12, where the cleanup did finish, is in `shared_dsp::resource_tests`.
    #[test]
    fn a_dsp_failure_without_a_proven_cleanup_refuses_every_later_change() {
        let dsp = crate::shared_dsp::State::new();
        for access in [AudioAccess::Shared, AudioAccess::Exclusive] {
            let route = route(access, AudioProcessing::Off);
            let observation = AudioRouteObservation {
                generation: 4, operation: RouteOperationState::Stable, applied: Some(route.clone()),
                null_output_test: false, eq_pipe_configured: false,
            };
            assert_eq!(confirmed_effective_route(&observation, &crate::shared_dsp::State::new().snapshot()).unwrap(), route);
            dsp.record_failure(crate::shared_dsp::Error::NodeMissing);
            for _ in 0..3 {
                let refused = confirmed_effective_route(&observation, &dsp.snapshot()).unwrap_err();
                assert_eq!(crate::shared_dsp::diagnostics::failure_cause(&refused), "dsp_state_does_not_match_route");
            }
        }
    }

    #[test]
    fn effective_route_requires_matching_supervisor_and_dsp_evidence() {
        let direct = route(AudioAccess::Exclusive, AudioProcessing::Off);
        let direct_observation = AudioRouteObservation {
            generation: 4,
            operation: RouteOperationState::Stable,
            applied: Some(direct.clone()),
            null_output_test: false,
            eq_pipe_configured: false,
        };
        assert_eq!(
            confirmed_effective_route(&direct_observation, &crate::shared_dsp::Snapshot::default())
                .unwrap(),
            direct
        );

        let shared = route(AudioAccess::Shared, AudioProcessing::Off);
        let mut eq = crate::shared_dsp::Snapshot::default();
        eq.phase = crate::shared_dsp::Phase::Ready;
        eq.verified = true;
        eq.applied = Some(crate::equalizer::EqPreset {
            id: "fixture".into(),
            name: "Fixture".into(),
            preamp_db: 0.0,
            bands: Vec::new(),
        });
        let eq_observation = AudioRouteObservation {
            generation: 5,
            operation: RouteOperationState::Stable,
            applied: Some(shared.clone()),
            null_output_test: false,
            eq_pipe_configured: true,
        };
        assert_eq!(
            confirmed_effective_route(&eq_observation, &eq).unwrap(),
            route(AudioAccess::Shared, AudioProcessing::Equalizer),
        );
        eq.verified = false;
        assert!(confirmed_effective_route(&eq_observation, &eq).is_err());
    }

    #[test]
    fn eq_preflight_accepts_pcm_and_rejects_dsd_dop_and_unknown_formats() {
        let pcm = OutputTransport {
            kind: TransportKind::Pcm,
            source_rate: 44100,
            output_rate: 44100,
            channels: 2,
            epoch: 1,
        };
        let dop = OutputTransport {
            kind: TransportKind::Dop,
            ..pcm.clone()
        };
        let dsd = OutputTransport {
            kind: TransportKind::NativeDsd,
            ..pcm.clone()
        };
        let playing = crate::audio::PlaybackState::Playing;
        assert_eq!(
            classify_eq_input(playing, true, "44100:16:2", Some(&pcm)),
            EqInputCompatibility::Pcm
        );
        assert_eq!(
            classify_eq_input(playing, true, "44100:16:2", None),
            EqInputCompatibility::Unknown
        );
        assert_eq!(
            classify_eq_input(playing, true, "44100:16:2", Some(&dop)),
            EqInputCompatibility::Dop
        );
        assert_eq!(
            classify_eq_input(playing, true, "2822400:dsd:2", Some(&dop)),
            EqInputCompatibility::Dop
        );
        assert_eq!(
            classify_eq_input(playing, true, "dsd64:2", Some(&dsd)),
            EqInputCompatibility::NativeDsd
        );
        assert_eq!(
            classify_eq_input(playing, true, "", None),
            EqInputCompatibility::Unknown
        );
        assert_eq!(
            classify_eq_input(crate::audio::PlaybackState::Stopped, false, "", None),
            EqInputCompatibility::NoSelectedTrack
        );
        assert_eq!(
            classify_eq_input(crate::audio::PlaybackState::Stopped, true, "", None),
            EqInputCompatibility::Unknown
        );
        assert_eq!(
            classify_eq_input(playing, false, "", None),
            EqInputCompatibility::Unknown
        );
        assert_eq!(
            require_eq_compatible_input(playing, true, "44100:16:2", Some(&pcm)),
            Ok(())
        );
        assert_eq!(
            require_eq_compatible_input(playing, true, "2822400:dsd:2", Some(&dop)),
            Err("EQ_UNSUPPORTED_DOP")
        );
        assert_eq!(
            require_eq_compatible_input(playing, true, "unknown", None),
            Err("EQ_SOURCE_FORMAT_UNCONFIRMED")
        );
        assert_eq!(
            require_eq_compatible_input(crate::audio::PlaybackState::Stopped, false, "", None),
            Ok(())
        );
    }
}
