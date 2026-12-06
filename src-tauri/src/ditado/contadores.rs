//! Contadores do Início com o histórico desligado: palavras ditadas por dia e no total. Só números,
//! nunca o texto. Com o histórico ligado, o Início conta pelo banco e isto não é usado.
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use tauri::AppHandle;

const ARQUIVO: &str = "contadores.json";
/// Dias guardados: os 7 da semana do Início.
const DIAS: i64 = 7;

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
struct Guardado {
    total: u64,
    /// "AAAA-MM-DD" (data local) -> palavras.
    dias: BTreeMap<String, u64>,
}

/// O que o Início mostra: a semana, o total e cada um dos 7 dias (o mais antigo primeiro).
#[derive(Serialize, Type, Debug, PartialEq)]
pub struct Contadores {
    pub semana: u32,
    pub total: u32,
    pub dias: Vec<u32>,
}

static TRAVA: Mutex<()> = Mutex::new(());

fn caminho(app: &AppHandle) -> Option<PathBuf> {
    crate::portable::app_data_dir(app)
        .ok()
        .map(|d| d.join(ARQUIVO))
}

fn carregar(p: &Path) -> Guardado {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn chave(d: chrono::NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Soma as palavras de um ditado ao dia de hoje e ao total; esquece os dias fora da semana.
fn somar_em(g: &mut Guardado, palavras: u64, hoje: chrono::NaiveDate) {
    g.total = g.total.saturating_add(palavras);
    let dia = g.dias.entry(chave(hoje)).or_insert(0);
    *dia = dia.saturating_add(palavras);
    let corte = chave(hoje - chrono::Duration::days(DIAS - 1));
    g.dias.retain(|k, _| *k >= corte);
}

fn resumo(g: &Guardado, hoje: chrono::NaiveDate) -> Contadores {
    let dias: Vec<u32> = (0..DIAS)
        .rev()
        .map(|atras| {
            let d = chave(hoje - chrono::Duration::days(atras));
            g.dias.get(&d).copied().unwrap_or(0).min(u32::MAX as u64) as u32
        })
        .collect();
    Contadores {
        semana: dias
            .iter()
            .map(|&d| d as u64)
            .sum::<u64>()
            .min(u32::MAX as u64) as u32,
        total: g.total.min(u32::MAX as u64) as u32,
        dias,
    }
}

/// Conta um ditado que saiu com o histórico desligado. Falha de disco só vai ao log.
pub fn somar(app: &AppHandle, texto: &str) {
    let palavras = texto.split_whitespace().count() as u64;
    let Some(p) = caminho(app) else {
        return;
    };
    if palavras == 0 {
        return;
    }
    let _t = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut g = carregar(&p);
    somar_em(&mut g, palavras, chrono::Local::now().date_naive());
    match serde_json::to_string(&g) {
        Ok(json) => {
            if let Err(e) = std::fs::write(&p, json) {
                log::warn!("contadores: {e}");
            }
        }
        Err(e) => log::warn!("contadores: {e}"),
    }
}

pub fn ler(app: &AppHandle) -> Contadores {
    let g = caminho(app).map(|p| carregar(&p)).unwrap_or_default();
    resumo(&g, chrono::Local::now().date_naive())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn soma_por_dia_e_esquece_o_que_saiu_da_semana() {
        let d = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let mut g = Guardado::default();
        somar_em(&mut g, 10, d("2026-11-20"));
        somar_em(&mut g, 5, d("2026-12-01"));
        somar_em(&mut g, 3, d("2026-12-03"));
        assert_eq!(g.total, 18);
        assert!(!g.dias.contains_key("2026-11-20"), "{:?}", g.dias);
        let r = resumo(&g, d("2026-12-03"));
        assert_eq!(r.dias, vec![0, 0, 0, 0, 5, 0, 3]);
        assert_eq!((r.semana, r.total), (8, 18));
    }
}
