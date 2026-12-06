//! Resumo do dia: as notas de hoje e os lembretes que ainda vão tocar, em voz e em poucas frases.
//! O texto sai do Rust, com as falas da língua do usuário (chaves "tray"): sem IA, rápido, sem
//! inventar. Nunca vai para o log: só tamanhos.
use crate::settings::get_settings;
use crate::tray_i18n::TrayStrings;
use chrono::{DateTime, Duration as Dur, Local};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use tauri::AppHandle;

/// Itens de cada lista que entram na fala; o resto vira "e mais N".
const MAX_ITENS: usize = 5;
/// Cada nota é cortada nesse tamanho: a fala é um resumo, não a nota inteira.
const MAX_CHARS_ITEM: usize = 100;
/// Arquivo de nota maior que isso não é lido.
const MAX_BYTES_NOTA: u64 = 1 << 20;

// ------------------------------------------------------------------ lembretes pendentes

/// Um lembrete que ainda vai tocar.
#[derive(Clone, Debug, PartialEq)]
pub struct Pendente {
    pub id: u64,
    pub quando: DateTime<Local>,
    pub texto: String,
}

/// Cada lembrete é uma thread que dorme e fala; a lista só existe para o resumo. Ao fechar o app
/// os lembretes somem (as threads também), como sempre foi.
static PENDENTES: Mutex<Vec<Pendente>> = Mutex::new(Vec::new());
static PROXIMO_ID: AtomicU64 = AtomicU64::new(1);

/// Põe na lista, em ordem de hora.
fn adicionar(v: &mut Vec<Pendente>, p: Pendente) {
    let i = v.partition_point(|x| x.quando <= p.quando);
    v.insert(i, p);
}

/// Tira da lista. `false`: já não estava.
fn retirar(v: &mut Vec<Pendente>, id: u64) -> bool {
    let antes = v.len();
    v.retain(|p| p.id != id);
    v.len() != antes
}

/// Registra um lembrete para daqui a `segundos`. Devolve o id para o `tocou`.
pub fn agendar(segundos: u64, texto: &str) -> u64 {
    let id = PROXIMO_ID.fetch_add(1, Ordering::Relaxed);
    let quando = Local::now() + Dur::seconds(i64::try_from(segundos).unwrap_or(i64::MAX / 4));
    adicionar(
        &mut PENDENTES.lock().unwrap_or_else(PoisonError::into_inner),
        Pendente {
            id,
            quando,
            texto: texto.trim().to_string(),
        },
    );
    id
}

/// O lembrete tocou: sai da lista.
pub fn tocou(id: u64) {
    retirar(
        &mut PENDENTES.lock().unwrap_or_else(PoisonError::into_inner),
        id,
    );
}

/// `(hora "HH:MM", texto)` dos que ainda vão tocar, do mais próximo ao mais distante.
fn pendentes() -> Vec<(String, String)> {
    PENDENTES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|p| (p.quando.format("%H:%M").to_string(), p.texto.clone()))
        .collect()
}

// ------------------------------------------------------------------ notas de hoje

fn cortar(s: &str) -> String {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= MAX_CHARS_ITEM {
        return t;
    }
    let mut c: String = t.chars().take(MAX_CHARS_ITEM).collect();
    c.push('…');
    c
}

/// O texto de uma nota do ditado ("anota isso"): sem o front matter do Obsidian nem o título
/// "# Nota de ...".
fn corpo_da_nota(conteudo: &str) -> String {
    let mut linhas: Vec<&str> = conteudo.lines().collect();
    if linhas.first().map(|l| l.trim()) == Some("---") {
        if let Some(fim) = linhas.iter().skip(1).position(|l| l.trim() == "---") {
            linhas.drain(..fim + 2);
        }
    }
    let corpo = linhas
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("# Nota de"))
        .collect::<Vec<_>>()
        .join(" ");
    cortar(&corpo)
}

/// "09:10 comprar pão" -> ("09:10", "comprar pão"). Linha sem hora fica inteira.
fn linha_da_lia(l: &str) -> (String, String) {
    let l = l.trim();
    match l.split_once(' ') {
        Some((h, resto))
            if h.len() == 5
                && h.as_bytes()[2] == b':'
                && h.bytes()
                    .enumerate()
                    .all(|(i, b)| i == 2 || b.is_ascii_digit()) =>
        {
            (h.to_string(), cortar(resto))
        }
        _ => (String::new(), cortar(l)),
    }
}

/// Os textos das notas de hoje (`hoje` = "AAAA-MM-DD") na pasta das notas, em ordem de hora:
/// as linhas de `Lia AAAA-MM-DD.txt` e os arquivos `AAAA-MM-DD_HH-MM-SS*.md` do "anota isso".
pub fn notas_de_hoje(dir: &Path, hoje: &str) -> Vec<String> {
    let Ok(lista) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let arquivo_lia = format!("Lia {hoje}.txt");
    let prefixo_nota = format!("{hoje}_");
    let mut itens: Vec<(String, String)> = Vec::new();
    for e in lista.flatten() {
        let nome = e.file_name().to_string_lossy().to_string();
        let eh_lia = nome == arquivo_lia;
        let eh_nota = nome.starts_with(&prefixo_nota) && nome.ends_with(".md");
        if !(eh_lia || eh_nota)
            || e.metadata()
                .map_or(true, |m| !m.is_file() || m.len() > MAX_BYTES_NOTA)
        {
            continue;
        }
        let Ok(conteudo) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        if eh_lia {
            itens.extend(
                conteudo
                    .lines()
                    .map(linha_da_lia)
                    .filter(|(_, t)| !t.is_empty()),
            );
        } else {
            let corpo = corpo_da_nota(&conteudo);
            let hora = nome
                .get(11..16)
                .map(|h| h.replace('-', ":"))
                .unwrap_or_default();
            if !corpo.is_empty() {
                itens.push((hora, corpo));
            }
        }
    }
    itens.sort_by(|a, b| a.0.cmp(&b.0));
    itens.into_iter().map(|(_, t)| t).collect()
}

// ------------------------------------------------------------------ a fala

/// Até `MAX_ITENS` itens separados por ponto e vírgula, e "e mais N" se passar.
fn lista_falada(itens: &[String], f: &TrayStrings) -> String {
    let mut s = itens
        .iter()
        .take(MAX_ITENS)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    if itens.len() > MAX_ITENS {
        s.push(' ');
        s.push_str(
            &f.lia_summary_more
                .replace("{n}", &(itens.len() - MAX_ITENS).to_string()),
        );
    }
    s
}

/// O que a Lia diz: notas de hoje e lembretes pendentes (`(hora, texto)`; texto vazio é um timer).
pub fn montar(notas: &[String], lembretes: &[(String, String)], f: &TrayStrings) -> String {
    if notas.is_empty() && lembretes.is_empty() {
        return f.lia_summary_nothing.clone();
    }
    let de_notas = if notas.is_empty() {
        f.lia_summary_no_notes.clone()
    } else {
        f.lia_summary_notes
            .replace("{lista}", &lista_falada(notas, f))
    };
    let de_lembretes = if lembretes.is_empty() {
        f.lia_summary_no_reminders.clone()
    } else {
        let itens: Vec<String> = lembretes
            .iter()
            .map(|(hora, texto)| {
                let modelo = if texto.is_empty() {
                    &f.lia_summary_timer_at
                } else {
                    &f.lia_summary_reminder_at
                };
                modelo.replace("{texto}", texto).replace("{hora}", hora)
            })
            .collect();
        f.lia_summary_reminders
            .replace("{lista}", &lista_falada(&itens, f))
    };
    format!("{de_notas} {de_lembretes}")
}

/// A fala do resumo do dia, na língua do usuário.
pub async fn falado(app: &AppHandle) -> Result<String, String> {
    let dir = crate::pastas::notas(app);
    let hoje = Local::now().format("%Y-%m-%d").to_string();
    let notas = tauri::async_runtime::spawn_blocking(move || notas_de_hoje(&dir, &hoje))
        .await
        .map_err(|e| e.to_string())?;
    let falas = crate::tray_i18n::falas(&get_settings(app));
    let lembretes = pendentes();
    log::info!(
        "resumo do dia: {} notas, {} lembretes",
        notas.len(),
        lembretes.len()
    );
    Ok(montar(&notas, &lembretes, &falas))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn f(l: &str) -> TrayStrings {
        crate::tray_i18n::get_tray_translations(Some(l.into()))
    }
    fn itens(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("nota {i}")).collect()
    }

    #[test]
    fn fala_sem_nada_com_um_e_com_sete_itens() {
        assert_eq!(
            montar(&[], &[], &f("pt")),
            "Você não tem notas hoje nem lembretes pendentes."
        );
        assert!(montar(&[], &[], &f("en")).contains("no notes"));
        // Um item de cada.
        let t = montar(
            &["comprar pão".into()],
            &[("14:30".into(), "ligar para a Ana".into())],
            &f("pt"),
        );
        assert!(t.contains("Notas de hoje: comprar pão."), "{t}");
        assert!(t.contains("ligar para a Ana às 14:30"), "{t}");
        assert!(!t.contains("e mais"), "{t}");
        // Sete notas: cinco e "e mais 2".
        let t = montar(&itens(7), &[], &f("pt"));
        assert!(t.contains("nota 5") && !t.contains("nota 6"), "{t}");
        assert!(t.contains("e mais 2"), "{t}");
        assert!(t.contains("Sem lembretes pendentes"), "{t}");
        // Exatos cinco não têm "e mais".
        assert!(!montar(&itens(5), &[], &f("pt")).contains("e mais"));
        // Em inglês, e timer sem texto.
        let t = montar(&itens(7), &[("09:00".into(), String::new())], &f("en"));
        assert!(
            t.contains("and 2 more") && t.contains("timer at 09:00"),
            "{t}"
        );
        assert!(!t.contains("Você") && !t.contains("às"), "{t}");
    }

    #[test]
    fn lembretes_entram_em_ordem_e_saem_ao_tocar() {
        let agora = Local::now();
        let p = |id, min: i64, t: &str| Pendente {
            id,
            quando: agora + Dur::minutes(min),
            texto: t.into(),
        };
        let mut v = Vec::new();
        adicionar(&mut v, p(1, 30, "b"));
        adicionar(&mut v, p(2, 10, "a"));
        adicionar(&mut v, p(3, 60, "c"));
        assert_eq!(
            v.iter().map(|x| x.texto.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert!(retirar(&mut v, 2));
        assert!(!retirar(&mut v, 2));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].texto, "b");
        // A lista de verdade: agendar entra, tocou sai.
        let id = agendar(600, "tomar água");
        assert!(pendentes().iter().any(|(_, t)| t == "tomar água"));
        tocou(id);
        assert!(!pendentes().iter().any(|(_, t)| t == "tomar água"));
    }

    #[test]
    fn le_so_as_notas_de_hoje() {
        let d = tempfile::tempdir().unwrap();
        let w = |nome: &str, c: &str| std::fs::write(d.path().join(nome), c).unwrap();
        w(
            "Lia 2026-12-04.txt",
            "09:10 comprar pão\n14:30 ligar para a Ana\n",
        );
        w("Lia 2026-12-03.txt", "10:00 nota de ontem\n");
        w(
            "2026-12-04_11-00-00.md",
            "# Nota de 04/12/2026 11:00\n\nreunião com o time\nsegunda linha\n",
        );
        w(
            "2026-12-04_16-45-10 Ideia.md",
            "---\ntitle: \"Ideia\"\ntags: [a]\ndate: 2026-12-04T16:45:10\n---\n\n# Nota de 04/12/2026 16:45\n\nideia do app\n",
        );
        w(
            "2026-12-03_08-00-00.md",
            "# Nota de 03/12/2026 08:00\n\nde ontem\n",
        );
        w("outra coisa.txt", "09:00 não é nota\n");
        assert_eq!(
            notas_de_hoje(d.path(), "2026-12-04"),
            [
                "comprar pão",
                "reunião com o time segunda linha",
                "ligar para a Ana",
                "ideia do app"
            ]
        );
        // Sem notas de hoje, ou sem a pasta: vazio.
        assert!(notas_de_hoje(d.path(), "2026-12-05").is_empty());
        assert!(notas_de_hoje(&d.path().join("nada"), "2026-12-04").is_empty());
        // Nota muito longa é cortada.
        w(
            "Lia 2026-12-06.txt",
            &format!("08:00 {}\n", "a".repeat(300)),
        );
        let n = notas_de_hoje(d.path(), "2026-12-06");
        assert_eq!(n[0].chars().count(), MAX_CHARS_ITEM + 1);
    }

    #[test]
    fn falas_do_resumo_existem_nas_duas_linguas() {
        for l in ["en", "pt"] {
            let f = f(l);
            for t in [
                &f.lia_summary_nothing,
                &f.lia_summary_notes,
                &f.lia_summary_no_notes,
                &f.lia_summary_reminders,
                &f.lia_summary_no_reminders,
                &f.lia_summary_more,
                &f.lia_summary_reminder_at,
                &f.lia_summary_timer_at,
            ] {
                assert!(!t.is_empty(), "{l}");
            }
        }
    }
}
