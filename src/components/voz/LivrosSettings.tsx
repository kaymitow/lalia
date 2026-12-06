// tela "Livros": importar, editar capítulos e gerar um WAV por capítulo.
import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  commands,
  type Juntado,
  type LivroUi,
  type Personagem,
  type ResumoLivro,
} from "@/bindings";
import { Button } from "../ui/Button";
import { Dropdown } from "../ui/Dropdown";
import { Input } from "../ui/Input";
import { SettingContainer } from "../ui/SettingContainer";
import { SettingsGroup } from "../ui/SettingsGroup";
import { Textarea } from "../ui/Textarea";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useEvento, useVozConfig } from "./useVoz";

interface ProgressoLivro {
  id: string;
  estado: string;
  capitulo: number;
  capitulos: number;
  frase: number;
  frases: number;
  texto: string;
  refeitas: number;
  suspeitas: number;
  aviso: string | null;
  erro: string | null;
}

// Sublinhado que varre as palavras e texto que surge; sem movimento se a pessoa pediu reduzir.
const CSS_GERACAO = `
.lalia-livro-palavra {
  background-image: linear-gradient(var(--color-logo-primary), var(--color-logo-primary));
  background-repeat: no-repeat;
  background-position: 0 100%;
  background-size: 0% 2px;
  animation: lalia-livro-sublinhar 0.5s ease-out forwards;
}
@keyframes lalia-livro-sublinhar { to { background-size: 100% 2px; } }
.lalia-livro-passada { animation: lalia-livro-surgir 0.4s ease-out both; }
@keyframes lalia-livro-surgir { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
@media (prefers-reduced-motion: reduce) {
  .lalia-livro-palavra { animation: none; background-image: none; }
  .lalia-livro-passada { animation: none; }
}
`;

// Ids de `motor::VOZES` no backend (F1 a F5, M1 a M5).
const VOZES_LIVRO = [
  "F1",
  "F2",
  "F3",
  "F4",
  "F5",
  "M1",
  "M2",
  "M3",
  "M4",
  "M5",
];

export const LivrosSettings: React.FC = () => {
  const { t } = useTranslation();
  const { config, salvar } = useVozConfig();
  const [lista, setLista] = useState<ResumoLivro[]>([]);
  const [livro, setLivro] = useState<LivroUi | null>(null);
  const [cap, setCap] = useState(0);
  const [sujo, setSujo] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const [importando, setImportando] = useState(false); //
  const [gerando, setGerando] = useState<string | null>(null);
  const [pausado, setPausado] = useState(false);
  const prog = useEvento<ProgressoLivro | null>("voz-livro", null);
  const [juntado, setJuntado] = useState<Juntado | null>(null);
  const [juntando, setJuntando] = useState(false);
  // resumo do capítulo (mostrado só no capítulo a que pertence).
  const [resumoCap, setResumoCap] = useState<{
    cap: number;
    texto: string;
  } | null>(null);
  // Frases já iniciadas no capítulo atual; a última é a que está sendo sintetizada.
  const [frasesCap, setFrasesCap] = useState<{ cap: number; textos: string[] }>(
    { cap: 0, textos: [] },
  );

  const recarregar = useCallback(
    () => commands.livroListar().then(setLista),
    [],
  );
  useEffect(() => {
    recarregar();
    commands.livroGerando().then(setGerando);
  }, [recarregar]);

  useEffect(() => {
    if (!prog?.texto) return;
    setFrasesCap((f) => {
      const base = f.cap === prog.capitulo ? f.textos : [];
      return base[base.length - 1] === prog.texto
        ? { cap: prog.capitulo, textos: base }
        : { cap: prog.capitulo, textos: [...base, prog.texto] };
    });
  }, [prog?.texto, prog?.capitulo]);

  const estado = prog?.estado;
  useEffect(() => {
    if (!estado) return;
    if (["pronto", "cancelado", "erro"].includes(estado)) {
      setGerando(null);
      setPausado(false);
      recarregar();
      if (livro && prog?.id === livro.id)
        commands
          .livroObter(livro.id)
          .then((r) => r.status === "ok" && setLivro(r.data));
      if (prog) commands.livroJuntado(prog.id).then(setJuntado);
    }
    // só reage a mudança de estado
  }, [estado]);

  const importar = async () => {
    const p = await open({
      filters: [
        {
          name: t("lalia.voz.livros.arquivos"),
          extensions: [
            "epub",
            "docx",
            "txt",
            "md",
            "pdf",
            "png",
            "jpg",
            "jpeg",
          ],
        },
      ],
    });
    if (typeof p !== "string") return;
    setMsg(null);
    setImportando(true);
    const r = await commands
      .livroImportar(p)
      .finally(() => setImportando(false));
    if (r.status === "ok") {
      setMsg(null);
      setLivro(r.data);
      setCap(0);
      setSujo(false);
      recarregar();
    } else setMsg(r.error);
  };

  const abrir = async (id: string) => {
    const r = await commands.livroObter(id);
    if (r.status === "ok") {
      setLivro(r.data);
      setCap(0);
      setSujo(false);
      setMsg(null);
      setJuntado(await commands.livroJuntado(id));
    } else setMsg(r.error);
  };

  const gravar = async () => {
    if (!livro) return;
    const r = await commands.livroSalvar(livro);
    if (r.status === "ok") {
      setLivro(r.data);
      setSujo(false);
      recarregar();
    } else setMsg(r.error);
  };

  const gerar = async () => {
    if (!livro) return;
    if (sujo) await gravar();
    const r = await commands.livroGerar(livro.id);
    if (r.status === "ok") setGerando(livro.id);
    else setMsg(r.error);
  };

  const juntar = async () => {
    if (!livro) return;
    setJuntando(true);
    const r = await commands.livroJuntar(livro.id);
    setJuntando(false);
    if (r.status === "ok") {
      setMsg(null);
      setJuntado(r.data);
    } else setMsg(r.error);
  };

  const editar = (parcial: Partial<LivroUi["capitulos"][number]>) => {
    if (!livro) return;
    setLivro({
      ...livro,
      capitulos: livro.capitulos.map((c, i) =>
        i === cap ? { ...c, ...parcial } : c,
      ),
    });
    setSujo(true);
  };

  // troca a voz de um personagem; vale da próxima geração (WAVs prontos ficam como estão).
  // Só marca o livro como editado: quem salva é o botão Salvar.
  const trocarVoz = (nome: string, voz: string) => {
    if (!livro) return;
    setLivro({
      ...livro,
      elenco: (livro.elenco ?? []).map((p) =>
        p.nome === nome ? { ...p, voz } : p,
      ),
    });
    setSujo(true);
  };

  // sem IA configurada não aparece nada (o pedido volta vazio).
  const resumirCapitulo = async () => {
    if (!livro) return;
    const r = await commands.livroResumirCapitulo(livro.id, cap);
    if (r.status === "ok" && r.data) {
      setResumoCap({ cap, texto: r.data });
      commands.vozLer(r.data);
    }
  };

  const abrirPasta = async () => {
    if (!livro) return;
    const r = await commands.livroPasta(livro.id);
    if (r.status === "ok") revealItemInDir(r.data).catch(console.error);
  };

  const meu = livro && gerando === livro.id;
  const atual = livro?.capitulos[cap];
  const gerados = livro?.gerados ?? [];
  const todosGerados = gerados.length > 0 && gerados.every(Boolean);
  const agora = prog && livro && prog.id === livro.id ? prog : null;
  const passadas = frasesCap.textos.slice(-4, -1);
  const textoAgora = frasesCap.textos[frasesCap.textos.length - 1];

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <style>{CSS_GERACAO}</style>
      <SettingsGroup
        title={t("lalia.voz.livros.titulo")}
        description={t("lalia.voz.livros.descricao")}
      >
        <div className="space-y-3 px-5 py-3">
          <div className="flex flex-wrap gap-2">
            <Button size="sm" onClick={importar} disabled={importando}>
              {importando
                ? t("lalia.voz.livros.importando")
                : t("lalia.voz.livros.importar")}
            </Button>
          </div>
          {msg && <p className="text-sm text-error">{msg}</p>}
          {lista.length === 0 ? (
            <p className="text-sm text-ink-2">{t("lalia.voz.livros.vazio")}</p>
          ) : (
            <ul className="divide-y divide-line rounded-lg border border-line">
              {lista.map((l) => (
                <li key={l.id}>
                  <button
                    type="button"
                    className="flex w-full cursor-pointer items-center justify-between px-3 py-2 text-start text-sm hover:bg-logo-primary/10"
                    onClick={() => abrir(l.id)}
                  >
                    <span className="truncate font-semibold">{l.titulo}</span>
                    <span className="shrink-0 text-ink-2">
                      {t("lalia.voz.livros.gerados", {
                        feitos: l.gerados,
                        total: l.capitulos,
                      })}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
        <ToggleSwitch
          checked={config?.conferir_livros ?? true}
          onChange={(v) => salvar({ conferir_livros: v })}
          label={t("lalia.voz.livros.conferir")}
          description={t("lalia.voz.livros.conferirDescricao")}
          grouped
        />
        {/* desligado por padrão; sem IA configurada, todo o livro usa a voz única. */}
        <ToggleSwitch
          checked={config?.vozes_personagem ?? false}
          onChange={(v) => salvar({ vozes_personagem: v })}
          label={t("lalia.voz.livros.vozesPersonagem")}
          description={t("lalia.voz.livros.vozesDescricao")}
          grouped
        />
      </SettingsGroup>

      {livro && atual && (
        <SettingsGroup
          title={livro.titulo}
          description={livro.autor ?? undefined}
        >
          <div className="space-y-3 px-5 py-3">
            <div className="flex flex-wrap items-center gap-2">
              <Button
                size="sm"
                disabled={!sujo || !!meu || juntando}
                onClick={gravar}
              >
                {t("lalia.voz.livros.salvar")}
              </Button>
              {!meu && (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={!!gerando || juntando}
                  onClick={gerar}
                >
                  {t("lalia.voz.livros.gerar")}
                </Button>
              )}
              {meu && (
                <>
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      commands.livroPausar(!pausado);
                      setPausado(!pausado);
                    }}
                  >
                    {pausado
                      ? t("lalia.voz.livros.retomar")
                      : t("lalia.voz.livros.pausar")}
                  </Button>
                  <Button
                    size="sm"
                    variant="danger-ghost"
                    onClick={() => commands.livroCancelar()}
                  >
                    {t("lalia.voz.livros.cancelar")}
                  </Button>
                </>
              )}
              {todosGerados && !meu && (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={juntando || !!gerando}
                  onClick={juntar}
                >
                  {juntando
                    ? t("lalia.voz.livros.juntando")
                    : t("lalia.voz.livros.juntar")}
                </Button>
              )}
              <Button size="sm" variant="ghost" onClick={abrirPasta}>
                {t("lalia.voz.livros.abrirPasta")}
              </Button>
            </div>
            {meu && agora?.texto && (
              <div className="space-y-2 rounded-lg border border-line bg-black/20 p-4">
                <div className="flex flex-wrap justify-between gap-2 text-xs text-ink-2">
                  <span>
                    {t("lalia.voz.livros.capituloDe", {
                      atual: agora.capitulo,
                      total: agora.capitulos,
                    })}
                  </span>
                  <span>
                    {t("lalia.voz.livros.fraseDe", {
                      atual: agora.frase,
                      total: agora.frases,
                    })}
                  </span>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded bg-line">
                  <div
                    className="h-full bg-logo-primary transition-[width] duration-500"
                    style={{
                      width: `${agora.frases ? (agora.frase / agora.frases) * 100 : 0}%`,
                    }}
                  />
                </div>
                {passadas.map((s, i) => (
                  <p
                    key={`${agora.capitulo}-${i}`}
                    className="lalia-livro-passada text-sm text-ink-2"
                  >
                    {s}
                  </p>
                ))}
                <p className="text-base leading-relaxed">
                  {textoAgora?.split(" ").map((w, i) => (
                    <span
                      key={`${agora.frase}-${i}`}
                      className="lalia-livro-palavra"
                      style={{ animationDelay: `${Math.min(i, 40) * 120}ms` }}
                    >
                      {w}{" "}
                    </span>
                  ))}
                </p>
              </div>
            )}
            {juntado && (
              <div className="space-y-1 rounded-lg border border-line p-3 text-sm">
                <p className="font-semibold">
                  {t("lalia.voz.livros.juntadoTitulo")}
                </p>
                {juntado.partes > 1 && (
                  <p className="text-ink-2">
                    {t("lalia.voz.livros.partes", { partes: juntado.partes })}
                  </p>
                )}
                <ul className="text-ink-2">
                  {juntado.arquivos.map((a) => (
                    <li key={a}>
                      <code className="text-xs">{a}</code>
                    </li>
                  ))}
                </ul>
                {!juntado.m4b && !juntado.aviso && (
                  <p className="text-ink-2">
                    {t("lalia.voz.livros.semFfmpeg")}
                  </p>
                )}
                {juntado.aviso && <p className="text-error">{juntado.aviso}</p>}
              </div>
            )}
            {/* elenco do livro: uma voz fixa por personagem. */}
            <div className="space-y-2 rounded-lg border border-line p-3 text-sm">
              <p className="font-semibold">
                {t("lalia.voz.livros.personagens")}
              </p>
              {(livro.elenco ?? []).length === 0 ? (
                <p className="text-ink-2">
                  {t("lalia.voz.livros.personagensVazio")}
                </p>
              ) : (
                (livro.elenco ?? []).map((p: Personagem) => (
                  <div
                    key={p.nome}
                    className="flex flex-wrap items-center justify-between gap-2"
                  >
                    <span className="truncate">{p.nome}</span>
                    <Dropdown
                      selectedValue={p.voz}
                      onSelect={(v) => trocarVoz(p.nome, v)}
                      options={VOZES_LIVRO.map((id) => ({
                        value: id,
                        label: `${t(`lalia.voz.leitor.voz.genero.${id.charAt(0)}`)} ${id.slice(1)}`,
                      }))}
                    />
                  </div>
                ))
              )}
            </div>
            {prog && prog.id === livro.id && (
              <p className="text-sm text-ink-2" role="status">
                {prog.erro ??
                  t(`lalia.voz.livros.estado.${prog.estado}`, {
                    capitulo: prog.capitulo,
                    capitulos: prog.capitulos,
                    frase: prog.frase,
                    frases: prog.frases,
                    refeitas: prog.refeitas,
                    suspeitas: prog.suspeitas,
                  })}
                {prog.aviso ? ` ${prog.aviso}` : ""}
              </p>
            )}
            <div className="grid gap-3 sm:grid-cols-[14rem_1fr]">
              <ol className="max-h-80 space-y-1 overflow-y-auto">
                {livro.capitulos.map((c, i) => (
                  <li key={i}>
                    <button
                      type="button"
                      aria-current={i === cap}
                      className={`w-full cursor-pointer truncate rounded px-2 py-1 text-start text-sm hover:bg-logo-primary/10 ${i === cap ? "bg-logo-primary/20 font-semibold" : ""}`}
                      onClick={() => setCap(i)}
                    >
                      {livro.gerados?.[i] ? t("lalia.voz.livros.feito") : ""}
                      {c.titulo ||
                        t("lalia.voz.livros.semTitulo", { n: i + 1 })}
                    </button>
                  </li>
                ))}
              </ol>
              <div className="space-y-2">
                <SettingContainer
                  title={t("lalia.voz.livros.tituloCapitulo")}
                  description={t("lalia.voz.livros.edicaoDescricao")}
                  layout="stacked"
                >
                  <Input
                    className="w-full"
                    value={atual.titulo}
                    onChange={(e) => editar({ titulo: e.target.value })}
                  />
                </SettingContainer>
                <Textarea
                  className="h-64 w-full"
                  value={atual.texto}
                  onChange={(e) => editar({ texto: e.target.value })}
                />
                {/* resumo do capítulo: lido em voz alta; sem IA, o botão não faz nada. */}
                <div className="flex flex-wrap items-start gap-2">
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={resumirCapitulo}
                  >
                    {t("lalia.voz.livros.resumoCapitulo")}
                  </Button>
                  {resumoCap?.cap === cap && (
                    <p className="text-sm text-ink-2">{resumoCap.texto}</p>
                  )}
                </div>
              </div>
            </div>
          </div>
        </SettingsGroup>
      )}
    </div>
  );
};
