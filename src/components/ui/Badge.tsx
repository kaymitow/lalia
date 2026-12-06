import React from "react";
import { Sparkles } from "lucide-react";

interface BadgeProps {
  children: React.ReactNode;
  // "ia" é a etiqueta "Precisa de IA": cápsula suave com ícone, igual em todas as telas.
  variant?: "primary" | "secondary" | "ia" | "ok";
  className?: string;
}

const Badge: React.FC<BadgeProps> = ({
  children,
  variant = "primary",
  className = "",
}) => {
  const variantClasses = {
    primary: "bg-logo-primary text-on-accent",
    secondary: "bg-line text-ink-2",
    ia: "bg-logo-primary/10 text-logo-primary",
    ok: "bg-moss-wash text-moss",
  };

  return (
    <span
      className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-3 py-1 text-xs leading-4 font-medium ${variantClasses[variant]} ${className}`}
    >
      {variant === "ia" && (
        <Sparkles className="h-3 w-3 shrink-0" aria-hidden="true" />
      )}
      {children}
    </span>
  );
};

export default Badge;
