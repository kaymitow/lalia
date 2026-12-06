//! "Interromper falando": decide, quadro a quadro, se há voz do usuário no microfone que o eco da
//! própria fala da Lalia não explica. Sem cancelamento de eco: compara a energia do microfone com a
//! do áudio tocado (a referência), com o atraso achado pela correlação e o ganho aprendido no
//! primeiro segundo da resposta. Errar o ganho faz perder uma interrupção, nunca inventar uma.
use std::collections::VecDeque;

/// Duração de um quadro, em ms (480 amostras a 16 kHz).
pub const QUADRO_MS: u32 = 30;
/// Histórico usado na correlação e na calibração (~2 s).
const HIST: usize = 67;
/// Maior atraso procurado entre o áudio tocado e o que volta no microfone (~510 ms).
const MAX_ATRASO: usize = 17;
/// Folga em volta do atraso (o eco espalha pela sala).
const FOLGA: usize = 2;
/// Quadros com referência ativa antes de calibrar (~600 ms de fala tocada).
const CALIBRA: usize = 20;
/// Referência abaixo disso conta como silêncio.
const REF_MIN: f32 = 0.002;
/// Margem sobre o eco previsto (~9,5 dB).
const MARGEM: f32 = 3.0;
/// Voz precisa passar disso vezes o ruído de fundo, e do piso absoluto.
const PISO_K: f32 = 3.0;
const PISO_ABS: f32 = 0.004;
/// Janela da decisão: `SUSTENTA` quadros com voz dentro dos últimos `JANELA` (~300 ms de voz).
const JANELA: usize = 15;
const SUSTENTA: usize = 10;

/// RMS de um trecho de amostras.
pub fn rms(amostras: &[f32]) -> f32 {
    if amostras.is_empty() {
        return 0.0;
    }
    (amostras.iter().map(|s| s * s).sum::<f32>() / amostras.len() as f32).sqrt()
}

#[derive(Default)]
pub struct Interruptor {
    mic: VecDeque<f32>,
    refe: VecDeque<f32>,
    /// Ruído de fundo do microfone (mínimo que sobe devagar).
    piso: Option<f32>,
    /// Quanto da referência volta no microfone; `None` até calibrar.
    ganho: Option<f32>,
    votos: VecDeque<bool>,
}

impl Interruptor {
    pub fn novo() -> Self {
        Self::default()
    }

    /// Um quadro: RMS do microfone e RMS do que tocava no mesmo intervalo. `true` = interromper.
    pub fn quadro(&mut self, mic: f32, referencia: f32) -> bool {
        let (mic, referencia) = (limpo(mic), limpo(referencia));
        self.mic.push_back(mic);
        self.refe.push_back(referencia);
        if self.mic.len() > HIST {
            self.mic.pop_front();
            self.refe.pop_front();
        }
        let piso = match self.piso {
            Some(p) if mic >= p => p * 1.005,
            _ => mic,
        };
        self.piso = Some(piso);
        if self.mic.len() < HIST {
            return false;
        }
        let atraso = self.atraso();
        let t = self.mic.len() - 1;
        let Some(ganho) = self.ganho.or_else(|| self.calibrar(atraso)) else {
            return false;
        };
        self.ganho = Some(ganho);
        let rw = self.janela_ref(t, atraso);
        let limite = (MARGEM * ganho * rw).max(PISO_K * piso).max(PISO_ABS);
        let voz = mic > limite;
        // Volume que sobe no meio da resposta: o ganho acompanha devagar, só em quadro sem voz.
        if !voz && rw > REF_MIN && mic / rw > ganho {
            self.ganho = Some(ganho + 0.02 * (mic / rw - ganho));
        }
        self.votos.push_back(voz);
        if self.votos.len() > JANELA {
            self.votos.pop_front();
        }
        self.votos.iter().filter(|v| **v).count() >= SUSTENTA
    }

    /// Maior referência em volta de `t - atraso`.
    fn janela_ref(&self, t: usize, atraso: usize) -> f32 {
        let centro = t.saturating_sub(atraso);
        let ini = centro.saturating_sub(FOLGA);
        let fim = (centro + FOLGA).min(t);
        (ini..=fim).map(|i| self.refe[i]).fold(0.0, f32::max)
    }

    /// Atraso com a maior correlação entre o microfone e a referência atrasada.
    fn atraso(&self) -> usize {
        let n = self.mic.len();
        let mut melhor = (0, f32::MIN);
        for d in 0..=MAX_ATRASO {
            let m: Vec<f32> = (d..n).map(|i| self.mic[i]).collect();
            let r: Vec<f32> = (d..n).map(|i| self.refe[i - d]).collect();
            let c = correlacao(&m, &r);
            if c > melhor.1 {
                melhor = (d, c);
            }
        }
        melhor.0
    }

    /// Ganho = percentil 90 da razão microfone / referência nos quadros com referência ativa.
    fn calibrar(&self, atraso: usize) -> Option<f32> {
        let mut razoes: Vec<f32> = (MAX_ATRASO + FOLGA..self.mic.len())
            .filter_map(|t| {
                let rw = self.janela_ref(t, atraso);
                (rw > REF_MIN).then(|| self.mic[t] / rw)
            })
            .collect();
        if razoes.len() < CALIBRA {
            return None;
        }
        razoes.sort_by(f32::total_cmp);
        Some(razoes[razoes.len() * 9 / 10])
    }
}

fn limpo(x: f32) -> f32 {
    if x.is_finite() {
        x.abs()
    } else {
        0.0
    }
}

fn correlacao(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len() as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut cov, mut va, mut vb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        cov += (x - ma) * (y - mb);
        va += (x - ma) * (x - ma);
        vb += (y - mb) * (y - mb);
    }
    if va <= 0.0 || vb <= 0.0 {
        return 0.0;
    }
    cov / (va * vb).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: usize = 16_000;
    const Q: usize = SR * QUADRO_MS as usize / 1000;

    /// Ruído branco determinístico em [-1, 1].
    struct Lcg(u32);
    impl Lcg {
        fn prox(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        }
    }

    fn ms(x: usize) -> usize {
        x * SR / 1000
    }

    /// Fala sintética: ruído modulado por sílabas (`ligado` ms com som, `desligado` sem).
    fn fala(semente: u32, total_ms: usize, amp: f32, ligado: usize, desligado: usize) -> Vec<f32> {
        let mut g = Lcg(semente);
        let ciclo = ms(ligado + desligado);
        (0..ms(total_ms))
            .map(|i| {
                let on = i % ciclo < ms(ligado);
                let s = g.prox();
                if on {
                    amp * s
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// Resposta tocada: 8 s de sílabas com uma pausa de frase em 4,0–4,8 s.
    fn resposta() -> Vec<f32> {
        let mut r = fala(7, 8000, 0.3, 170, 70);
        r[ms(4000)..ms(4800)].iter_mut().for_each(|s| *s = 0.0);
        r
    }

    /// O que volta no microfone: atraso de 120 ms, eco espalhado pela sala e ruído de fundo.
    fn eco(refe: &[f32], ganho: f32) -> Vec<f32> {
        let mut g = Lcg(99);
        let taps = [(ms(120), 1.0), (ms(130), 0.5), (ms(145), 0.25)];
        (0..refe.len())
            .map(|i| {
                let e: f32 = taps
                    .iter()
                    .filter(|(d, _)| i >= *d)
                    .map(|(d, k)| k * refe[i - d])
                    .sum();
                ganho * e + 0.001 * g.prox()
            })
            .collect()
    }

    fn somar(mic: &mut [f32], voz: &[f32], inicio_ms: usize) {
        for (m, v) in mic[ms(inicio_ms)..].iter_mut().zip(voz) {
            *m += v;
        }
    }

    /// Roda o detector e devolve o primeiro instante (ms) em que ele pede para interromper.
    fn disparo(mic: &[f32], refe: &[f32]) -> Option<usize> {
        let mut d = Interruptor::novo();
        mic.chunks(Q)
            .zip(refe.chunks(Q))
            .position(|(m, r)| d.quadro(rms(m), rms(r)))
            .map(|q| q * QUADRO_MS as usize)
    }

    #[test]
    fn so_eco_nao_interrompe() {
        let r = resposta();
        assert_eq!(disparo(&eco(&r, 0.15), &r), None);
    }

    #[test]
    fn eco_alto_sozinho_nao_interrompe() {
        let r = resposta();
        assert_eq!(disparo(&eco(&r, 2.0), &r), None);
    }

    #[test]
    fn eco_mais_voz_interrompe() {
        let r = resposta();
        let mut mic = eco(&r, 0.15);
        somar(&mut mic, &fala(3, 1000, 0.4, 200, 60), 2000);
        let t = disparo(&mic, &r).expect("devia interromper");
        assert!((2000..2700).contains(&t), "disparou em {t} ms");
    }

    #[test]
    fn voz_na_pausa_com_eco_alto_interrompe() {
        let r = resposta();
        let mut mic = eco(&r, 2.0);
        somar(&mut mic, &fala(3, 600, 0.4, 200, 60), 4200);
        let t = disparo(&mic, &r).expect("devia interromper");
        assert!((4200..4900).contains(&t), "disparou em {t} ms");
    }

    #[test]
    fn silencio_nao_interrompe() {
        let r = resposta();
        let mut g = Lcg(5);
        let mic: Vec<f32> = r.iter().map(|_| 0.0005 * g.prox()).collect();
        assert_eq!(disparo(&mic, &vec![0.0; r.len()]), None);
        // A resposta tocando no fone: o microfone não ouve nada dela.
        assert_eq!(disparo(&mic, &r), None);
    }

    #[test]
    fn ruido_curto_nao_interrompe() {
        let r = resposta();
        let mut mic = eco(&r, 0.15);
        let mut g = Lcg(11);
        let estalo: Vec<f32> = (0..ms(100)).map(|_| 0.8 * g.prox()).collect();
        somar(&mut mic, &estalo, 2500);
        somar(&mut mic, &estalo, 5500);
        assert_eq!(disparo(&mic, &r), None);
    }

    #[test]
    fn voz_com_fone_interrompe() {
        // Fone: o microfone não ouve a resposta, só a voz.
        let r = resposta();
        let mut g = Lcg(5);
        let mut mic: Vec<f32> = r.iter().map(|_| 0.0005 * g.prox()).collect();
        somar(&mut mic, &fala(3, 800, 0.2, 200, 60), 3000);
        assert!(disparo(&mic, &r).is_some());
    }

    #[test]
    fn entrada_estranha_nao_quebra() {
        let mut d = Interruptor::novo();
        for _ in 0..200 {
            assert!(!d.quadro(f32::NAN, f32::INFINITY));
        }
        assert_eq!(rms(&[]), 0.0);
    }
}
