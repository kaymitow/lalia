// livros: importar (EPUB, DOCX, TXT, MD), editar capítulos e gerar um WAV por capítulo
// em segundo plano, com pausa, retomada (capítulo pronto é pulado) e conferência por transcrição.
use super::wav::Juntador;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Acima disto (fração de palavras erradas) o trecho é refeito.
const LIMITE_ERRO: f32 = 0.5;
const REFAZER: usize = 2;
const MAX_ARQUIVO: u64 = 200 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Type)]
pub struct CapituloUi {
    pub titulo: String,
    pub texto: String,
}

#[derive(Serialize, Deserialize, Clone, Type)]
pub struct LivroUi {
    pub id: String,
    pub titulo: String,
    pub autor: Option<String>,
    pub capitulos: Vec<CapituloUi>,
    /// Calculado ao carregar: capítulo com WAV pronto.
    #[serde(default)]
    pub gerados: Vec<bool>,
    // vozes por personagem (IA); fixas no livro. Trocar a voz não refaz WAVs prontos.
    #[serde(default)]
    pub elenco: Vec<super::personagens::Personagem>,
}

#[derive(Serialize, Clone, Type)]
pub struct ResumoLivro {
    pub id: String,
    pub titulo: String,
    pub capitulos: u32,
    pub gerados: u32,
}

#[derive(Serialize, Clone)]
struct Progresso {
    id: String,
    /// "gerando" | "pausado" | "pronto" | "cancelado" | "erro"
    estado: String,
    capitulo: u32,
    capitulos: u32,
    frase: u32,
    frases: u32,
    /// Texto da frase que está sendo sintetizada.
    texto: String,
    refeitas: u32,
    suspeitas: u32,
    aviso: Option<String>,
    erro: Option<String>,
}

/// Pasta dos livros: `Documentos\Lalia\Livros` (ver `pastas`).
pub fn raiz(app: &AppHandle) -> PathBuf {
    crate::pastas::livros(app)
}

fn slug(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if c != '-' || !o.ends_with('-') {
            o.push(c);
        }
    }
    let o: String = o.trim_matches('-').chars().take(48).collect();
    if o.is_empty() {
        "livro".into()
    } else {
        o
    }
}

/// O id vira nome de pasta: só letras minúsculas, dígitos e hífen.
pub fn id_valido(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn pasta_do(raiz: &Path, id: &str) -> Result<PathBuf, String> {
    if id_valido(id) {
        Ok(raiz.join(id))
    } else {
        Err("livro inválido".into())
    }
}

fn nome_wav(i: usize, titulo: &str) -> String {
    format!("{:02}-{}.wav", i + 1, slug(titulo))
}

fn marcar_gerados(dir: &Path, l: &mut LivroUi) {
    l.gerados = l
        .capitulos
        .iter()
        .enumerate()
        .map(|(i, c)| dir.join(nome_wav(i, &c.titulo)).exists())
        .collect();
}

pub fn importar(raiz: &Path, nome_arquivo: &str, bytes: &[u8]) -> Result<LivroUi, String> {
    let livro = lalia_core::livro::abrir(nome_arquivo, bytes)?;
    guardar_livro(raiz, livro, nome_arquivo, bytes)
}

/// Páginas lidas pelo OCR (PDF ou imagem) viram um capítulo a cada `PAGINAS_POR_CAPITULO`, com o
/// título que `titulo(primeira, ultima)` der (de 1 em diante). Página sem texto fica fora; capítulo
/// sem texto nenhum, também.
pub const PAGINAS_POR_CAPITULO: usize = 10;
/// Mais páginas que isto, o PDF não é importado.
pub const MAX_PAGINAS_OCR: u32 = 300;

pub fn capitulos_de_paginas(
    paginas: &[String],
    titulo: impl Fn(usize, usize) -> String,
) -> Vec<lalia_core::livro::Capitulo> {
    paginas
        .chunks(PAGINAS_POR_CAPITULO)
        .enumerate()
        .filter_map(|(i, grupo)| {
            let texto = grupo
                .iter()
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            let primeira = i * PAGINAS_POR_CAPITULO + 1;
            (!texto.is_empty()).then(|| lalia_core::livro::Capitulo {
                titulo: titulo(primeira, primeira + grupo.len() - 1),
                texto,
            })
        })
        .collect()
}

/// Grava o livro já aberto (pelo `lalia_core::livro` ou pelo OCR) na pasta de livros.
pub fn guardar_livro(
    raiz: &Path,
    livro: lalia_core::livro::Livro,
    nome_arquivo: &str,
    bytes: &[u8],
) -> Result<LivroUi, String> {
    let base = slug(&livro.titulo);
    let mut id = base.clone();
    let mut n = 2;
    while raiz.join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let l = LivroUi {
        id,
        titulo: livro.titulo,
        autor: livro.autor,
        capitulos: livro
            .capitulos
            .into_iter()
            .map(|c| CapituloUi {
                titulo: c.titulo,
                texto: c.texto,
            })
            .collect(),
        gerados: vec![],
        elenco: vec![],
    };
    std::fs::create_dir_all(raiz.join(&l.id)).map_err(|e| e.to_string())?;
    escrever_json(raiz, &l)?;
    if nome_arquivo.to_ascii_lowercase().ends_with(".epub") {
        if let Some((ext, img)) = capa_epub(bytes) {
            // A capa só serve de imagem do .m4b; falhar aqui não impede o livro.
            let _ = std::fs::write(raiz.join(&l.id).join(format!("capa.{ext}")), img);
        }
    }
    Ok(l)
}

fn escrever_json(raiz: &Path, l: &LivroUi) -> Result<(), String> {
    let dir = pasta_do(raiz, &l.id)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(l).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("livro.json"), json).map_err(|e| e.to_string())
}

pub fn carregar(raiz: &Path, id: &str) -> Result<LivroUi, String> {
    let dir = pasta_do(raiz, id)?;
    let txt = std::fs::read_to_string(dir.join("livro.json"))
        .map_err(|e| format!("livro não encontrado: {e}"))?;
    let mut l: LivroUi = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
    l.id = id.to_string();
    marcar_gerados(&dir, &mut l);
    Ok(l)
}

/// Salva as edições; capítulo cujo texto ou título mudou perde o WAV antigo.
pub fn salvar(raiz: &Path, novo: LivroUi) -> Result<LivroUi, String> {
    let dir = pasta_do(raiz, &novo.id)?;
    if let Ok(velho) = carregar(raiz, &novo.id) {
        for (i, c) in velho.capitulos.iter().enumerate() {
            let igual = novo
                .capitulos
                .get(i)
                .map(|n| n.titulo == c.titulo && n.texto == c.texto)
                .unwrap_or(false);
            if !igual {
                let _ = std::fs::remove_file(dir.join(nome_wav(i, &c.titulo)));
                // O áudio único ficou velho: some junto, e volta ao juntar de novo.
                apagar_juntado(&dir);
            }
        }
    }
    escrever_json(raiz, &novo)?;
    carregar(raiz, &novo.id)
}

pub fn listar(raiz: &Path) -> Vec<ResumoLivro> {
    let mut v: Vec<ResumoLivro> = std::fs::read_dir(raiz)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| carregar(raiz, e.file_name().to_str()?).ok())
        .map(|l| ResumoLivro {
            capitulos: l.capitulos.len() as u32,
            gerados: l.gerados.iter().filter(|g| **g).count() as u32,
            id: l.id,
            titulo: l.titulo,
        })
        .collect();
    v.sort_by(|a, b| a.titulo.cmp(&b.titulo));
    v
}

fn palavras(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(|p| p.to_lowercase())
        .collect()
}

/// Fração de palavras erradas (distância de edição por palavra) do que o ASR ouviu contra o esperado.
/// ponytail: números ditos por extenso podem voltar como dígitos do ASR e contar como erro; o limite
/// de 0,5 e as 2 repetições limitam o custo disso.
pub fn erro_palavras(esperado: &str, ouvido: &str) -> f32 {
    let (a, b) = (palavras(esperado), palavras(ouvido));
    if a.is_empty() {
        return 0.0;
    }
    let mut d: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut anterior = d[0];
        d[0] = i;
        for j in 1..=b.len() {
            let atual = d[j];
            d[j] = (d[j] + 1)
                .min(d[j - 1] + 1)
                .min(anterior + usize::from(a[i - 1] != b[j - 1]));
            anterior = atual;
        }
    }
    d[b.len()] as f32 / a.len() as f32
}

struct Job {
    id: String,
    /// Juntando o áudio único, não gerando: fica fora de `gerando`.
    juntar: bool,
    pausar: Arc<AtomicBool>,
    cancelar: Arc<AtomicBool>,
}

/// Solta a vaga única de trabalho dos livros ao sair de escopo, mesmo num pânico.
struct Vaga(Arc<super::VozState>);

impl Drop for Vaga {
    fn drop(&mut self) {
        if let Ok(mut j) = self.0.livros.job.lock() {
            *j = None;
        }
    }
}

type Sinais = (Arc<AtomicBool>, Arc<AtomicBool>);

/// Gerar e juntar escrevem na pasta do livro: um trabalho por vez. Devolve pausar e cancelar.
fn ocupar(st: &Arc<super::VozState>, id: &str, juntar: bool) -> Result<(Vaga, Sinais), String> {
    let sinais: Sinais = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let mut j = st.livros.job.lock().unwrap();
    if j.is_some() {
        return Err("já existe um livro sendo gerado ou juntado".into());
    }
    *j = Some(Job {
        id: id.to_string(),
        juntar,
        pausar: sinais.0.clone(),
        cancelar: sinais.1.clone(),
    });
    drop(j);
    Ok((Vaga(st.clone()), sinais))
}

#[derive(Default)]
pub struct Livros {
    job: Mutex<Option<Job>>,
}

impl Livros {
    pub fn pausar(&self, p: bool) {
        if let Some(j) = self.job.lock().unwrap().as_ref() {
            j.pausar.store(p, Ordering::SeqCst);
        }
    }
    pub fn cancelar(&self) {
        if let Some(j) = self.job.lock().unwrap().as_ref() {
            j.cancelar.store(true, Ordering::SeqCst);
        }
    }
    pub fn gerando(&self) -> Option<String> {
        let j = self.job.lock().unwrap();
        j.as_ref().filter(|j| !j.juntar).map(|j| j.id.clone())
    }
    /// Livro gerando ou juntando: editar no meio deixaria áudio velho marcado como pronto.
    pub fn ocupado(&self) -> Option<String> {
        self.job.lock().unwrap().as_ref().map(|j| j.id.clone())
    }
}

pub fn gerar(app: &AppHandle, id: String) -> Result<(), String> {
    let st = app.state::<Arc<super::VozState>>().inner().clone();
    let livro = carregar(&raiz(app), &id)?;
    let (vaga, (pausar, cancelar)) = ocupar(&st, &id, false)?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let r = trabalhar(&app, &st, livro, &pausar, &cancelar).await;
        drop(vaga);
        if let Err(e) = r {
            log::error!("livro {id}: {e}");
            let _ = app.emit(
                "voz-livro",
                Progresso {
                    id,
                    estado: "erro".into(),
                    capitulo: 0,
                    capitulos: 0,
                    frase: 0,
                    frases: 0,
                    texto: String::new(),
                    refeitas: 0,
                    suspeitas: 0,
                    aviso: None,
                    erro: Some(e),
                },
            );
        }
    });
    Ok(())
}

async fn trabalhar(
    app: &AppHandle,
    st: &Arc<super::VozState>,
    livro: LivroUi,
    pausar: &AtomicBool,
    cancelar: &AtomicBool,
) -> Result<(), String> {
    let cfg = super::config(app);
    let dir = pasta_do(&raiz(app), &livro.id)?;
    let dic = super::dicionario(&cfg);
    let ditado_cfg = crate::settings::get_settings(app).ditado;
    let mut aviso = None;
    let mut conferir = cfg.conferir_livros;
    if conferir {
        match preparar_asr(app).await {
            Ok(()) => {}
            Err(e) => {
                conferir = false;
                aviso = Some(format!("conferência desligada: {e}"));
            }
        }
    }
    let n = livro.capitulos.len() as u32;
    let (mut refeitas, mut suspeitas) = (0u32, 0u32);
    // A IA fora do ar num capítulo não é pedida de novo nos próximos.
    let mut ia_ok = true;
    let mut p = Progresso {
        id: livro.id.clone(),
        estado: "gerando".into(),
        capitulo: 0,
        capitulos: n,
        frase: 0,
        frases: 0,
        texto: String::new(),
        refeitas,
        suspeitas,
        aviso: aviso.clone(),
        erro: None,
    };
    for (i, cap) in livro.capitulos.iter().enumerate() {
        let final_ = dir.join(nome_wav(i, &cap.titulo));
        p.capitulo = i as u32 + 1;
        if final_.exists() {
            continue;
        }
        let lingua = super::lingua_do_texto(app, &cap.texto); //
        let frases =
            super::leitor::preparar(&format!("{}.\n{}", cap.titulo, cap.texto), &dic, lingua);
        if frases.is_empty() {
            continue;
        }
        p.frases = frases.len() as u32;
        // vozes por personagem: a IA marca as frases; o elenco vai para o livro.json.
        let vozes = if cfg.vozes_personagem {
            let marcas =
                super::personagens::marcar(&ditado_cfg, &frases, &mut ia_ok, cancelar).await;
            let mut atual = carregar(&raiz(app), &livro.id)?;
            super::personagens::atribuir(&mut atual.elenco, &marcas, &cfg.voz);
            escrever_json(&raiz(app), &atual)?;
            super::personagens::vozes_das_frases(&atual.elenco, &marcas, &cfg.voz)
        } else {
            vec![cfg.voz.clone(); frases.len()]
        };
        let parte = final_.with_extension("parte");
        let arq =
            std::io::BufWriter::new(std::fs::File::create(&parte).map_err(|e| e.to_string())?);
        let mut juntador = Juntador::novo(arq);
        for (k, frase) in frases.iter().enumerate() {
            while pausar.load(Ordering::SeqCst) && !cancelar.load(Ordering::SeqCst) {
                emitir(
                    app,
                    &Progresso {
                        estado: "pausado".into(),
                        ..p.clone()
                    },
                );
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            if cancelar.load(Ordering::SeqCst) {
                drop(juntador);
                let _ = std::fs::remove_file(&parte);
                emitir(
                    app,
                    &Progresso {
                        estado: "cancelado".into(),
                        ..p.clone()
                    },
                );
                return Ok(());
            }
            p.frase = k as u32 + 1;
            p.texto = frase.clone();
            p.estado = "gerando".into();
            emitir(app, &p);
            let (wav, refez, suspeita) =
                sintetizar_conferido(app, st, frase, &vozes[k], &cfg, conferir, lingua).await?;
            refeitas += refez;
            suspeitas += u32::from(suspeita);
            p.refeitas = refeitas;
            p.suspeitas = suspeitas;
            juntador.adicionar(&wav)?;
        }
        juntador.fechar()?;
        std::fs::rename(&parte, &final_).map_err(|e| e.to_string())?;
    }
    if livro_completo(&dir, &livro) {
        // Juntar é I/O pesado (e o ffmpeg pode demorar): sai do executor.
        let (r, id) = (raiz(app), livro.id.clone());
        let feito = tokio::task::spawn_blocking(move || juntar(&r, &id)).await;
        if let Err(e) = feito.map_err(|e| e.to_string()).and_then(|r| r.map(|_| ())) {
            p.aviso = Some(format!("áudio único: {e}"));
        }
    }
    emitir(
        app,
        &Progresso {
            estado: "pronto".into(),
            ..p
        },
    );
    Ok(())
}

fn emitir(app: &AppHandle, p: &Progresso) {
    let _ = app.emit("voz-livro", p.clone());
}

/// Sintetiza; se a conferência achar erro alto, refaz até `REFAZER` vezes e fica com a melhor.
async fn sintetizar_conferido(
    app: &AppHandle,
    st: &Arc<super::VozState>,
    frase: &str,
    voz: &str,
    cfg: &super::VozConfig,
    conferir: bool,
    lingua: lalia_core::Lingua,
) -> Result<(Vec<u8>, u32, bool), String> {
    let mut melhor = st
        .motor
        .sintetizar(app, frase, voz, cfg.velocidade, lingua)
        .await?;
    if !conferir || palavras(frase).len() < 4 {
        return Ok((melhor, 0, false));
    }
    let mut erro = ouvir_e_comparar(app, &melhor, frase).await;
    let mut refez = 0;
    while erro > LIMITE_ERRO && (refez as usize) < REFAZER {
        refez += 1;
        let outro = st
            .motor
            .sintetizar(app, frase, voz, cfg.velocidade, lingua)
            .await?;
        let e2 = ouvir_e_comparar(app, &outro, frase).await;
        if e2 < erro {
            melhor = outro;
            erro = e2;
        }
    }
    Ok((melhor, refez, erro > LIMITE_ERRO))
}

async fn preparar_asr(app: &AppHandle) -> Result<(), String> {
    let tm = app
        .try_state::<Arc<crate::managers::transcription::TranscriptionManager>>()
        .ok_or("ditado indisponível")?
        .inner()
        .clone();
    if tm.is_model_loaded() {
        return Ok(());
    }
    let modelo = crate::settings::get_settings(app).selected_model;
    if modelo.is_empty() {
        return Err("nenhum modelo de ditado escolhido".into());
    }
    tokio::task::spawn_blocking(move || tm.load_model(&modelo).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// Erro do trecho conferido; 0 se a transcrição falhar (não pune o áudio por falha do ASR).
/// O ditado tem a vez: enquanto a pessoa grava, a conferência espera; se demorar, o trecho fica
/// sem conferir em vez de disputar o motor com a gravação.
async fn ouvir_e_comparar(app: &AppHandle, wav: &[u8], esperado: &str) -> f32 {
    let Some(tm) = app.try_state::<Arc<crate::managers::transcription::TranscriptionManager>>()
    else {
        return 0.0;
    };
    let tm = tm.inner().clone();
    let gravando = || {
        tm.is_streaming()
            || app
                .try_state::<Arc<crate::managers::audio::AudioRecordingManager>>()
                .is_some_and(|rm| rm.is_recording())
    };
    let mut espera = 0;
    while gravando() {
        if espera >= 120 {
            return 0.0; // ponytail: 60 s de ditado e o trecho passa sem conferência
        }
        espera += 1;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let (wav, esperado) = (wav.to_vec(), esperado.to_string());
    tokio::task::spawn_blocking(move || {
        let amostras = super::wav::para_16k_mono(&wav).ok()?;
        let ouvido = tm.transcribe(amostras).ok()?;
        Some(erro_palavras(&esperado, &ouvido))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or(0.0)
}

// ---- Áudio único: capítulos em sequência com pausa, marcadores e .m4b opcional ----

/// Silêncio entre um capítulo e o próximo.
const PAUSA_SEG: u32 = 2;
/// O RIFF guarda o tamanho em 32 bits: cada WAV fica abaixo de 4 GB.
const LIMITE_WAV_BYTES: u64 = 4_000_000_000;
const JUNTADO: &str = "juntado.json";
const LISTA_FFMPEG: &str = "lista-ffmpeg.txt";
const META_FFMPEG: &str = "capitulos.ffmeta";

#[derive(Serialize, Deserialize, Clone, Type, Debug)]
pub struct Juntado {
    /// Arquivos gerados, na pasta do livro.
    pub arquivos: Vec<String>,
    /// Quantos WAVs foram preciso (mais de 1 se passou de 4 GB).
    pub partes: u32,
    /// Se o .m4b foi gerado (precisa de ffmpeg no PATH).
    pub m4b: bool,
    /// Falha do ffmpeg; o WAV, o .cue e o capitulos.txt saem mesmo assim.
    pub aviso: Option<String>,
}

/// Quadro = uma amostra por canal. Início de cada capítulo; a pausa vem antes de todos menos o primeiro.
pub fn inicios(duracoes: &[u64], pausa: u64) -> Vec<u64> {
    let mut v = Vec::with_capacity(duracoes.len());
    let mut t = 0;
    for d in duracoes {
        v.push(t);
        t += d + pausa;
    }
    v
}

/// Em qual WAV cai um quadro, e a posição dentro dele.
pub fn parte_de(quadro: u64, por_parte: u64) -> (u32, u64) {
    let por_parte = por_parte.max(1);
    ((quadro / por_parte) as u32, quadro % por_parte)
}

/// Quadros por WAV para o limite dado, com 16 bits por amostra.
pub fn quadros_por_parte(limite_bytes: u64, canais: u16) -> u64 {
    limite_bytes / (2 * u64::from(canais.max(1)))
}

/// hh:mm:ss, para o capitulos.txt.
pub fn hms(quadros: u64, taxa: u32) -> String {
    let s = quadros / u64::from(taxa.max(1));
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// MM:SS:FF, o índice do .cue (75 quadros por segundo).
pub fn msf(quadros: u64, taxa: u32) -> String {
    let f = quadros * 75 / u64::from(taxa.max(1));
    format!("{:02}:{:02}:{:02}", f / 4500, f / 75 % 60, f % 75)
}

/// Título sem aspas nem quebra de linha, para o .cue e o capitulos.txt.
fn limpo(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '"' => '\'',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Conteúdo do .cue; cada WAV ganha um FILE e os capítulos nele viram TRACKs.
pub fn cue(
    arquivos: &[String],
    titulos: &[String],
    inicios: &[u64],
    por_parte: u64,
    taxa: u32,
) -> String {
    let mut s = String::new();
    let mut atual = None;
    for (i, ini) in inicios.iter().enumerate() {
        let (p, dentro) = parte_de(*ini, por_parte);
        if atual != Some(p) {
            let nome = arquivos.get(p as usize).map_or("", String::as_str);
            s.push_str(&format!("FILE \"{nome}\" WAVE\n"));
            atual = Some(p);
        }
        let titulo = titulos.get(i).map(|t| limpo(t)).unwrap_or_default();
        s.push_str(&format!(
            "  TRACK {:02} AUDIO\n    TITLE \"{titulo}\"\n    INDEX 01 {}\n",
            i + 1,
            msf(dentro, taxa)
        ));
    }
    s
}

/// Uma linha por capítulo: início hh:mm:ss e título.
pub fn capitulos_txt(titulos: &[String], inicios: &[u64], taxa: u32) -> String {
    titulos
        .iter()
        .zip(inicios)
        .map(|(t, ini)| format!("{}  {}\n", hms(*ini, taxa), limpo(t)))
        .collect()
}

/// Escapa o que o FFMETADATA trata como separador.
fn meta(s: &str) -> String {
    let mut o = String::new();
    for c in limpo(s).chars() {
        if matches!(c, '=' | ';' | '#' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// Metadados do ffmpeg: título, autor e um CHAPTER por capítulo (em milissegundos).
pub fn ffmetadata(
    titulo: &str,
    autor: Option<&str>,
    titulos: &[String],
    inicios: &[u64],
    duracoes: &[u64],
    taxa: u32,
) -> String {
    let taxa = u64::from(taxa.max(1));
    let ms = |q: u64| q * 1000 / taxa;
    let mut s = format!(";FFMETADATA1\ntitle={}\n", meta(titulo));
    if let Some(a) = autor {
        s.push_str(&format!("artist={}\n", meta(a)));
    }
    for (i, t) in titulos.iter().enumerate() {
        let ini = inicios.get(i).copied().unwrap_or(0);
        let fim = ini + duracoes.get(i).copied().unwrap_or(0);
        s.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n",
            ms(ini),
            ms(fim),
            meta(t)
        ));
    }
    s
}

/// Escreve amostras em WAVs sucessivos de até `por_parte` quadros; abre o próximo quando enche.
struct Partes {
    dir: PathBuf,
    nomes: Vec<String>,
    spec: hound::WavSpec,
    por_parte: u64,
    atual: Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>,
    usados: usize,
    na_parte: u64,
}

impl Partes {
    fn quadro(&mut self, amostras: &[i16]) -> Result<(), String> {
        if self.atual.is_none() || self.na_parte == self.por_parte {
            self.fechar_parte()?;
            let nome = self
                .nomes
                .get(self.usados)
                .ok_or("áudio maior que o previsto")?;
            let arq = std::io::BufWriter::new(
                std::fs::File::create(self.dir.join(nome)).map_err(|e| e.to_string())?,
            );
            self.atual = Some(hound::WavWriter::new(arq, self.spec).map_err(|e| e.to_string())?);
            self.usados += 1;
            self.na_parte = 0;
        }
        let w = self.atual.as_mut().ok_or("parte fechada")?;
        for a in amostras {
            w.write_sample(*a).map_err(|e| e.to_string())?;
        }
        self.na_parte += 1;
        Ok(())
    }

    fn fechar_parte(&mut self) -> Result<(), String> {
        if let Some(w) = self.atual.take() {
            w.finalize().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

struct Gravado {
    nomes: Vec<String>,
    inicios: Vec<u64>,
    duracoes: Vec<u64>,
    taxa: u32,
    por_parte: u64,
}

/// Une os WAVs dos capítulos em streaming (nada inteiro na memória), com a pausa entre eles.
/// Só lê os cabeçalhos antes, para saber os tempos e quantas partes vão sair.
fn gravar_capitulos(
    dir: &Path,
    base: &str,
    faixas: &[PathBuf],
    limite_bytes: u64,
) -> Result<Gravado, String> {
    let mut primeiro: Option<hound::WavSpec> = None;
    let mut duracoes = Vec::with_capacity(faixas.len());
    for p in faixas {
        let r = hound::WavReader::open(p).map_err(|e| format!("capítulo ilegível: {e}"))?;
        let spec = r.spec();
        if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 {
            return Err("capítulo fora de PCM de 16 bits".into());
        }
        let s0 = *primeiro.get_or_insert(spec);
        if s0.channels != spec.channels || s0.sample_rate != spec.sample_rate {
            return Err("capítulos com formatos diferentes".into());
        }
        duracoes.push(u64::from(r.duration()));
    }
    let spec0 = primeiro.ok_or("livro sem capítulos")?;
    let por_parte = quadros_por_parte(limite_bytes, spec0.channels).max(1);
    let pausa = u64::from(PAUSA_SEG) * u64::from(spec0.sample_rate);
    let inicios = inicios(&duracoes, pausa);
    let total = inicios.last().copied().unwrap_or(0) + duracoes.last().copied().unwrap_or(0);
    let n = total.div_ceil(por_parte).max(1) as usize;
    let nomes: Vec<String> = (0..n)
        .map(|k| {
            if n == 1 {
                format!("{base}.wav")
            } else {
                format!("{base}-parte-{:02}.wav", k + 1)
            }
        })
        .collect();

    let mut w = Partes {
        dir: dir.to_path_buf(),
        nomes: nomes.clone(),
        spec: hound::WavSpec {
            channels: spec0.channels,
            sample_rate: spec0.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
        por_parte,
        atual: None,
        usados: 0,
        na_parte: 0,
    };
    let escrito = escrever_faixas(&mut w, faixas, pausa, spec0.channels);
    if let Err(e) = escrito {
        for n in &nomes {
            let _ = std::fs::remove_file(dir.join(n));
        }
        return Err(e);
    }
    Ok(Gravado {
        nomes,
        inicios,
        duracoes,
        taxa: spec0.sample_rate,
        por_parte,
    })
}

fn escrever_faixas(
    w: &mut Partes,
    faixas: &[PathBuf],
    pausa: u64,
    canais: u16,
) -> Result<(), String> {
    let silencio = vec![0i16; usize::from(canais)];
    for (i, p) in faixas.iter().enumerate() {
        if i > 0 {
            for _ in 0..pausa {
                w.quadro(&silencio)?;
            }
        }
        let r = hound::WavReader::open(p).map_err(|e| e.to_string())?;
        let mut quadro = Vec::with_capacity(usize::from(canais));
        for s in r.into_samples::<i16>() {
            quadro.push(s.map_err(|e| format!("capítulo truncado: {e}"))?);
            if quadro.len() == usize::from(canais) {
                w.quadro(&quadro)?;
                quadro.clear();
            }
        }
    }
    w.fechar_parte()
}

fn sem_janela(c: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn ffmpeg_no_path() -> bool {
    sem_janela(&mut std::process::Command::new("ffmpeg"))
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn capa_do(dir: &Path) -> Option<String> {
    ["capa.jpg", "capa.png"]
        .into_iter()
        .find(|n| dir.join(n).exists())
        .map(str::to_string)
}

/// Gera o .m4b (AAC 64 kbps mono) com capítulos e capa, rodando o ffmpeg na pasta do livro.
fn gerar_m4b(
    dir: &Path,
    base: &str,
    nomes: &[String],
    meta: &str,
    capa: Option<&str>,
) -> Result<(), String> {
    let lista: String = nomes.iter().map(|n| format!("file '{n}'\n")).collect();
    std::fs::write(dir.join(LISTA_FFMPEG), lista).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(META_FFMPEG), meta).map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new("ffmpeg");
    c.current_dir(dir).args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
        LISTA_FFMPEG,
        "-i",
        META_FFMPEG,
    ]);
    if let Some(cap) = capa {
        c.args(["-i", cap]);
    }
    c.args([
        "-map_metadata",
        "1",
        "-map_chapters",
        "1",
        "-map",
        "0:a",
        "-c:a",
        "aac",
        "-b:a",
        "64k",
        "-ac",
        "1",
    ]);
    if capa.is_some() {
        c.args([
            "-map",
            "2:v",
            "-c:v",
            "copy",
            "-disposition:v",
            "attached_pic",
        ]);
    }
    c.arg(format!("{base}.m4b"));
    let saida = sem_janela(&mut c).output();
    let _ = std::fs::remove_file(dir.join(LISTA_FFMPEG));
    let _ = std::fs::remove_file(dir.join(META_FFMPEG));
    let saida = saida.map_err(|e| e.to_string())?;
    if saida.status.success() {
        Ok(())
    } else {
        let erro = String::from_utf8_lossy(&saida.stderr);
        Err(erro.lines().last().unwrap_or("ffmpeg falhou").to_string())
    }
}

/// Junta pelo botão: ocupa a vaga (gerar não cruza com ele) e roda fora do executor.
pub async fn juntar_agora(app: &AppHandle, id: String) -> Result<Juntado, String> {
    let st = app.state::<Arc<super::VozState>>().inner().clone();
    let (vaga, _) = ocupar(&st, &id, true)?;
    let r = raiz(app);
    tokio::task::spawn_blocking(move || {
        let _vaga = vaga;
        juntar(&r, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Apaga o que o último juntar gerou. Só nomes simples, na pasta do livro.
fn apagar_juntado(dir: &Path) {
    if let Some(antigo) = ler_juntado(dir) {
        for a in &antigo.arquivos {
            if Path::new(a).file_name() == Some(std::ffi::OsStr::new(a)) {
                let _ = std::fs::remove_file(dir.join(a));
            }
        }
    }
    let _ = std::fs::remove_file(dir.join(JUNTADO));
}

/// Nome base do áudio único. Não começa com dígito, para nunca cair no nome de um capítulo
/// ("01-prologo.wav" de um livro chamado "01 Prólogo").
fn base_juntado(titulo: &str) -> String {
    let base = slug(titulo);
    if base.starts_with(|c: char| c.is_ascii_digit()) {
        format!("livro-{base}")
    } else {
        base
    }
}

/// Junta os capítulos prontos do livro em um áudio só, com .cue e capitulos.txt, e o .m4b se houver ffmpeg.
pub fn juntar(raiz: &Path, id: &str) -> Result<Juntado, String> {
    let l = carregar(raiz, id)?;
    let dir = pasta_do(raiz, id)?;
    let faixas: Vec<PathBuf> = l
        .capitulos
        .iter()
        .enumerate()
        .map(|(i, c)| dir.join(nome_wav(i, &c.titulo)))
        .collect();
    if faixas.iter().any(|p| !p.exists()) {
        return Err("faltam capítulos gerados".into());
    }
    // Refazer o áudio único troca os arquivos: os da vez anterior saem antes.
    apagar_juntado(&dir);
    let base = base_juntado(&l.titulo);
    let g = gravar_capitulos(&dir, &base, &faixas, LIMITE_WAV_BYTES)?;
    let titulos: Vec<String> = l.capitulos.iter().map(|c| c.titulo.clone()).collect();
    let mut arquivos = g.nomes.clone();

    let cue_nome = format!("{base}.cue");
    let cue_txt = cue(&g.nomes, &titulos, &g.inicios, g.por_parte, g.taxa);
    std::fs::write(dir.join(&cue_nome), cue_txt).map_err(|e| e.to_string())?;
    arquivos.push(cue_nome);
    std::fs::write(
        dir.join("capitulos.txt"),
        capitulos_txt(&titulos, &g.inicios, g.taxa),
    )
    .map_err(|e| e.to_string())?;
    arquivos.push("capitulos.txt".into());

    let (mut m4b, mut aviso) = (false, None);
    if ffmpeg_no_path() {
        let metadados = ffmetadata(
            &l.titulo,
            l.autor.as_deref(),
            &titulos,
            &g.inicios,
            &g.duracoes,
            g.taxa,
        );
        match gerar_m4b(&dir, &base, &g.nomes, &metadados, capa_do(&dir).as_deref()) {
            Ok(()) => {
                m4b = true;
                arquivos.push(format!("{base}.m4b"));
            }
            Err(e) => aviso = Some(format!("ffmpeg falhou: {e}")),
        }
    }

    let j = Juntado {
        arquivos,
        partes: g.nomes.len() as u32,
        m4b,
        aviso,
    };
    let json = serde_json::to_string_pretty(&j).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(JUNTADO), json).map_err(|e| e.to_string())?;
    Ok(j)
}

fn ler_juntado(dir: &Path) -> Option<Juntado> {
    let txt = std::fs::read_to_string(dir.join(JUNTADO)).ok()?;
    serde_json::from_str(&txt).ok()
}

/// O que o último juntar gerou, se houver.
pub fn juntado(raiz: &Path, id: &str) -> Option<Juntado> {
    ler_juntado(&pasta_do(raiz, id).ok()?)
}

/// Todos os capítulos do livro têm WAV pronto.
pub fn livro_completo(dir: &Path, l: &LivroUi) -> bool {
    l.capitulos
        .iter()
        .enumerate()
        .all(|(i, c)| dir.join(nome_wav(i, &c.titulo)).exists())
}

/// Lê um arquivo de dentro do zip do EPUB, até 50 MB (o teto do lalia-core): uma entrada
/// que infla sem fim não enche a memória.
fn ler_entrada<R: std::io::Read + std::io::Seek>(
    z: &mut zip::ZipArchive<R>,
    nome: &str,
) -> Option<Vec<u8>> {
    const LIMITE: u64 = 50 * 1024 * 1024;
    let mut v = Vec::new();
    let entrada = std::io::Read::take(z.by_name(nome).ok()?, LIMITE + 1);
    std::io::Read::read_to_end(&mut { entrada }, &mut v).ok()?;
    (v.len() as u64 <= LIMITE).then_some(v)
}

/// Tags de um elemento XML (ex.: "item"), sem parser: basta para achar atributos no OPF.
fn tags<'a>(xml: &'a str, nome: &'a str) -> impl Iterator<Item = &'a str> {
    xml.split('<')
        .filter(move |t| t.starts_with(nome) && t[nome.len()..].starts_with(char::is_whitespace))
        .map(|t| t.split('>').next().unwrap_or(""))
}

fn atributo(tag: &str, nome: &str) -> Option<String> {
    let chave = format!("{nome}=");
    let (i, _) = tag
        .match_indices(&chave)
        .find(|(i, _)| tag[..*i].ends_with(char::is_whitespace))?;
    let resto = &tag[i + chave.len()..];
    let aspas = resto.chars().next()?;
    if aspas != '"' && aspas != '\'' {
        return None;
    }
    Some(resto[1..].split(aspas).next()?.to_string())
}

/// Capa do EPUB (jpg ou png) pelo OPF: `<meta name="cover">` ou `properties="cover-image"`.
/// ponytail: sem parser XML; href com caracteres codificados (%20) não é resolvido.
fn capa_epub(bytes: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let container = String::from_utf8(ler_entrada(&mut z, "META-INF/container.xml")?).ok()?;
    let opf_nome = atributo(tags(&container, "rootfile").next()?, "full-path")?;
    let opf = String::from_utf8(ler_entrada(&mut z, &opf_nome)?).ok()?;
    let id_capa = tags(&opf, "meta")
        .find(|m| atributo(m, "name").as_deref() == Some("cover"))
        .and_then(|m| atributo(m, "content"));
    let item = tags(&opf, "item").find(|i| match &id_capa {
        Some(id) => atributo(i, "id").as_deref() == Some(id.as_str()),
        None => atributo(i, "properties")
            .is_some_and(|p| p.split_whitespace().any(|x| x == "cover-image")),
    })?;
    let ext = match atributo(item, "media-type")?.as_str() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => return None,
    };
    let dir_opf = opf_nome.rfind('/').map_or("", |i| &opf_nome[..=i]);
    let img = ler_entrada(&mut z, &format!("{dir_opf}{}", atributo(item, "href")?))?;
    Some((ext, img))
}

#[cfg(test)]
mod juntar_testes {
    use super::*;
    use crate::voz::wav::wav_de_teste;

    fn nomes(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn inicios_somam_duracao_e_pausa() {
        assert_eq!(inicios(&[10, 5, 7], 3), vec![0, 13, 21]);
        assert_eq!(inicios(&[], 3), Vec::<u64>::new());
    }

    #[test]
    fn parte_de_respeita_a_borda() {
        assert_eq!(parte_de(0, 10), (0, 0));
        assert_eq!(parte_de(9, 10), (0, 9));
        assert_eq!(parte_de(10, 10), (1, 0));
        assert_eq!(parte_de(25, 10), (2, 5));
        assert_eq!(parte_de(5, 0), (5, 0)); // limite zero vira 1, sem dividir por zero
    }

    #[test]
    fn limite_de_4_gb_cabe_no_riff() {
        // Mono 16 bits: 2e9 quadros = 4e9 bytes de dados, abaixo do teto de 32 bits com o cabeçalho.
        let por = quadros_por_parte(LIMITE_WAV_BYTES, 1);
        assert_eq!(por, 2_000_000_000);
        assert!(36 + por * 2 < u64::from(u32::MAX));
        // Estéreo: mesmo tamanho em bytes, metade dos quadros.
        assert_eq!(quadros_por_parte(LIMITE_WAV_BYTES, 2), 1_000_000_000);
        // Dez horas em 24 kHz mono cabem numa parte só.
        assert_eq!(parte_de(10 * 3600 * 24_000, por).0, 0);
        // Um livro de 2,5e9 quadros vira duas partes; o capítulo que começa em 2,5e9 cai na 2ª.
        assert_eq!(parte_de(2_500_000_000, por), (1, 500_000_000));
    }

    #[test]
    fn tempos_em_hms_e_msf() {
        assert_eq!(hms(3723 * 22_050, 22_050), "01:02:03");
        assert_eq!(msf(22_050 + 11_025, 22_050), "00:01:37");
        assert_eq!(msf(0, 22_050), "00:00:00");
    }

    #[test]
    fn cue_troca_de_arquivo_na_borda_da_parte() {
        let c = cue(
            &nomes(&["a-parte-01.wav", "a-parte-02.wav"]),
            &nomes(&["Um", "Dois \"x\""]),
            &[0, 6],
            5,
            1,
        );
        assert_eq!(
            c,
            "FILE \"a-parte-01.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Um\"\n    INDEX 01 00:00:00\n\
             FILE \"a-parte-02.wav\" WAVE\n  TRACK 02 AUDIO\n    TITLE \"Dois 'x'\"\n    INDEX 01 00:01:00\n"
        );
    }

    #[test]
    fn capitulos_txt_com_hms() {
        let t = capitulos_txt(&nomes(&["Um", "Dois"]), &[0, 3725 * 2], 2);
        assert_eq!(t, "00:00:00  Um\n01:02:05  Dois\n");
    }

    #[test]
    fn ffmetadata_escapa_e_marca_capitulos() {
        assert_eq!(meta("A=B;C#D\\E"), "A\\=B\\;C\\#D\\\\E");
        let m = ffmetadata("Livro", Some("Autor"), &nomes(&["Um"]), &[0], &[1000], 1000);
        assert!(m.starts_with(";FFMETADATA1\ntitle=Livro\nartist=Autor\n"));
        assert!(m.contains("START=0\nEND=1000\ntitle=Um\n"));
    }

    #[test]
    fn apagar_juntado_so_toca_nomes_simples_da_pasta() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("livro");
        std::fs::create_dir(&dir).unwrap();
        let fora = d.path().join("fora.txt");
        std::fs::write(&fora, "fica").unwrap();
        std::fs::write(dir.join("dom-casmurro.wav"), "x").unwrap();
        let j = Juntado {
            arquivos: vec![
                "dom-casmurro.wav".into(),
                "../fora.txt".into(),
                fora.display().to_string(),
            ],
            partes: 1,
            m4b: false,
            aviso: None,
        };
        std::fs::write(dir.join(JUNTADO), serde_json::to_string(&j).unwrap()).unwrap();
        apagar_juntado(&dir);
        assert!(!dir.join("dom-casmurro.wav").exists());
        assert!(!dir.join(JUNTADO).exists());
        assert!(fora.exists(), "nome com caminho não sai da pasta do livro");
    }

    #[test]
    fn audio_unico_nunca_tem_nome_de_capitulo() {
        // Livro "01 Prólogo" com o capítulo 1 "Prólogo": o WAV do capítulo é 01-prologo.wav.
        assert_eq!(nome_wav(0, "Prólogo"), "01-prologo.wav");
        assert_eq!(base_juntado("01 Prólogo"), "livro-01-prologo");
        assert_eq!(base_juntado("Dom Casmurro"), "dom-casmurro");
    }

    #[test]
    fn junta_com_pausa_e_parte_extra() {
        // Taxa 10: pausa de 20 quadros. Capítulos de 5 e 7 quadros: 5 + 20 + 7 = 32 quadros.
        // Limite de 8 quadros (16 bytes mono) gera 4 partes.
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a.wav");
        let b = d.path().join("b.wav");
        std::fs::write(&a, wav_de_teste(10, &[1, 2, 3, 4, 5])).unwrap();
        std::fs::write(&b, wav_de_teste(10, &[6, 7, 8, 9, 10, 11, 12])).unwrap();
        let g = gravar_capitulos(d.path(), "livro", &[a, b], 16).unwrap();
        assert_eq!(g.nomes.len(), 4);
        assert_eq!(g.inicios, vec![0, 25]);
        assert_eq!(g.taxa, 10);
        let mut todas = Vec::new();
        for n in &g.nomes {
            let (_, s) = crate::voz::wav::ler(&std::fs::read(d.path().join(n)).unwrap()).unwrap();
            assert!(s.len() <= 8, "{n}: {}", s.len());
            todas.extend(s);
        }
        let esperado: Vec<f32> = [1, 2, 3, 4, 5]
            .into_iter()
            .chain(std::iter::repeat_n(0, 20))
            .chain(6..=12)
            .map(|v: i32| v as f32 / 32768.0)
            .collect();
        assert_eq!(todas.len(), esperado.len());
        for (x, y) in todas.iter().zip(&esperado) {
            assert!((x - y).abs() < 1e-4, "{x} != {y}");
        }
    }

    #[test]
    fn capa_de_epub_pelo_opf() {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        let arquivos: [(&str, &[u8]); 3] = [
            (
                "META-INF/container.xml",
                br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#,
            ),
            (
                "OEBPS/content.opf",
                br#"<package><metadata><meta name="cover" content="img1"/></metadata><manifest><item id="img1" href="imagens/capa.jpg" media-type="image/jpeg"/><item id="x" href="c.xhtml" media-type="application/xhtml+xml"/></manifest></package>"#,
            ),
            ("OEBPS/imagens/capa.jpg", &[1, 2, 3]),
        ];
        for (nome, dados) in arquivos {
            z.start_file(nome, o).unwrap();
            z.write_all(dados).unwrap();
        }
        let epub = z.finish().unwrap().into_inner();
        assert_eq!(capa_epub(&epub), Some(("jpg", vec![1, 2, 3])));
        assert_eq!(capa_epub(b"nao e zip"), None);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn erro_de_palavras() {
        assert_eq!(
            erro_palavras("o gato subiu no telhado", "O gato subiu no telhado."),
            0.0
        );
        assert_eq!(
            erro_palavras("o gato subiu no telhado", "o gato subiu no"),
            0.2
        );
        assert!(erro_palavras("o gato subiu no telhado", "banana de pijama azul") >= 0.8);
        assert_eq!(erro_palavras("", "qualquer coisa"), 0.0);
        assert_eq!(erro_palavras("oi", ""), 1.0);
    }

    #[test]
    fn id_so_com_caracteres_seguros() {
        for ruim in ["", "..", "a/b", "a\\b", "../x", "Maiúscula", "a b"] {
            assert!(pasta_do(Path::new("x"), ruim).is_err(), "{ruim}");
        }
        assert!(pasta_do(Path::new("x"), "dom-casmurro-2").is_ok());
        assert_eq!(
            slug("Memórias Póstumas de Brás Cubas!"),
            "memorias-postumas-de-bras-cubas"
        );
    }

    #[test]
    fn importa_edita_e_apaga_wav_do_capitulo_editado() {
        let d = tempfile::tempdir().unwrap();
        let txt = "# Capítulo Um\n\nO gato subiu no telhado.\n\n# Capítulo Dois\n\nA chuva caiu.\n";
        let l = importar(d.path(), "meu livro.md", txt.as_bytes()).unwrap();
        assert!(l.capitulos.len() >= 2, "{}", l.capitulos.len());
        let dir = d.path().join(&l.id);
        for (i, c) in l.capitulos.iter().enumerate() {
            std::fs::write(dir.join(nome_wav(i, &c.titulo)), b"x").unwrap();
        }
        assert!(carregar(d.path(), &l.id)
            .unwrap()
            .gerados
            .iter()
            .all(|g| *g));
        let mut novo = l.clone();
        novo.capitulos[0].texto.push_str(" Editado.");
        let salvo = salvar(d.path(), novo).unwrap();
        assert!(!salvo.gerados[0] && salvo.gerados[1]);
        assert_eq!(listar(d.path()).len(), 1);
    }

    #[test]
    fn importar_nao_sobrescreve_livro_de_mesmo_titulo() {
        let d = tempfile::tempdir().unwrap();
        let a = importar(d.path(), "a.txt", b"Um texto qualquer para o livro.").unwrap();
        let b = importar(d.path(), "a.txt", b"Um texto qualquer para o livro.").unwrap();
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn arquivo_invalido_vira_erro() {
        let d = tempfile::tempdir().unwrap();
        assert!(importar(d.path(), "x.epub", b"nao e zip").is_err());
        assert!(importar(d.path(), "x.pdf", b"%PDF").is_err());
    }

    #[test]
    fn paginas_do_ocr_viram_um_capitulo_a_cada_dez() {
        let titulo = |a: usize, b: usize| format!("Páginas {a} a {b}");
        let paginas: Vec<String> = (1..=23).map(|i| format!("texto da página {i}")).collect();
        let c = capitulos_de_paginas(&paginas, titulo);
        let titulos: Vec<&str> = c.iter().map(|c| c.titulo.as_str()).collect();
        assert_eq!(
            titulos,
            ["Páginas 1 a 10", "Páginas 11 a 20", "Páginas 21 a 23"]
        );
        assert!(c[0].texto.starts_with("texto da página 1\n\n"));
        assert!(c[2].texto.ends_with("texto da página 23"));
        // Página em branco fica fora; grupo todo em branco some, e a numeração segue.
        let mut p = vec![String::new(); 10];
        p.push("  só a 11  ".into());
        p.push("\n".into());
        let c = capitulos_de_paginas(&p, titulo);
        assert_eq!(c.len(), 1);
        assert_eq!(
            (c[0].titulo.as_str(), c[0].texto.as_str()),
            ("Páginas 11 a 12", "só a 11")
        );
        assert!(capitulos_de_paginas(&[], titulo).is_empty());
        assert!(capitulos_de_paginas(&["  ".into()], titulo).is_empty());
    }

    #[test]
    fn livro_do_ocr_e_guardado_como_os_outros() {
        let d = tempfile::tempdir().unwrap();
        let livro = lalia_core::livro::Livro {
            titulo: "Contrato escaneado".into(),
            autor: None,
            capitulos: capitulos_de_paginas(&["Cláusula primeira.".into()], |a, b| {
                format!("Páginas {a} a {b}")
            }),
        };
        let l = guardar_livro(d.path(), livro, "contrato.pdf", b"%PDF").unwrap();
        assert_eq!(l.capitulos.len(), 1);
        assert_eq!(
            carregar(d.path(), &l.id).unwrap().capitulos[0].titulo,
            "Páginas 1 a 1"
        );
    }
}

pub const LIMITE_ARQUIVO: u64 = MAX_ARQUIVO;
