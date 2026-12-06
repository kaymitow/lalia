//! Legenda ao vivo: o som que toca no PC (o loopback da saída padrão do Windows) vira texto numa
//! faixa por cima da tela. Tudo local: o som não sai do PC, nada é gravado e o texto nunca vai para
//! o log nem para o disco. Sempre começa desligada; só o usuário liga.

use crate::audio_toolkit::audio::Resampled;
use crate::audio_toolkit::get_cpal_host;
use crate::ditado::{ia, pipeline, DitadoConfig};
use crate::managers::audio::{create_detector, AudioRecordingManager};
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::get_settings;
use anyhow::{anyhow, bail};
use lalia_core::comandos::{Destino, Tarefa};
use lalia_core::Lingua;
use log::{debug, warn};
use rodio::cpal::{
    self,
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
};

/// Só as escolhas. Ligada ou não nunca fica guardado: a legenda começa desligada ao abrir o app.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
#[serde(default)]
pub struct LegendaConfig {
    /// Idioma do áudio: "auto" ou um código ("en", "pt"...). O idioma do ditado estragaria a
    /// legenda de um vídeo em outra língua.
    pub idioma: String,
    /// Código do idioma para traduzir ("en", "es"...); vazio: desligada. Só com isto o texto da
    /// legenda vai para a IA.
    pub traduzir_para: String,
}

impl Default for LegendaConfig {
    fn default() -> Self {
        Self {
            idioma: "auto".into(),
            traduzir_para: String::new(),
        }
    }
}

/// Mais que isto e a legenda mostra o original: atrasada ela já não serve.
const PRAZO_TRADUCAO: Duration = Duration::from_secs(4);

/// A tradução de um trecho, com a mesma instrução da tradução do ditado. Falhou, a trava recusou
/// ou passou do `prazo`: volta o original, para a legenda nunca parar por causa da IA.
async fn traduzida<F, Fut>(
    texto: String,
    destino: Destino,
    lingua: Lingua,
    cfg: &DitadoConfig,
    prazo: Duration,
    ia: F,
) -> String
where
    F: FnOnce(String, String) -> Fut,
    Fut: std::future::Future<Output = Result<String, String>>,
{
    let tarefa = Tarefa::Traduzir(destino);
    let pedido = pipeline::reescrever(&texto, tarefa.instrucao(lingua), tarefa.regras(), cfg, ia);
    match tokio::time::timeout(prazo, pedido).await {
        Ok(Ok(t)) if !t.trim().is_empty() => pipeline::sem_aspas_de_fora(&texto, &t),
        Ok(_) => {
            debug!("Legenda: tradução falhou, vai o original");
            texto
        }
        Err(_) => {
            debug!("Legenda: tradução passou do prazo, vai o original");
            texto
        }
    }
}

const TAXA: usize = 16_000;
/// Som de antes da fala que entra no trecho, para não comer a primeira sílaba.
const ANTES: usize = TAXA / 4;
/// Silêncio que fecha uma fala.
const FIM_DA_FALA: usize = TAXA / 2;
/// Fala contínua (um vídeo): corta na primeira pausa depois daqui...
const CEDO: usize = TAXA * 4;
/// ...e nunca passa disto.
const MAXIMO: usize = TAXA * 6;
/// Menos fala do que isso some: tosse, clique, um "é".
const MINIMO_DE_FALA: usize = TAXA * 2 / 5;
/// Sem pacote do loopback por este tempo, nada está tocando: fecha a fala aberta.
const SEM_SOM: Duration = Duration::from_millis(500);

const JANELA: &str = "legenda";
/// Altura da faixa, em pixels lógicos: 2 linhas de texto grande.
const ALTURA: f64 = 110.0;
/// Espaço entre a faixa e a barra de tarefas.
const MARGEM: f64 = 24.0;

/// Frases que o modelo inventa com música ou silêncio, já normalizadas (`normalizar`).
const FANTASMAS: &[&str] = &[
    "legendas pela comunidade amara org",
    "obrigado por assistir",
    "obrigada por assistir",
    "obrigado",
    "inscreva se no canal",
    "subtitles by the amara org community",
    "thank you for watching",
    "thanks for watching",
    "please subscribe",
    "thank you",
    "you",
    "subtítulos realizados por la comunidad de amara org",
    "gracias por ver el video",
    "sous titres réalisés para la communauté d amara org",
    "untertitel der amara org community",
    "sottotitoli creati dalla comunità amara org",
];
/// Abaixo disso (RMS) o trecho tem pouca energia: música baixa, ruído ou quase silêncio.
const ENERGIA_FANTASMA: f32 = 0.01;

/// Média dos canais de cada quadro intercalado, já em f32.
fn para_mono<T>(dados: &[T], canais: usize) -> Vec<f32>
where
    T: cpal::Sample,
    f32: cpal::FromSample<T>,
{
    let canais = canais.max(1);
    dados
        .chunks_exact(canais)
        .map(|q| {
            q.iter()
                .map(|&s| <f32 as cpal::FromSample<T>>::from_sample_(s))
                .sum::<f32>()
                / canais as f32
        })
        .collect()
}

/// Corta o som em falas a partir do "tem fala?" de cada quadro do VAD. Não sabe do modelo.
#[derive(Default)]
struct Cortador {
    /// Som recente sem fala, até `ANTES`.
    antes: Vec<f32>,
    /// A fala aberta; vazia quando não há.
    trecho: Vec<f32>,
    /// Amostras com fala no trecho.
    fala: usize,
    /// Amostras sem fala seguidas, no fim do trecho.
    silencio: usize,
}

impl Cortador {
    fn empurrar(&mut self, quadro: &[f32], fala: bool) -> Option<Vec<f32>> {
        if self.trecho.is_empty() {
            if !fala {
                self.antes.extend_from_slice(quadro);
                let sobra = self.antes.len().saturating_sub(ANTES);
                self.antes.drain(..sobra);
                return None;
            }
            self.trecho = std::mem::take(&mut self.antes);
        }
        self.trecho.extend_from_slice(quadro);
        if fala {
            self.fala += quadro.len();
            self.silencio = 0;
        } else {
            self.silencio += quadro.len();
        }
        let n = self.trecho.len();
        if self.silencio >= FIM_DA_FALA || n >= MAXIMO || (!fala && n >= CEDO) {
            return self.fechar();
        }
        None
    }

    /// Fecha a fala aberta (o som parou). Curta demais, some.
    fn fechar(&mut self) -> Option<Vec<f32>> {
        let trecho = std::mem::take(&mut self.trecho);
        let fala = std::mem::take(&mut self.fala);
        self.silencio = 0;
        (fala >= MINIMO_DE_FALA).then_some(trecho)
    }
}

/// RMS do trecho.
fn energia(audio: &[f32]) -> f32 {
    (audio.iter().map(|s| s * s).sum::<f32>() / audio.len().max(1) as f32).sqrt()
}

/// Minúsculas, só letras e números, um espaço entre as palavras.
fn normalizar(texto: &str) -> String {
    texto
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// O texto é só frase-fantasma ("Obrigado por assistir. Inscreva-se no canal.").
fn so_fantasma(texto: &str) -> bool {
    let mut lista = FANTASMAS.to_vec();
    lista.sort_by_key(|f| std::cmp::Reverse(f.len()));
    let mut resto = format!(" {} ", normalizar(texto));
    for f in lista {
        let alvo = format!(" {f} ");
        while resto.contains(&alvo) {
            resto = resto.replacen(&alvo, " ", 1);
        }
    }
    resto.trim().is_empty()
}

/// Some o trecho vazio, e a frase-fantasma quando o som tinha pouca energia. A mesma frase dita
/// com voz forte fica.
fn descartar(texto: &str, energia: f32) -> bool {
    texto.trim().is_empty() || (energia < ENERGIA_FANTASMA && so_fantasma(texto))
}

/// Um trecho pendente, no máximo: o novo toma o lugar do velho, e a fila nunca cresce.
struct Vaga<T> {
    item: Mutex<Option<T>>,
    sinal: Condvar,
}

impl<T> Vaga<T> {
    fn new() -> Self {
        Self {
            item: Mutex::new(None),
            sinal: Condvar::new(),
        }
    }

    /// Guarda `t` e devolve o que ele substituiu.
    fn por(&self, t: T) -> Option<T> {
        let velho = trava(&self.item).replace(t);
        self.sinal.notify_one();
        velho
    }

    /// O pendente, esperando até `prazo` por um.
    fn tirar(&self, prazo: Duration) -> Option<T> {
        let item = trava(&self.item);
        let (mut item, _) = self
            .sinal
            .wait_timeout_while(item, prazo, |i| i.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        item.take()
    }
}

fn trava<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A sessão ligada: o sinal de parar das suas threads.
static SESSAO: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

pub fn ligada() -> bool {
    trava(&SESSAO).is_some()
}

/// Liga a captura e a transcrição. Já ligada, não faz nada.
pub fn ligar(app: &AppHandle) {
    let parar = {
        let mut sessao = trava(&SESSAO);
        if sessao.is_some() {
            return;
        }
        let parar = Arc::new(AtomicBool::new(false));
        *sessao = Some(parar.clone());
        parar
    };
    notices::clear(app, NoticeSource::Legenda);
    let vaga = Arc::new(Vaga::new());
    {
        let (app, parar, vaga) = (app.clone(), parar.clone(), vaga.clone());
        std::thread::spawn(move || capturar(&app, &parar, &vaga));
    }
    {
        let app = app.clone();
        std::thread::spawn(move || transcrever(&app, &parar, &vaga));
    }
    mudou(app);
}

pub fn desligar(app: &AppHandle) {
    encerrar(app, None);
}

/// Desliga a sessão `so_esta`, ou a que estiver ligada. Uma sessão velha que falha depois de a
/// legenda ser religada não desliga a nova.
fn encerrar(app: &AppHandle, so_esta: Option<&Arc<AtomicBool>>) {
    {
        let mut sessao = trava(&SESSAO);
        let Some(atual) = sessao.as_ref() else {
            return;
        };
        if so_esta.is_some_and(|p| !Arc::ptr_eq(p, atual)) {
            return;
        }
        atual.store(true, Ordering::SeqCst);
        *sessao = None;
    }
    mudou(app);
}

/// A faixa, a bandeja e a tela acompanham a legenda ligada ou desligada.
fn mudou(app: &AppHandle) {
    let ligada = ligada();
    if ligada {
        // Criar a janela na thread principal (bandeja, comando) trava no Windows.
        let app = app.clone();
        std::thread::spawn(move || abrir_janela(&app));
    } else if let Some(janela) = app.get_webview_window(JANELA) {
        // `close` só esconderia: o app esconde toda janela que pede para fechar.
        let _ = janela.destroy();
    }
    let _ = app.emit("legenda-estado", ligada);
    crate::tray::update_tray_menu(app);
}

/// Centralizada embaixo da área de trabalho (acima da barra de tarefas), com 70% da largura.
fn faixa(
    origem: PhysicalPosition<i32>,
    area: PhysicalSize<u32>,
    escala: f64,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let largura = (area.width as f64 * 0.7).round() as u32;
    let altura = (ALTURA * escala).round() as u32;
    let x = origem.x + ((area.width - largura) / 2) as i32;
    let y = origem.y + area.height as i32 - altura as i32 - (MARGEM * escala).round() as i32;
    (
        PhysicalPosition::new(x, y),
        PhysicalSize::new(largura, altura),
    )
}

/// A faixa no monitor principal: sem foco, fora da barra de tarefas, por cima de tudo e com o
/// clique atravessando. As opções são as da pílula (`overlay.rs`).
fn abrir_janela(app: &AppHandle) {
    if app.get_webview_window(JANELA).is_some() {
        return;
    }
    let Some(monitor) = app.primary_monitor().ok().flatten() else {
        warn!("Legenda: sem monitor principal para a faixa");
        return;
    };
    let area = monitor.work_area();
    let (posicao, tamanho) = faixa(area.position, area.size, monitor.scale_factor());
    let mut builder = WebviewWindowBuilder::new(
        app,
        JANELA,
        WebviewUrl::App("src/legenda/index.html".into()),
    )
    .title("Lalia")
    .resizable(false)
    .shadow(false)
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .transparent(true)
    .focusable(false)
    .focused(false)
    .visible(false);
    if let Some(dados) = crate::portable::data_dir() {
        builder = builder.data_directory(dados.join("webview"));
    }
    let janela = match builder.build() {
        Ok(janela) => janela,
        Err(e) => {
            warn!("Legenda: a faixa não abriu: {e}");
            return;
        }
    };
    // Desligou enquanto a faixa abria.
    if !ligada() {
        let _ = janela.destroy();
        return;
    }
    let _ = janela.set_size(tamanho);
    let _ = janela.set_position(posicao);
    let _ = janela.set_ignore_cursor_events(true);
    let _ = janela.show();
    #[cfg(target_os = "windows")]
    crate::overlay::force_overlay_topmost(&janela);
    // O primeiro show pode mexer na posição (troca de DPI): põe de novo.
    let _ = janela.set_position(posicao);
}

/// Falha da captura ou do modelo: aviso com a fonte da legenda, e a legenda desliga.
fn falhar(app: &AppHandle, parar: &Arc<AtomicBool>, aviso: Notice) {
    if parar.load(Ordering::SeqCst) {
        return;
    }
    notices::raise(app, aviso);
    encerrar(app, Some(parar));
}

enum Pacote {
    Som(Vec<f32>),
    Falha(cpal::Error),
}

fn capturar(app: &AppHandle, parar: &Arc<AtomicBool>, vaga: &Vaga<Vec<f32>>) {
    if let Err(e) = capturar_ate_parar(app, parar, vaga) {
        warn!("Legenda: a captura do som do PC parou: {e:#}");
        let aviso = Notice::new(NoticeCode::LegendaFalhou, NoticeSource::Legenda)
            .with_detail(format!("{e:#}"));
        falhar(app, parar, aviso);
    }
}

/// O loopback da saída padrão, em 16 kHz mono, cortado em falas que vão para a `vaga`. O stream
/// nasce e morre nesta thread.
fn capturar_ate_parar(
    app: &AppHandle,
    parar: &AtomicBool,
    vaga: &Vaga<Vec<f32>>,
) -> anyhow::Result<()> {
    let mut vad = create_detector(get_settings(app).vad_backend, app)?;
    let quadro = vad.frame_samples();
    let saida = get_cpal_host()
        .default_output_device()
        .ok_or_else(|| anyhow!("no default sound output"))?;
    let formato = saida.default_output_config()?;
    let (tx, rx) = mpsc::channel();
    let stream = match formato.sample_format() {
        SampleFormat::F32 => abrir::<f32>(&saida, formato.config(), tx)?,
        SampleFormat::I16 => abrir::<i16>(&saida, formato.config(), tx)?,
        SampleFormat::I32 => abrir::<i32>(&saida, formato.config(), tx)?,
        outro => bail!("unsupported sound format {outro}"),
    };
    stream.play()?;
    debug!(
        "Legenda: capturando o som do PC ({} Hz, {} canais)",
        formato.sample_rate(),
        formato.channels()
    );
    let mut para_16k = Resampled::new(formato.sample_rate())?;
    let mut resto: Vec<f32> = Vec::new();
    let mut cortador = Cortador::default();
    while !parar.load(Ordering::SeqCst) {
        match rx.recv_timeout(SEM_SOM) {
            Ok(Pacote::Som(mono)) => {
                para_16k.push(mono.into_iter())?;
                resto.extend(para_16k.tirar());
                let mut usado = 0;
                while resto.len() - usado >= quadro {
                    let q = &resto[usado..usado + quadro];
                    if let Some(t) = cortador.empurrar(q, vad.is_voice(q)?) {
                        vaga.por(t);
                    }
                    usado += quadro;
                }
                resto.drain(..usado);
            }
            Ok(Pacote::Falha(e)) => return Err(e.into()),
            Err(RecvTimeoutError::Timeout) => {
                if let Some(t) = cortador.fechar() {
                    vaga.por(t);
                }
            }
            Err(RecvTimeoutError::Disconnected) => bail!("the sound capture stopped"),
        }
    }
    Ok(())
}

/// Num dispositivo de saída, o stream de entrada do cpal liga o loopback do WASAPI.
fn abrir<T>(
    saida: &cpal::Device,
    config: cpal::StreamConfig,
    tx: mpsc::Sender<Pacote>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let canais = config.channels as usize;
    let tx_falha = tx.clone();
    saida.build_input_stream(
        config,
        move |dados: &[T], _: &cpal::InputCallbackInfo| {
            let _ = tx.send(Pacote::Som(para_mono(dados, canais)));
        },
        move |e: cpal::Error| {
            // Um estalo (xrun) não para a legenda; saída trocada ou sumida, sim.
            if !matches!(
                e.kind(),
                cpal::ErrorKind::Xrun
                    | cpal::ErrorKind::DeviceChanged
                    | cpal::ErrorKind::RealtimeDenied
            ) {
                let _ = tx_falha.send(Pacote::Falha(e));
            }
        },
        None,
    )
}

/// O ditado vem primeiro: gravando, transcrevendo ou colando, numa sessão da Lia ou com um
/// arquivo na fila, o trecho da legenda é pulado.
fn ditado_ocupado(app: &AppHandle, tm: &TranscriptionManager) -> bool {
    app.try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|a| a.is_recording())
        || crate::tray::dictation_in_progress(app)
        || crate::conversa::sessao_ativa()
        || tm.job_active()
}

/// O modelo de transcrição está pronto? Descarregado, a legenda o carrega pelo caminho de sempre;
/// se outro já carrega, este trecho espera a vez (`false`).
fn modelo_pronto(app: &AppHandle, tm: &TranscriptionManager) -> Result<bool, Notice> {
    if tm.is_model_loaded() {
        return Ok(true);
    }
    let Some(_carregando) = tm.try_start_loading() else {
        return Ok(false);
    };
    let modelo = get_settings(app).selected_model;
    if modelo.is_empty() {
        return Err(Notice::new(
            NoticeCode::NoModelSelected,
            NoticeSource::Legenda,
        ));
    }
    let inicio = Instant::now();
    tm.load_model(&modelo)
        .map_err(|e| tm.model_load_notice(&modelo, &e, NoticeSource::Legenda))?;
    debug!("Legenda: modelo carregado em {:?}", inicio.elapsed());
    Ok(true)
}

fn transcrever(app: &AppHandle, parar: &Arc<AtomicBool>, vaga: &Vaga<Vec<f32>>) {
    let tm = app.state::<Arc<TranscriptionManager>>().inner().clone();
    if let Err(aviso) = modelo_pronto(app, &tm) {
        falhar(app, parar, aviso);
        return;
    }
    while !parar.load(Ordering::SeqCst) {
        let Some(trecho) = vaga.tirar(Duration::from_millis(250)) else {
            continue;
        };
        if ditado_ocupado(app, &tm) {
            debug!("Legenda: trecho pulado, o ditado vem primeiro");
            continue;
        }
        match modelo_pronto(app, &tm) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(aviso) => {
                falhar(app, parar, aviso);
                return;
            }
        }
        let ajustes = get_settings(app);
        let idioma = ajustes.legenda.idioma.clone();
        let (amostras, forca) = (trecho.len(), energia(&trecho));
        let inicio = Instant::now();
        let texto = match tm.transcrever_legenda(trecho, &idioma) {
            Ok(t) => t,
            Err(e) => {
                warn!("Legenda: a transcrição de um trecho falhou: {e:#}");
                continue;
            }
        };
        debug!(
            "Legenda: {amostras} amostras em {} ms, {} caracteres",
            inicio.elapsed().as_millis(),
            texto.chars().count()
        );
        if descartar(&texto, forca) || parar.load(Ordering::SeqCst) {
            continue;
        }
        let texto = match Destino::de_codigo(&ajustes.legenda.traduzir_para) {
            Some(d) if ia::configurada(&ajustes.ditado) => {
                let lingua = crate::tray_i18n::lingua(&ajustes);
                let cfg = &ajustes.ditado;
                tauri::async_runtime::block_on(traduzida(
                    texto,
                    d,
                    lingua,
                    cfg,
                    PRAZO_TRADUCAO,
                    |sis, usu| async move { ia::pedir(cfg, &sis, &usu).await },
                ))
            }
            _ => texto,
        };
        if parar.load(Ordering::SeqCst) {
            continue;
        }
        let _ = app.emit_to("legenda", "legenda-texto", texto);
    }
}

#[tauri::command]
#[specta::specta]
pub fn legenda_ligar(app: AppHandle, ativa: bool) {
    if ativa {
        ligar(&app);
    } else {
        desligar(&app);
    }
}

#[tauri::command]
#[specta::specta]
pub fn legenda_ligada() -> bool {
    ligada()
}

#[tauri::command]
#[specta::specta]
pub fn legenda_obter_config(app: AppHandle) -> LegendaConfig {
    get_settings(&app).legenda
}

#[tauri::command]
#[specta::specta]
pub fn legenda_salvar_config(app: AppHandle, nova: LegendaConfig) {
    let mut s = get_settings(&app);
    s.legenda = nova;
    crate::settings::write_settings(&app, s);
}

#[cfg(test)]
mod testes {
    use super::*;

    const QUADRO: usize = 512;

    /// Roda o cortador sobre `(tem fala?, segundos)` e devolve os trechos.
    fn cortar(sequencia: &[(bool, f32)]) -> Vec<Vec<f32>> {
        let mut c = Cortador::default();
        let mut trechos = Vec::new();
        for &(fala, s) in sequencia {
            for _ in 0..(s * TAXA as f32) as usize / QUADRO {
                let q = vec![if fala { 0.3 } else { 0.0 }; QUADRO];
                trechos.extend(c.empurrar(&q, fala));
            }
        }
        trechos
    }

    fn segundos(t: &[f32]) -> f32 {
        t.len() as f32 / TAXA as f32
    }

    fn tom(taxa: usize, n: usize, amplitude: f32) -> Vec<f32> {
        (0..n)
            .map(|i| amplitude * (i as f32 * 440.0 * std::f32::consts::TAU / taxa as f32).sin())
            .collect()
    }

    #[test]
    fn mistura_os_canais_em_mono() {
        assert_eq!(
            para_mono(&[1.0f32, 0.0, 0.5, 0.5, -1.0, 1.0], 2),
            [0.5, 0.5, 0.0]
        );
        assert_eq!(para_mono(&[0.25f32, -0.25], 1), [0.25, -0.25]);
        assert_eq!(
            para_mono(&[i16::MAX, i16::MAX], 2),
            [i16::MAX as f32 / 32768.0]
        );
        // Um quadro pela metade (não acontece com o cpal) fica de fora, sem pânico.
        assert_eq!(para_mono(&[0.5f32, 0.5, 0.5], 2), [0.5]);
    }

    #[test]
    fn o_som_de_48k_chega_a_16k_aos_poucos() {
        let estereo: Vec<f32> = tom(48_000, 48_000, 0.5)
            .into_iter()
            .flat_map(|s| [s, s])
            .collect();
        let mut para_16k = Resampled::new(48_000).unwrap();
        let mut saida = Vec::new();
        for pacote in estereo.chunks(960) {
            para_16k.push(para_mono(pacote, 2).into_iter()).unwrap();
            saida.extend(para_16k.tirar());
        }
        // 1 s a 48 kHz vira quase 16 000 amostras (um passo do resampler espera o próximo pacote).
        assert!((14_500..=16_000).contains(&saida.len()), "{}", saida.len());
        let pico = saida[4_000..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((0.4..0.6).contains(&pico), "pico {pico}");
        assert!(para_16k.tirar().is_empty());
    }

    #[test]
    fn silencio_nao_gera_trecho() {
        let mut c = Cortador::default();
        for _ in 0..(10 * TAXA / QUADRO) {
            assert!(c.empurrar(&[0.0; QUADRO], false).is_none());
        }
        assert!(c.fechar().is_none());
    }

    #[test]
    fn fala_continua_e_cortada_perto_de_6_s() {
        let trechos = cortar(&[(true, 20.0)]);
        assert_eq!(trechos.len(), 3);
        for t in &trechos {
            assert!((5.5..=6.5).contains(&segundos(t)), "{}", segundos(t));
        }
    }

    #[test]
    fn fala_longa_e_cortada_na_primeira_pausa_depois_de_4_s() {
        let trechos = cortar(&[(true, 4.5), (false, 0.1), (true, 0.5)]);
        assert_eq!(trechos.len(), 1);
        assert!((4.4..=4.7).contains(&segundos(&trechos[0])));
    }

    #[test]
    fn trecho_curto_demais_some() {
        assert!(cortar(&[(false, 1.0), (true, 0.2), (false, 1.0)]).is_empty());
        let mut c = Cortador::default();
        c.empurrar(&[0.3; QUADRO], true);
        assert!(c.fechar().is_none());
    }

    #[test]
    fn a_fala_fecha_no_silencio_com_um_pouco_de_antes_e_de_depois() {
        let trechos = cortar(&[(false, 1.0), (true, 2.0), (false, 1.0)]);
        assert_eq!(trechos.len(), 1);
        // 0,25 s antes + 2 s de fala + 0,5 s de silêncio que fecha.
        assert!((2.6..=2.9).contains(&segundos(&trechos[0])));
    }

    #[test]
    fn quando_o_som_para_a_fala_aberta_fecha() {
        let mut c = Cortador::default();
        for _ in 0..(TAXA / QUADRO) {
            assert!(c.empurrar(&[0.3; QUADRO], true).is_none());
        }
        let t = c.fechar().expect("1 s de fala");
        assert!((0.9..=1.1).contains(&segundos(&t)));
        assert!(c.fechar().is_none());
    }

    #[test]
    fn frase_fantasma_some_com_pouca_energia() {
        let baixo = energia(&tom(TAXA, TAXA, 0.005));
        for f in [
            "Legendas pela comunidade Amara.org",
            "Obrigado por assistir!",
            "Obrigado por assistir. Inscreva-se no canal.",
            "Thank you for watching.",
            "you",
        ] {
            assert!(descartar(f, baixo), "{f}");
        }
        assert!(descartar("", 0.5));
        assert!(descartar("   ", 0.5));
    }

    #[test]
    fn frase_real_fica() {
        let forte = energia(&tom(TAXA, TAXA, 0.3));
        let baixo = energia(&tom(TAXA, TAXA, 0.005));
        // A mesma frase, dita com voz forte, é fala de verdade.
        assert!(!descartar("Obrigado por assistir!", forte));
        assert!(!descartar("Thank you.", forte));
        // Fala comum nunca some, nem baixinha.
        assert!(!descartar("O preço subiu 3% em março.", baixo));
        assert!(!descartar("Obrigado por assistir à aula de ontem.", baixo));
        assert!(!descartar("Você viu o jogo?", baixo));
    }

    #[test]
    fn na_fila_o_novo_toma_o_lugar_do_velho() {
        let vaga = Vaga::new();
        assert_eq!(vaga.por(1), None);
        assert_eq!(vaga.por(2), Some(1));
        assert_eq!(vaga.tirar(Duration::ZERO), Some(2));
        assert_eq!(vaga.tirar(Duration::from_millis(5)), None);
    }

    #[test]
    fn a_faixa_fica_embaixo_no_meio_com_70_por_cento_da_largura() {
        // 1920x1080 com a barra de tarefas (40 px) embaixo, escala 100%.
        let (p, t) = faixa(
            PhysicalPosition::new(0, 0),
            PhysicalSize::new(1920, 1040),
            1.0,
        );
        assert_eq!((p.x, p.y, t.width, t.height), (288, 906, 1344, 110));
        // Monitor principal à direita de outro, escala 150%.
        let (p, t) = faixa(
            PhysicalPosition::new(1920, 0),
            PhysicalSize::new(2560, 1392),
            1.5,
        );
        assert_eq!((p.x, p.y, t.width, t.height), (2304, 1191, 1792, 165));
    }

    #[test]
    fn configuracao_antiga_abre_igual_e_com_a_legenda_desligada() {
        let antiga = serde_json::json!({
            "selected_model": "qwen3-asr",
            "app_language": "pt",
            "conversa": { "ativo": true }
        });
        let s: crate::settings::AppSettings = serde_json::from_value(antiga).unwrap();
        assert_eq!(s.selected_model, "qwen3-asr");
        assert_eq!(s.legenda, LegendaConfig::default());
        assert_eq!(s.legenda.idioma, "auto");
        assert_eq!(s.legenda.traduzir_para, "");
        let parcial: LegendaConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(parcial, LegendaConfig::default());
        // Nada guardado diz "ligada": ao abrir o app, nem captura de som nem modelo a mais.
        let guardado = serde_json::to_value(LegendaConfig::default()).unwrap();
        assert!(guardado
            .as_object()
            .unwrap()
            .keys()
            .all(|k| !["ligada", "ativo", "ativa"].contains(&k.as_str())));
        assert!(!ligada());
    }

    fn ia_que_falha(_: String, _: String) -> std::future::Ready<Result<String, String>> {
        std::future::ready(Err("servidor fora".into()))
    }

    #[test]
    fn traducao_que_falha_ou_demora_mostra_o_original() {
        let cfg = DitadoConfig::default();
        let original = "Bom dia a todos.".to_string();
        let prazo = Duration::from_secs(4);
        let r = tauri::async_runtime::block_on(traduzida(
            original.clone(),
            Destino::Ingles,
            Lingua::Pt,
            &cfg,
            prazo,
            ia_que_falha,
        ));
        assert_eq!(r, original);

        let lenta = |_: String, _: String| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok::<_, String>("Good morning, everyone.".to_string())
        };
        let inicio = Instant::now();
        let curto = Duration::from_millis(50);
        let r = tauri::async_runtime::block_on(traduzida(
            original.clone(),
            Destino::Ingles,
            Lingua::Pt,
            &cfg,
            curto,
            lenta,
        ));
        assert_eq!(r, original);
        assert!(
            inicio.elapsed() < Duration::from_secs(2),
            "esperou a IA lenta"
        );

        let vazia = |_: String, _: String| async { Ok::<_, String>("  ".to_string()) };
        let r = tauri::async_runtime::block_on(traduzida(
            original.clone(),
            Destino::Ingles,
            Lingua::Pt,
            &cfg,
            prazo,
            vazia,
        ));
        assert_eq!(r, original);
    }

    #[test]
    fn traducao_que_volta_a_tempo_aparece_sem_aspas() {
        let cfg = DitadoConfig::default();
        let pedidos = std::cell::RefCell::new(Vec::new());
        let ia = |sis: String, usu: String| {
            pedidos.borrow_mut().push((sis, usu));
            async { Ok::<_, String>("\"Good morning, everyone.\"".to_string()) }
        };
        let r = tauri::async_runtime::block_on(traduzida(
            "Bom dia a todos.".into(),
            Destino::Ingles,
            Lingua::Pt,
            &cfg,
            Duration::from_secs(4),
            ia,
        ));
        assert_eq!(r, "Good morning, everyone.");
        let pedidos = pedidos.into_inner();
        assert_eq!(pedidos.len(), 1);
        let instrucao = Tarefa::Traduzir(Destino::Ingles).instrucao(Lingua::Pt);
        assert!(pedidos[0].1.contains(instrucao) && pedidos[0].1.contains("Bom dia a todos."));
    }
}
