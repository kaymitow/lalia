//! Ditado da Lalia: depois da transcrição, comandos de voz, dicionário, snippets e limpeza
//! por IA (com trava). As regras puras ficam em `lalia-core`; aqui só a cola com o app.

pub mod acoes;
pub mod cmds;
pub mod cofre;
pub mod config;
pub mod contadores;
pub mod ia;
pub mod ia_local;
pub mod ia_servidor;
pub mod pipeline;
pub mod receitas;

pub use config::{DitadoConfig, Limpeza};
