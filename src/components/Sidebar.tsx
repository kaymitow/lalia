import React, { lazy } from "react";
import { useTranslation } from "react-i18next";
import {
  Cog,
  Palette,
  History,
  House,
  SlidersHorizontal,
  BookA,
  ShieldCheck,
  Volume2,
  FlaskConical,
} from "lucide-react";
import LaliaLogo, { useAtividade } from "./icons/LaliaLogo";
import LaliaMark from "./icons/LaliaMark";
import { useSettings } from "../hooks/useSettings";

export type SidebarSection = keyof typeof SECTIONS_CONFIG;

interface IconProps {
  width?: number | string;
  height?: number | string;
  size?: number | string;
  className?: string;
  [key: string]: any;
}

interface SectionConfig {
  labelKey: string;
  icon: React.ComponentType<IconProps>;
  /** `null` when App renders the section itself (Home and Debug, with their handlers). */
  component: React.ComponentType | null;
  enabled: (settings: any) => boolean;
}

// as telas (telas.tsx) vêm num pedaço à parte, carregado quando uma delas abre.
const tela = (nome: keyof typeof import("./telas")) =>
  lazy(() => import("./telas").then((m) => ({ default: m[nome] })));

// Oito itens na barra (o Depurar só aparece no modo debug). O resto vira seção de outra tela (ver SECAO_ANTIGA).
export const SECTIONS_CONFIG = {
  home: {
    labelKey: "sidebar.home",
    icon: House,
    component: null,
    enabled: () => true,
  },
  general: {
    labelKey: "sidebar.general",
    icon: SlidersHorizontal,
    component: tela("GeralTela"),
    enabled: () => true,
  },
  history: {
    labelKey: "sidebar.history",
    icon: History,
    component: tela("HistorySettings"),
    // sem histórico, o item some
    enabled: (settings: any) => settings?.ditado?.guardar_historico !== false,
  },
  limpeza: {
    labelKey: "sidebar.limpeza",
    icon: ShieldCheck,
    component: tela("LimpezaTela"),
    enabled: () => true,
  },
  dicionario: {
    labelKey: "sidebar.dicionario",
    icon: BookA,
    component: tela("DicionarioTela"),
    enabled: () => true,
  },
  leitor: {
    labelKey: "lalia.voz.menu.leitor",
    icon: Volume2,
    component: tela("LeitorTela"),
    enabled: () => true,
  },
  aparencia: {
    labelKey: "sidebar.aparencia",
    icon: Palette,
    component: tela("AparenciaSettings"),
    enabled: () => true,
  },
  advanced: {
    labelKey: "sidebar.advanced",
    icon: Cog,
    component: tela("AvancadoTela"),
    enabled: () => true,
  },
  debug: {
    labelKey: "sidebar.debug",
    icon: FlaskConical,
    component: null,
    enabled: (settings) => settings?.debug_mode ?? false,
  },
} as const satisfies Record<string, SectionConfig>;

/** Ids de antes da reorganização: quem ainda os chama cai na tela que os guarda agora. */
const SECAO_ANTIGA: Record<string, SidebarSection> = {
  models: "general",
  postprocessing: "limpeza",
  prompt: "limpeza",
  snippets: "dicionario",
  livros: "leitor",
  extensao: "leitor",
  agentes: "advanced",
  about: "advanced",
};

/** Resolve um id (novo ou antigo) para a seção que existe hoje. */
export const resolverSecao = (id: string): SidebarSection => {
  if (id in SECAO_ANTIGA) return SECAO_ANTIGA[id];
  if (id in SECTIONS_CONFIG) return id as SidebarSection;
  return "home";
};

interface SidebarProps {
  activeSection: SidebarSection;
  onSectionChange: (section: SidebarSection) => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  activeSection,
  onSectionChange,
}) => {
  const { t } = useTranslation();
  // as barras da marca balançam enquanto o app grava ou lê.
  const ativo = useAtividade();
  const { settings } = useSettings();

  const availableSections = Object.entries(SECTIONS_CONFIG)
    .filter(([_, config]) => config.enabled(settings))
    .map(([id, config]) => ({ id: id as SidebarSection, ...config }));

  return (
    <nav
      aria-label={t("sidebar.label")}
      className="flex h-full w-16 shrink-0 flex-col border-e border-line px-2.5 sm:w-52"
    >
      <LaliaLogo className="mx-2.5 mt-5 mb-6 max-sm:hidden" animada={ativo} />
      <LaliaMark
        width={36}
        animada={ativo}
        className="mx-auto mt-5 mb-6 text-logo-primary sm:hidden"
      />
      {/* sem barra grossa; a fina aparece só ao passar o mouse. */}
      <div className="lalia-menu flex w-full flex-col gap-1 overflow-y-auto p-0.5">
        {availableSections.map((section) => {
          const Icon = section.icon;
          const isActive = activeSection === section.id;
          const label = t(section.labelKey);

          return (
            <button
              type="button"
              key={section.id}
              aria-current={isActive ? "page" : undefined}
              aria-label={label}
              title={label}
              className={`flex w-full cursor-pointer items-center gap-3 rounded-lg px-3 py-2 text-start transition-colors max-sm:justify-center ${
                isActive
                  ? "bg-logo-primary text-on-accent"
                  : "text-ink-2 hover:bg-wash hover:text-text"
              }`}
              onClick={() => onSectionChange(section.id)}
            >
              <Icon width={19} height={19} className="shrink-0" />
              <span className="truncate text-sm font-medium max-sm:hidden">
                {label}
              </span>
            </button>
          );
        })}
      </div>
    </nav>
  );
};
