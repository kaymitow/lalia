// fila de frases do leitor: sintetiza a próxima enquanto a atual toca.

/// Quantas frases ficam sintetizadas à frente da que está tocando.
const ADIANTE: usize = 1;

pub struct Fila {
    frases: Vec<String>,
    proxima: usize,
    /// Aberta: ainda podem chegar frases (a IA segue escrevendo); só termina depois de `fechar`.
    aberta: bool, //
}

impl Fila {
    pub fn nova(frases: Vec<String>) -> Self {
        Self {
            frases,
            proxima: 0,
            aberta: false,
        }
    }

    /// Fila sem frases que espera as próximas chegarem.
    pub fn aberta() -> Self {
        Self {
            aberta: true,
            ..Self::nova(Vec::new())
        }
    }

    pub fn empurrar(&mut self, mais: Vec<String>) {
        self.frases.extend(mais);
    }

    pub fn fechar(&mut self) {
        self.aberta = false;
    }

    pub fn total(&self) -> usize {
        self.frases.len()
    }

    /// Frases já entregues ao player.
    pub fn enviadas(&self) -> usize {
        self.proxima
    }

    /// Próxima frase a sintetizar, só se o player (com `no_player` trechos na fila,
    /// contando o que toca agora) ainda tem menos que `ADIANTE` esperando.
    pub fn pegar(&mut self, no_player: usize) -> Option<(usize, String)> {
        if self.proxima >= self.frases.len() || no_player > ADIANTE {
            return None;
        }
        let i = self.proxima;
        self.proxima += 1;
        Some((i, self.frases[i].clone()))
    }

    pub fn terminou(&self, no_player: usize) -> bool {
        !self.aberta && self.proxima >= self.frases.len() && no_player == 0
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fila(n: usize) -> Fila {
        Fila::nova((0..n).map(|i| format!("frase {i}")).collect())
    }

    #[test]
    fn adianta_so_uma_frase() {
        let mut f = fila(4);
        assert_eq!(f.pegar(0).unwrap().0, 0); // nada tocando: sintetiza a primeira
        assert_eq!(f.pegar(1).unwrap().0, 1); // a 0 toca: já prepara a 1
        assert!(f.pegar(2).is_none()); // 0 tocando e 1 esperando: segura
        assert_eq!(f.pegar(1).unwrap().0, 2); // a 0 acabou
        assert_eq!(f.enviadas(), 3);
    }

    #[test]
    fn termina_so_quando_o_player_esvazia() {
        let mut f = fila(1);
        assert!(!f.terminou(0));
        f.pegar(0);
        assert!(!f.terminou(1));
        assert!(f.terminou(0));
        assert!(f.pegar(0).is_none());
    }

    #[test]
    fn fila_vazia_termina_logo() {
        assert!(fila(0).terminou(0));
    }

    #[test]
    fn fila_aberta_nao_termina_ate_fechar() {
        let mut f = Fila::aberta();
        assert!(!f.terminou(0)); // vazia, mas a IA ainda escreve
        assert!(f.pegar(0).is_none());
        f.empurrar(vec!["a".into(), "b".into()]);
        assert_eq!(f.total(), 2);
        assert_eq!(f.pegar(0).unwrap().1, "a");
        f.pegar(1);
        assert!(!f.terminou(0)); // tudo enviado e tocado, mas ainda aberta
        f.empurrar(vec!["c".into()]);
        assert_eq!(f.pegar(0).unwrap().1, "c");
        f.fechar();
        assert!(!f.terminou(1)); // ainda toca
        assert!(f.terminou(0));
    }
}
