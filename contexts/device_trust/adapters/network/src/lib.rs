//! Network adapter for device trust.
//!
//! Implements the channel attachment handshake that every secondary channel
//! (audio 5002, control 5003, file transfer 5004) performs after the mTLS
//! handshake and before its packet loop: the client sends a 37-byte LSAT
//! frame, the server validates it against the session authority and answers
//! with a one-byte status.

pub mod attachment;
