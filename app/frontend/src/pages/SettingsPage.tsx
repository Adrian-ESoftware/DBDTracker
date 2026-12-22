import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import type {
  CollectorStatus,
  CommunityStatus,
  DbStats,
  PublicSettings,
  UpdaterState,
} from "../types";

interface Props {
  collector: CollectorStatus;
  community: CommunityStatus;
  updater: UpdaterState | null;
  onThemeChange: (theme: string) => void;
}

function fmtBytes(b: number): string {
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
  return `${(b / (1024 * 1024)).toFixed(2)} MB`;
}

export function SettingsPage({ collector, community, updater, onThemeChange }: Props) {
  const [settings, setSettings] = useState<PublicSettings | null>(null);
  const [dbStats, setDbStats] = useState<DbStats | null>(null);
  const [maintMsg, setMaintMsg] = useState("");
  const [cloudSummary, setCloudSummary] = useState<any>(null);
  const [loginBusy, setLoginBusy] = useState(false);
  const [loginErr, setLoginErr] = useState<string | null>(null);

  const handleShowLogin = async () => {
    setLoginBusy(true);
    setLoginErr(null);
    try {
      await api.showLogin();
    } catch (e: any) {
      setLoginErr(String(e));
    } finally {
      setLoginBusy(false);
    }
  };

  const loadMeta = () => {
    api.getOverlaySettings().then(setSettings).catch(() => {});
    api.getDbStats().then(setDbStats).catch(() => {});
    api.getCloudBackupSummary().then(setCloudSummary).catch(() => {});
  };

  useEffect(() => {
    loadMeta();
  }, []);

  const updateSetting = async (patch: Partial<PublicSettings>) => {
    if (!settings) return;
    const optimistic = { ...settings, ...patch };
    setSettings(optimistic);
    if (patch.theme) onThemeChange(patch.theme);
    const saved = await api.saveOverlaySettings(patch);
    setSettings(saved);
  };

  const handleLinkEmail = async () => {
    const suggested = community.officialEmail || community.email || "";
    const email = window.prompt("Digite o e-mail para vincular/recuperar na nuvem:", suggested);
    if (!email || !email.trim()) return;
    try {
      await api.linkCommunityEmail(email.trim());
      loadMeta();
    } catch (e: any) {
      alert(e);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
      <h2 style={{ margin: 0 }}>Configurações & Manutenção</h2>

      <div class="card">
        <h3>Conta Oficial BHVR</h3>
        <div class="muted" style={{ fontSize: "11px", marginBottom: "8px" }}>
          {collector.loggedIn
            ? `Conectado: ${collector.userEmail || "token ativo"}`
            : "Desconectado. Faça login para coletar partidas."}
        </div>
        <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
          {!collector.loggedIn ? (
            <>
              <button class="primary" disabled={loginBusy} onClick={handleShowLogin}>
                {loginBusy ? "Abrindo login..." : "Fazer Login"}
              </button>
              <button onClick={() => api.finishLogin()}>Concluir Login</button>
            </>
          ) : (
            <button style={{ background: "#d93838", borderColor: "#d93838", color: "#fff" }} onClick={() => api.clearLogin()}>
              Desconectar / Trocar Conta
            </button>
          )}
        </div>
        {loginErr && (
          <div class="loss" style={{ fontSize: "11px", marginTop: "6px" }}>
            Erro ao abrir login: {loginErr}
          </div>
        )}
      </div>

      {settings && (
        <>
          <div class="card">
            <h3>Coleta, Aparência & Hibernação</h3>
            <div class="metric">
              <span>Intervalo de coleta</span>
              <select
                value={settings.collectorIntervalSec}
                onChange={(e) =>
                  updateSetting({ collectorIntervalSec: Number((e.target as HTMLSelectElement).value) })
                }
              >
                <option value={10}>10 segundos</option>
                <option value={15}>15 segundos (Padrão)</option>
                <option value={30}>30 segundos</option>
                <option value={60}>60 segundos</option>
              </select>
            </div>
            <div class="metric">
              <span>Tema</span>
              <select
                value={settings.theme}
                onChange={(e) => updateSetting({ theme: (e.target as HTMLSelectElement).value })}
              >
                <option value="blood">Blood</option>
                <option value="ocean">Ocean</option>
                <option value="forest">Forest</option>
                <option value="amber">Amber</option>
              </select>
            </div>
            <div class="metric">
              <span>Sempre no topo</span>
              <input
                type="checkbox"
                checked={settings.alwaysOnTop}
                onChange={(e) => updateSetting({ alwaysOnTop: (e.target as HTMLInputElement).checked })}
              />
            </div>
            <div class="metric">
              <span>Iniciar com o sistema</span>
              <input
                type="checkbox"
                checked={settings.startWithSystem}
                onChange={(e) => updateSetting({ startWithSystem: (e.target as HTMLInputElement).checked })}
              />
            </div>
            <div class="metric">
              <span>Iniciar minimizado na bandeja</span>
              <input
                type="checkbox"
                checked={settings.startMinimized}
                onChange={(e) => updateSetting({ startMinimized: (e.target as HTMLInputElement).checked })}
              />
            </div>
            <div class="metric">
              <span>Hibernar WebView na bandeja (RAM ~20 MB)</span>
              <input
                type="checkbox"
                checked={settings.hibernateWhenHidden}
                onChange={(e) => updateSetting({ hibernateWhenHidden: (e.target as HTMLInputElement).checked })}
              />
            </div>
          </div>

          <div class="card">
            <h3>Atalhos Globais</h3>
            <div class="metric">
              <span>Mostrar / Ocultar Overlay</span>
              <input
                value={settings.shortcutToggleOverlay}
                onChange={(e) => updateSetting({ shortcutToggleOverlay: (e.target as HTMLInputElement).value })}
              />
            </div>
            <div class="metric">
              <span>Modo Clique-Através</span>
              <input
                value={settings.shortcutToggleClicks}
                onChange={(e) => updateSetting({ shortcutToggleClicks: (e.target as HTMLInputElement).value })}
              />
            </div>
          </div>
        </>
      )}

      <div class="card">
        <h3>Nuvem & Comunidade (Cloudflare D1)</h3>
        <div class="metric">
          <span>Contribuir e sincronizar partidas</span>
          <input
            type="checkbox"
            checked={community.enabled}
            onChange={(e) => api.setCommunityOptIn((e.target as HTMLInputElement).checked)}
          />
        </div>
        <div class="muted" style={{ fontSize: "11px", margin: "6px 0" }}>
          {community.message}
          {cloudSummary && ` • Nuvem: ${cloudSummary.total_matches} | Local: ${cloudSummary.local_matches}`}
        </div>
        <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
          <button onClick={handleLinkEmail}>
            {community.email ? `E-mail: ${community.email} (Alterar)` : "Vincular E-mail"}
          </button>
          <button class="primary" onClick={() => api.restoreCommunityMatches().then(loadMeta)}>
            Restaurar da Nuvem
          </button>
        </div>
      </div>

      <div class="card">
        <h3>Dados Locais & Manutenção</h3>
        {dbStats && (
          <div class="grid-2" style={{ marginBottom: "8px", fontSize: "11.5px" }}>
            <div class="metric">
              <span class="muted">SQLite (+WAL)</span>
              <b>{fmtBytes(dbStats.db_size_bytes + dbStats.wal_size_bytes)}</b>
            </div>
            <div class="metric">
              <span class="muted">Partidas / Notas</span>
              <b>{dbStats.matches_count} / {dbStats.notes_count}</b>
            </div>
            <div class="metric">
              <span class="muted">raw_json solto</span>
              <b>{fmtBytes(dbStats.raw_json_bytes)} ({dbStats.uncompressed_raw_count})</b>
            </div>
            <div class="metric">
              <span class="muted">community-session.json</span>
              <b>{fmtBytes(dbStats.community_session_size_bytes)}</b>
            </div>
          </div>
        )}
        <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
          <button
            onClick={async () => {
              const path = await api.createManualBackup();
              setMaintMsg(`Backup criado em: ${path}`);
            }}
          >
            Backup Manual
          </button>
          <button
            onClick={async () => {
              const r = await api.compactDatabase();
              setMaintMsg(
                `Compactado (${r.compressed_rows} partidas zstd): ${fmtBytes(r.before_bytes)} → ${fmtBytes(r.after_bytes)}`
              );
              loadMeta();
            }}
          >
            Compactar SQLite (zstd)
          </button>
          <button
            onClick={async () => {
              const r = await api.cleanupCommunitySession();
              setMaintMsg(
                `community-session.json: ${fmtBytes(r.before_bytes)} → ${fmtBytes(r.after_bytes)} (${r.imported_keys} chaves migradas)`
              );
              loadMeta();
            }}
          >
            Limpar Session JSON
          </button>
          <button
            onClick={async () => {
              const r = await api.exportMatches({ limit: 5000, offset: 0 }, "csv");
              setMaintMsg(`Exportado ${r.count} partidas para CSV: ${r.path}`);
            }}
          >
            Exportar CSV
          </button>
          <button
            onClick={async () => {
              const r = await api.exportMatches({ limit: 5000, offset: 0 }, "json");
              setMaintMsg(`Exportado ${r.count} partidas para JSON: ${r.path}`);
            }}
          >
            Exportar JSON
          </button>
        </div>
        {maintMsg && <div class="good" style={{ fontSize: "11px", marginTop: "8px" }}>{maintMsg}</div>}
      </div>

      <div class="card">
        <h3>Atualizações (GitHub Releases)</h3>
        <div class="muted" style={{ fontSize: "11px", marginBottom: "6px" }}>
          {updater?.message || "Verificando..."}
        </div>
        {(updater?.status === "downloading" || updater?.status === "installing") && (
          <div style={{ marginBottom: "8px", background: "rgba(255,255,255,0.08)", borderRadius: "4px", overflow: "hidden", height: "6px" }}>
            <div style={{ width: `${Math.min(100, Math.max(0, updater.progress || 0))}%`, height: "100%", background: "var(--accent, #e03e3e)", transition: "width 0.2s ease" }} />
          </div>
        )}
        <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
          <button
            disabled={updater?.status === "checking" || updater?.status === "downloading" || updater?.status === "installing"}
            onClick={() => api.checkForUpdates()}
          >
            Verificar Atualizações
          </button>
          {updater?.status === "available" && updater.canAutoInstall && (
            <button
              class="primary"
              onClick={() => {
                api.installUpdate().catch((e: any) => alert(`Erro ao atualizar: ${e}`));
              }}
            >
              Atualizar e Reiniciar (v{updater.latestVersion})
            </button>
          )}
          {updater?.status === "available" && (
            <button
              class={updater.canAutoInstall ? "" : "primary"}
              onClick={() => api.openReleasePage()}
            >
              {updater.canAutoInstall ? "Ver no GitHub" : `Baixar v${updater.latestVersion}`}
            </button>
          )}
        </div>
      </div>

      <div class="card">
        <h3>Detector de Mapas (WIP)</h3>
        <div class="muted" style={{ fontSize: "11px", marginBottom: "6px" }}>
          Desativado temporariamente até conclusão do catálogo completo de mapas.
        </div>
        <button onClick={() => api.showMapPreview()}>Mostrar Preview do Overlay</button>
      </div>
    </div>
  );
}
