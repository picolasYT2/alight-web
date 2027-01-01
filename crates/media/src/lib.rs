//! `vaiven-media`: lectura y escritura de contenedores multimedia en Rust puro.
//!
//! El crate no depende del navegador. La aplicación le entrega bytes y recibe
//! estructuras (o listas de trozos listos para concatenar en un `Blob`); la
//! decodificación y codificación de vídeo/audio queda en manos de WebCodecs.
//!
//! - [`mp4demux`]: MP4/MOV, progresivos y fragmentados.
//! - [`mp4mux`]: MP4 *faststart* con H.264, HEVC, VP9, AV1, AAC y Opus.
//! - [`gif`]: codificación de fotogramas GIF independientes (paralelizable).
//! - [`png`]: PNG RGBA con filtrado adaptativo.
//! - [`zip`]: escritura sin compresión y lectura (almacenado + deflate).
//! - [`wav`]: PCM de 16 bits.
//!
//! Ninguna función entra en pánico con datos malformados.

#![forbid(unsafe_code)]

mod aac;
mod bytes;
mod crc;

pub mod gif;
pub mod mp4demux;
pub mod mp4mux;
pub mod png;
pub mod wav;
pub mod zip;
