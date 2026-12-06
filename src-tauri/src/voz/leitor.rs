// leitor: texto -> normalizar -> dicionário -> frases -> motor -> rodio.
use super::fila::Fila;
use serde::Serialize;
use specta::Type;
use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const MAX_FRASE: usize = 220;

enum Cmd {
    Tocar(Vec<u8>),
    Pausar,
    Retomar,
    Parar,
    Pular,
}

#[derive(Serialize, Clone, PartialEq, Type)]
pub struct EstadoLeitor {
    /// "parado" | "sintetizando" | "lendo" | "pausado" | "erro"
    pub estado: String,
    pub atual: u32,
    pub total: u32,
    pub erro: Option<String>,
}

impl EstadoLeitor {
    fn parado() -> Self {
        Self {
            estado: "parado".into(),
            atual: 0,
            total: 0,
            erro: None,
        }
    }
}

pub struct Leitor {
    tx: mpsc::Sender<Cmd>,
    na_fila: Arc<AtomicUsize>,
    /// Trechos enviados que o player ainda não pegou: sem isto, logo depois do envio a fila
    /// parece vazia e a leitura se dá por terminada com o áudio ainda por tocar.
    pendentes: Arc<AtomicUsize>,
    pausado: Arc<AtomicBool>,
    geracao: AtomicU64,
    estado: Mutex<EstadoLeitor>,
}

impl Default for Leitor {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        let na_fila = Arc::new(AtomicUsize::new(0));
        let pendentes = Arc::new(AtomicUsize::new(0));
        let pausado = Arc::new(AtomicBool::new(false));
        let (n, e, p) = (na_fila.clone(), pendentes.clone(), pausado.clone());
        std::thread::spawn(move || thread_player(rx, n, e, p));
        Self {
            tx,
            na_fila,
            pendentes,
            pausado,
            geracao: AtomicU64::new(0),
            estado: Mutex::new(EstadoLeitor::parado()),
        }
    }
}

/// A saída de áudio mora numa thread só (o stream do cpal não pode trocar de thread).
fn thread_player(
    rx: mpsc::Receiver<Cmd>,
    na_fila: Arc<AtomicUsize>,
    pendentes: Arc<AtomicUsize>,
    pausado: Arc<AtomicBool>,
) {
    let mut saida: Option<(rodio::stream::MixerDeviceSink, rodio::Player)> = None;
    loop {
        let cmd = rx.recv_timeout(Duration::from_millis(20));
        if let Err(mpsc::RecvTimeoutError::Disconnected) = cmd {
            return;
        }
        let era_tocar = matches!(cmd, Ok(Cmd::Tocar(_)));
        if let Ok(cmd) = cmd {
            if let Cmd::Tocar(_) = cmd {
                if saida.is_none() {
                    let aberto = rodio::DeviceSinkBuilder::from_default_device().and_then(|b| {
                        b.with_buffer_size(rodio::cpal::BufferSize::Default)
                            .open_stream()
                    });
                    match aberto {
                        Ok(s) => {
                            let p = rodio::Player::connect_new(s.mixer());
                            saida = Some((s, p));
                        }
                        Err(e) => log::error!("leitor: sem saída de áudio: {e}"),
                    }
                }
            }
            if let Some((_, p)) = saida.as_ref() {
                match cmd {
                    Cmd::Tocar(wav) => match rodio::Decoder::new(Cursor::new(wav)) {
                        Ok(d) => p.append(Escuta::nova(d)),
                        Err(e) => log::error!("leitor: áudio ilegível: {e}"),
                    },
                    Cmd::Pausar => p.pause(),
                    Cmd::Retomar => p.play(),
                    Cmd::Parar => {
                        p.clear();
                        p.play();
                    }
                    Cmd::Pular => p.skip_one(),
                }
                pausado.store(p.is_paused(), Ordering::SeqCst);
            }
        }
        na_fila.store(
            saida.as_ref().map(|(_, p)| p.len()).unwrap_or(0),
            Ordering::SeqCst,
        );
        // só depois de `na_fila` já contar o trecho (ou de ele ser descartado)
        if era_tocar {
            pendentes.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

// energia do que está tocando, a cada 30 ms, para o "Interromper falando".
// Só energia, nunca amostras; os últimos ~3 s.
static REFERENCIA: Mutex<VecDeque<f32>> = Mutex::new(VecDeque::new());
const REF_CAP: usize = 100;

/// Maior energia tocada desde a última chamada (0 se nada tocou). Esvazia a fila.
pub fn tomar_referencia() -> f32 {
    let mut q = REFERENCIA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    q.drain(..).fold(0.0, f32::max)
}

/// Repassa o áudio ao player e anota a energia de cada 30 ms puxados pela saída.
struct Escuta<S> {
    fonte: S,
    soma: f32,
    n: usize,
    por_quadro: usize,
}

impl<S: rodio::Source> Escuta<S> {
    fn nova(fonte: S) -> Self {
        let por_quadro =
            (fonte.sample_rate().get() as usize * fonte.channels().get() as usize * 30 / 1000)
                .max(1);
        Self {
            fonte,
            soma: 0.0,
            n: 0,
            por_quadro,
        }
    }
}

impl<S: rodio::Source> Iterator for Escuta<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let s = self.fonte.next()?;
        self.soma += s * s;
        self.n += 1;
        if self.n >= self.por_quadro {
            // Thread de áudio: nunca espera a trava; perder um quadro não faz mal.
            if let Ok(mut q) = REFERENCIA.try_lock() {
                if q.len() >= REF_CAP {
                    q.pop_front();
                }
                q.push_back((self.soma / self.n as f32).sqrt());
            }
            self.soma = 0.0;
            self.n = 0;
        }
        Some(s)
    }
}

impl<S: rodio::Source> rodio::Source for Escuta<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.fonte.current_span_len()
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.fonte.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.fonte.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.fonte.total_duration()
    }
}

impl Leitor {
    pub fn estado(&self) -> EstadoLeitor {
        self.estado
            .lock()
            .map(|e| e.clone())
            .unwrap_or_else(|_| EstadoLeitor::parado())
    }

    fn publicar(&self, app: &AppHandle, novo: EstadoLeitor) {
        if let Ok(mut e) = self.estado.lock() {
            if *e == novo {
                return;
            }
            *e = novo.clone();
        }
        let _ = app.emit("voz-leitor", novo);
    }

    pub fn pausar(&self) {
        let _ = self.tx.send(Cmd::Pausar);
    }
    pub fn retomar(&self) {
        let _ = self.tx.send(Cmd::Retomar);
    }
    pub fn pular(&self) {
        let _ = self.tx.send(Cmd::Pular);
    }

    pub fn parar(&self, app: &AppHandle) {
        self.geracao.fetch_add(1, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Parar);
        self.publicar(app, EstadoLeitor::parado());
    }
}

/// Texto escrito -> frases prontas para a voz.
pub fn preparar(
    texto: &str,
    dicionario: &[lalia_core::dicionario::Entrada],
    lingua: lalia_core::Lingua,
) -> Vec<String> {
    let fala = lalia_core::dicionario::aplicar_fala(
        &lalia_core::normalizador::normalizar_lingua(texto, lingua),
        dicionario,
    );
    lalia_core::normalizador::frases(&fala, MAX_FRASE)
        .into_iter()
        .filter(|f| f.chars().any(|c| c.is_alphanumeric()))
        .collect()
}

/// Andamento de uma leitura, para quem a pediu: a frase que toca (1 = a primeira) e o fim.
/// O fim só chega quando o texto acaba de tocar, nunca quando a leitura é parada ou trocada.
pub enum Andamento {
    Frase(u32),
    Fim,
}

pub type Aviso = Box<dyn Fn(&AppHandle, Andamento) + Send + Sync>;

/// Lê `texto` em voz alta, trocando a leitura que estiver em andamento.
pub fn ler(app: &AppHandle, texto: String) {
    super::fila_ouvir::parou(app);
    ler_com(app, texto, true, None);
}

/// Como `ler`. `resumir` deixa valer o "resumo antes" (a fila "Ouvir depois" não quer, para a
/// posição guardada bater com o texto); `aviso` recebe o andamento desta leitura.
pub fn ler_com(app: &AppHandle, texto: String, resumir: bool, aviso: Option<Aviso>) {
    ler_com_voz(app, texto, resumir, aviso, None);
}

/// Como `ler`, com uma voz que não é a da leitura (a da Lia).
pub fn ler_voz(app: &AppHandle, texto: String, voz: Option<String>) {
    super::fila_ouvir::parou(app);
    ler_com_voz(app, texto, true, None, voz);
}

/// `voz`: o id de uma voz; `None` usa a da leitura.
fn ler_com_voz(
    app: &AppHandle,
    texto: String,
    resumir: bool,
    aviso: Option<Aviso>,
    voz: Option<String>,
) {
    *ULTIMO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(texto.clone());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(st) = app.try_state::<Arc<super::VozState>>() else {
            return;
        };
        let st: Arc<super::VozState> = st.inner().clone();
        let l = &st.leitor;
        l.parar(&app);
        let g = l.geracao.load(Ordering::SeqCst);
        let cfg = super::config(&app);
        let dic = super::dicionario(&cfg);
        let lingua = super::lingua_do_texto(&app, &texto); //
        let mut frases = preparar(&texto, &dic, lingua);
        if frases.is_empty() {
            return;
        }
        // resumo antes (opcional). Sem IA ou se ela falhar, lê o texto direto.
        if resumir && cfg.resumir_antes && super::ia_leitura::precisa_resumo(&texto) {
            l.publicar(
                &app,
                EstadoLeitor {
                    estado: "sintetizando".into(),
                    atual: 0,
                    total: 0,
                    erro: None,
                },
            );
            let ditado = crate::settings::get_settings(&app).ditado;
            let resumo = super::ia_leitura::resumir(&ditado, &texto).await;
            // Parar ou trocar a leitura durante a espera anula o resumo.
            if l.geracao.load(Ordering::SeqCst) != g {
                return;
            }
            if let Some(r) = resumo {
                let mut com_resumo = preparar(&r, &dic, lingua);
                com_resumo.append(&mut frases);
                frases = com_resumo;
            }
        }
        tocar(
            app,
            st,
            g,
            Fila::nova(frases),
            voz.unwrap_or_else(|| cfg.voz.clone()),
            dic,
            lingua,
            aviso,
            None,
            None,
        )
        .await;
    });
}

/// Lê uma resposta que ainda está sendo escrita: cada texto mandado no canal
/// vira frases na fila, e a leitura só termina quando o canal fecha (o `Sender` cai). Usa sempre o
/// idioma da Lalia, para a voz não trocar no meio por causa de uma frase curta. Devolve `None` se o
/// leitor não existe. `inicio` é a hora da pergunta, para os tempos do log.
pub fn ler_em_partes(
    app: &AppHandle,
    inicio: Instant,
    voz: Option<String>,
) -> Option<mpsc::Sender<String>> {
    super::fila_ouvir::parou(app);
    let st: Arc<super::VozState> = app.try_state::<Arc<super::VozState>>()?.inner().clone();
    st.leitor.parar(app);
    let g = st.leitor.geracao.load(Ordering::SeqCst);
    // Já "sintetizando": quem espera a fala começar (`continuar`, `escutar`) não desiste.
    st.leitor.publicar(
        app,
        EstadoLeitor {
            estado: "sintetizando".into(),
            atual: 0,
            total: 0,
            erro: None,
        },
    );
    let (tx, rx) = mpsc::channel();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let cfg = super::config(&app);
        let dic = super::dicionario(&cfg);
        let lingua = crate::tray_i18n::lingua(&crate::settings::get_settings(&app));
        tocar(
            app,
            st,
            g,
            Fila::aberta(),
            voz.unwrap_or_else(|| cfg.voz.clone()),
            dic,
            lingua,
            None,
            Some(rx),
            Some(inicio),
        )
        .await;
    });
    Some(tx)
}

/// Guarda o texto inteiro de uma leitura em partes, para o "lê de novo".
pub fn guardar_ultimo(texto: String) {
    *ULTIMO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(texto);
}

/// Sintetiza e toca a fila até ela acabar, ser parada ou trocada (`g` mudou). Com `entrada`, as
/// frases novas chegam por ela e a fila fica aberta até o canal fechar.
#[allow(clippy::too_many_arguments)]
async fn tocar(
    app: AppHandle,
    st: Arc<super::VozState>,
    g: u64,
    mut fila: Fila,
    voz: String,
    dic: Vec<lalia_core::dicionario::Entrada>,
    lingua: lalia_core::Lingua,
    aviso: Option<Aviso>,
    mut entrada: Option<mpsc::Receiver<String>>,
    inicio: Option<Instant>,
) {
    let l = &st.leitor;
    let mut avisada = 0;
    let mut primeiro_audio = inicio.is_some();
    loop {
        if l.geracao.load(Ordering::SeqCst) != g {
            return;
        }
        while let Some(rx) = &entrada {
            match rx.try_recv() {
                Ok(texto) => fila.empurrar(preparar(&texto, &dic, lingua)),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    fila.fechar();
                    entrada = None;
                }
            }
        }
        let total = fila.total() as u32;
        let no_player = l.na_fila.load(Ordering::SeqCst) + l.pendentes.load(Ordering::SeqCst);
        if fila.terminou(no_player) {
            l.publicar(&app, EstadoLeitor::parado());
            if let Some(a) = &aviso {
                a(&app, Andamento::Fim);
            }
            if let Some(t) = inicio {
                log::info!("leitor: fala completa em {} ms", t.elapsed().as_millis());
            }
            return;
        }
        let atual = (fila.enviadas().saturating_sub(no_player) + 1).min(total as usize) as u32;
        let estado = if l.pausado.load(Ordering::SeqCst) {
            "pausado"
        } else {
            "lendo"
        };
        l.publicar(
            &app,
            EstadoLeitor {
                estado: estado.into(),
                atual,
                total,
                erro: None,
            },
        );
        if let Some(a) = aviso.as_ref().filter(|_| atual != avisada) {
            avisada = atual;
            a(&app, Andamento::Frase(atual));
        }
        let Some((_, frase)) = fila.pegar(no_player) else {
            tokio::time::sleep(Duration::from_millis(40)).await;
            continue;
        };
        let velocidade = super::config(&app).velocidade;
        match st
            .motor
            .sintetizar(&app, &frase, &voz, velocidade, lingua)
            .await
        {
            Ok(wav) => {
                if l.geracao.load(Ordering::SeqCst) != g {
                    return;
                }
                if let Some(t) = inicio.filter(|_| std::mem::take(&mut primeiro_audio)) {
                    log::info!("leitor: primeiro áudio em {} ms", t.elapsed().as_millis());
                }
                l.pendentes.fetch_add(1, Ordering::SeqCst);
                if l.tx.send(Cmd::Tocar(wav)).is_err() {
                    l.pendentes.fetch_sub(1, Ordering::SeqCst);
                }
            }
            Err(e) => {
                log::error!("leitor: {e}");
                if l.geracao.load(Ordering::SeqCst) == g {
                    l.publicar(
                        &app,
                        EstadoLeitor {
                            estado: "erro".into(),
                            atual,
                            total,
                            erro: Some(e),
                        },
                    );
                }
                return;
            }
        }
    }
}

/// Seleção do app em primeiro plano: pela UI Automation, ou copiada (com a área de transferência
/// devolvida como estava) quando o app não a oferece. É a mesma leitura do Comando por voz.
pub async fn copiar_selecao(app: &AppHandle) -> Option<String> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || crate::selecao::ler_com_copia(&app))
        .await
        .ok()?
        .map_err(|e| log::error!("leitor: {e}"))
        .ok()?
        .filter(|t| !t.trim().is_empty())
}

/// O último texto lido, para "lê de novo".
static ULTIMO: Mutex<Option<String>> = Mutex::new(None);

/// "lê de novo": repete a última leitura. `false` se ainda não leu nada.
pub fn ler_de_novo(app: &AppHandle) -> bool {
    let texto = ULTIMO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    match texto {
        Some(t) => {
            ler(app, t);
            true
        }
        None => false,
    }
}

/// "mais rápido" / "mais devagar": muda a velocidade em `passo`, entre 0,5 e 2. Vale já na
/// próxima frase da leitura em andamento.
pub fn mudar_velocidade(app: &AppHandle, passo: f32) {
    let mut cfg = super::config(app);
    let atual = if cfg.velocidade.is_finite() {
        cfg.velocidade
    } else {
        1.0
    };
    cfg.velocidade = ((atual + passo) * 100.0).round() / 100.0;
    cfg.velocidade = cfg.velocidade.clamp(0.5, 2.0);
    super::salvar_config(app, cfg);
}

#[cfg(test)]
mod testes {
    use super::*;
    use lalia_core::dicionario::Entrada;

    #[test]
    fn prepara_numeros_e_dicionario() {
        let d = [Entrada {
            escrever: "Lalia".into(),
            ouvir: vec![],
            falar: Some("To-ada".into()),
        }];
        let f = preparar("A Lalia lê 3 livros.", &d, lalia_core::Lingua::Pt);
        let junto = f.join(" ");
        assert!(junto.contains("To-ada"), "{junto}");
        assert!(junto.contains("três"), "{junto}");
    }

    #[test]
    fn descarta_frases_sem_letra_e_texto_vazio() {
        assert!(preparar("   ", &[], lalia_core::Lingua::Pt).is_empty());
        assert!(preparar("...", &[], lalia_core::Lingua::Pt).is_empty());
    }
}
