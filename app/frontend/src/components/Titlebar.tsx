import { getCurrentWindow } from "@tauri-apps/api/window";
import type { CollectorStatus } from "../types";

interface Props {
  status: CollectorStatus;
  compact: boolean;
  onToggleSize: () => void;
  onHide: () => void;
  onOpenPalette: () => void;
}

export function Titlebar({ status, compact, onToggleSize, onHide, onOpenPalette }: Props) {
  const dotClass = status.collecting
    ? "status-dot collecting"
    : status.loggedIn
      ? "status-dot online"
      : "status-dot";

  const tip =
    status.message +
    (status.lastRun ? ` — ${new Date(status.lastRun).toLocaleTimeString("pt-BR")}` : "");

  return (
    <div class="titlebar">
      <div
        class="titlebar-drag"
        onMouseDown={(e) => {
          if (e.button === 0) {
            getCurrentWindow().startDragging().catch(() => {});
          }
        }}
      >
        <i class="mark" />
        <span>DBD TRACKER</span>
        <div class={dotClass} title={tip} />
      </div>
      <div class="actions">
        <button class="cmd-trigger" onClick={onOpenPalette} title="Busca rápida global (Ctrl+K)">
          <span>Buscar</span>
          <span class="kbd">Ctrl+K</span>
        </button>
        <button
          class="icon-btn"
          onClick={onToggleSize}
          title={compact ? "Expandir visualização" : "Visualização compacta"}
        >
          {compact ? "□" : "▣"}
        </button>
        <button class="icon-btn close" onClick={onHide} title="Ocultar na bandeja">
          ✕
        </button>
      </div>
    </div>
  );
}
