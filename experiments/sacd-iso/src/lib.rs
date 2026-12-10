//! Experimental, isolated SACD ISO reader and virtual DSF/HTTP bridge.
//!
//! This crate is not connected to Sonante's production application or MPD lifecycle.

#![forbid(unsafe_code)]

pub mod http_media;
pub mod sacd_virtual;

pub use sacd_virtual::{
    index_cache_step, inspect, AreaSummary, DiscSummary, IndexCachePaths, IndexStep,
    SacdTrackLocator, TrackSummary, VirtualDsf,
};
