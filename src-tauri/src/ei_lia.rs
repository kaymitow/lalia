//! "Ei Lia": com a opção e a Lia ligadas, o microfone fica aberto e a fala que
//! começa com "Ei Lia" abre a Lia, como o atalho. Nada é gravado nem sai do PC: o começo de cada
//! fala passa pelo modelo de transcrição local e é jogado fora. No log, só tamanhos e tempos.
use crate::audio_toolkit::VoiceActivityDetector;
use crate::managers::audio::AudioRecordingManager;
use crate::managers::transcription::TranscriptionManager;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::{get_settings, AppSettings, ModelUnloadTimeout};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

// Em amostras a 16 kHz.
/// O pedaço de antes da voz, para não cortar o começo da fala (450 ms).
const ANTES: usize = 7_200;
/// Silêncio que encerra uma fala (450 ms).
const FIM: usize = 7_200;
/// Menos voz que isso é estalo ou tosse (0,3 s).
const MINIMO: usize = 4_800;
/// Só os 2 primeiros segundos de cada fala vão ao modelo para achar a chamada.
const INICIO: usize = 32_000;
/// a fala é guardada até 12 s: com a chamada, ela inteira vira a pergunta.
const MAXIMO: usize = 192_000;
/// Depois de uma chamada, as próximas são ignoradas por um tempo.
const ESPERA: Duration = Duration::from_secs(3);

/// Muda a cada `aplicar` e a cada falha: a escuta de outra geração fecha o microfone e acaba.
static GERACAO: AtomicU64 = AtomicU64::new(0);

/// A escuta só existe com o "Ei Lia" e a Lia ligados. O "Ei Lia" começa desligado.
pub fn deve_ouvir(s: &AppSettings) -> bool {
    s.conversa.ativo && s.conversa.ei_lia
}

/// Liga ou desliga a escuta conforme a configuração: ao abrir o app e quando a opção, a Lia ou o
/// microfone mudam. Desligar fecha o microfone em até 50 ms.
pub fn aplicar(app: &AppHandle) {
    let g = GERACAO.fetch_add(1, Ordering::SeqCst) + 1;
    crate::tray::update_tray_menu(app);
    if !deve_ouvir(&get_settings(app)) {
        notices::clear(app, NoticeSource::EiLia);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || ouvir(app, g));
}

/// Liga ou desliga a opção (tela e bandeja) e avisa a janela.
fn definir(app: &AppHandle, ligado: bool) {
    let mut s = get_settings(app);
    s.conversa.ei_lia = ligado;
    crate::settings::write_settings(app, s);
    aplicar(app);
    let _ = app.emit(
        "settings-changed",
        serde_json::json!({ "setting": "ei_lia", "value": ligado }),
    );
}

#[tauri::command]
#[specta::specta]
pub fn ei_lia_definir(app: AppHandle, ligado: bool) {
    definir(&app, ligado);
}

/// O item da bandeja inverte a opção.
pub fn alternar(app: &AppHandle) {
    definir(app, !get_settings(app).conversa.ei_lia);
    crate::tray::rebuild_tray_menu(app);
}

/// A escuta cede a vez ao ditado e à Lia (gravando ou pensando), à sessão da Lia, a um arquivo
/// sendo transcrito e à voz do próprio app, que o microfone também ouve.
fn cede(gravando: bool, sessao: bool, arquivo: bool, leitor: &str) -> bool {
    gravando || sessao || arquivo || matches!(leitor, "sintetizando" | "lendo")
}

fn pausado(app: &AppHandle) -> bool {
    // A bandeja fica ocupada da gravação até a resposta da Lia.
    let gravando = crate::tray::dictation_in_progress(app)
        || app
            .try_state::<Arc<AudioRecordingManager>>()
            .is_some_and(|rm| rm.is_recording());
    let arquivo = app
        .try_state::<Arc<TranscriptionManager>>()
        .is_some_and(|tm| tm.job_active());
    let leitor = app
        .try_state::<Arc<crate::voz::VozState>>()
        .map(|st| st.leitor.estado().estado)
        .unwrap_or_default();
    cede(gravando, crate::conversa::sessao_ativa(), arquivo, &leitor)
}

/// Corta o som do microfone em falas e entrega o começo de cada uma quando ela acaba.
struct Cortador {
    vad: Box<dyn VoiceActivityDetector>,
    /// Em silêncio, o pedaço de antes; numa fala, o começo dela (até `MAXIMO`).
    trecho: Vec<f32>,
    /// Amostras com voz na fala atual (0: ninguém falando).
    voz: usize,
    /// Amostras sem voz desde a última com voz.
    silencio: usize,
}

impl Cortador {
    fn novo(vad: Box<dyn VoiceActivityDetector>) -> Self {
        Self {
            vad,
            trecho: Vec::new(),
            voz: 0,
            silencio: 0,
        }
    }

    /// Um quadro do VAD. Pausado, esquece a fala em curso: a voz do app não vira chamada.
    fn quadro(&mut self, quadro: &[f32], pausado: bool) -> Option<Vec<f32>> {
        if pausado {
            if !self.trecho.is_empty() {
                self.trecho.clear();
                self.voz = 0;
                self.silencio = 0;
                self.vad.reset();
            }
            return None;
        }
        let voz = self.vad.is_voice(quadro).unwrap_or(false);
        if self.voz == 0 && !voz {
            self.trecho.extend_from_slice(quadro);
            let sobra = self.trecho.len().saturating_sub(ANTES);
            self.trecho.drain(..sobra);
            return None;
        }
        if voz {
            self.voz += quadro.len();
            self.silencio = 0;
        } else {
            self.silencio += quadro.len();
        }
        let cabe = MAXIMO.saturating_sub(self.trecho.len()).min(quadro.len());
        self.trecho.extend_from_slice(&quadro[..cabe]);
        if self.silencio < FIM {
            return None;
        }
        let falou = std::mem::take(&mut self.voz) >= MINIMO;
        self.silencio = 0;
        let trecho = std::mem::take(&mut self.trecho);
        falou.then_some(trecho)
    }
}

type Vaga = Arc<Mutex<Option<Vec<f32>>>>;

/// Só uma fala espera a vez: a nova toma o lugar da que ainda não foi ouvida.
fn guardar(vaga: &Vaga, trecho: Vec<f32>) {
    *vaga.lock().unwrap_or_else(PoisonError::into_inner) = Some(trecho);
}

fn tirar(vaga: &Vaga) -> Option<Vec<f32>> {
    vaga.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// Recebe o microfone (16 kHz, mono, um quadro do VAD por vez).
struct Escuta {
    app: AppHandle,
    cortador: Cortador,
    vaga: Vaga,
}

impl handy_recorder::Sink for Escuta {
    fn process_chunk(&mut self, c: handy_recorder::AudioChunk<'_>) {
        if let Some(trecho) = self.cortador.quadro(c.samples, pausado(&self.app)) {
            guardar(&self.vaga, trecho);
        }
    }
}

/// Decide se uma fala chama a Lia. `transcrever` é o modelo (um falso nos testes).
struct Ouvinte<T> {
    transcrever: T,
    ultima: Option<Instant>,
}

impl<T: FnMut(Vec<f32>) -> Option<String>> Ouvinte<T> {
    fn novo(transcrever: T) -> Self {
        Self {
            transcrever,
            ultima: None,
        }
    }

    /// Com a fala chamando a Lia, o que veio depois do nome (vazio: só a chamada). Pausado ou logo
    /// depois de uma chamada, nem transcreve. Só o começo da fala vai ao modelo; a fala inteira,
    /// só quando ela chama a Lia.
    fn ouvir(
        &mut self,
        trecho: Vec<f32>,
        pausado: impl Fn() -> bool,
        agora: Instant,
    ) -> Option<String> {
        let recente = self
            .ultima
            .is_some_and(|t| agora.saturating_duration_since(t) < ESPERA);
        if recente || pausado() {
            return None;
        }
        // O texto acaba aqui: não vai a log, disco nem histórico. Fala comum nunca sai daqui.
        let inicio = trecho[..trecho.len().min(INICIO)].to_vec();
        let texto = (self.transcrever)(inicio)?;
        let mut resto = lalia_core::ativacao::detectar(&texto)?.to_string();
        if trecho.len() > INICIO {
            if let Some(inteira) = (self.transcrever)(trecho) {
                if let Some(r) = lalia_core::ativacao::detectar(&inteira) {
                    resto = r.to_string();
                }
            }
        }
        if pausado() {
            return None;
        }
        self.ultima = Some(agora);
        Some(resto)
    }
}

/// O microfone do ditado, como no "interromper falando"; fora da lista, o padrão do sistema.
fn microfone(app: &AppHandle) -> Option<String> {
    let nome = get_settings(app).selected_microphone?;
    handy_recorder::list_input_devices()
        .ok()?
        .into_iter()
        .find(|d| d.name == nome)
        .map(|d| d.id)
}

fn ouvir(app: AppHandle, g: u64) {
    let vale = || GERACAO.load(Ordering::SeqCst) == g;
    let vad: Box<dyn VoiceActivityDetector> =
        match crate::managers::audio::create_detector(get_settings(&app).vad_backend, &app) {
            Ok(vad) => vad,
            Err(e) => return parar_por_falha(&app, g, e.to_string()),
        };
    let config = handy_recorder::RecorderConfig {
        device: microfone(&app),
        frames_per_chunk: Some(vad.frame_samples()),
        ..handy_recorder::RecorderConfig::speech()
    };
    let falhou = {
        let app = app.clone();
        move |e: handy_recorder::Error| parar_por_falha(&app, g, e.to_string())
    };
    let rec = match handy_recorder::Recorder::open_with_failure_handler(config, falhou) {
        Ok(rec) => rec,
        Err(e) => return parar_por_falha(&app, g, e.to_string()),
    };
    let vaga = Vaga::default();
    let escuta = Escuta {
        app: app.clone(),
        cortador: Cortador::novo(vad),
        vaga: vaga.clone(),
    };
    if let Err(e) = rec.start(escuta) {
        return parar_por_falha(&app, g, e.error.to_string());
    }
    notices::clear(&app, NoticeSource::EiLia);
    log::info!("ei-lia: microfone aberto");
    {
        let app = app.clone();
        std::thread::spawn(move || trabalhar(app, g, vaga));
    }
    while vale() {
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(rec);
    log::info!("ei-lia: microfone fechado");
}

/// O microfone (ou o VAD) falhou: a escuta para e avisa, se ainda for a atual.
fn parar_por_falha(app: &AppHandle, g: u64, detalhe: String) {
    if GERACAO
        .compare_exchange(g, g + 1, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        log::warn!("ei-lia: a escuta parou: {detalhe}");
        notices::raise(
            app,
            Notice::new(NoticeCode::EiLiaStopped, NoticeSource::EiLia).with_detail(detalhe),
        );
    }
}

/// Ouve as falas guardadas, uma por vez, longe da thread do microfone.
fn trabalhar(app: AppHandle, g: u64, vaga: Vaga) {
    let vale = || GERACAO.load(Ordering::SeqCst) == g;
    let mut pediu_carga = false;
    let mut ouvinte = Ouvinte::novo(|audio| transcrever(&app, &mut pediu_carga, audio));
    while vale() {
        let Some(trecho) = tirar(&vaga) else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if let Some(resto) = ouvinte.ouvir(trecho, || pausado(&app), Instant::now()) {
            if vale() {
                disparar(&app, resto);
            }
        }
    }
}

/// O modelo do ditado. Fora da memória, a escuta pede a carga uma vez (de novo só depois de ver o
/// modelo carregado): uma carga que falha não se repete a cada fala da sala. Com "descarregar
/// imediatamente", nunca carrega.
fn transcrever(app: &AppHandle, pediu_carga: &mut bool, audio: Vec<f32>) -> Option<String> {
    let tm = app.state::<Arc<TranscriptionManager>>();
    if tm.is_model_loaded() {
        *pediu_carga = false;
    } else {
        let s = get_settings(app);
        if *pediu_carga
            || s.selected_model.is_empty()
            || s.model_unload_timeout == ModelUnloadTimeout::Immediately
        {
            return None;
        }
        *pediu_carga = true;
        tm.initiate_model_load(false); // `transcribe` espera a carga terminar
    }
    let (amostras, inicio) = (audio.len(), Instant::now());
    let texto = tm.transcribe(audio);
    log::debug!(
        "ei-lia: {} ms de fala ouvidos em {:?}",
        amostras / 16,
        inicio.elapsed()
    );
    texto.ok()
}

/// Abre a Lia como a fala por cima da resposta abre: o pedido por voz e o atalho do painel. Com a
/// pergunta dita junto ("Lia, que horas são?"), a gravação acaba logo e a Lia responde a ela.
fn disparar(app: &AppHandle, resto: String) {
    log::info!("ei-lia: ativação detectada");
    if !resto.trim().is_empty() {
        crate::conversa::guardar_pergunta_pronta(resto);
    }
    crate::conversa::pedir_por_voz();
    crate::signal_handle::send_transcription_input(app, "transcribe", "ei-lia");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_toolkit::vad::VadFrame;
    use std::cell::Cell;

    /// VAD falso: voz é qualquer quadro com amplitude acima de 0,1.
    struct VadFalso;

    impl VoiceActivityDetector for VadFalso {
        fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> anyhow::Result<VadFrame<'a>> {
            Ok(if frame.iter().any(|x| x.abs() > 0.1) {
                VadFrame::Speech(frame)
            } else {
                VadFrame::Noise
            })
        }

        fn frame_samples(&self) -> usize {
            512
        }
    }

    /// Passa `ms` de voz (onda de 0,5) ou silêncio pelo cortador, em quadros de 32 ms.
    fn tocar(c: &mut Cortador, ms: usize, voz: bool, pausado: bool) -> Vec<Vec<f32>> {
        let quadro: Vec<f32> = (0..512)
            .map(|i| {
                if voz {
                    0.5 * (i as f32 / 8.0).sin()
                } else {
                    0.0
                }
            })
            .collect();
        (0..(ms * 16).div_ceil(512))
            .filter_map(|_| c.quadro(&quadro, pausado))
            .collect()
    }

    fn cortador() -> Cortador {
        Cortador::novo(Box::new(VadFalso))
    }

    #[test]
    fn so_ouve_com_a_opcao_e_a_lia_ligadas() {
        let mut s = crate::settings::get_default_settings();
        assert!(!deve_ouvir(&s), "desligado por padrão");
        s.conversa.ei_lia = true;
        assert!(deve_ouvir(&s));
        s.conversa.ativo = false;
        assert!(!deve_ouvir(&s), "sem a Lia, o microfone não abre");
        s.conversa.ei_lia = false;
        assert!(!deve_ouvir(&s));
        // Configuração de antes do "Ei Lia": abre desligado.
        s.conversa = serde_json::from_str(r#"{"ativo":true,"nome_assistente":"Lia"}"#).unwrap();
        assert!(!deve_ouvir(&s));
    }

    #[test]
    fn cede_ao_ditado_a_sessao_ao_arquivo_e_a_voz_do_app() {
        assert!(!cede(false, false, false, "parado"));
        assert!(!cede(false, false, false, "pausado"));
        assert!(!cede(false, false, false, ""));
        assert!(cede(true, false, false, "parado"));
        assert!(cede(false, true, false, "parado"));
        assert!(cede(false, false, true, "parado"));
        assert!(cede(false, false, false, "lendo"));
        assert!(cede(false, false, false, "sintetizando"));
    }

    #[test]
    fn silencio_e_estalo_nao_viram_fala() {
        let mut c = cortador();
        assert!(tocar(&mut c, 2000, false, false).is_empty());
        assert!(tocar(&mut c, 64, true, false).is_empty());
        assert!(tocar(&mut c, 1000, false, false).is_empty());
    }

    #[test]
    fn fala_curta_sai_inteira_com_o_pedaco_de_antes() {
        let mut c = cortador();
        assert!(tocar(&mut c, 1000, false, false).is_empty());
        assert!(
            tocar(&mut c, 640, true, false).is_empty(),
            "só sai quando acaba"
        );
        let saiu = tocar(&mut c, 600, false, false);
        assert_eq!(saiu.len(), 1);
        let t = &saiu[0];
        let com_voz = t.iter().filter(|x| x.abs() > 0.0).count();
        assert!(com_voz >= 10_000, "a voz inteira veio: {com_voz}");
        assert!(t[..ANTES / 2].iter().all(|x| *x == 0.0), "veio o antes");
        assert!(t.len() <= MAXIMO);
    }

    #[test]
    fn fala_longa_so_o_comeco() {
        let mut c = cortador();
        assert!(tocar(&mut c, 15000, true, false).is_empty());
        let saiu = tocar(&mut c, 600, false, false);
        assert_eq!(saiu.len(), 1);
        assert_eq!(saiu[0].len(), MAXIMO);
        // A fala seguinte é outra.
        assert!(tocar(&mut c, 640, true, false).is_empty());
        assert_eq!(tocar(&mut c, 600, false, false).len(), 1);
    }

    #[test]
    fn pausa_esquece_a_fala_em_curso() {
        let mut c = cortador();
        assert!(tocar(&mut c, 400, true, false).is_empty());
        assert!(tocar(&mut c, 3000, true, true).is_empty(), "o app falando");
        assert!(tocar(&mut c, 600, false, false).is_empty());
        // Sem pausa, volta a ouvir.
        assert!(tocar(&mut c, 640, true, false).is_empty());
        assert_eq!(tocar(&mut c, 600, false, false).len(), 1);
    }

    #[test]
    fn so_a_fala_mais_nova_espera() {
        let vaga = Vaga::default();
        guardar(&vaga, vec![1.0]);
        guardar(&vaga, vec![2.0]);
        assert_eq!(tirar(&vaga), Some(vec![2.0]));
        assert_eq!(tirar(&vaga), None);
    }

    #[test]
    fn chamada_dispara_e_fala_comum_nao() {
        let agora = Instant::now();
        let mut o = Ouvinte::novo(|_: Vec<f32>| Some("Ei, Lia!".to_string()));
        assert!(o.ouvir(vec![0.0; 8], || false, agora).is_some());
        let mut o = Ouvinte::novo(|_: Vec<f32>| Some("Hey Leah, what time is it?".to_string()));
        assert!(o.ouvir(vec![0.0; 8], || false, agora).is_some());
        for fala in [
            "eu li a notícia",
            "Falei com a Lia ontem.",
            "Eleia o jornal",
            "",
        ] {
            let mut o = Ouvinte::novo(|_: Vec<f32>| Some(fala.to_string()));
            assert!(o.ouvir(vec![0.0; 8], || false, agora).is_none(), "{fala:?}");
        }
        // Sem modelo ou com erro, nada acontece.
        let mut o = Ouvinte::novo(|_: Vec<f32>| None);
        assert!(o.ouvir(vec![0.0; 8], || false, agora).is_none());
    }

    #[test]
    fn a_pergunta_dita_junto_vem_inteira() {
        let agora = Instant::now();
        let mut o = Ouvinte::novo(|_: Vec<f32>| Some("Lia, que horas são?".to_string()));
        assert_eq!(
            o.ouvir(vec![0.0; 8], || false, agora).as_deref(),
            Some("que horas são?")
        );
        let mut o = Ouvinte::novo(|_: Vec<f32>| Some("Ei Lia.".to_string()));
        assert_eq!(o.ouvir(vec![0.0; 8], || false, agora).as_deref(), Some(""));
        // Fala longa: o começo acha a chamada, e a fala inteira dá a pergunta.
        let vezes = Cell::new(0);
        let mut o = Ouvinte::novo(|a: Vec<f32>| {
            vezes.set(vezes.get() + 1);
            Some(if a.len() > INICIO {
                "Lia, abre o bloco de notas e escreve bom dia".to_string()
            } else {
                "Lia, abre o bloco".to_string()
            })
        });
        assert_eq!(
            o.ouvir(vec![0.0; INICIO + 16_000], || false, agora)
                .as_deref(),
            Some("abre o bloco de notas e escreve bom dia")
        );
        assert_eq!(vezes.get(), 2);
        // Fala comum longa: só o começo vai ao modelo.
        let vezes = Cell::new(0);
        let mut o = Ouvinte::novo(|_: Vec<f32>| {
            vezes.set(vezes.get() + 1);
            Some("A Lia saiu cedo hoje".to_string())
        });
        assert!(o.ouvir(vec![0.0; INICIO * 3], || false, agora).is_none());
        assert_eq!(vezes.get(), 1);
    }

    #[test]
    fn pausado_nem_transcreve() {
        let vezes = Cell::new(0);
        let mut o = Ouvinte::novo(|_: Vec<f32>| {
            vezes.set(vezes.get() + 1);
            Some("Ei Lia".to_string())
        });
        assert!(o.ouvir(vec![], || true, Instant::now()).is_none());
        assert_eq!(vezes.get(), 0);
        // A pausa começou durante a transcrição (o ditado abriu): não dispara.
        let consultas = Cell::new(0);
        let pausa_no_meio = || {
            consultas.set(consultas.get() + 1);
            consultas.get() > 1
        };
        assert!(o.ouvir(vec![], pausa_no_meio, Instant::now()).is_none());
        assert_eq!(vezes.get(), 1);
    }

    #[test]
    fn espera_tres_segundos_entre_chamadas() {
        let vezes = Cell::new(0);
        let mut o = Ouvinte::novo(|_: Vec<f32>| {
            vezes.set(vezes.get() + 1);
            Some("Hey Leah.".to_string())
        });
        let t0 = Instant::now();
        assert!(o.ouvir(vec![], || false, t0).is_some());
        assert!(o
            .ouvir(vec![], || false, t0 + Duration::from_secs(1))
            .is_none());
        assert_eq!(vezes.get(), 1, "nem transcreveu");
        assert!(o
            .ouvir(vec![], || false, t0 + Duration::from_millis(3100))
            .is_some());
        assert_eq!(vezes.get(), 2);
    }
}
