import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrent, onOpenUrl } from "@tauri-apps/plugin-deep-link";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { Blocks, FolderOpen, Import, Play, Plus, Settings as Cog, Share2, Trash2, X, Search, Download, Minus, House, Palette, Trophy, ChevronRight, UserRound, Layers3, Upload, Star, Package, Network, Wifi, WifiOff, RefreshCw, ExternalLink, CircleHelp, Copy, ClipboardPaste, Activity, Monitor } from "lucide-react";
import { SkinViewer } from "skinview3d";

type Instance = { id: string; name: string; version: string; loader: string; mods: number; installed: boolean };
type Settings = { nickname: string; memory: number; window_width: number; window_height: number; fullscreen: boolean; minimize_to_tray: boolean; ask_before_skin_mod: boolean; auto_install_skin_mod: boolean };
type JavaRuntime = { major: number; path: string; version: string; working: boolean };
type ModCandidate = { filename: string; mod_id: string; display_name: string; version: string; matched_class: string; confidence: string; reason: string };
type RepairFinding = { severity: "critical" | "high" | "medium" | "info"; title: string; detail: string; evidence: string; recommendation: string; confidence: string; suspected_mods: ModCandidate[] };
type InstanceDiagnostics = { latest_log: string; latest_crash_name: string; latest_crash: string; crash_count: number; summary: string; findings: RepairFinding[] };
type ModHit = { project_id: string; slug: string; title: string; description: string; icon_url?: string; downloads: number; follows: number; author: string; date_published: string; date_modified: string; installed: boolean };
type LocalMod = { filename: string; enabled: boolean; size: number };
type WorldInfo = { name: string; size_bytes: number };
type SnapshotInfo = { id: string; created: string; size: number; name: string };
type ZeroTierNetwork = { id: string; name: string; status: string; assigned_addresses: string[] };
type ZeroTierPeer = { id: string; role: string; latency: string; version: string; path: string };
type ZeroTierStatus = { supported: boolean; installed: boolean; service_running: boolean; cli_available: boolean; node_id: string; device_name: string; version: string; networks: ZeroTierNetwork[]; peers: ZeroTierPeer[]; autostart_enabled: boolean; message: string };
type ModUpdate = { project_id: string; title: string; latest_version: string; current_files: string[]; latest_files: string[] };
type DependencyIssue = { mod_title: string; dependency_title: string; status: string; detail: string };
type ModpackHit = { project_id: string; slug: string; title: string; description: string; icon_url?: string; downloads: number; follows: number; author: string; date_published: string; date_modified: string; latest_version: string; versions: string[]; categories: string[]; available_versions: ModpackVersionHit[] };
type ModpackDetails = { project_id: string; version_id: string; title: string; version_name: string; minecraft_version: string; loader: string; changelog: string; description: string; author: string; downloads: number; follows: number; date_published: string; date_modified: string; version_type: string; gallery: string[]; mods: string[] };
type ModpackVersionHit = { version_id: string; name: string; minecraft_version: string; loader: string; date_published: string };
type AssetDetails = { project_id:string; icon_url?:string; title:string; description:string; body:string; author:string; downloads:number; follows:number; date_created:string; date_modified:string; gallery:string[]; game_versions:string[]; license:string };
type AssetVersion = { version_id:string; name:string; game_versions:string[]; loaders:string[]; version_type:string; date_published:string; downloads:number; changelog:string };
type Progress = { stage: string; done: number; total: number };
type Modal = null | "diagnostics" | "rename" | "duplicate" | "create" | "settings" | "share" | "linkimport" | "missingmods" | "modpacklink" | "modpackpreview" | "modpackdetails" | "assetdetails" | "modpackinstall" | "skinsinstall" | "importchoice";
type MainView = "dashboard" | "multiplayer" | "home" | "worlds" | "snapshots" | "modrinth" | "mods" | "shaders" | "shaderpacks" | "resourcepacks" | "resourcepacks-installed" | "modpacks" | "skins";

const ZIP_FILTER = [{ name: "OffGrid збірка", extensions: ["zip"] }];


function renderModpackInline(text: string, references: Record<string, string> = {}): ReactNode[] {
  const expanded = text
    .replace(/!\[([^\]]*)\]\[([^\]]*)\]/g, (_m, label: string, key: string) => {
      const url = references[(key || label).trim().toLowerCase()];
      return url ? `![${label}](${url})` : label;
    })
    .replace(/\[([^\]]+)\]\[([^\]]*)\]/g, (_m, label: string, key: string) => {
      const url = references[(key || label).trim().toLowerCase()];
      return url ? `[${label}](${url})` : label;
    })
    .replace(/\[(\d+)\]/g, (match: string, key: string) => {
      const url = references[key.toLowerCase()];
      return url ? `[${key}](${url})` : match;
    });
  const tokenPattern = /(!\[[^\]]*\]\(https?:\/\/[^)\s]+\)|\[[^\]]+\]\(https?:\/\/[^)\s]+\)|\*\*[\s\S]+?\*\*|~~[\s\S]+?~~|`[^`]+`|\*[^*\n]+\*|_[^_\n]+_)/g;
  const parts: ReactNode[] = [];
  let last = 0;
  for (const match of expanded.matchAll(tokenPattern)) {
    const value = match[0], index = match.index ?? 0;
    if (index > last) parts.push(expanded.slice(last, index));
    if (value.startsWith("![")) {
      const parsed = value.match(/^!\[([^\]]*)\]\((https?:\/\/[^)\s]+)\)$/);
      if (parsed) parts.push(<img className="modpack-description-image" key={`img-${index}`} src={parsed[2]} alt={parsed[1]} loading="lazy" />);
    } else if (value.startsWith("[")) {
      const parsed = value.match(/^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/);
      if (parsed) parts.push(<a key={`link-${index}`} href={parsed[2]} onClick={(event) => { event.preventDefault(); void invoke("open_external_url", { url: parsed[2] }).catch((error) => console.error("Не вдалося відкрити посилання:", error)); }}>{parsed[1]}</a>);
    } else if (value.startsWith("**")) parts.push(<strong key={`bold-${index}`}>{value.slice(2,-2)}</strong>);
    else if (value.startsWith("~~")) parts.push(<del key={`del-${index}`}>{value.slice(2,-2)}</del>);
    else if (value.startsWith("`")) parts.push(<code key={`code-${index}`}>{value.slice(1,-1)}</code>);
    else parts.push(<em key={`em-${index}`}>{value.slice(1,-1)}</em>);
    last = index + value.length;
  }
  if (last < expanded.length) parts.push(expanded.slice(last));
  return parts;
}

function ModpackMarkdown({ source }: { source: string }) {
  const references: Record<string, string> = {};
  // Modrinth descriptions may mix Markdown with a limited set of HTML tags.
  // Convert common formatting to Markdown instead of displaying raw markup.
  const normalizedSource = source
    .replace(/<iframe\b[^>]*src=["']([^"']+)["'][^>]*>[\s\S]*?<\/iframe>/gi, (_m, url: string) => `\n[Відкрити відео](${url})\n`)
    .replace(/<img\b[^>]*src=["']([^"']+)["'][^>]*alt=["']([^"']*)["'][^>]*\/?\s*>/gi, (_m, url: string, alt: string) => `\n![${alt}](${url})\n`)
    .replace(/<img\b[^>]*alt=["']([^"']*)["'][^>]*src=["']([^"']+)["'][^>]*\/?\s*>/gi, (_m, alt: string, url: string) => `\n![${alt}](${url})\n`)
    .replace(/<a\b[^>]*href=["']([^"']+)["'][^>]*>([\s\S]*?)<\/a>/gi, (_m, url: string, label: string) => `[${label.replace(/<[^>]+>/g, "").trim() || url}](${url})`)
    .replace(/<br\s*\/?\s*>/gi, "\n")
    .replace(/<\/?(?:center|div|span|p)\b[^>]*>/gi, "\n")
    .replace(/<h([1-6])\b[^>]*>([\s\S]*?)<\/h\1>/gi, (_m, level: string, text: string) => `\n${"#".repeat(Number(level))} ${text.replace(/<[^>]+>/g, "").trim()}\n`)
    .replace(/<(strong|b)\b[^>]*>([\s\S]*?)<\/\1>/gi, "**$2**")
    .replace(/<(em|i)\b[^>]*>([\s\S]*?)<\/\1>/gi, "*$2*")
    .replace(/<li\b[^>]*>/gi, "\n- ").replace(/<\/li>/gi, "\n")
    .replace(/<\/?(?:ul|ol)\b[^>]*>/gi, "\n")
    .replace(/<hr\b[^>]*\/?\s*>/gi, "\n---\n")
    .replace(/<[^>]+>/g, "")
    .replace(/&nbsp;/gi, " ").replace(/&amp;/gi, "&").replace(/&lt;/gi, "<").replace(/&gt;/gi, ">").replace(/&quot;/gi, '"').replace(/&#39;/gi, "'");
  const contentLines = normalizedSource.replace(/\r/g, "").split("\n").filter((line) => {
    const definition = line.trim().match(/^\[([^\]]+)\]:\s*<?(https?:\/\/\S+)>?/);
    if (!definition) return true;
    references[definition[1].trim().toLowerCase()] = definition[2].replace(/[)>]+$/, "");
    return false;
  });
  const blocks: ReactNode[] = [];
  let paragraph: string[] = [], list: string[] = [], ordered = false;
  const flushParagraph = () => {
    if (paragraph.length) {
      blocks.push(<p key={`p-${blocks.length}`}>{paragraph.map((line, i) => <React.Fragment key={i}>{i > 0 && " "}{renderModpackInline(line, references)}</React.Fragment>)}</p>);
      paragraph = [];
    }
  };
  const flushList = () => {
    if (list.length) {
      const ListTag = ordered ? "ol" : "ul";
      blocks.push(<ListTag key={`list-${blocks.length}`}>{list.map((line, i) => <li key={i}>{renderModpackInline(line, references)}</li>)}</ListTag>);
      list = [];
    }
  };
  contentLines.forEach((line, index) => {
    const trimmed = line.trim();
    if (!trimmed) { flushParagraph(); flushList(); return; }
    if (/^<\/?(?:details|summary)\b/i.test(trimmed)) return;
    const heading = trimmed.match(/^(#{1,6})\s+(.+)$/);
    if (heading) {
      flushParagraph(); flushList();
      const level = heading[1].length;
      blocks.push(level <= 2 ? <h2 key={`h-${index}`}>{renderModpackInline(heading[2], references)}</h2> : level === 3 ? <h3 key={`h-${index}`}>{renderModpackInline(heading[2], references)}</h3> : <h4 key={`h-${index}`}>{renderModpackInline(heading[2], references)}</h4>);
      return;
    }
    const listMatch = trimmed.match(/^([-*+]|\d+[.)])\s+(.+)$/);
    if (listMatch) {
      flushParagraph();
      const nextOrdered = /^\d/.test(listMatch[1]);
      if (list.length && nextOrdered !== ordered) flushList();
      ordered = nextOrdered; list.push(listMatch[2]); return;
    }
    flushList();
    if (trimmed.startsWith("> ")) {
      flushParagraph(); blocks.push(<blockquote key={`q-${index}`}>{renderModpackInline(trimmed.slice(2), references)}</blockquote>); return;
    }
    if (/^---+$/.test(trimmed)) { flushParagraph(); blocks.push(<hr key={`hr-${index}`} />); return; }
    paragraph.push(trimmed);
  });
  flushParagraph(); flushList();
  return <div className="modpack-markdown">{blocks}</div>;
}

function MinecraftSkinViewer({ skin, className = "" }: { skin: string; className?: string }) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const canvas = document.createElement("canvas");
    canvas.setAttribute("aria-label", "Інтерактивна 3D-модель Minecraft");
    host.replaceChildren(canvas);
    const viewer = new SkinViewer({
      canvas,
      width: Math.max(className.includes("sidebar") ? 150 : 220, host.clientWidth || 260),
      height: Math.max(className.includes("sidebar") ? 170 : 250, host.clientHeight || 300),
      skin: skin || "https://mc-heads.net/skin/Steve",
    });
    viewer.controls.enableRotate = true;
    viewer.controls.enableZoom = true;
    viewer.controls.enablePan = false;
    const resize = () => {
      if (!host.isConnected) return;
      viewer.setSize(Math.max(className.includes("sidebar") ? 150 : 220, host.clientWidth || 260), Math.max(className.includes("sidebar") ? 170 : 250, host.clientHeight || 300));
    };
    const observer = new ResizeObserver(resize);
    observer.observe(host);
    return () => {
      observer.disconnect();
      viewer.dispose();
      host.replaceChildren();
    };
  }, [skin]);
  return <div className={`minecraft-viewer ${className}`} ref={hostRef}><span className="viewer-hint">Перетягуй мишкою, щоб обертати</span></div>;
}

export default function App() {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [selected, setSelected] = useState("");
  const [nick, setNick] = useState("Player");
  const [ram, setRam] = useState(4);
  const [javaRuntimes, setJavaRuntimes] = useState<JavaRuntime[]>([]);
  const [javaBusy, setJavaBusy] = useState(false);
  const [windowWidth, setWindowWidth] = useState(1160);
  const [windowHeight, setWindowHeight] = useState(780);
  const [fullscreen, setFullscreen] = useState(false);
  const [minimizeToTray, setMinimizeToTray] = useState(true);
  const [askBeforeSkinMod, setAskBeforeSkinMod] = useState(true);
  const [autoInstallSkinMod, setAutoInstallSkinMod] = useState(false);
  const [skinPromptInstanceId, setSkinPromptInstanceId] = useState("");
  const [fov, setFov] = useState(70);
  const [sensitivity, setSensitivity] = useState(0.5);
  const [gameLanguage, setGameLanguage] = useState("en_us");
  const [shareUrl, setShareUrl] = useState("");
  const [shareImportUrl, setShareImportUrl] = useState("");
  const [missingImportedMods, setMissingImportedMods] = useState<string[]>([]);
  const [missingModsInstanceId, setMissingModsInstanceId] = useState("");
  const [missingModsInstanceName, setMissingModsInstanceName] = useState("");
  const [importedModsCount, setImportedModsCount] = useState(0);
  const [consoleLog, setConsoleLog] = useState("");
  const [diagnostics, setDiagnostics] = useState<InstanceDiagnostics | null>(null);
  const [diagnosticsBusy, setDiagnosticsBusy] = useState(false);
  const [diagnosticsTab, setDiagnosticsTab] = useState<"crash" | "log">("crash");
  const [diagnosticsBuildName, setDiagnosticsBuildName] = useState("");
  const [diagnosticsInstanceId, setDiagnosticsInstanceId] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [running, setRunning] = useState<string[]>([]);
  const [notice, setNotice] = useState("");
  const [modal, setModal] = useState<Modal>(null);

  const [newName, setNewName] = useState("");
  const [buildNameInput, setBuildNameInput] = useState("");
  const [newLoader, setNewLoader] = useState("Vanilla");
  const [versions, setVersions] = useState<string[]>([]);
  const [newVersion, setNewVersion] = useState("");
  const [includeSaves, setIncludeSaves] = useState(false);
  const [view, setView] = useState<MainView>("dashboard");
  const [dashboardPacks, setDashboardPacks] = useState<ModpackHit[]>([]);
  const [dashboardPacksLoading, setDashboardPacksLoading] = useState(false);
  const [skinImage, setSkinImage] = useState(() => localStorage.getItem("offgrid.skin.image") || "");
  const [skinLabel, setSkinLabel] = useState(() => localStorage.getItem("offgrid.skin.label") || "");
  const [skinSystemEnabled, setSkinSystemEnabled] = useState(() => localStorage.getItem("offgrid.skin.enabled") !== "false");
  const [skinSearchNick, setSkinSearchNick] = useState("");
  const [skinSearchPreview, setSkinSearchPreview] = useState("");
  const [skinSearchLoading, setSkinSearchLoading] = useState(false);
  const [modQuery, setModQuery] = useState("");
  const [modResults, setModResults] = useState<ModHit[]>([]);
  const [modLoading, setModLoading] = useState(false);
  const [modSort, setModSort] = useState("relevance");
  const [modOffset, setModOffset] = useState(0);
  const [localMods, setLocalMods] = useState<LocalMod[]>([]);
  const [localModQuery, setLocalModQuery] = useState("");
  const [localModFilter, setLocalModFilter] = useState("all");
  const [modUpdates, setModUpdates] = useState<ModUpdate[]>([]);
  const [checkingModUpdates, setCheckingModUpdates] = useState(false);
  const [updatingModIds, setUpdatingModIds] = useState<string[]>([]);
  const [dependencyIssues, setDependencyIssues] = useState<DependencyIssue[]>([]);
  const [checkingDependencies, setCheckingDependencies] = useState(false);
  const [shaderQuery, setShaderQuery] = useState("");
  const [shaderResults, setShaderResults] = useState<ModHit[]>([]);
  const [shaderSort, setShaderSort] = useState("relevance");
  const [shaderOffset, setShaderOffset] = useState(0);
  const [shaderLoading, setShaderLoading] = useState(false);
  const [localShaders, setLocalShaders] = useState<LocalMod[]>([]);
  const [localShaderQuery, setLocalShaderQuery] = useState("");
  const [resourceQuery, setResourceQuery] = useState("");
  const [resourceResults, setResourceResults] = useState<ModHit[]>([]);
  const [resourceSort, setResourceSort] = useState("relevance");
  const [resourceOffset, setResourceOffset] = useState(0);
  const [resourceLoading, setResourceLoading] = useState(false);
  const [localResourcepacks, setLocalResourcepacks] = useState<LocalMod[]>([]);
  const [localResourcepackQuery, setLocalResourcepackQuery] = useState("");
  const [worlds, setWorlds] = useState<WorldInfo[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotInfo[]>([]);
  const [snapshotBusy, setSnapshotBusy] = useState(false);
  const [zeroTierStatus, setZeroTierStatus] = useState<ZeroTierStatus | null>(null);
  const zeroTierRefreshInFlight = useRef(false);
  const [zeroTierNetworkId, setZeroTierNetworkId] = useState("");
  const [zeroTierBusy, setZeroTierBusy] = useState(false);
  const [zeroTierPeerAddress, setZeroTierPeerAddress] = useState("");
  const [zeroTierPeerPort, setZeroTierPeerPort] = useState("25565");
  const [zeroTierHistory, setZeroTierHistory] = useState<string[]>(() => { try { const v = JSON.parse(localStorage.getItem("offgrid.zerotier.history") || "[]"); return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string").slice(0, 10) : []; } catch { return []; } });
  const [testVersions, setTestVersions] = useState<string[]>([]);
  const [worldQuery, setWorldQuery] = useState("");
  const [worldBusy, setWorldBusy] = useState(false);
  const [playerProfiles, setPlayerProfiles] = useState<string[]>(() => { try { const parsed = JSON.parse(localStorage.getItem("offgrid.player-profiles") || "[]"); return Array.isArray(parsed) ? parsed.filter((value): value is string => typeof value === "string") : []; } catch { return []; } });
  const [profileToAdd, setProfileToAdd] = useState("");
  type PlayerProfileData = { skinImage: string; skinLabel: string; memory: number; favoriteBuildId: string };
  const [profileData, setProfileData] = useState<Record<string, PlayerProfileData>>(() => {
    try { const value = JSON.parse(localStorage.getItem("offgrid.profile-data") || "{}"); return value && typeof value === "object" ? value : {}; } catch { return {}; }
  });
  const [settingsTab, setSettingsTab] = useState<"profiles" | "minecraft" | "java" | "interface" | "skins" | "zerotier" | "maintenance">("profiles");
  const [instanceQuery, setInstanceQuery] = useState("");
  const [instanceSort, setInstanceSort] = useState("recent");
  const [recentBuildIds, setRecentBuildIds] = useState<string[]>(() => { try { return JSON.parse(localStorage.getItem("offgrid.recent-builds") || "[]"); } catch { return []; } });
  const [favoriteBuildIds, setFavoriteBuildIds] = useState<string[]>(() => { try { const value = JSON.parse(localStorage.getItem("offgrid.favorite-builds") || "[]"); return Array.isArray(value) ? value.filter((id): id is string => typeof id === "string") : []; } catch { return []; } });
  const [modpackQuery, setModpackQuery] = useState("");
  const [modpackVersion, setModpackVersion] = useState("");
  const [modpackLoader, setModpackLoader] = useState("");
  const [modpackCategory, setModpackCategory] = useState("");
  const [modpackSort, setModpackSort] = useState("downloads");
  const [modpackResults, setModpackResults] = useState<ModpackHit[]>([]);
  const [modpackLoading, setModpackLoading] = useState(false);
  const [modpackOffset, setModpackOffset] = useState(0);
  const [gameVersions, setGameVersions] = useState<string[]>([]);
  const [modpackLink, setModpackLink] = useState("");
  const [pendingModpack, setPendingModpack] = useState<ModpackDetails | null>(null);
  const [pendingModpackProject, setPendingModpackProject] = useState<ModpackHit | null>(null);
  const [modpackDetailTab, setModpackDetailTab] = useState<"description" | "mods" | "versions" | "gallery">("description");
  const [modpackDetailVersions, setModpackDetailVersions] = useState<ModpackVersionHit[]>([]);
  const [modpackDetailVersionId, setModpackDetailVersionId] = useState("");
  const [modpackDetailLoading, setModpackDetailLoading] = useState(false);
  const [modpackDetailModQuery, setModpackDetailModQuery] = useState("");
  const [modpackLightboxIndex, setModpackLightboxIndex] = useState<number | null>(null);
  const [modpackLightboxZoom, setModpackLightboxZoom] = useState(1);
  const [modpackLightboxPan, setModpackLightboxPan] = useState({ x: 0, y: 0 });
  const [modpackLightboxDragging, setModpackLightboxDragging] = useState(false);
  const [assetDetails, setAssetDetails] = useState<AssetDetails | null>(null);
  const [assetVersions, setAssetVersions] = useState<AssetVersion[]>([]);
  const [assetType, setAssetType] = useState<"shader" | "resourcepack">("shader");
  const [assetTab, setAssetTab] = useState<"description" | "versions" | "gallery">("description");
  const [assetSelectedVersion, setAssetSelectedVersion] = useState("");
  const [assetLoading, setAssetLoading] = useState(false);
  const [assetGalleryIndex, setAssetGalleryIndex] = useState<number | null>(null);
  const modpackLightboxDragStart = useRef({ x: 0, y: 0, panX: 0, panY: 0 });

  useEffect(() => {
    setModpackLightboxZoom(1);
    setModpackLightboxPan({ x: 0, y: 0 });
    setModpackLightboxDragging(false);
  }, [modpackLightboxIndex]);
  useEffect(() => {
    if (modpackLightboxIndex === null || !pendingModpack?.gallery?.length) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setModpackLightboxIndex(null);
      if (event.key === "ArrowLeft") setModpackLightboxIndex(current => current === null ? null : (current - 1 + pendingModpack.gallery.length) % pendingModpack.gallery.length);
      if (event.key === "ArrowRight") setModpackLightboxIndex(current => current === null ? null : (current + 1) % pendingModpack.gallery.length);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [modpackLightboxIndex, pendingModpack]);
  const [installMcVersion, setInstallMcVersion] = useState("");
  const [installLoader, setInstallLoader] = useState("");
  const [installVersionId, setInstallVersionId] = useState("");
  const [installVersions, setInstallVersions] = useState<ModpackVersionHit[]>([]);
  const [installVersionsLoading, setInstallVersionsLoading] = useState(false);
  const modpackSearchToken = useRef(0);
  const shaderSearchToken = useRef(0);
  const resourceSearchToken = useRef(0);
  const modSearchToken = useRef(0);
  const detailScrollRef = useRef<HTMLElement | null>(null);
  const modResultsScrollRef = useRef<HTMLDivElement | null>(null);

  const active = useMemo(() => instances.find((x) => x.id === selected) ?? instances[0], [instances, selected]);
  const favoriteBuilds = useMemo(() => favoriteBuildIds.map(id => instances.find(item => item.id === id)).filter((item): item is Instance => !!item), [favoriteBuildIds, instances]);
  const dashboardStats = useMemo(() => ({ total: instances.length, installed: instances.filter(item => item.installed).length, mods: instances.reduce((sum, item) => sum + item.mods, 0) }), [instances]);
  const toggleFavoriteBuild = (id: string) => setFavoriteBuildIds(current => { const next = current.includes(id) ? current.filter(item => item !== id) : [id, ...current]; localStorage.setItem("offgrid.favorite-builds", JSON.stringify(next)); return next; });
  const sortedInstances = useMemo(() => {
    const q = instanceQuery.trim().toLocaleLowerCase();
    const list = instances.filter(x => !q || `${x.name} ${x.version} ${x.loader}`.toLocaleLowerCase().includes(q));
    return list.sort((a,b) => instanceSort === "name" ? a.name.localeCompare(b.name, "uk") : instanceSort === "version" ? b.version.localeCompare(a.version) : instanceSort === "loader" ? a.loader.localeCompare(b.loader) : (recentBuildIds.includes(a.id) ? recentBuildIds.indexOf(a.id) : 9999) - (recentBuildIds.includes(b.id) ? recentBuildIds.indexOf(b.id) : 9999));
  }, [instances, instanceQuery, instanceSort, recentBuildIds]);
  const filteredLocalMods = useMemo(() => {
    const q = localModQuery.trim().toLocaleLowerCase();
    return localMods.filter((mod) => {
      const matchesQuery = !q || mod.filename.toLocaleLowerCase().includes(q);
      const matchesFilter = localModFilter === "all" || (localModFilter === "enabled" ? mod.enabled : !mod.enabled);
      return matchesQuery && matchesFilter;
    });
  }, [localMods, localModQuery, localModFilter]);
  const filteredLocalShaders = useMemo(() => {
    const q = localShaderQuery.trim().toLocaleLowerCase();
    return localShaders.filter(item => !q || item.filename.toLocaleLowerCase().includes(q));
  }, [localShaders, localShaderQuery]);
  const filteredLocalResourcepacks = useMemo(() => {
    const q = localResourcepackQuery.trim().toLocaleLowerCase();
    return localResourcepacks.filter(item => !q || item.filename.toLocaleLowerCase().includes(q));
  }, [localResourcepacks, localResourcepackQuery]);
  const filteredWorlds = useMemo(() => { const q = worldQuery.trim().toLocaleLowerCase(); return worlds.filter(w => !q || w.name.toLocaleLowerCase().includes(q)); }, [worlds, worldQuery]);
  useEffect(() => { localStorage.setItem("offgrid.player-profiles", JSON.stringify(playerProfiles)); }, [playerProfiles]);
  useEffect(() => { localStorage.setItem("offgrid.profile-data", JSON.stringify(profileData)); }, [profileData]);
  const updateActiveProfile = (patch: Partial<PlayerProfileData>) => {
    setProfileData(current => ({ ...current, [nick]: { skinImage: current[nick]?.skinImage ?? skinImage, skinLabel: current[nick]?.skinLabel ?? skinLabel, memory: current[nick]?.memory ?? ram, favoriteBuildId: current[nick]?.favoriteBuildId ?? "", ...patch } }));
  };
  const isRunning = !!active && running.includes(active.id);

  useEffect(() => {
    modSearchToken.current += 1;
    setModResults([]);
    setModQuery("");
    setModLoading(false);
    setModOffset(0);
    setLocalMods([]);
    setLocalModQuery("");
    setLocalModFilter("all");
    shaderSearchToken.current += 1;
    setShaderResults([]);
    setShaderQuery("");
    setShaderOffset(0);
    setLocalShaders([]);
    setLocalShaderQuery("");
    setLocalResourcepackQuery("");
    setWorlds([]);
    setWorldQuery("");
  }, [active?.id]);
  const isBusy = busy !== null;
  const openModpackLink = useCallback(async (raw: string) => {
    try {
      const url = new URL(raw);
      if (url.protocol !== "offgrid:") return;
      if (url.hostname === "import") {
        setShareImportUrl(raw);
        setModal("linkimport");
        await getCurrentWindow().show();
        await getCurrentWindow().setFocus();
        return;
      }
      if (url.hostname !== "modpack") return;
      const parts = url.pathname.split("/").filter(Boolean);
      if (parts.length !== 2) throw new Error("Посилання на збірку має неправильний формат.");
      const details = await invoke<ModpackDetails>("get_modpack_details", { projectId: parts[0], versionId: parts[1] });
      setPendingModpack(details);
      setModal("modpackpreview");
      setView("modpacks");
      await getCurrentWindow().show();
      await getCurrentWindow().setFocus();
    } catch (e) { setNotice(`Не вдалося відкрити посилання на збірку: ${String(e)}`); }
  }, []);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrent().then((urls) => { if (urls?.length) void openModpackLink(urls[0]); }).catch(() => {});
    onOpenUrl((urls) => { if (urls?.length) void openModpackLink(urls[0]); }).then((off) => { unlisten = off; }).catch(() => {});
    return () => { unlisten?.(); };
  }, [openModpackLink]);

  const refresh = useCallback(async (pick?: string) => {
    const items = await invoke<Instance[]>("list_instances");
    setInstances(items);
    setSelected((cur) => pick ?? (items.some((x) => x.id === cur) ? cur : items[0]?.id ?? ""));
    return items;
  }, []);

  useEffect(() => {
    invoke<Settings>("get_settings")
      .then((s) => {
        setNick(s.nickname);
        setPlayerProfiles((current) => current.includes(s.nickname) ? current : [...current, s.nickname]);
        setRam(s.memory);
        setProfileData(current => current[s.nickname] ? current : ({ ...current, [s.nickname]: { skinImage: localStorage.getItem("offgrid.skin.image") || "", skinLabel: localStorage.getItem("offgrid.skin.label") || "", memory: s.memory, favoriteBuildId: "" } }));
        setWindowWidth(Math.max(1160, s.window_width ?? 1160));
        setWindowHeight(Math.max(780, s.window_height ?? 780));
        setFullscreen(s.fullscreen ?? false);
        setMinimizeToTray(s.minimize_to_tray ?? true);
        setAskBeforeSkinMod(s.ask_before_skin_mod ?? true);
        setAutoInstallSkinMod(s.auto_install_skin_mod ?? false);
      })
      .catch(() => {});
    refresh().catch((e) => setNotice(String(e)));
  }, [refresh]);

  useEffect(() => {
    if (!active) { setConsoleLog(""); return; }
    let alive = true;
    const read = () => invoke<string>("read_instance_log", { id: active.id }).then(v => { if (alive) setConsoleLog(v.slice(-900)); }).catch(() => {});
    void read();
    const timer = window.setInterval(read, 1800);
    return () => { alive = false; window.clearInterval(timer); };
  }, [active?.id]);

  // Progress from the downloader and "game closed" notifications.
  useEffect(() => {
    const subs: Promise<() => void>[] = [
      listen<Progress>("install-progress", (e) => setProgress(e.payload)),
      listen<{ id: string; code: number | null }>("game-exit", (e) => {
        setRunning((r) => r.filter((x) => x !== e.payload.id));
        const code = e.payload.code;
        if (code !== null && code !== 0) {
          const exitedBuild = instances.find((item) => item.id === e.payload.id);
          setNotice(`Minecraft аварійно завершив роботу${code !== null ? ` (код ${code})` : ""}. Відкриваю діагностику…`);
          void openDiagnosticsFor(e.payload.id, exitedBuild?.name || "Збірка Minecraft");
        }
      }),
    ];
    return () => {
      subs.forEach((p) => p.then((off) => off()).catch(() => {}));
    };
  }, [instances]);

  const saveSettings = async () => {
    try {
      const s = await invoke<Settings>("save_settings", { nickname: nick, memory: ram });
      setNick(s.nickname);
      setPlayerProfiles((current) => current.includes(s.nickname) ? current : [...current, s.nickname]);
      setProfileData(current => ({ ...current, [s.nickname]: { skinImage, skinLabel, memory: ram, favoriteBuildId: current[s.nickname]?.favoriteBuildId || "" } }));
      return true;
    } catch (e) {
      setNotice(String(e));
      return false;
    }
  };

  const refreshJavaRuntimes = async () => {
    setJavaBusy(true);
    try {
      const runtimes = await invoke<JavaRuntime[]>("get_java_runtimes");
      setJavaRuntimes(runtimes);
      setNotice("Перевірку Java завершено.");
    } catch (e) {
      setNotice(`Не вдалося перевірити Java: ${String(e)}`);
    } finally {
      setJavaBusy(false);
    }
  };

  const download = async (id: string) => {
    setBusy(id);
    setProgress(null);
    setNotice("Завантажую файли гри…");
    try {
      setNotice(await invoke<string>("install_instance", { id }));
      return true;
    } catch (e) {
      setNotice(String(e));
      return false;
    } finally {
      setBusy(null);
      setProgress(null);
      refresh().catch(() => {});
    }
  };

  const launchSelected = async (installSkinMod: boolean) => {
    const targetId = skinPromptInstanceId || active?.id;
    if (!targetId || !active || isBusy || isRunning) return;
    setModal(null);
    setBusy(targetId);
    try {
      if (installSkinMod) {
        setNotice("Встановлюю CustomSkinLoader для цієї збірки…");
        try {
          await invoke<string>("install_modrinth_project", { id: targetId, projectId: "customskinloader" });
          setNotice("CustomSkinLoader встановлено. Запускаю Minecraft…");
        } catch (e) {
          setNotice(`Не вдалося встановити CustomSkinLoader: ${String(e)}. Запускаю гру без синхронізації скінів.`);
        }
      } else {
        setNotice("Запускаю Minecraft без додаткового моду скінів…");
      }
      if (skinSystemEnabled && skinImage) {
        try {
          const skinResult = await invoke<string>("apply_local_skin", {
            id: targetId,
            nickname: nick,
            pngDataUrl: skinImage,
          });
          setNotice(`${skinResult} Запускаю Minecraft…`);
        } catch (skinError) {
          setNotice(`Не вдалося підготувати локальний скін: ${String(skinError)}. Продовжую запуск гри…`);
        }
      }
      await invoke("launch_instance", { id: targetId });
      setRecentBuildIds(current => { const next = [targetId, ...current.filter(x => x !== targetId)].slice(0, 8); localStorage.setItem("offgrid.recent-builds", JSON.stringify(next)); return next; });
      setRunning((r) => [...r, targetId]);
      const prefs = await invoke<Settings>("get_settings");
      if (prefs.minimize_to_tray) await getCurrentWindow().hide();
      setNotice("Minecraft запускається…");
    } catch (e) {
      setNotice(String(e));
    } finally {
      setBusy(null);
      setSkinPromptInstanceId("");
      await refresh(targetId).catch(() => {});
    }
  };

  const play = async () => {
    if (!active || isBusy || isRunning) return;
    if (!(await saveSettings())) return;
    if (!active.installed && !(await download(active.id))) return;
    if (!skinSystemEnabled) {
      setSkinPromptInstanceId(active.id);
      await launchSelected(false);
      return;
    }
    if (active.loader === "Vanilla") {
      setNotice("Синхронізація скінів потребує Fabric, Forge або NeoForge.");
      await launchSelected(false);
      return;
    }
    try {
      const mods = await invoke<LocalMod[]>("list_instance_mods", { id: active.id });
      const hasSkinMod = mods.some(m => /customskinloader/i.test(m.filename) && m.enabled);
      if (hasSkinMod) {
        setSkinPromptInstanceId(active.id);
        await launchSelected(false);
        return;
      }
      const prefs = await invoke<Settings>("get_settings");
      if (prefs.auto_install_skin_mod) {
        setSkinPromptInstanceId(active.id);
        await launchSelected(true);
      } else if (prefs.ask_before_skin_mod) {
        setSkinPromptInstanceId(active.id);
        setModal("skinsinstall");
      } else {
        setSkinPromptInstanceId(active.id);
        await launchSelected(false);
      }
    } catch (e) {
      setNotice(`Не вдалося перевірити моди скінів: ${String(e)}`);
      setSkinPromptInstanceId(active.id);
      await launchSelected(false);
    }
  };

  const applySkinImage = async (image: string, label: string) => {
    try {
      let pngDataUrl = image;
      if (/^https?:\/\//i.test(image)) {
        const response = await fetch(image);
        if (!response.ok) throw new Error("Не вдалося завантажити знайдений скін.");
        const blob = await response.blob();
        if (blob.type !== "image/png") throw new Error("Сервіс повернув файл не у форматі PNG.");
        pngDataUrl = await new Promise<string>((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result || ""));
          reader.onerror = () => reject(new Error("Не вдалося прочитати PNG."));
          reader.readAsDataURL(blob);
        });
      }
      localStorage.setItem("offgrid.skin.image", pngDataUrl);
      localStorage.setItem("offgrid.skin.label", label);
      setSkinImage(pngDataUrl); setSkinLabel(label);
      setProfileData(current => ({ ...current, [nick]: { skinImage: pngDataUrl, skinLabel: label, memory: ram, favoriteBuildId: current[nick]?.favoriteBuildId || "" } }));
      setNotice("Скін збережено локально. Під час запуску він буде скопійований у вибрану збірку.");
    } catch (e) {
      setNotice(`Не вдалося зберегти скін: ${String(e)}. Якщо це великий PNG, зменш його розмір.`);
    }
  };

  const importSkinPng = (file?: File) => {
    if (!file) return;
    if (!/\.png$/i.test(file.name) && file.type !== "image/png") { setNotice("Потрібен файл PNG."); return; }
    if (file.size > 2 * 1024 * 1024) { setNotice("Файл завеликий. Максимальний розмір — 2 МБ."); return; }
    const reader = new FileReader();
    reader.onload = () => {
      const data = String(reader.result || ""); const image = new Image();
      image.onload = () => {
        if (image.width !== 64 || ![64, 32].includes(image.height)) { setNotice("Потрібен PNG 64×64 (сучасний) або 64×32 (класичний) формат."); return; }
        applySkinImage(data, file.name); setSkinSearchPreview("");
      };
      image.onerror = () => setNotice("Не вдалося прочитати PNG."); image.src = data;
    };
    reader.onerror = () => setNotice("Не вдалося відкрити файл."); reader.readAsDataURL(file);
  };

  const searchSkinByNick = async () => {
    const name = skinSearchNick.trim();
    if (!/^[A-Za-z0-9_]{1,16}$/.test(name)) { setNotice("Введи коректний Minecraft-нік (до 16 символів)."); return; }
    setSkinSearchLoading(true);
    const url = `https://mc-heads.net/skin/${encodeURIComponent(name)}`;
    const probe = new Image();
    probe.onload = () => { setSkinSearchPreview(url); setSkinSearchLoading(false); };
    probe.onerror = () => { setNotice("Не вдалося знайти скін для цього ніку."); setSkinSearchLoading(false); };
    probe.src = url;
  };

  const openCreate = async () => {
    setModal("create");
    if (versions.length) return;
    try {
      const list = await invoke<string[]>("list_game_versions");
      setVersions(list);
      setNewVersion(list[0] ?? "");
    } catch (e) {
      setNotice(String(e));
    }
  };

  const create = async () => {
    try {
      const item = await invoke<Instance>("create_instance", { name: newName, version: newVersion, loader: newLoader });
      await refresh(item.id);
      setModal(null);
      setNewName("");
      void download(item.id);
    } catch (e) {
      setNotice(String(e));
    }
  };

  const importFrom = async (source: string) => {
    if (isBusy) return;
    try {
      setNotice("Імпортую збірку…");
      const item = await invoke<Instance>("import_pack", { source });
      await refresh(item.id);
      void download(item.id);
    } catch (e) {
      setNotice(String(e));
    }
  };
  const importRef = useRef(importFrom);
  importRef.current = importFrom;

  const minimizeToSystemTray = async () => {
    try {
      await getCurrentWindow().hide();
      setNotice("OffGrid працює у системному треї. Натисни його іконку, щоб відкрити лаунчер.");
    } catch (e) {
      setNotice(`Не вдалося згорнути в трей: ${String(e)}`);
    }
  };

  const pickImport = async () => {
    const f = await open({ title: "Імпорт збірки", multiple: false, filters: ZIP_FILTER });
    if (typeof f === "string") void importFrom(f);
  };

  // Drop a pack ZIP onto the window to import it.
  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "drop") {
        const zip = event.payload.paths.find((p) => p.toLowerCase().endsWith(".zip"));
        if (zip) void importRef.current(zip);
      }
    });
    return () => {
      off.then((f) => f()).catch(() => {});
    };
  }, []);

  const share = async () => {
    if (!active) return;
    const safe = active.name.replace(/[^a-zA-Z0-9_-]+/g, "-").replace(/^-+|-+$/g, "") || "build";
    const target = await save({ title: "Зберегти збірку", defaultPath: `${safe}.offgrid.zip`, filters: ZIP_FILTER });
    if (!target) return;
    setModal(null);
    setNotice("Архівую збірку…");
    try {
      setNotice(await invoke<string>("export_pack", { id: active.id, destination: target, includeSaves }));
    } catch (e) {
      setNotice(String(e));
    }
  };

  const createShareLink = async () => {
    if (!active) return;
    setNotice("Формую зашифроване посилання…");
    try {
      const manifest = await invoke<string>("build_share_manifest", { id: active.id });
      const key = crypto.getRandomValues(new Uint8Array(32));
      const iv = crypto.getRandomValues(new Uint8Array(12));
      const cryptoKey = await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["encrypt"]);
      const encrypted = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, cryptoKey, new TextEncoder().encode(manifest));
      const toB64 = (bytes: Uint8Array) => {
        let binary = ""; bytes.forEach((b) => binary += String.fromCharCode(b));
        return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
      };
      setShareUrl(`offgrid://import/#${toB64(iv)}.${toB64(new Uint8Array(encrypted))}.${toB64(key)}`);
      setNotice("Зашифроване посилання створено.");
    } catch (e) { setNotice(String(e)); }
  };

  const importShareLink = async () => {
    if (!shareImportUrl.trim()) return;
    try {
      const payload = shareImportUrl.trim().split("#").pop()!;
      const [ivPart, cipherPart, keyPart] = payload.split(".");
      if (!ivPart || !cipherPart || !keyPart) throw new Error("Некоректне посилання OffGrid.");
      const fromB64 = (value: string) => {
        const normalized = value.replace(/-/g, "+").replace(/_/g, "/");
        const binary = atob(normalized + "=".repeat((4 - normalized.length % 4) % 4));
        return Uint8Array.from(binary, c => c.charCodeAt(0));
      };
      const cryptoKey = await crypto.subtle.importKey("raw", fromB64(keyPart), "AES-GCM", false, ["decrypt"]);
      const clear = await crypto.subtle.decrypt({ name: "AES-GCM", iv: fromB64(ivPart) }, cryptoKey, fromB64(cipherPart));
      const manifest = new TextDecoder().decode(clear);
      setNotice("Розшифровано. Завантажую моди з Modrinth…");
      const result = await invoke<string>("import_share_manifest", { manifest });
      const imported = JSON.parse(result) as { instance_id: string; instance_name: string; downloaded: number; missing: string[] };
      setModal(null);
      await refresh(imported.instance_id);
      setNotice(`Збірку «${imported.instance_name}» імпортовано. Автоматично встановлено модів: ${imported.downloaded}.`);
      if (imported.missing.length) {
        setMissingImportedMods(imported.missing);
        setMissingModsInstanceId(imported.instance_id);
        setMissingModsInstanceName(imported.instance_name);
        setImportedModsCount(imported.downloaded);
        setModal("missingmods");
      }
      if (imported.instance_id) void download(imported.instance_id);
    } catch (e) { setNotice(`Не вдалося імпортувати посилання: ${String(e)}`); }
  };

  const openBuildNameDialog = (kind: "rename" | "duplicate") => {
    if (!active) return;
    setBuildNameInput(kind === "rename" ? active.name : `${active.name} - копія`);
    setModal(kind);
  };

  const submitBuildName = async () => {
    if (!active || !buildNameInput.trim()) return;
    setBusy(modal === "rename" ? "rename" : "duplicate");
    try {
      const command = modal === "rename" ? "rename_instance" : "duplicate_instance";
      const result = await invoke<Instance>(command, { id: active.id, name: buildNameInput.trim() });
      if (modal === "rename") {
        setInstances((items) => items.map((item) => item.id === result.id ? result : item));
        setNotice("Назву збірки змінено.");
      } else {
        setInstances((items) => [...items, result]);
        setSelected(result.id);
        setView("home");
        setNotice("Копію збірки створено разом із модами, конфігураціями та світами.");
      }
      setModal(null);
    } catch (e) {
      setNotice(`Не вдалося ${modal === "rename" ? "перейменувати" : "скопіювати"} збірку: ${String(e)}`);
    } finally {
      setBusy(null);
    }
  };

  const openDiagnosticsFor = async (instanceId: string, buildName: string) => {
    if (!instanceId) return;
    setDiagnosticsInstanceId(instanceId);
    setDiagnosticsBuildName(buildName || "Збірка Minecraft");
    setModal("diagnostics");
    setDiagnosticsBusy(true);
    setDiagnostics(null);
    try {
      const result = await invoke<InstanceDiagnostics>("get_instance_diagnostics", { id: instanceId });
      setDiagnostics(result);
      setDiagnosticsTab(result.crash_count > 0 ? "crash" : "log");
    } catch (e) {
      setNotice(`Не вдалося зібрати діагностику: ${String(e)}`);
    } finally {
      setDiagnosticsBusy(false);
    }
  };

  const openDiagnostics = async () => {
    if (!active) return;
    await openDiagnosticsFor(active.id, active.name);
  };

  const openSettings = async () => {
    setModal("settings");
    if (active) {
      try {
        const options = await invoke<{fov:number;sensitivity:number;language:string}>("get_game_options", { id: active.id });
        setFov(Math.round(options.fov)); setSensitivity(options.sensitivity); setGameLanguage(options.language);
      } catch { /* defaults remain available */ }
    }
  };

  const saveGameOptions = async () => {
    if (!active) return;
    try {
      await invoke("save_game_options", { id: active.id, fov, sensitivity, language: gameLanguage });
      setNotice("Налаштування Minecraft збережено для цієї збірки.");
    } catch (e) { setNotice(String(e)); }
  };

  const stopMinecraft = async () => {
    try { await invoke("stop_game"); setNotice("Надіслано команду завершення Minecraft…"); }
    catch (e) { setNotice(String(e)); }
  };

  const remove = async () => {
    if (!active) return;
    const ok = await ask(`Видалити «${active.name}» разом із модами та світами? Це не можна скасувати.`, {
      title: "Видалення збірки",
      kind: "warning",
      okLabel: "Видалити",
      cancelLabel: "Скасувати",
    });
    if (!ok) return;
    try {
      await invoke("delete_instance", { id: active.id });
      await refresh();
      setNotice("Збірку видалено.");
    } catch (e) {
      setNotice(String(e));
    }
  };

  const searchModpacks = async (append = false) => {
    const token = ++modpackSearchToken.current;
    const offset = append ? modpackOffset + 30 : 0;
    setModpackLoading(true);
    if (!append) setModpackResults([]);
    try {
      const results = await invoke<ModpackHit[]>("search_modpacks", {
        query: modpackQuery.trim(), gameVersion: modpackVersion, loader: modpackLoader,
        category: modpackCategory, sort: modpackSort, offset
      });
      if (token !== modpackSearchToken.current) return;
      setModpackResults((current) => append ? [...current, ...results] : results);
      setModpackOffset(offset);
    } catch (e) { if (token === modpackSearchToken.current) setNotice(String(e)); }
    finally { if (token === modpackSearchToken.current) setModpackLoading(false); }
  };

  // Головний екран показує п'ять найпопулярніших модпаків з Modrinth.
  useEffect(() => {
    let alive = true;
    setDashboardPacksLoading(true);
    invoke<ModpackHit[]>("search_modpacks", {
      query: "", gameVersion: "", loader: "", category: "", sort: "downloads", offset: 0
    }).then((items) => { if (alive) setDashboardPacks(items.slice(0, 5)); })
      .catch((e) => { if (alive) setNotice(`Не вдалося завантажити популярні збірки: ${String(e)}`); })
      .finally(() => { if (alive) setDashboardPacksLoading(false); });
    return () => { alive = false; };
  }, []);

  const availableInstallMcVersions = Array.from(new Set(installVersions.map(v => v.minecraft_version))).sort((a,b) => b.localeCompare(a, undefined, { numeric: true }));
  const availableInstallLoaders = Array.from(new Set(installVersions
    .filter(v => !installMcVersion || v.minecraft_version === installMcVersion)
    .map(v => v.loader)));
  const matchingInstallVersions = installVersions.filter(v =>
    (!installMcVersion || v.minecraft_version === installMcVersion) &&
    (!installLoader || v.loader === installLoader)
  );
  const loadModpackVersions = async (projectId: string, mc: string, loader: string) => {
    setInstallVersionsLoading(true);
    setInstallVersions([]);
    setInstallVersionId("");
    try {
      const versions = await invoke<ModpackVersionHit[]>("list_modpack_versions", {
        projectId, gameVersion: mc, loader
      });
      setInstallVersions(versions);
      setInstallVersionId(versions[0]?.version_id ?? "");
    } catch (e) { setNotice(`Не вдалося отримати версії збірки: ${String(e)}`); }
    finally { setInstallVersionsLoading(false); }
  };

  const openModpackDetails = async (pack: ModpackHit) => {
    const first = pack.available_versions[0];
    if (!first) return;
    setPendingModpackProject(pack);
    setPendingModpack(null);
    setModpackDetailTab("description");
    setModpackDetailModQuery("");
    setModpackDetailVersionId(first.version_id);
    setModpackDetailLoading(true);
    setModal("modpackdetails");
    try {
      const details = await invoke<ModpackDetails>("get_modpack_details", { projectId: pack.project_id, versionId: first.version_id });
      setPendingModpack(details);
      const versions = await invoke<ModpackVersionHit[]>("list_modpack_versions", { projectId: pack.project_id, gameVersion: "", loader: "" });
      setModpackDetailVersions(versions);
    } catch (e) { setNotice(`Не вдалося завантажити інформацію про збірку: ${String(e)}`); }
    finally { setModpackDetailLoading(false); }
  };

  const selectModpackDetailVersion = async (version: ModpackVersionHit) => {
    if (!pendingModpackProject) return;
    setModpackDetailVersionId(version.version_id);
    setModpackDetailLoading(true);
    try {
      const details = await invoke<ModpackDetails>("get_modpack_details", { projectId: pendingModpackProject.project_id, versionId: version.version_id });
      setPendingModpack(details);
    } catch (e) { setNotice(String(e)); }
    finally { setModpackDetailLoading(false); }
  };

  const openModpackInstall = async (pack: ModpackHit) => {
    if (isBusy) return;
    const requestedMc = modpackVersion;
    const requestedLoader = modpackLoader === "fabric" ? "Fabric" : modpackLoader === "forge" ? "Forge" : modpackLoader === "neoforge" ? "NeoForge" : "";
    const versions = pack.available_versions;
    const firstForRequestedMc = versions.find(v => !requestedMc || v.minecraft_version === requestedMc);
    const effectiveMc = firstForRequestedMc?.minecraft_version ?? versions[0]?.minecraft_version ?? "";
    const firstForRequestedPair = versions.find(v =>
      (!requestedMc || v.minecraft_version === requestedMc) &&
      (!requestedLoader || v.loader === requestedLoader)
    );
    const effectiveLoader = firstForRequestedPair?.loader ??
      versions.find(v => v.minecraft_version === effectiveMc)?.loader ??
      versions[0]?.loader ?? "";
    const initialVersion = versions.find(v =>
      v.minecraft_version === effectiveMc && v.loader === effectiveLoader
    ) ?? versions[0];

    setPendingModpackProject(pack);
    setInstallMcVersion(effectiveMc);
    setInstallLoader(effectiveLoader);
    setInstallVersions(versions);
    setInstallVersionId(initialVersion?.version_id ?? "");
    setModal("modpackinstall");
  };
  const installModpack = async (projectId: string, versionId: string) => {
    if (isBusy) return;
    setBusy("modpack");
    setNotice("Завантажую файли модпака з Modrinth…");
    try {
      const item = await invoke<Instance>("install_modrinth_modpack", { projectId, versionId });
      await refresh(item.id);
      setSelected(item.id);
      setView("home");
      setModal(null);
      setNotice(`Збірку «${item.name}» підготовлено. Встановлюю Minecraft та завантажувач…`);
      await download(item.id);
    } catch (e) { setNotice(`Не вдалося встановити збірку: ${String(e)}`); }
    finally { setBusy(null); }
  };

  const makeModpackLink = (projectId: string, versionId: string) => {
    setModpackLink(`offgrid://modpack/${projectId}/${versionId}`);
    setModal("modpacklink");
  };

  const searchMods = async (append = false) => {
    if (!active || active.loader === "Vanilla") return;
    const token = ++modSearchToken.current;
    const offset = append ? modOffset + 30 : 0;
    setModLoading(true);
    if (!append) setModResults([]);
    try {
      const results = await invoke<ModHit[]>("search_modrinth", {
        id: active.id, query: modQuery.trim(), sort: modSort, offset
      });
      if (token !== modSearchToken.current) return;
      setModResults((current) => append ? [...current, ...results] : results);
      setModOffset(offset);
      if (!results.length && !append) setNotice("Немає модів для цієї версії Minecraft та завантажувача.");
    } catch (e) {
      if (token === modSearchToken.current) setNotice(String(e));
    } finally {
      if (token === modSearchToken.current) setModLoading(false);
    }
  };

  const checkModDependencies = async () => {
    if (!active || checkingDependencies) return;
    setCheckingDependencies(true);
    setDependencyIssues([]);
    try {
      const issues = await invoke<DependencyIssue[]>("check_mod_dependencies", { id: active.id });
      setDependencyIssues(issues);
      setNotice(issues.length ? `Перевірку завершено: знайдено зауважень ${issues.length}.` : "Обов'язкових відсутніх залежностей серед модів Modrinth не знайдено.");
    } catch (error) {
      setNotice(`Не вдалося перевірити залежності: ${String(error)}`);
    } finally {
      setCheckingDependencies(false);
    }
  };

  const updateMod = async (projectId: string) => {
    if (!active || updatingModIds.includes(projectId)) return;
    setUpdatingModIds((current) => [...current, projectId]);
    try {
      const message = await invoke<string>("update_modrinth_project", { id: active.id, projectId });
      setNotice(message);
      await loadLocalMods();
      setModUpdates((current) => current.filter((item) => item.project_id !== projectId));
    } catch (error) {
      setNotice(`Не вдалося оновити мод: ${String(error)}`);
    } finally {
      setUpdatingModIds((current) => current.filter((item) => item !== projectId));
    }
  };

  const updateAllMods = async () => {
    if (!active || updatingModIds.length || !modUpdates.length) return;
    const queue = [...modUpdates];
    for (const item of queue) {
      await updateMod(item.project_id);
    }
    setNotice("Оновлення сумісних модів завершено.");
  };

  const checkModUpdates = async () => {
    if (!active || checkingModUpdates) return;
    setCheckingModUpdates(true);
    setModUpdates([]);
    try {
      const result = await invoke<ModUpdate[]>("check_mod_updates", { id: active.id });
      setModUpdates(result);
      setNotice(result.length
        ? `Знайдено доступних оновлень: ${result.length}. Перевір список нижче.`
        : "Оновлень для модів, встановлених через Modrinth, не знайдено. Моди, додані вручну, не перевіряються.");
    } catch (error) {
      setNotice(`Не вдалося перевірити оновлення: ${String(error)}`);
    } finally {
      setCheckingModUpdates(false);
    }
  };

  const loadLocalMods = async () => {
    if (!active) return;
    try { setLocalMods(await invoke<LocalMod[]>("list_instance_mods", { id: active.id })); }
    catch (e) { setNotice(String(e)); }
  };

  const openAssetDetails = async (projectId: string, type: "shader" | "resourcepack") => {
    setAssetType(type); setAssetDetails(null); setAssetVersions([]); setAssetTab("description"); setAssetSelectedVersion(""); setAssetGalleryIndex(null); setAssetLoading(true); setModal("assetdetails");
    try {
      const [details, versions] = await Promise.all([
        invoke<AssetDetails>("get_modrinth_asset_details", { projectId }),
        invoke<AssetVersion[]>("list_modrinth_asset_versions", { projectId })
      ]);
      setAssetDetails(details); setAssetVersions(versions); setAssetSelectedVersion(versions[0]?.version_id ?? "");
    } catch (e) { setNotice(`Не вдалося завантажити інформацію Modrinth: ${String(e)}`); }
    finally { setAssetLoading(false); }
  };
  const installSelectedAssetVersion = async () => {
    if (!active || !assetDetails || !assetSelectedVersion || isBusy) return;
    setBusy(active.id);
    try {
      setNotice(await invoke<string>("install_modrinth_asset_version", { id: active.id, projectId: assetDetails.project_id, versionId: assetSelectedVersion, assetType }));
      if (assetType === "shader") { await loadLocalShaders(); await searchShaders(); }
      else { await loadLocalResourcepacks(); await searchResourcepacks(); }
    } catch (e) { setNotice(String(e)); }
    finally { setBusy(null); }
  };

  const searchShaders = async (append = false) => {
    if (!active) return;
    const token = ++shaderSearchToken.current;
    const offset = append ? shaderOffset + 30 : 0;
    setShaderLoading(true);
    if (!append) setShaderResults([]);
    try {
      const results = await invoke<ModHit[]>("search_modrinth_shaders", {
        id: active.id, query: shaderQuery.trim(), sort: shaderSort, offset
      });
      if (token !== shaderSearchToken.current) return;
      setShaderResults((current) => append ? [...current, ...results] : results);
      setShaderOffset(offset);
      if (!results.length && !append) setNotice("Шейдерів для цієї версії Minecraft не знайдено.");
    } catch (e) { if (token === shaderSearchToken.current) setNotice(String(e)); }
    finally { if (token === shaderSearchToken.current) setShaderLoading(false); }
  };

  const loadLocalShaders = async () => {
    if (!active) return;
    try { setLocalShaders(await invoke<LocalMod[]>("list_instance_shaders", { id: active.id })); }
    catch (e) { setNotice(String(e)); }
  };

  const installShader = async (projectId: string) => {
    if (!active || isBusy) return;
    setBusy(active.id);
    try {
      setNotice("Завантажую шейдерпак…");
      setNotice(await invoke<string>("install_modrinth_shader", { id: active.id, projectId }));
      await searchShaders();
      await loadLocalShaders();
    } catch (e) { setNotice(String(e)); }
    finally { setBusy(null); }
  };

  const toggleShader = async (shader: LocalMod) => {
    if (!active || isBusy) return;
    try {
      await invoke("set_shader_enabled", { id: active.id, filename: shader.filename, enabled: !shader.enabled });
      await loadLocalShaders();
    } catch (e) { setNotice(String(e)); }
  };

  const deleteShader = async (shader: LocalMod) => {
    if (!active || isBusy) return;
    const ok = await ask(`Видалити шейдерпак ${shader.filename}?`, { title: "Видалення шейдерпака", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" });
    if (!ok) return;
    try {
      await invoke("remove_instance_shader", { id: active.id, filename: shader.filename });
      await loadLocalShaders();
      await searchShaders();
    } catch (e) { setNotice(String(e)); }
  };

  const removeShaderModrinth = async (projectId: string) => {
    if (!active || isBusy) return;
    const ok = await ask("Видалити цей шейдерпак із поточної збірки?", { title: "Видалення шейдерпака", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" });
    if (!ok) return;
    try {
      await invoke("remove_modrinth_shader", { id: active.id, projectId });
      await loadLocalShaders();
      await searchShaders();
    } catch (e) { setNotice(String(e)); }
  };

  const searchResourcepacks = async (append = false) => {
    if (!active) return;
    const token = ++resourceSearchToken.current;
    const offset = append ? resourceOffset + 30 : 0;
    setResourceLoading(true); if (!append) setResourceResults([]);
    try {
      const results = await invoke<ModHit[]>("search_modrinth_resourcepacks", { id: active.id, query: resourceQuery.trim(), sort: resourceSort, offset });
      if (token !== resourceSearchToken.current) return;
      setResourceResults(current => append ? [...current, ...results] : results); setResourceOffset(offset);
      if (!results.length && !append) setNotice("Ресурспаків для цієї версії Minecraft не знайдено.");
    } catch (e) { if (token === resourceSearchToken.current) setNotice(String(e)); }
    finally { if (token === resourceSearchToken.current) setResourceLoading(false); }
  };
  const loadLocalResourcepacks = async () => { if (!active) return; try { setLocalResourcepacks(await invoke<LocalMod[]>("list_instance_resourcepacks", { id: active.id })); } catch (e) { setNotice(String(e)); } };
  const installResourcepack = async (projectId: string) => { if (!active || isBusy) return; setBusy(active.id); try { setNotice(await invoke<string>("install_modrinth_resourcepack", { id: active.id, projectId })); await searchResourcepacks(); await loadLocalResourcepacks(); } catch (e) { setNotice(String(e)); } finally { setBusy(null); } };
  const toggleResourcepack = async (item: LocalMod) => { if (!active) return; try { await invoke("set_resourcepack_enabled", { id: active.id, filename: item.filename, enabled: !item.enabled }); await loadLocalResourcepacks(); } catch (e) { setNotice(String(e)); } };
  const deleteResourcepack = async (item: LocalMod) => { if (!active) return; const ok = await ask(`Видалити ресурспак ${item.filename}?`, { title: "Видалення ресурспака", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" }); if (!ok) return; try { await invoke("remove_instance_resourcepack", { id: active.id, filename: item.filename }); await loadLocalResourcepacks(); await searchResourcepacks(); } catch (e) { setNotice(String(e)); } };
  const removeResourcepackModrinth = async (projectId: string) => { if (!active) return; const ok = await ask("Видалити цей ресурспак із поточної збірки?", { title: "Видалення ресурспака", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" }); if (!ok) return; try { await invoke("remove_modrinth_resourcepack", { id: active.id, projectId }); await loadLocalResourcepacks(); await searchResourcepacks(); } catch (e) { setNotice(String(e)); } };

  const installMod = async (projectId: string) => {
    if (!active || isBusy) return;
    const detailTop = detailScrollRef.current?.scrollTop ?? 0;
    const resultsTop = modResultsScrollRef.current?.scrollTop ?? 0;
    const restoreScroll = () => {
      requestAnimationFrame(() => requestAnimationFrame(() => {
        if (detailScrollRef.current) detailScrollRef.current.scrollTop = detailTop;
        if (modResultsScrollRef.current) modResultsScrollRef.current.scrollTop = resultsTop;
      }));
    };
    setBusy(active.id);
    try {
      setNotice("Встановлюю мод і його обов’язкові залежності…");
      setNotice(await invoke<string>("install_modrinth_project", { id: active.id, projectId }));
      await searchMods();
      await loadLocalMods();
      await refresh(active.id);
    } catch (e) { setNotice(String(e)); }
    finally {
      setBusy(null);
      restoreScroll();
    }
  };

  const removeModrinth = async (projectId: string) => {
    if (!active || isBusy) return;
    const ok = await ask("Видалити цей мод із поточної збірки?", { title: "Видалення моду", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" });
    if (!ok) return;
    setBusy(active.id);
    try {
      await invoke("remove_modrinth_project", { id: active.id, projectId });
      await searchMods();
      await loadLocalMods();
      await refresh(active.id);
    } catch (e) { setNotice(String(e)); }
    finally { setBusy(null); }
  };

  const toggleLocalMod = async (mod: LocalMod) => {
    if (!active || isBusy) return;
    try {
      await invoke("set_mod_enabled", { id: active.id, filename: mod.filename, enabled: !mod.enabled });
      await loadLocalMods();
      await refresh(active.id);
    } catch (e) { setNotice(String(e)); }
  };

  const deleteLocalMod = async (mod: LocalMod) => {
    if (!active || isBusy) return;
    const ok = await ask(`Видалити файл ${mod.filename}?`, { title: "Видалення моду", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" });
    if (!ok) return;
    try {
      await invoke("remove_instance_mod", { id: active.id, filename: mod.filename });
      await loadLocalMods();
      await refresh(active.id);
      await searchMods();
    } catch (e) { setNotice(String(e)); }
  };
  const transferMods = async () => {
    if (!active || isBusy) return;
    if (active.loader === "Vanilla") {
      setNotice("Для модів потрібна збірка Fabric, Forge або NeoForge.");
      return;
    }
    try {
      const files = await open({
        title: `Вибери моди для збірки «${active.name}»`,
        multiple: true,
        filters: [{ name: "Minecraft моди", extensions: ["jar"] }]
      });
      if (!files || typeof files === "string" || files.length === 0) return;
      setBusy(active.id);
      setNotice("Переношу моди до вибраної збірки…");
      const copied = await invoke<number>("import_mod_files", { id: active.id, sources: files });
      await loadLocalMods();
      await refresh(active.id);
      setNotice(`Перенесення завершено. Додано файлів: ${copied}.`);
    } catch (e) {
      setNotice(String(e));
      await loadLocalMods();
    } finally {
      setBusy(null);
    }
  };


  useEffect(() => {
    if (String(view) === "modpacks") {
      if (!gameVersions.length) invoke<string[]>("list_game_versions").then(setGameVersions).catch((e) => setNotice(String(e)));
      void searchModpacks();
    }
  }, [view, modpackSort, modpackVersion, modpackLoader, modpackCategory]);

  useEffect(() => {
    if (view === "modrinth" && active?.loader !== "Vanilla") void searchMods();
    if (view === "mods") void loadLocalMods();
    if (view === "shaders") void searchShaders();
    if (view === "shaderpacks") void loadLocalShaders();
    if (view === "worlds") void loadWorlds();
    if (view === "snapshots") { void loadSnapshots(); void loadTestVersions(); }
  }, [view, active?.id, modSort, shaderSort]);

  const loadWorlds = async () => { if (!active) return; setWorldBusy(true); try { setWorlds(await invoke<WorldInfo[]>("list_instance_worlds", { id: active.id })); } catch (e) { setNotice(String(e)); } finally { setWorldBusy(false); } };
  const refreshZeroTier = async (showBusy = true, elevated = false) => {
    if (zeroTierRefreshInFlight.current) return;
    zeroTierRefreshInFlight.current = true;
    if (showBusy) setZeroTierBusy(true);
    try {
      const status = elevated
        ? await invoke<ZeroTierStatus>("refresh_zerotier_status_admin")
        : await invoke<ZeroTierStatus>("get_zerotier_status");
      setZeroTierStatus(status);
      if (elevated) setNotice("Статус ZeroTier успішно оновлено.");
    } catch (e) { if (showBusy) setNotice(String(e)); }
    finally { zeroTierRefreshInFlight.current = false; if (showBusy) setZeroTierBusy(false); }
  };
  const copyZeroTier = async (value: string, label = "Скопійовано") => { try { await navigator.clipboard.writeText(value); setNotice(`${label}: ${value}`); } catch { setNotice("Не вдалося скопіювати. Перевір дозвіл буфера обміну Windows."); } };
  const pasteZeroTier = async () => { try { const value = await navigator.clipboard.readText(); setZeroTierNetworkId(value.replace(/[^a-fA-F0-9]/g, "").slice(0, 16)); } catch { setNotice("Не вдалося прочитати буфер обміну. Встав Network ID вручну."); } };
  const removeZeroTierHistory = (id: string) => {
    const next = zeroTierHistory.filter(item => item !== id);
    setZeroTierHistory(next);
    localStorage.setItem("offgrid.zerotier.history", JSON.stringify(next));
    setNotice("Network ID видалено з історії. Підключення до мережі не змінено.");
  };
  const clearZeroTierHistory = async () => {
    const ok = await ask("Очистити всю історію нещодавніх Network ID? Активні підключення не зміняться.", { title: "Історія ZeroTier", kind: "warning", okLabel: "Очистити", cancelLabel: "Скасувати" });
    if (!ok) return;
    setZeroTierHistory([]);
    localStorage.removeItem("offgrid.zerotier.history");
    setNotice("Історію Network ID очищено.");
  };
  const startZeroTier = async () => {
    setZeroTierBusy(true);
    try { setNotice(await invoke<string>("start_zerotier_service")); }
    catch (e) { setNotice(`Автоматичний запуск не вдався: ${String(e)}. Можеш запустити ZeroTier вручну через «Служби Windows».`); }
    finally { setZeroTierBusy(false); }
    window.setTimeout(() => void refreshZeroTier(false), 1800);
    window.setTimeout(() => void refreshZeroTier(false), 4500);
  };
  const joinZeroTier = async () => {
    setZeroTierBusy(true);
    try {
      const id = zeroTierNetworkId.trim();
      setNotice(await invoke<string>("join_zerotier_network", { networkId: id }));
      const next = [id, ...zeroTierHistory.filter(x => x !== id)].slice(0,10);
      setZeroTierHistory(next); localStorage.setItem("offgrid.zerotier.history", JSON.stringify(next)); setZeroTierNetworkId("");
    } catch (e) { setNotice(String(e)); }
    finally { setZeroTierBusy(false); }
    // ZeroTier може кілька секунд отримувати конфігурацію від мережі.
    window.setTimeout(() => void refreshZeroTier(false), 1200);
    window.setTimeout(() => void refreshZeroTier(false), 3500);
    window.setTimeout(() => void refreshZeroTier(false), 7000);
  };
  const leaveZeroTier = async (id: string) => { const ok = await ask(`Від'єднати цей комп'ютер від мережі ${id}?`, { title: "ZeroTier", kind: "warning", okLabel: "Від'єднати", cancelLabel: "Скасувати" }); if (!ok) return; setZeroTierBusy(true); try { setNotice(await invoke<string>("leave_zerotier_network", { networkId: id })); await refreshZeroTier(); } catch (e) { setNotice(String(e)); } finally { setZeroTierBusy(false); } };
  const testZeroTierPeer = async () => { const port = Number(zeroTierPeerPort); if (!Number.isInteger(port) || port < 1 || port > 65535) { setNotice("Вкажи порт від 1 до 65535."); return; } setZeroTierBusy(true); try { setNotice(await invoke<string>("test_zerotier_peer", { address: zeroTierPeerAddress.trim(), port })); } catch (e) { setNotice(String(e)); } finally { setZeroTierBusy(false); } };
  const setZeroTierAutostart = async (enabled: boolean) => { try { setNotice(await invoke<string>("set_zerotier_autostart", { enabled })); window.setTimeout(() => void refreshZeroTier(), 2500); } catch (e) { setNotice(String(e)); } };

  useEffect(() => {
    if (view !== "multiplayer") return;
    void refreshZeroTier(false);
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void refreshZeroTier(false);
    }, 20000);
    const onFocus = () => { if (document.visibilityState === "visible") void refreshZeroTier(false); };
    window.addEventListener("focus", onFocus);
    return () => { window.clearInterval(timer); window.removeEventListener("focus", onFocus); };
  }, [view]);
  const loadSnapshots = async () => { if (!active) return; try { setSnapshots(await invoke<SnapshotInfo[]>("list_snapshots", { id: active.id })); } catch (e) { setNotice(String(e)); } };
  const createSnapshot = async () => { if (!active) return; const name = window.prompt("Назва контрольної точки", `Перед змінами · ${new Date().toLocaleString()}`); if (name === null) return; setSnapshotBusy(true); try { await invoke("create_snapshot", { id: active.id, name }); await loadSnapshots(); setNotice("Контрольну точку створено. Світи не включалися."); } catch (e) { setNotice(String(e)); } finally { setSnapshotBusy(false); } };
  const restoreSnapshot = async (item: SnapshotInfo) => { if (!active) return; const ok = await ask(`Відновити «${item.name}»? Поточний стан буде автоматично збережено перед відновленням. Світи не змінюватимуться.`, { title: "Відновлення контрольної точки", kind: "warning", okLabel: "Відновити", cancelLabel: "Скасувати" }); if (!ok) return; setSnapshotBusy(true); try { setNotice(await invoke<string>("restore_snapshot", { id: active.id, snapshotId: item.id })); await loadSnapshots(); await loadLocalMods(); await loadLocalShaders(); await loadLocalResourcepacks(); } catch (e) { setNotice(String(e)); } finally { setSnapshotBusy(false); } };
  const removeSnapshot = async (item: SnapshotInfo) => { if (!active) return; const ok = await ask(`Видалити контрольну точку «${item.name}»?`, { title: "Видалення", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" }); if (!ok) return; try { await invoke("delete_snapshot", { id: active.id, snapshotId: item.id }); await loadSnapshots(); } catch (e) { setNotice(String(e)); } };
  const loadTestVersions = async () => { try { setTestVersions(await invoke<string[]>("list_test_game_versions")); } catch (e) { setNotice(String(e)); } };
  const installTestVersion = async (version: string) => { const name = window.prompt(`Назва окремої тестової збірки для Minecraft ${version}`, `Snapshot ${version}`); if (!name) return; setSnapshotBusy(true); try { const created = await invoke<Instance>("create_instance", { name, version, loader: "Vanilla" }); setNotice(`Створено окрему збірку ${created.name}. Тепер встановлюю Minecraft ${version}…`); await invoke("install_instance", { id: created.id }); await refresh(created.id); setNotice(`Тестову версію ${version} встановлено в окрему збірку.`); } catch (e) { setNotice(String(e)); } finally { setSnapshotBusy(false); } };
  const importWorld = async () => { if (!active) return; const source = await open({ title: "Імпорт світу Minecraft", multiple: false, filters: [{ name: "Архів світу", extensions: ["zip"] }] }); if (typeof source !== "string") return; setWorldBusy(true); try { setNotice(await invoke<string>("import_instance_world", { id: active.id, source })); await loadWorlds(); } catch (e) { setNotice(String(e)); } finally { setWorldBusy(false); } };
  const exportWorld = async (world: WorldInfo) => { if (!active) return; const destination = await save({ title: "Експорт світу Minecraft", defaultPath: `${world.name}.zip`, filters: [{ name: "ZIP архів", extensions: ["zip"] }] }); if (!destination) return; try { setNotice(await invoke<string>("export_instance_world", { id: active.id, name: world.name, destination })); } catch (e) { setNotice(String(e)); } };
  const deleteWorld = async (world: WorldInfo) => { if (!active) return; const ok = await ask(`Видалити світ «${world.name}»? Це не можна скасувати.`, { title: "Видалення світу", kind: "warning", okLabel: "Видалити", cancelLabel: "Скасувати" }); if (!ok) return; try { await invoke("delete_instance_world", { id: active.id, name: world.name }); await loadWorlds(); setNotice(`Світ «${world.name}» видалено.`); } catch (e) { setNotice(String(e)); } };
  useEffect(() => { if (view === "home") void loadWorlds(); }, [view, active?.id]);
  const addPlayerProfile = async () => {
    const value = profileToAdd.replace(/[^a-zA-Z0-9_]/g, "").slice(0, 16);
    if (!value) { setNotice("Вкажи нікнейм із латинських літер, цифр або _."); return; }
    if (playerProfiles.includes(value)) { setNotice("Профіль із таким ніком уже існує."); return; }
    setProfileData(current => ({ ...current, [value]: { skinImage: "", skinLabel: "", memory: ram, favoriteBuildId: "" } }));
    setPlayerProfiles(current => [...current, value]); setProfileToAdd("");
    await switchPlayerProfile(value);
  };
  const switchPlayerProfile = async (value: string) => {
    if (!value || value === nick) return;
    setProfileData(current => ({ ...current, [nick]: { skinImage, skinLabel, memory: ram, favoriteBuildId: current[nick]?.favoriteBuildId || "" } }));
    const target = profileData[value];
    const nextSkin = target?.skinImage || "";
    const nextLabel = target?.skinLabel || "";
    const nextRam = target?.memory || 4;
    setNick(value); setSkinImage(nextSkin); setSkinLabel(nextLabel); setRam(nextRam);
    if (nextSkin) localStorage.setItem("offgrid.skin.image", nextSkin); else localStorage.removeItem("offgrid.skin.image");
    if (nextLabel) localStorage.setItem("offgrid.skin.label", nextLabel); else localStorage.removeItem("offgrid.skin.label");
    if (target?.favoriteBuildId && instances.some(item => item.id === target.favoriteBuildId)) setSelected(target.favoriteBuildId);
    try { await invoke<Settings>("save_settings", { nickname: value, memory: nextRam }); setNotice(`Активний профіль: ${value}.`); }
    catch (e) { setNotice(String(e)); }
  };
  const deletePlayerProfile = async () => {
    if (playerProfiles.length <= 1) { setNotice("Потрібен щонайменше один профіль."); return; }
    const remaining = playerProfiles.filter(p => p !== nick);
    setPlayerProfiles(remaining);
    setProfileData(current => { const next = { ...current }; delete next[nick]; return next; });
    await switchPlayerProfile(remaining[0]);
  };

  const openFolder = (kind: string) => {
    if (active) invoke("open_instance_folder", { id: active.id, kind }).catch((e) => setNotice(String(e)));
  };

  const closeSettings = async () => {
    if (!(await saveSettings())) return;
    try {
      await invoke<Settings>("save_skin_preferences", { askBeforeSkinMod, autoInstallSkinMod });
      const updated = await invoke<Settings>("save_window_preferences", {
        width: windowWidth, height: windowHeight, fullscreen, minimizeToTray
      });
      setWindowWidth(updated.window_width);
      setWindowHeight(updated.window_height);
    } catch (e) { setNotice(String(e)); return; }
    setModal(null);
  };

  const playLabel = !active
    ? "Грати"
    : isRunning
      ? "Запущено"
      : busy === active.id
        ? "Завантаження…"
        : active.installed
          ? "Грати"
          : "Завантажити і грати";

  return (
    <div className="app">
      <header className="top">
        <div className="logo">
          <span className="logo-mark" />
          OffGrid
        </div>
        <div className="top-actions">
          <button className="icon tray-button" onClick={() => void minimizeToSystemTray()} title="Згорнути у трей" aria-label="Згорнути у трей">
            <Minus size={18} />
          </button>
          <button className="icon" title="Налаштування" onClick={() => void openSettings()}>
            <Cog size={18} />
          </button>
        </div>
      </header>

      <div className="body">
        <aside className="list">
          <button className={`row add nav-home ${view === "dashboard" ? "on" : ""}`} onClick={() => setView("dashboard")}>
            <House size={16} /> Головна
          </button>
          <button className={`row add ${view === "multiplayer" ? "on" : ""}`} onClick={() => { setView("multiplayer"); void refreshZeroTier(); }}>
            <Network size={16} /> Мультиплеєр
          </button>
          <div className="sidebar-caption">МОЇ ЗБІРКИ</div>
          <input className="instance-search" value={instanceQuery} onChange={e => setInstanceQuery(e.target.value)} placeholder="Пошук збірок…" />
          <select className="instance-sort" value={instanceSort} onChange={e => setInstanceSort(e.target.value)}><option value="recent">Нещодавні</option><option value="name">За назвою</option><option value="version">За версією</option><option value="loader">За завантажувачем</option></select>
          {sortedInstances.map((item) => (
            <div className="instance-row-wrap" key={item.id}>
              <button className={`row ${active?.id === item.id ? "on" : ""}`} onClick={() => { setSelected(item.id); setView("home"); }}>
                <b>{item.name}</b><span>{item.version} · {item.loader}</span>
              </button>
              <button className={`instance-favorite ${favoriteBuildIds.includes(item.id) ? "on" : ""}`} title={favoriteBuildIds.includes(item.id) ? "Прибрати з обраного" : "Додати в обране"} onClick={() => toggleFavoriteBuild(item.id)}><Star size={14} fill={favoriteBuildIds.includes(item.id) ? "currentColor" : "none"}/></button>
            </div>
          ))}
          <button className="row add" onClick={openCreate} disabled={isBusy}>
            <Plus size={16} /> Нова збірка
          </button>
          <button className={`row add ${view === "modpacks" ? "on" : ""}`} onClick={() => { setView("modpacks"); void searchModpacks(); }} disabled={isBusy}>
            <Blocks size={16} /> Збірки Modrinth
          </button>
          <button className="row add" onClick={() => setModal("importchoice")} disabled={isBusy}>
            <Import size={16} /> Імпортувати збірку
          </button>
          {(view !== "dashboard" || modal === "settings") && <div className="sidebar-skin-card">
            <div className="sidebar-skin-preview"><MinecraftSkinViewer skin={skinSystemEnabled ? skinImage : ""} className="sidebar-skin-viewer"/></div>
            <b className="sidebar-skin-name">{nick || "Player"}</b>
            <button className="ghost sidebar-skin-edit" onClick={() => setView("skins")}><Palette size={14}/> Налаштувати скін</button>
            <label className="sidebar-skin-toggle"><span>Система скінів OffGrid</span><input type="checkbox" checked={skinSystemEnabled} onChange={(e) => { const enabled=e.target.checked; setSkinSystemEnabled(enabled); localStorage.setItem("offgrid.skin.enabled",String(enabled)); }}/></label>
          </div>}
        </aside>

        <section className="detail" ref={detailScrollRef}>
          {view === "dashboard" ? (
            <div className="dashboard">
              <div className="dashboard-welcome">
                <div><span className="eyebrow">OFFGRID LAUNCHER</span><h1>Головна</h1><p>Твій Minecraft — твої правила.</p></div>
                <div className="dashboard-profile"><span className="profile-dot"/><span>{nick || "Player"}</span></div>
              </div>
              <div className="dashboard-hero">
                <div className="hero-copy">
                  <span className="eyebrow">ТВІЙ ПЕРСОНАЖ</span>
                  <h2>{nick || "Player"}</h2>
                  <p>Переглядай свій образ і керуй скіном. Налаштування та завантаження скінів будуть доступні тут.</p>
                  <div className="dashboard-hero-actions"><button className="play skin-manage" onClick={() => setView("skins")}><Palette size={16}/> Налаштувати скін</button><button className="ghost dashboard-launch" onClick={() => void play()} disabled={!active || isBusy || isRunning}><Play size={15}/> {active ? `Грати · ${active.name}` : "Створи збірку"}</button></div>
                </div>
                <div className="player-stage" aria-label="Попередній перегляд скіну гравця">
                  <div className="player-glow"/>
                  <MinecraftSkinViewer skin={skinSystemEnabled ? skinImage : ""} className="dashboard-skin-viewer"/>
                  <span className="player-caption">{skinSystemEnabled && skinImage ? "CURRENT SKIN" : "SKIN PREVIEW"}</span>
                </div>
              </div>
              <div className="dashboard-stats">
                <div className="dashboard-stat"><span>МОЇ ЗБІРКИ</span><b>{dashboardStats.total}</b><small>Усього створено</small></div>
                <div className="dashboard-stat"><span>ГОТОВІ ДО ГРИ</span><b>{dashboardStats.installed}</b><small>Встановлені збірки</small></div>
                <div className="dashboard-stat"><span>МОДИ</span><b>{dashboardStats.mods.toLocaleString("uk-UA")}</b><small>У всіх збірках</small></div>
              </div>
              <div className="dashboard-section-head"><div><span className="eyebrow">ШВИДКИЙ ДОСТУП</span><h2>Інструменти OffGrid</h2><p>Основні розділи лаунчера в один клік</p></div></div>
              <div className="dashboard-shortcuts dashboard-shortcuts-expanded">
                <button className="dashboard-shortcut" onClick={() => { setView("modpacks"); setModpackQuery(""); setModpackSort("downloads"); }}><span className="shortcut-icon"><Layers3 size={20}/></span><span><b>Готові збірки</b><small>Знайти модпак на Modrinth</small></span><ChevronRight size={18}/></button>
                <button className="dashboard-shortcut" onClick={() => { if (!active) { setNotice("Спочатку створи або вибери збірку."); return; } setView("mods"); void loadLocalMods(); }}><span className="shortcut-icon"><Package size={20}/></span><span><b>Моди</b><small>Керування модами активної збірки</small></span><ChevronRight size={18}/></button>
                <button className="dashboard-shortcut" onClick={() => { if (!active) { setNotice("Спочатку створи або вибери збірку."); return; } setView("worlds"); void loadWorlds(); }}><span className="shortcut-icon"><House size={20}/></span><span><b>Світи</b><small>Збереження активної збірки</small></span><ChevronRight size={18}/></button>
                <button className="dashboard-shortcut" onClick={() => { if (!active) { setNotice("Спочатку створи або вибери збірку."); return; } setView("shaders"); void searchShaders(); }}><span className="shortcut-icon"><Palette size={20}/></span><span><b>Шейдери</b><small>Знайти та встановити шейдери</small></span><ChevronRight size={18}/></button>
                <button className="dashboard-shortcut" onClick={() => { if (!active) { setNotice("Спочатку створи або вибери збірку."); return; } setView("resourcepacks"); void searchResourcepacks(); }}><span className="shortcut-icon"><FolderOpen size={20}/></span><span><b>Ресурспаки</b><small>Текстури та оформлення гри</small></span><ChevronRight size={18}/></button>
                <button className="dashboard-shortcut" onClick={() => setView("skins")}><span className="shortcut-icon"><UserRound size={20}/></span><span><b>Профіль і скін</b><small>Персоналізація персонажа</small></span><ChevronRight size={18}/></button>
                <button className="dashboard-shortcut" onClick={() => { if (!active) { setNotice("Спочатку створи або вибери збірку."); return; } setView("mods"); void loadLocalMods(); void checkModUpdates(); }}><span className="shortcut-icon"><Search size={20}/></span><span><b>Оновлення модів</b><small>Перевірити оновлення активної збірки</small></span><ChevronRight size={18}/></button>
              </div>
              <div className="dashboard-section-head"><div><span className="eyebrow">ОБРАНЕ</span><h2><Star size={18}/> Улюблені збірки</h2><p>Збірки, які ти позначив зірочкою</p></div></div>
              <div className="dashboard-build-grid">
                {favoriteBuilds.map(item => <div className="dashboard-build-card" key={item.id}><button className="dashboard-build-open" onClick={() => { setSelected(item.id); setView("home"); }}><b>{item.name}</b><span>{item.version} · {item.loader}</span><small>{item.installed ? "Готова до запуску" : "Потрібне встановлення"}</small></button><button className="dashboard-favorite on" title="Прибрати з обраного" onClick={() => toggleFavoriteBuild(item.id)}><Star size={16} fill="currentColor"/></button></div>)}
                {!favoriteBuilds.length && <p className="mod-empty dashboard-empty">Тут будуть твої улюблені збірки. Познач їх зірочкою у списку збірок ліворуч або в нещодавніх.</p>}
              </div>
              <div className="dashboard-section-head"><div><span className="eyebrow">ШВИДКИЙ ДОСТУП</span><h2><Play size={18}/> Нещодавні збірки</h2><p>Продовжуй гру з останніх використаних збірок</p></div><button className="ghost" onClick={() => setView("home")} disabled={!active}>Відкрити активну <ChevronRight size={15}/></button></div>
              <div className="dashboard-build-grid">
                {recentBuildIds.map(id => instances.find(x => x.id === id)).filter((x): x is Instance => !!x).map(item => <div className="dashboard-build-card" key={item.id}><button className="dashboard-build-open" onClick={() => { setSelected(item.id); setView("home"); }}><b>{item.name}</b><span>{item.version} · {item.loader}</span><small>{item.installed ? "Готова до запуску" : "Потрібне встановлення"}</small></button><button className={`dashboard-favorite ${favoriteBuildIds.includes(item.id) ? "on" : ""}`} title={favoriteBuildIds.includes(item.id) ? "Прибрати з обраного" : "Додати в обране"} onClick={() => toggleFavoriteBuild(item.id)}><Star size={16} fill={favoriteBuildIds.includes(item.id) ? "currentColor" : "none"}/></button></div>)}
                {!recentBuildIds.some(id => instances.some(x => x.id === id)) && <p className="mod-empty dashboard-empty">Тут з’являться збірки, які ти запускав останнім часом.</p>}
              </div>
              <div className="dashboard-section-head"><div><span className="eyebrow">MODRINTH</span><h2><Trophy size={19}/> ТОП-5 популярних збірок</h2><p>Найпопулярніші модпаки за кількістю завантажень</p></div><button className="ghost" onClick={() => { setView("modpacks"); setModpackQuery(""); setModpackSort("downloads"); }}>Усі збірки <ChevronRight size={15}/></button></div>
              <div className="dashboard-top-packs">
                {dashboardPacks.map((pack, index) => <button className="dashboard-pack" key={pack.project_id} onClick={() => { setView("modpacks"); setModpackQuery(pack.title); }}>
                  <span className="pack-rank">{index + 1}</span>
                  {pack.icon_url ? <img src={pack.icon_url} alt=""/> : <span className="pack-fallback"><Blocks size={20}/></span>}
                  <span className="pack-main"><b>{pack.title}</b><small>{pack.author} · {pack.downloads.toLocaleString("uk-UA")} завантажень</small></span>
                  <ChevronRight size={17}/>
                </button>)}
                {dashboardPacksLoading && <p className="mod-empty">Завантажую популярні збірки з Modrinth…</p>}
                {!dashboardPacksLoading && !dashboardPacks.length && <p className="mod-empty">Не вдалося отримати список збірок. Перевір підключення до інтернету.</p>}
              </div>
            </div>
          ) : view === "multiplayer" ? (
            <div className="local-mods zerotier-page">
              <div className="skin-manager-head"><div><span className="eyebrow">OFFGRID MULTIPLAYER</span><h1><Network size={25}/> Мультиплеєр</h1><p>Підключайся до друзів через приватну віртуальну мережу ZeroTier.</p></div><button className="ghost" onClick={() => void refreshZeroTier(true, true)} disabled={zeroTierBusy}><RefreshCw size={15}/> Оновити статус з правами Windows</button></div>
              <div className="zerotier-status-card">
                <div className="zerotier-status-icon">{zeroTierStatus?.service_running ? <Wifi size={25}/> : <WifiOff size={25}/>}</div>
                <div className="zerotier-status-copy"><b>{zeroTierStatus?.service_running ? "ZeroTier запущено" : zeroTierStatus?.installed ? "ZeroTier не запущено" : "ZeroTier не встановлено"}</b><small>{zeroTierStatus?.message || "Перевіряємо стан ZeroTier…"}</small></div>
                <span className={`zerotier-pill ${zeroTierStatus?.service_running ? "online" : "offline"}`}>{zeroTierStatus?.service_running ? "Активний" : "Неактивний"}</span>
              </div>
              {!zeroTierStatus?.installed && <div className="zerotier-panel"><h3>Встановлення ZeroTier</h3><p className="lead">Для роботи потрібен офіційний клієнт ZeroTier One. Після встановлення повернися сюди та натисни «Перевірити».</p><button className="primary" onClick={() => void invoke("open_external_url", { url: "https://www.zerotier.com/download/" })}><Download size={15}/> Завантажити ZeroTier <ExternalLink size={14}/></button></div>}
              {zeroTierStatus?.installed && !zeroTierStatus.service_running && <div className="zerotier-panel"><h3>Запуск ZeroTier</h3><p className="lead">OffGrid спробує запустити системну службу. Windows може показати запит UAC. Якщо автоматичний запуск не вдасться, можна запустити службу вручну.</p><div className="zerotier-join-row"><button className="primary" onClick={() => void startZeroTier()} disabled={zeroTierBusy}><Play size={15}/> Запустити ZeroTier</button><button className="ghost" onClick={() => void invoke("open_zerotier_services").catch(e => setNotice(String(e)))}><ExternalLink size={14}/> Служби Windows</button></div><small>Для ручного запуску знайди «ZeroTierOneService», відкрий властивості та натисни «Запустити».</small></div>}
              {zeroTierStatus?.installed && <div className="zerotier-panel"><div className="local-mods-head"><h3>Підключення до мережі</h3><button className="ghost" onClick={() => void invoke("open_zerotier_app").catch(e => setNotice(String(e)))}><ExternalLink size={14}/> Відкрити ZeroTier</button></div><p className="lead">Встав 16-значний Network ID, який створив ти або твій друг на сайті ZeroTier Central.</p><div className="zerotier-join-row"><input value={zeroTierNetworkId} onChange={e => setZeroTierNetworkId(e.target.value.replace(/[^a-fA-F0-9]/g, "").slice(0,16))} placeholder="Наприклад: a1b2c3d4e5f67890" maxLength={16}/><button className="ghost" title="Вставити з буфера обміну" onClick={() => void pasteZeroTier()}><ClipboardPaste size={15}/> Вставити</button><button className="primary" onClick={() => void joinZeroTier()} disabled={zeroTierBusy || !zeroTierStatus.service_running || zeroTierNetworkId.length !== 16}>Підключитися</button></div><small style={{color:"var(--muted)"}}>Підключення можливе після запуску служби ZeroTier.</small></div>}
              {zeroTierStatus?.networks && zeroTierStatus.networks.length > 0 && <div className="zerotier-panel"><h3>Мої мережі</h3>{zeroTierStatus.networks.map(network => <div className="zerotier-network" key={network.id}><div className="zerotier-network-main"><b>{network.name || "ZeroTier Network"}</b><small>{network.id} · {network.status === "OK" ? "Підключено" : network.status === "ACCESS_DENIED" ? "Очікує авторизації" : network.status === "REQUESTING_CONFIGURATION" ? "Отримує конфігурацію" : network.status} <button className="zt-inline-copy" title="Копіювати Network ID" onClick={() => void copyZeroTier(network.id, "Network ID скопійовано")}><Copy size={13}/></button></small>{network.assigned_addresses.map(address => <small key={address}>IP цього ПК: <b>{address.split("/")[0]}</b> <button className="zt-inline-copy" title="Копіювати IP" onClick={() => void copyZeroTier(address.split("/")[0], "IP скопійовано")}><Copy size={13}/></button> <button className="zt-inline-copy" title="Копіювати IP:порт для Minecraft" onClick={() => void copyZeroTier(`${address.split("/")[0]}:${zeroTierPeerPort || "25565"}`, "Адресу Minecraft скопійовано")}><ClipboardPaste size={13}/></button></small>)}</div><button className="ghost" onClick={() => void leaveZeroTier(network.id)} disabled={zeroTierBusy}>Від'єднати</button></div>)}</div>}
              {zeroTierStatus?.installed && zeroTierStatus.service_running && zeroTierStatus.networks.length === 0 && <div className="zerotier-panel"><h3>Підключені мережі</h3><p className="lead">{zeroTierStatus.cli_available ? "Цей пристрій наразі не підключений до жодної мережі ZeroTier." : "Не вдалося прочитати список мереж через локальний CLI. Перевір дозвіл до authtoken.secret і натисни «Оновити статус з правами Windows». Node ID пристрою може бути доступний окремо."}</p></div>}
              {zeroTierHistory.length > 0 && <div className="zerotier-panel"><div className="local-mods-head"><h3>Нещодавні Network ID</h3><button className="ghost" onClick={() => void clearZeroTierHistory()}><Trash2 size={14}/> Очистити історію</button></div>{zeroTierHistory.map(id => <div className="zt-history-row" key={id}><code>{id}</code><button className="ghost" onClick={() => setZeroTierNetworkId(id)}>Використати</button><button className="ghost" title="Копіювати Network ID" onClick={() => void copyZeroTier(id, "Network ID скопійовано")}><Copy size={14}/></button><button className="ghost" title="Видалити з історії" onClick={() => removeZeroTierHistory(id)}><Trash2 size={14}/></button></div>)}</div>}
              <div className="zerotier-panel"><h3><Monitor size={18}/> Мій пристрій ZeroTier</h3><p className="lead">Особистий пристрій цього комп'ютера у мережі ZeroTier.</p><div className="zt-peer-row"><Monitor size={18}/><div><b>{zeroTierStatus?.device_name || "Цей пристрій"}</b><small>Node ID: {zeroTierStatus?.node_id || "Недоступний — онови статус із правами Windows"} {zeroTierStatus?.node_id && <button className="zt-inline-copy" title="Копіювати Node ID" onClick={() => void copyZeroTier(zeroTierStatus.node_id, "Node ID скопійовано")}><Copy size={13}/></button>}</small>{(zeroTierStatus?.networks || []).flatMap(network => network.assigned_addresses.map(address => ({network, address}))).map(({network,address}) => <small key={`${network.id}-${address}`}>{network.name || network.id} · Моя ZeroTier IP: <b>{address.split("/")[0]}</b> <button className="zt-inline-copy" title="Копіювати ZeroTier IP" onClick={() => void copyZeroTier(address.split("/")[0], "ZeroTier IP скопійовано")}><Copy size={13}/></button></small>)}{!(zeroTierStatus?.networks || []).some(network => network.assigned_addresses.length > 0) && <small>ZeroTier IP поки не отримано. Перевір статус мережі та онови його після авторизації пристрою в ZeroTier Central.</small>}</div></div></div>
              <div className="zerotier-panel"><h3><Activity size={18}/> Видимі пристрої ZeroTier</h3><p className="lead">Це мережеві вузли, які зараз бачить локальний ZeroTier CLI. Це не повний список учасників ZeroTier Central: CLI не надає перелік усіх авторизованих пристроїв мережі.</p>{zeroTierStatus?.peers?.length ? zeroTierStatus.peers.map(peer => <div className="zt-peer-row" key={peer.id}><Monitor size={17}/><div><b>{peer.id} <button className="zt-inline-copy" title="Копіювати Node ID пристрою" onClick={() => void copyZeroTier(peer.id, "Node ID пристрою скопійовано")}><Copy size={13}/></button></b><small>{peer.role} · затримка: {peer.latency} ms · {peer.version}</small><small>Мережевий маршрут / endpoint: {peer.path || "ще не визначено"} (це не ZeroTier IP пристрою)</small></div></div>) : <small>Зараз CLI не повернув видимих вузлів. Друг може бути авторизований у ZeroTier Central, але не відображатися тут, доки локальний вузол не отримає інформацію про peer. Для гарантованого списку всіх учасників потрібен ZeroTier Central API.</small>}</div>
              <div className="zerotier-panel"><h3>Перевірити з'єднання з другом</h3><p className="lead">Введи ZeroTier IP друга та порт Minecraft LAN. Це перевіряє TCP-доступність порту, а не саму авторизацію Minecraft.</p><div className="zerotier-join-row"><input value={zeroTierPeerAddress} onChange={e=>setZeroTierPeerAddress(e.target.value)} placeholder="IP друга, наприклад 10.235.145.97"/><input className="zt-port-input" value={zeroTierPeerPort} onChange={e=>setZeroTierPeerPort(e.target.value.replace(/\D/g, "").slice(0,5))} placeholder="Порт"/><button className="primary" onClick={()=>void testZeroTierPeer()} disabled={zeroTierBusy || !zeroTierPeerAddress.trim()}>Перевірити</button></div></div>
              <div className="zerotier-panel"><h3><CircleHelp size={18}/> Інструкція для гри з друзями</h3><div className="zerotier-guide"><b>1. Створи мережу</b><p>Відкрий ZeroTier Central, увійди в обліковий запис і натисни Create A Network. Скопіюй Network ID.</p><button className="ghost" onClick={() => void invoke("open_external_url", { url: "https://central.zerotier.com/" })}>Відкрити ZeroTier Central <ExternalLink size={14}/></button><b>2. Підключи друзів</b><p>Надішли їм Network ID. Нехай вони встановлять ZeroTier і вставлять код у OffGrid.</p><b>3. Авторизуй їхні пристрої</b><p>У ZeroTier Central відкрий свою мережу, знайди нового учасника в Members та увімкни Authorize. Без цього приватна мережа не пустить друга.</p><b>4. Запусти Minecraft</b><p>Один гравець відкриває світ для LAN. Друг підключається до ZeroTier IP господаря та порту, який показав Minecraft у чаті.</p></div></div>
              <div className="zerotier-panel zerotier-troubleshoot"><h3>Друг не може підключитися?</h3><ul><li>Перевір, що ZeroTier запущений на обох комп'ютерах.</li><li>Переконайся, що обидва пристрої авторизовані власником мережі.</li><li>Перевір ZeroTier IP, порт LAN-світу та правила Windows Firewall.</li><li>Якщо мережа працює, але Minecraft не пускає офлайн-профіль, може знадобитися сумісний мод Offline LAN для вашої версії та завантажувача.</li></ul></div>
              <p className="lead">ZeroTier створює приватну мережу, але не запускає Minecraft-сервер автоматично. Для гри один із гравців має відкрити світ для LAN або запустити окремий сервер.</p>
            </div>
          ) : view === "skins" ? (
            <div className="skin-manager">
              <div className="skin-manager-head"><div><span className="eyebrow">ПЕРСОНАЛІЗАЦІЯ</span><h1>Керування скіном</h1><p>Завантаж власний PNG або знайди скін за Minecraft-ніком.</p></div><button className="ghost" onClick={() => setView("dashboard")}><House size={15}/> На головну</button></div>
              <div className="skin-manager-grid">
                <section className="skin-current"><div className="skin-current-preview"><MinecraftSkinViewer skin={skinImage} className="manager-skin-viewer"/></div><b>{skinLabel || (skinImage ? "Поточний скін" : "Стандартний персонаж")}</b><small>{skinImage ? "Збережено локально на цьому ПК" : "Власний скін ще не вибрано"}</small>{skinImage && <button className="ghost" onClick={() => { localStorage.removeItem("offgrid.skin.image"); localStorage.removeItem("offgrid.skin.label"); setSkinImage(""); setSkinLabel(""); updateActiveProfile({ skinImage: "", skinLabel: "" }); setNotice("Повернуто стандартний вигляд."); }}><Trash2 size={14}/> Видалити скін</button>}</section>
                <section className="skin-tools">
                  <div className="skin-tool-block"><h2><Import size={17}/> Завантажити PNG</h2><p>Вибери файл скіна Minecraft. Підтримуються стандартні формати 64×64 та 64×32.</p><label className="play skin-upload"><Import size={15}/> Вибрати PNG<input type="file" accept="image/png,.png" onChange={(e)=>importSkinPng(e.target.files?.[0])}/></label></div>
                  <div className="skin-tool-block"><h2><Search size={17}/> Знайти за ніком</h2><p>Пошук публічного скіна за Minecraft-ніком через mc-heads.net.</p><form className="skin-search-row" onSubmit={(e)=>{e.preventDefault();void searchSkinByNick();}}><input value={skinSearchNick} onChange={(e)=>setSkinSearchNick(e.target.value)} placeholder="Minecraft нікнейм" maxLength={16}/><button className="ghost" type="submit" disabled={skinSearchLoading}>{skinSearchLoading ? "Пошук…" : "Знайти"}</button></form>{skinSearchPreview && <div className="skin-found"><img src={skinSearchPreview} alt="Знайдений скін"/><div><b>Скін знайдено</b><small>{skinSearchNick}</small><button className="play small" onClick={()=>applySkinImage(skinSearchPreview,`Скін ${skinSearchNick}`)}>Застосувати</button></div></div>}</div>
                  <div className="skin-tool-block skin-sync-note">
                    <h2><UserRound size={17}/> Скіни інших гравців</h2>
                    <p>CustomSkinLoader самостійно завантажує доступні скіни за Minecraft-ніками. За результатами тестування Offline-профілів окремий сервер для цього не потрібен.</p>
                    <span className="skin-status">Працює через CustomSkinLoader</span>
                  </div>
                </section>
              </div>
            </div>
          ) : active && view !== "modpacks" ? (
            <>
              <h1>{active.name}</h1>
              <div className="chips">
                <span className="chip">Minecraft {active.version}</span>
                <span className="chip">{active.loader}</span>
                <span className="chip">{active.mods} модів</span>
                <span className={`chip ${active.installed ? "ok" : "warn"}`}>
                  {active.installed ? "Завантажено" : "Не завантажено"}
                </span>
              </div>
              <div className="view-tabs">
                <button className={view === "home" ? "on" : ""} onClick={() => setView("home")}>Збірка</button>
                <button className={view === "worlds" ? "on" : ""} onClick={() => { setView("worlds"); void loadWorlds(); }}>Світи</button>
                <button className={view === "snapshots" ? "on" : ""} onClick={() => { setView("snapshots"); void loadSnapshots(); void loadTestVersions(); }}>Snapshots</button>
                <button className={view === "mods" ? "on" : ""} onClick={() => setView("mods")}>Модифікації ({active.mods})</button>
                <button className={view === "modrinth" ? "on" : ""} onClick={() => setView("modrinth")}>Modrinth · Моди</button>
                <button className={view === "shaders" ? "on" : ""} onClick={() => setView("shaders")}>Шейдери</button>
                <button className={view === "shaderpacks" ? "on" : ""} onClick={() => setView("shaderpacks")}>Мої шейдери ({localShaders.length})</button>
                <button className={view === "resourcepacks" ? "on" : ""} onClick={() => { setView("resourcepacks"); void searchResourcepacks(); }}>Ресурспаки</button>
                <button className={view === "resourcepacks-installed" ? "on" : ""} onClick={() => { setView("resourcepacks-installed"); void loadLocalResourcepacks(); }}>Мої ресурспаки ({localResourcepacks.length})</button>
              </div>
              {view === "home" ? <div className="actions">
                <button className="tile" onClick={() => setModal("share")} disabled={isBusy}>
                  <Share2 size={20} />
                  <b>Поділитися</b>
                  <span>Архів для друга</span>
                </button>
                <button className="tile danger" onClick={remove} disabled={isBusy || isRunning}>
                  <Trash2 size={20} />
                  <b>Видалити</b>
                  <span>Збірка та її файли</span>
                </button>
                <button className="tile" onClick={() => openBuildNameDialog("rename")} disabled={isBusy || isRunning}>
                  <b>Перейменувати</b>
                  <span>Змінити назву збірки</span>
                </button>
                <button className="tile" onClick={() => openBuildNameDialog("duplicate")} disabled={isBusy || isRunning}>
                  <b>Створити копію</b>
                  <span>Копія з модами, конфігами та світами</span>
                </button>
                <button className="tile" onClick={() => void openDiagnostics()} disabled={isBusy}>
                  <b>Діагностика</b>
                  <span>Логи та звіти про помилки Minecraft</span>
                </button>
                <div className="build-info-panel"><b>Інформація про збірку</b><div className="build-info-grid"><span>Версія Minecraft<strong>{active.version}</strong></span><span>Завантажувач<strong>{active.loader}</strong></span><span>Встановлення<strong>{active.installed ? "Готова до запуску" : "Потрібне завантаження"}</strong></span><span>Моди<strong>{active.mods}</strong></span><span>Ідентифікатор<strong>{active.id}</strong></span><span>Світи<strong>{worlds.length} у збірці</strong></span></div><button className="ghost" onClick={() => { setView("worlds"); void loadWorlds(); }}>Керувати світами <ChevronRight size={15}/></button></div>
              </div> : view === "snapshots" ? <div className="local-mods"><div className="local-mods-head"><b>Контрольні точки збірки</b><button className="primary" onClick={() => void createSnapshot()} disabled={snapshotBusy || !active.installed}>Створити копію</button></div><p className="lead">Зберігаються моди, конфігурації, ресурспаки та шейдери. Світи (saves) навмисно виключені. Перед відновленням OffGrid автоматично збереже поточний стан.</p>{snapshots.length ? snapshots.map(item => <div className="mod-card" key={item.id}><div className="mod-icon"><Package size={18}/></div><div className="mod-info"><b>{item.name}</b><small>{new Date(Number(item.created)*1000).toLocaleString()} · {(item.size/1024/1024).toFixed(1)} MB</small></div><button className="ghost" onClick={() => void restoreSnapshot(item)} disabled={snapshotBusy}>Відновити</button><button className="icon remove-mod" onClick={() => void removeSnapshot(item)}><X size={17}/></button></div>) : <p className="mod-empty">Контрольних точок ще немає.</p>}<div className="local-mods-head" style={{marginTop:24}}><b>Тестові версії Minecraft Java</b></div><p className="lead">Snapshot, Pre-release та Release Candidate встановлюються як окремі Vanilla-збірки. Не використовуй їх зі світами, які важливі для тебе.</p>{testVersions.slice(0,60).map(version => <div className="mod-card" key={version}><div className="mod-icon"><Download size={18}/></div><div className="mod-info"><b>{version}</b><small>Офіційна тестова версія Mojang</small></div><button className="ghost" onClick={() => void installTestVersion(version)} disabled={snapshotBusy}>Створити збірку</button></div>)}</div> : view === "worlds" ? <div className="local-mods">
                <div className="local-mods-head"><b>Світи цієї збірки ({worlds.length})</b><div className="row-actions"><button className="ghost" onClick={() => void importWorld()} disabled={worldBusy || isBusy}><Upload size={15}/> Імпортувати ZIP</button><button className="ghost" onClick={() => openFolder("saves")}><FolderOpen size={15}/> Папка світів</button></div></div>
                <div className="local-mod-search"><Search size={17}/><input value={worldQuery} onChange={e => setWorldQuery(e.target.value)} placeholder="Пошук світів…" aria-label="Пошук світів"/></div>
                {worldBusy ? <p className="mod-empty">Завантаження списку світів…</p> : filteredWorlds.length ? filteredWorlds.map(world => <div className="mod-card" key={world.name}><div className="mod-icon"><House size={19}/></div><div className="mod-info"><b>{world.name}</b><small>{(world.size_bytes / 1024 / 1024).toFixed(1)} MB · папка saves</small></div><button className="ghost" onClick={() => void exportWorld(world)} title="Експортувати світ"><Download size={16}/></button><button className="icon remove-mod" onClick={() => void deleteWorld(world)} title="Видалити світ"><X size={17}/></button></div>) : <p className="mod-empty">{worlds.length ? "За цим запитом світів не знайдено." : "У цій збірці ще немає світів."}</p>}
                <p className="lead shader-note">Імпорт приймає ZIP-архів одного світу з кореневою папкою. Якщо світ із такою назвою вже існує, імпорт буде зупинено без перезапису.</p>
              </div> : view === "modrinth" ? <div className="modrinth">
                {active.loader === "Vanilla" ? <p className="lead">Modrinth-моди потребують Fabric, Forge або NeoForge. Створи збірку з одним із цих завантажувачів.</p> : <>
                  <form className="mod-search" onSubmit={(e) => { e.preventDefault(); void searchMods(); }}>
                    <input value={modQuery} onChange={(e) => setModQuery(e.target.value)} placeholder="Пошук модів на Modrinth…" />
                    <select value={modSort} onChange={(e) => setModSort(e.target.value)} aria-label="Сортування модів">
                      <option value="relevance">Популярність</option><option value="downloads">Завантаження</option><option value="follows">Підписники</option><option value="newest">Дата публікації</option><option value="updated">Дата оновлення</option>
                    </select>
                    <button className="play small" type="submit" disabled={modLoading}><Search size={15} /> Знайти</button>
                  </form>
                  <div className="mod-results" ref={modResultsScrollRef}>
                    {modResults.map((mod) => <div className="mod-card" key={mod.project_id}>
                      {mod.icon_url ? <img src={mod.icon_url} alt="" /> : <div className="mod-icon"><Blocks size={20}/></div>}
                      <div className="mod-info"><b>{mod.title}</b><span>{mod.description}</span><small>{mod.author} · {mod.downloads.toLocaleString("uk-UA")} завантажень · {mod.follows.toLocaleString("uk-UA")} підписників</small></div>
                      {mod.installed
                        ? <button className="icon remove-mod" title="Видалити з цієї збірки" disabled={isBusy} onClick={() => void removeModrinth(mod.project_id)}><X size={18}/></button>
                        : <button className="icon install-mod" title="Встановити" disabled={isBusy} onClick={() => void installMod(mod.project_id)}><Download size={17}/></button>}
                    </div>)}
                    {!modResults.length && !modLoading && <p className="mod-empty">Модів не знайдено.</p>}
                    {modLoading && <p className="mod-empty">Завантаження каталогу Modrinth…</p>}
                  </div>
                  <button className="ghost load-more" onClick={() => void searchMods(true)} disabled={modLoading || modResults.length < 30}>Завантажити ще</button>
                </>}
              </div> : view === "shaders" ? <div className="modrinth">
                <form className="mod-search" onSubmit={(e) => { e.preventDefault(); void searchShaders(); }}>
                  <input value={shaderQuery} onChange={(e) => setShaderQuery(e.target.value)} placeholder="Пошук шейдерів на Modrinth…" />
                  <select value={shaderSort} onChange={(e) => setShaderSort(e.target.value)} aria-label="Сортування шейдерів">
                    <option value="relevance">Популярність</option><option value="downloads">Завантаження</option><option value="follows">Підписники</option><option value="newest">Дата публікації</option><option value="updated">Дата оновлення</option>
                  </select>
                  <button className="play small" type="submit" disabled={shaderLoading}><Search size={15}/> Знайти</button>
                </form>
                <div className="mod-results">
                  {shaderResults.map((shader) => <div className="mod-card" key={shader.project_id}>
                    <button className="asset-icon-open" title={`Детальніше про ${shader.title}`} onClick={() => void openAssetDetails(shader.project_id, "shader")}>{shader.icon_url ? <img src={shader.icon_url} alt="" /> : <div className="mod-icon"><Blocks size={20}/></div>}</button>
                    <div className="mod-info"><button className="asset-title-link" onClick={() => void openAssetDetails(shader.project_id, "shader")}>{shader.title}</button><span>{shader.description}</span><small>{shader.author} · {shader.downloads.toLocaleString("uk-UA")} завантажень · {shader.follows.toLocaleString("uk-UA")} підписників</small></div>
                    {shader.installed
                      ? <button className="icon remove-mod" title="Видалити шейдерпак" disabled={isBusy} onClick={() => void removeShaderModrinth(shader.project_id)}><X size={18}/></button>
                      : <button className="icon install-mod" title="Завантажити шейдерпак" disabled={isBusy} onClick={() => void installShader(shader.project_id)}><Download size={17}/></button>}
                  </div>)}
                  {!shaderResults.length && !shaderLoading && <p className="mod-empty">Шейдерів не знайдено.</p>}
                  {shaderLoading && <p className="mod-empty">Завантаження каталогу шейдерів…</p>}
                </div>
                <button className="ghost load-more" onClick={() => void searchShaders(true)} disabled={shaderLoading || shaderResults.length < 30}>Завантажити ще</button>
                <p className="lead shader-note">Шейдерпаки зберігаються у shaderpacks. Для їх запуску потрібен сумісний Iris або OptiFine; сам лаунчер не встановлює shader loader автоматично.</p>
              </div> : view === "shaderpacks" ? <div className="local-mods">
                <div className="local-mods-head"><b>Шейдерпаки цієї збірки ({localShaders.length})</b><button className="ghost" onClick={() => openFolder("shaderpacks")}><FolderOpen size={15}/> Відкрити папку</button></div>
                <div className="local-mod-search"><Search size={17}/><input value={localShaderQuery} onChange={e => setLocalShaderQuery(e.target.value)} placeholder="Пошук встановлених шейдерів…" aria-label="Пошук встановлених шейдерів"/></div>
                {filteredLocalShaders.length ? filteredLocalShaders.map((shader) => <div className="mod-card" key={shader.filename}>
                  <div className="mod-icon"><Blocks size={19}/></div>
                  <div className="mod-info"><b>{shader.filename}</b><small>{shader.enabled ? "Увімкнений" : "Вимкнений"} · {(shader.size / 1024 / 1024).toFixed(1)} MB</small></div>
                  <button className={`switch ${shader.enabled ? "on" : ""}`} role="switch" aria-checked={shader.enabled} title={shader.enabled ? "Вимкнути шейдерпак" : "Увімкнути шейдерпак"} onClick={() => void toggleShader(shader)}><span /></button>
                  <button className="icon remove-mod" title="Видалити" onClick={() => void deleteShader(shader)}><X size={17}/></button>
                </div>) : <p className="mod-empty">{localShaders.length ? "За цим запитом шейдерів не знайдено." : "У цій збірці поки немає шейдерпаків."}</p>}
              </div> : view === "resourcepacks" ? <div className="modrinth">
                <form className="mod-search" onSubmit={(e) => { e.preventDefault(); void searchResourcepacks(); }}>
                  <input value={resourceQuery} onChange={e => setResourceQuery(e.target.value)} placeholder="Пошук ресурспаків на Modrinth…" />
                  <select value={resourceSort} onChange={e => setResourceSort(e.target.value)}><option value="relevance">Популярність</option><option value="downloads">Завантаження</option><option value="follows">Підписники</option><option value="newest">Дата публікації</option><option value="updated">Дата оновлення</option></select>
                  <button className="play small" type="submit" disabled={resourceLoading}><Search size={15}/> Знайти</button>
                </form>
                <div className="mod-results">{resourceResults.map(item => <div className="mod-card" key={item.project_id}><button className="asset-icon-open" title={`Детальніше про ${item.title}`} onClick={() => void openAssetDetails(item.project_id, "resourcepack")}>{item.icon_url ? <img src={item.icon_url} alt=""/> : <div className="mod-icon"><Layers3 size={20}/></div>}</button><div className="mod-info"><button className="asset-title-link" onClick={() => void openAssetDetails(item.project_id, "resourcepack")}>{item.title}</button><span>{item.description}</span><small>{item.author} · {item.downloads.toLocaleString("uk-UA")} завантажень</small></div>{item.installed ? <button className="icon remove-mod" title="Видалити" onClick={() => void removeResourcepackModrinth(item.project_id)}><X size={18}/></button> : <button className="icon install-mod" title="Встановити" onClick={() => void installResourcepack(item.project_id)}><Download size={17}/></button>}</div>)}{!resourceResults.length && !resourceLoading && <p className="mod-empty">Ресурспаків не знайдено.</p>}{resourceLoading && <p className="mod-empty">Завантаження каталогу…</p>}</div>
                <button className="ghost load-more" onClick={() => void searchResourcepacks(true)} disabled={resourceLoading || resourceResults.length < 30}>Завантажити ще</button>
              </div> : view === "resourcepacks-installed" ? <div className="local-mods"><div className="local-mods-head"><b>Ресурспаки цієї збірки ({localResourcepacks.length})</b><button className="ghost" onClick={() => openFolder("resourcepacks")}><FolderOpen size={15}/> Відкрити папку</button></div><div className="local-mod-search"><Search size={17}/><input value={localResourcepackQuery} onChange={e => setLocalResourcepackQuery(e.target.value)} placeholder="Пошук встановлених ресурспаків…" aria-label="Пошук встановлених ресурспаків"/></div>{filteredLocalResourcepacks.length ? filteredLocalResourcepacks.map(item => <div className="mod-card" key={item.filename}><div className="mod-icon"><Layers3 size={19}/></div><div className="mod-info"><b>{item.filename}</b><small>{item.enabled ? "Увімкнений" : "Вимкнений"} · {(item.size / 1024 / 1024).toFixed(1)} MB</small></div><button className={`switch ${item.enabled ? "on" : ""}`} role="switch" aria-checked={item.enabled} onClick={() => void toggleResourcepack(item)}><span/></button><button className="icon remove-mod" onClick={() => void deleteResourcepack(item)}><X size={17}/></button></div>) : <p className="mod-empty">{localResourcepacks.length ? "За цим запитом ресурспаків не знайдено." : "У цій збірці поки немає ресурспаків."}</p>}</div> : <div className="local-mods">
                <div className="local-mods-head"><b>Моди цієї збірки ({localMods.length})</b><div className="row-actions"><button className="ghost" onClick={() => void checkModUpdates()} disabled={checkingModUpdates || isBusy || active?.loader === "Vanilla"}><Search size={15}/> {checkingModUpdates ? "Перевіряю…" : "Перевірити оновлення"}</button><button className="ghost" onClick={() => void checkModDependencies()} disabled={checkingDependencies || isBusy || active?.loader === "Vanilla"}><Search size={15}/> {checkingDependencies ? "Перевіряю залежності…" : "Перевірити залежності"}</button><button className="ghost" onClick={() => void transferMods()} disabled={isBusy || active?.loader === "Vanilla"}><Import size={15}/> Додати моди</button><button className="ghost" onClick={() => openFolder("mods")}><FolderOpen size={15}/> Відкрити папку</button></div></div>
                {dependencyIssues.length > 0 && <div className="mod-update-panel dependency-report">
                  <div className="local-mods-head"><b>Перевірка залежностей ({dependencyIssues.length})</b><button className="ghost" onClick={() => setDependencyIssues([])}>Закрити</button></div>
                  {dependencyIssues.map((issue, index) => <div className="mod-update-row" key={`${issue.mod_title}-${issue.dependency_title}-${index}`}>
                    <div className="mod-info"><b>{issue.dependency_title}</b><small>Потрібна для: {issue.mod_title}</small><small>{issue.detail}</small></div>
                    <span className={`dependency-status ${issue.status}`}>{issue.status === "missing" ? "Відсутня" : issue.status === "incompatible" ? "Несумісна" : "Не перевірено"}</span>
                  </div>)}
                  <small className="dependency-footnote">Перевірка використовує метадані Modrinth. Моди, встановлені вручну або без доступних метаданих, можуть залишитися неперевіреними.</small>
                </div>}
                {modUpdates.length > 0 && <div className="mod-update-panel">
                  <div className="local-mods-head">
                    <b>Доступні оновлення ({modUpdates.length})</b>
                    <div className="row-actions">
                      <button className="primary" onClick={() => void updateAllMods()} disabled={updatingModIds.length > 0}> {updatingModIds.length ? "Оновлюю…" : "Оновити всі сумісні"} </button>
                      <button className="ghost" onClick={() => setModUpdates([])}>Закрити</button>
                    </div>
                  </div>
                  {modUpdates.map((update) => <div className="mod-update-row" key={update.project_id}>
                    <div className="mod-info">
                      <b>{update.title}</b>
                      <small>Нова версія: {update.latest_version}</small>
                      <details className="mod-update-details">
                        <summary>Деталі файлів</summary>
                        <small>Поточні файли: {update.current_files.join(", ")}</small>
                        <small>Нові файли: {update.latest_files.join(", ")}</small>
                      </details>
                    </div>
                    <button className="ghost" onClick={() => void updateMod(update.project_id)} disabled={updatingModIds.includes(update.project_id) || updatingModIds.length > 0}>
                      {updatingModIds.includes(update.project_id) ? "Оновлюю…" : "Оновити"}
                    </button>
                  </div>)}
                </div>}
                <div className="local-mod-toolbar">
                  <div className="local-mod-search"><Search size={17}/><input value={localModQuery} onChange={(e) => setLocalModQuery(e.target.value)} placeholder="Пошук встановлених модів..." aria-label="Пошук встановлених модів"/></div>
                  <select value={localModFilter} onChange={(e) => setLocalModFilter(e.target.value)} aria-label="Фільтр модів"><option value="all">Усі моди</option><option value="enabled">Увімкнені</option><option value="disabled">Вимкнені</option></select>
                </div>
                <div className="local-mod-results-count">Знайдено: {filteredLocalMods.length} з {localMods.length}</div>
                {filteredLocalMods.length ? filteredLocalMods.map((mod) => <div className="mod-card" key={mod.filename}>
                  <div className="mod-icon"><Blocks size={19}/></div>
                  <div className="mod-info"><b>{mod.filename}</b><small>{mod.enabled ? "Увімкнений" : "Вимкнений"} · {(mod.size / 1024 / 1024).toFixed(1)} MB</small></div>
                  <button className={`switch ${mod.enabled ? "on" : ""}`} role="switch" aria-checked={mod.enabled} title={mod.enabled ? "Вимкнути мод" : "Увімкнути мод"} onClick={() => void toggleLocalMod(mod)}><span /></button>
                  <button className="icon remove-mod" title="Видалити" onClick={() => void deleteLocalMod(mod)}><X size={17}/></button>
                </div>) : <p className="mod-empty">{localMods.length ? "За цим запитом модів не знайдено." : "У цій збірці поки немає файлів модів."}</p>}
              </div>}
            </>
          ) : String(view) === "modpacks" ? (
            <div className="modrinth modpack-catalog">
              <div className="modpack-heading"><div><h1>Готові збірки</h1><p className="lead">Знаходь і встановлюй модпаки безпосередньо з Modrinth.</p></div><button className="ghost" onClick={() => setView("dashboard")}>На головну</button></div>
              <form className="mod-search modpack-search" onSubmit={(e) => { e.preventDefault(); void searchModpacks(); }}>
                <input value={modpackQuery} onChange={(e) => setModpackQuery(e.target.value)} placeholder="Пошук збірок за назвою…" />
                <button className="play small" type="submit" disabled={modpackLoading}><Search size={15}/> Знайти</button>
              </form>
              <div className="modpack-filters">
                <label>Версія Minecraft<select value={modpackVersion} onChange={(e)=>setModpackVersion(e.target.value)}><option value="">Усі версії</option>{gameVersions.map(v=><option key={v} value={v}>{v}</option>)}</select></label>
                <label>Завантажувач<select value={modpackLoader} onChange={(e)=>setModpackLoader(e.target.value)}><option value="">Усі</option><option value="fabric">Fabric</option><option value="forge">Forge</option><option value="neoforge">NeoForge</option></select></label>
                <label>Категорія<select value={modpackCategory} onChange={(e)=>setModpackCategory(e.target.value)}><option value="">Усі жанри</option><option value="adventure">Пригоди</option><option value="magic">Магія</option><option value="technology">Технології</option><option value="exploration">Дослідження</option><option value="optimization">Оптимізація</option><option value="lightweight">Легкі збірки</option><option value="multiplayer">Мультиплеєр</option><option value="combat">Бої</option><option value="quests">Квести</option><option value="kitchen-sink">Усе в одному</option></select></label>
                <label>Сортування<select value={modpackSort} onChange={(e)=>setModpackSort(e.target.value)}><option value="downloads">За завантаженнями</option><option value="follows">За популярністю</option><option value="newest">Найновіші</option><option value="updated">Оновлені</option><option value="relevance">За релевантністю</option></select></label>
              </div>
              <div className="modpack-filter-actions">
                <button className="ghost" type="button" onClick={() => {
                  setModpackQuery(""); setModpackVersion(""); setModpackLoader(""); setModpackCategory(""); setModpackSort("downloads");
                  setModpackOffset(0); setModpackResults([]);
                  void invoke<ModpackHit[]>("search_modpacks", { query: "", gameVersion: "", loader: "", category: "", sort: "downloads", offset: 0 }).then(setModpackResults).catch(e => setNotice(String(e)));
                }}>Скинути фільтри</button>
              </div>
              <div className="modpack-results">
                {modpackResults.map((pack) => <article className="modpack-card modpack-card-compact" key={pack.project_id}>
                  <button className="modpack-card-open" title={`Детальніше про ${pack.title}`} onClick={()=>void openModpackDetails(pack)}>{pack.icon_url ? <img src={pack.icon_url} alt=""/> : <div className="modpack-placeholder"><Blocks size={28}/></div>}</button>
                  <div className="modpack-info"><button className="modpack-title-link" onClick={()=>void openModpackDetails(pack)}>{pack.title}</button><p>{pack.description}</p><small>{pack.available_versions[0]?.name} · Minecraft {pack.available_versions[0]?.minecraft_version} · {pack.available_versions[0]?.loader}</small><small>{pack.downloads.toLocaleString("uk-UA")} завантажень · Оновлено {new Date(pack.date_modified).toLocaleDateString("uk-UA")}</small></div>
                  <div className="modpack-actions"><button className="play small" disabled={isBusy || !pack.available_versions.length} onClick={()=>void openModpackInstall(pack)}><Download size={15}/> Встановити</button><button className="ghost" disabled={!pack.available_versions.length} onClick={()=>makeModpackLink(pack.project_id,pack.available_versions[0].version_id)}><Share2 size={15}/> Поділитися</button></div>
                </article>)}
                {!modpackResults.length && !modpackLoading && <p className="mod-empty">Збірок не знайдено. Спробуй змінити фільтри.</p>}
                {modpackLoading && <p className="mod-empty">Завантаження каталогу Modrinth…</p>}
              </div>
              <button className="ghost load-more" onClick={()=>void searchModpacks(true)} disabled={modpackLoading || modpackResults.length < 30}>Завантажити ще</button>
            </div>
          ) : (
            <div className="empty">
              <h1>Створи першу збірку</h1>
              <p>Або імпортуй архів від друга — перетягни ZIP у це вікно.</p>
              <div className="empty-buttons">
                <button className="play small" onClick={openCreate}>
                  <Plus size={16} /> Нова збірка
                </button>
                <button className="ghost" onClick={pickImport}>
                  <Import size={16} /> Імпорт
                </button>
              </div>
            </div>
          )}
        </section>
      </div>

      <footer className="bar">
        <label className="nick">
          <span>Нікнейм</span>
          <input
            value={nick}
            maxLength={16}
            spellCheck={false}
            onChange={(e) => setNick(e.target.value.replace(/[^a-zA-Z0-9_]/g, ""))}
            onBlur={saveSettings}
          />
        </label>
        <div className="status">
          {busy ? (
            <>
              <div className="status-text">
                {progress ? `${progress.stage}${progress.total ? ` · ${progress.done}/${progress.total}` : "…"}` : notice}
              </div>
              <div className={`progress ${progress && progress.total ? "" : "indeterminate"}`}>
                <div
                  style={{ width: progress && progress.total ? `${(progress.done / progress.total) * 100}%` : undefined }}
                />
              </div>
            </>
          ) : (
            <div className="status-text">{notice}</div>
          )}
        </div>
        {active && <div className="console-mini" title="Останні повідомлення Minecraft">{consoleLog || "Консоль Minecraft"}</div>}
        {active && <div className="folder-actions">
          <button className="ghost" onClick={() => openFolder("mods")}><Blocks size={15}/> Папка модів</button>
          <button className="ghost" onClick={() => openFolder("root")}><FolderOpen size={15}/> Папка збірки</button>
        </div>}
        {isRunning ? <button className="play stop-game" onClick={stopMinecraft}><X size={17}/> Завершити гру</button> :
        <button className={`play ${isBusy ? "launching" : ""}`} onClick={play} disabled={!active || isBusy}>
          <Play size={18} fill="currentColor" /> {playLabel}
        </button>}
      </footer>

      {modal && (
        <div className="backdrop" onClick={() => (modal === "settings" ? closeSettings() : setModal(null))}>
          <div className={`modal ${modal === "diagnostics" ? "diagnostics-modal-shell" : ""}`} onClick={(e) => e.stopPropagation()}>
            {modal === "create" && (
              <>
                <div className="modal-head">
                  <h2>Нова збірка</h2>
                  <button className="icon" onClick={() => setModal(null)}>
                    <X size={18} />
                  </button>
                </div>
                <label className="field">
                  Назва
                  <input
                    autoFocus
                    value={newName}
                    placeholder="Наприклад, Survival"
                    onChange={(e) => setNewName(e.target.value)}
                    onKeyDown={(e) => e.key === "Enter" && newName.trim() && newVersion && create()}
                  />
                </label>
                <div className="field">
                  Тип
                  <div className="seg">
                    {["Vanilla", "Fabric", "Forge", "NeoForge"].map((l) => (
                      <button key={l} className={newLoader === l ? "on" : ""} onClick={() => setNewLoader(l)}>
                        {l}
                      </button>
                    ))}
                  </div>
                  <small>{newLoader === "Vanilla" ? "Чиста гра без модів." : `${newLoader} — завантажувач модифікацій.`}</small>
                </div>
                <label className="field">
                  Версія Minecraft
                  <select value={newVersion} onChange={(e) => setNewVersion(e.target.value)} disabled={!versions.length}>
                    {!versions.length && <option value="">Завантажую список…</option>}
                    {versions.map((v) => (
                      <option key={v} value={v}>
                        {v}
                      </option>
                    ))}
                  </select>
                </label>
                <div className="modal-actions">
                  <button className="ghost" onClick={() => setModal(null)}>
                    Скасувати
                  </button>
                  <button className="play small" onClick={create} disabled={!newName.trim() || !newVersion}>
                    Створити і завантажити
                  </button>
                </div>
              </>
            )}

            {modal === "settings" && (
              <div className="settings-modal">
                <div className="settings-header">
                  <div><span className="eyebrow">OFFGRID CONTROL</span><h2>Налаштування</h2></div>
                  <button className="icon" onClick={closeSettings} title="Закрити"><X size={18}/></button>
                </div>
                <div className="settings-layout">
                  <nav className="settings-nav" aria-label="Категорії налаштувань">
                    {([ ["profiles","Профілі"], ["minecraft","Minecraft"], ["java","Java"], ["interface","Інтерфейс"], ["skins","Скіни"], ["zerotier","ZeroTier"], ["maintenance","Обслуговування"] ] as const).map(([id,label]) => <button key={id} className={settingsTab===id?"on":""} onClick={()=>setSettingsTab(id)}>{label}</button>)}
                  </nav>
                  <div className="settings-content">
                    {settingsTab === "profiles" && <>
                      <section className="settings-section"><h3>Локальні профілі гравців</h3><p>Офлайн-ніки для запуску Minecraft. Вхід у Microsoft не потрібен. Кожен профіль має власний скін, пам'ять та улюблену збірку.</p>
                        <label className="field">Активний профіль<select value={nick} onChange={e=>void switchPlayerProfile(e.target.value)}>{Array.from(new Set([...playerProfiles,nick])).map(profile=><option key={profile} value={profile}>{profile}</option>)}</select></label>
                        <div className="profile-manage-row"><input value={profileToAdd} maxLength={16} onChange={e=>setProfileToAdd(e.target.value.replace(/[^a-zA-Z0-9_]/g,""))} placeholder="Новий нікнейм"/><button className="ghost" onClick={()=>void addPlayerProfile()} disabled={!profileToAdd.trim()}>Додати</button></div>
                        <small>Збережено профілів: {new Set([...playerProfiles,nick]).size}. Видалення профілю не видаляє його світи або файли Minecraft.</small>
                        <button className="ghost danger-outline" onClick={()=>void deletePlayerProfile()} disabled={playerProfiles.length<=1}>Видалити активний профіль</button>
                      </section>
                      <section className="settings-section"><h3>Персоналізація профілю</h3>
                        <div className="profile-skin-row"><div className="profile-skin-thumb">{skinImage ? <img src={skinImage} alt="Скін профілю"/> : <UserRound size={28}/>}</div><div><b>{skinLabel || "Стандартний скін"}</b><small>{skinImage ? "Скін збережений окремо для цього профілю" : "Для профілю ще не вибрано власний скін"}</small><button className="ghost" onClick={()=>{setModal(null);setView("skins");}}>Керувати скіном</button></div></div>
                        <label className="field">Оперативна пам'ять: <b>{ram} GB</b><input type="range" min={2} max={16} value={ram} onChange={e=>{const v=Number(e.target.value);setRam(v);updateActiveProfile({memory:v});}}/><small>Легкі збірки: 2–4 GB · більшість збірок з модами: 4–6 GB · важкі модпаки: 8–10 GB.</small></label>
                        <label className="field">Улюблена збірка<select value={profileData[nick]?.favoriteBuildId || ""} onChange={e=>updateActiveProfile({favoriteBuildId:e.target.value})}><option value="">Не вибрано</option>{instances.map(item=><option key={item.id} value={item.id}>{item.name} · {item.version}</option>)}</select><small>Після перемикання профілю лаунчер може швидко перейти до цієї збірки.</small></label>
                      </section>
                    </>}
                    {settingsTab === "minecraft" && <>
                      <section className="settings-section"><h3>Налаштування Minecraft для вибраної збірки</h3><label className="field">Поле зору: <b>{fov}</b><input type="range" min="30" max="110" value={fov} onChange={e=>setFov(Number(e.target.value))}/></label><label className="field">Чутливість миші: <b>{Math.round(sensitivity*200)}%</b><input type="range" min="0" max="1" step="0.01" value={sensitivity} onChange={e=>setSensitivity(Number(e.target.value))}/></label><label className="field">Мова гри<select value={gameLanguage} onChange={e=>setGameLanguage(e.target.value)}><option value="en_us">English (US)</option><option value="uk_ua">Українська</option><option value="ru_ru">Русский</option><option value="pl_pl">Polski</option><option value="de_de">Deutsch</option><option value="fr_fr">Français</option></select></label><button className="ghost" onClick={saveGameOptions} disabled={!active}>Зберегти налаштування для {active?.name || "збірки"}</button></section>
                    </>}
                    {settingsTab === "java" && <section className="settings-section"><h3>Java для Minecraft</h3><p>OffGrid автоматично завантажує потрібну версію Java під час встановлення збірки. Тут можна перевірити вже встановлені середовища.</p><button className="ghost" onClick={()=>void refreshJavaRuntimes()} disabled={javaBusy}>{javaBusy?"Перевіряю Java…":"Перевірити Java"}</button>{javaRuntimes.length===0?<small>Натисни «Перевірити Java», щоб побачити встановлені версії.</small>:<div className="java-runtime-list">{javaRuntimes.map(j=><div className="java-runtime" key={j.major}><span><b>Java {j.major}</b><small>{j.version || j.path}</small></span><b className={j.working?"java-ok":"java-error"}>{j.working?"Працює":"Помилка"}</b></div>)}</div>}</section>}
                    {settingsTab === "interface" && <section className="settings-section"><h3>Вікно лаунчера</h3><label className="field">Ширина: <b>{windowWidth} px</b><input type="range" min="1160" max="1800" step="20" value={windowWidth} disabled={fullscreen} onChange={e=>setWindowWidth(Number(e.target.value))}/></label><label className="field">Висота: <b>{windowHeight} px</b><input type="range" min="780" max="1200" step="20" value={windowHeight} disabled={fullscreen} onChange={e=>setWindowHeight(Number(e.target.value))}/></label><label className="check"><input type="checkbox" checked={fullscreen} onChange={e=>setFullscreen(e.target.checked)}/> Повноекранний режим</label><label className="check"><input type="checkbox" checked={minimizeToTray} onChange={e=>setMinimizeToTray(e.target.checked)}/> Згортати лаунчер у трей після запуску гри</label><p>Мінімальний розмір вікна — 1160 × 780 px.</p></section>}
                    {settingsTab === "zerotier" && <section className="settings-section"><h3>ZeroTier</h3><p>Автозапуск керує типом запуску системної служби ZeroTier разом із Windows. Для зміни налаштування Windows запросить підтвердження UAC.</p><label className="check"><input type="checkbox" checked={!!zeroTierStatus?.autostart_enabled} disabled={!zeroTierStatus?.installed} onChange={e=>void setZeroTierAutostart(e.target.checked)}/> Автоматично запускати ZeroTier разом із Windows</label><button className="ghost" onClick={()=>void refreshZeroTier(true, true)}>Оновити стан ZeroTier з правами Windows</button><small>OffGrid не зберігає API-токени ZeroTier. Список пристроїв береться з локального ZeroTier CLI.</small></section>}
                    {settingsTab === "skins" && <section className="settings-section"><h3>Система скінів</h3><label className="check"><input type="checkbox" checked={skinSystemEnabled} onChange={e=>{setSkinSystemEnabled(e.target.checked);localStorage.setItem("offgrid.skin.enabled",String(e.target.checked));}}/> Увімкнути систему скінів OffGrid</label><label className="check"><input type="checkbox" checked={askBeforeSkinMod} onChange={e=>{setAskBeforeSkinMod(e.target.checked);if(e.target.checked)setAutoInstallSkinMod(false);}}/> Запитувати перед встановленням CustomSkinLoader</label><label className="check"><input type="checkbox" checked={autoInstallSkinMod} onChange={e=>{setAutoInstallSkinMod(e.target.checked);if(e.target.checked)setAskBeforeSkinMod(false);}}/> Автоматично встановлювати CustomSkinLoader</label><p>Скін зберігається окремо для кожного локального профілю. Для видимості скінів іншим гравцям потрібен CustomSkinLoader у відповідних клієнтів.</p></section>}
                    {settingsTab === "maintenance" && <section className="settings-section"><h3>Обслуговування та діагностика</h3><p>Інструменти для пошуку причин проблем із запуском Minecraft.</p><button className="ghost" onClick={()=>void openDiagnostics()}>Відкрити діагностику активної збірки</button><div className="settings-warning"><b>Резервні копії</b><small>Перед ручним видаленням файлів або модів рекомендується зберігати резервні копії папки збірки.</small></div><button className="uninstall" onClick={async()=>{const ok=await ask("Видалити OffGrid Launcher з цього комп’ютера? Файли збірок і світи залишаться в папці даних.",{title:"Видалення OffGrid Launcher",kind:"warning",okLabel:"Видалити лаунчер",cancelLabel:"Скасувати"});if(ok)invoke("uninstall_launcher").catch(e=>setNotice(String(e)));}}>Видалити лаунчер</button><small className="about">OffGrid Launcher 1.6.17 · локальні профілі (без входу в акаунт)</small></section>}
                  </div>
                </div>
                <div className="settings-footer"><span>{notice || "Зміни зберігаються локально на цьому комп’ютері."}</span><button className="play small" onClick={closeSettings}>Зберегти й закрити</button></div>
              </div>
            )}

            {modal === "skinsinstall" && active && (
              <>
                <div className="modal-head"><h2>Бачити скіни інших гравців?</h2><button className="icon" onClick={() => { setModal(null); void launchSelected(false); }}><X size={18}/></button></div>
                <p className="lead">Для завантаження користувацьких скінів потрібен додатковий клієнтський мод CustomSkinLoader. Він буде встановлений лише в збірку «{active.name}». Сервер Minecraft змінювати не потрібно.</p>
                <p className="lead">Підтримка двох Offline-профілів і власного сервісу скінів ще перевіряється. Встановлення моду саме по собі не гарантує, що інші гравці побачать твій локальний скін.</p>
                <div className="modal-actions"><button className="ghost" onClick={() => void launchSelected(false)}>Скасувати</button><button className="play small" onClick={() => void launchSelected(true)}>ОК, встановити</button></div>
              </>
            )}
            {modal === "modpacklink" && (
              <>
                <div className="modal-head"><h2>Посилання на збірку</h2><button className="icon" onClick={()=>setModal(null)}><X size={18}/></button></div>
                <p className="lead">Надішли це посилання другу. Якщо OffGrid встановлений, відкриється вікно з цією збіркою та кнопкою встановлення.</p>
                <label className="field">Посилання<input readOnly value={modpackLink} onFocus={(e)=>e.currentTarget.select()}/></label>
                <div className="modal-actions"><button className="play small" onClick={()=>navigator.clipboard.writeText(modpackLink).then(()=>setNotice("Посилання скопійовано." )).catch(()=>setNotice("Виділи посилання та скопіюй його вручну."))}>Копіювати</button><button className="ghost" onClick={()=>setModal(null)}>Готово</button></div>
              </>
            )}
            {modal === "modpackinstall" && pendingModpackProject && (
              <>
                <div className="modal-head"><h2>Налаштування встановлення</h2><button className="icon" onClick={()=>setModal(null)}><X size={18}/></button></div>
                <p className="lead">Вибери сумісну версію Minecraft і завантажувач для «{pendingModpackProject.title}».</p>
                <div className="modpack-install-selects">
                  <label className="field">Версія Minecraft
                    <select value={installMcVersion} onChange={e => { const v=e.target.value; setInstallMcVersion(v); const nextLoader = installVersions.find(x => x.minecraft_version === v && (!installLoader || x.loader === installLoader))?.loader ?? ""; setInstallLoader(nextLoader); const next = installVersions.find(x => x.minecraft_version === v && (!nextLoader || x.loader === nextLoader)); setInstallVersionId(next?.version_id ?? ""); }}>
                      {availableInstallMcVersions.map(v=><option key={v} value={v}>{v}</option>)}
                    </select>
                  </label>
                  <label className="field">Завантажувач
                    <select value={installLoader} onChange={e => { const v=e.target.value; setInstallLoader(v); const next = installVersions.find(x => x.loader === v && (!installMcVersion || x.minecraft_version === installMcVersion)); setInstallVersionId(next?.version_id ?? ""); }}>
                      {availableInstallLoaders.map(v=><option key={v} value={v}>{v}</option>)}
                    </select>
                  </label>
                  <label className="field">Версія збірки
                    <select value={installVersionId} onChange={e=>setInstallVersionId(e.target.value)} disabled={installVersionsLoading || !matchingInstallVersions.length}>
                      {matchingInstallVersions.length ? matchingInstallVersions.map(v=><option key={`${v.version_id}-${v.minecraft_version}-${v.loader}`} value={v.version_id}>{v.name} · {v.date_published.slice(0,10)}</option>) : <option value="">Немає версій для цієї комбінації</option>}
                    </select>
                  </label>
                </div>
                <div className="modal-actions">
                  <button className="ghost" onClick={()=>setModal(null)}>Скасувати</button>
                  <button className="play small" disabled={isBusy || installVersionsLoading || !installVersionId} onClick={()=>void installModpack(pendingModpackProject.project_id,installVersionId)}><Download size={15}/> Встановити збірку</button>
                </div>
              </>
            )}
            {modal === "assetdetails" && (
              <div className="modpack-detail-modal asset-detail-modal">
                <div className="modal-head"><h2>{assetType === "shader" ? "Інформація про шейдерпак" : "Інформація про ресурспак"}</h2><button className="icon" onClick={()=>setModal(null)}><X size={18}/></button></div>
                {assetDetails && <div className="modpack-detail-hero"><div className="modpack-detail-asset-icon">{assetDetails.icon_url ? <img src={assetDetails.icon_url} alt=""/> : <div className="mod-icon"><Layers3 size={28}/></div>}</div><div><h2>{assetDetails.title}</h2><p>Автор: {assetDetails.author}</p><small>{assetDetails.downloads.toLocaleString("uk-UA")} завантажень · {assetDetails.follows.toLocaleString("uk-UA")} підписників · Оновлено {assetDetails.date_modified ? new Date(assetDetails.date_modified).toLocaleDateString("uk-UA") : "—"}</small></div></div>}
                <div className="modpack-detail-tabs"><button className={assetTab==="description"?"on":""} onClick={()=>setAssetTab("description")}>Опис</button><button className={assetTab==="versions"?"on":""} onClick={()=>setAssetTab("versions")}>Версії ({assetVersions.length})</button><button className={assetTab==="gallery"?"on":""} onClick={()=>setAssetTab("gallery")}>Скріншоти ({assetDetails?.gallery.length ?? 0})</button></div>
                <div className="modpack-detail-content">
                  {assetLoading && <p className="mod-empty">Завантаження інформації Modrinth…</p>}
                  {!assetLoading && assetDetails && assetTab==="description" && <><div className="chips"><span className="chip">{assetType === "shader" ? "Shader pack" : "Resource pack"}</span><span className="chip">{assetDetails.license}</span><span className="chip">{assetDetails.game_versions.length} версій Minecraft</span></div><div className="modpack-description-full"><ModpackMarkdown source={assetDetails.body || assetDetails.description || "Автор не додав опис."}/></div></>}
                  {!assetLoading && assetTab==="versions" && <div className="modpack-version-list">{assetVersions.map(v=><div className={assetSelectedVersion===v.version_id?"selected":""} key={v.version_id}><span><b>{v.name}</b><small>Minecraft {v.game_versions.join(", ") || "не вказано"} · {v.loaders.join(", ") || "minecraft"} · {v.version_type} · {v.date_published ? new Date(v.date_published).toLocaleDateString("uk-UA") : ""}</small></span><button className="ghost" onClick={()=>setAssetSelectedVersion(v.version_id)}>{assetSelectedVersion===v.version_id?"Обрано":"Вибрати"}</button></div>)}{!assetVersions.length && <p className="mod-empty">Доступних версій не знайдено.</p>}</div>}
                  {!assetLoading && assetDetails && assetTab==="gallery" && <div className="modpack-gallery">{assetDetails.gallery.map((url,i)=><button className="modpack-gallery-item" key={`${url}-${i}`} onClick={()=>setAssetGalleryIndex(i)}><img src={url} alt={`Скріншот ${i+1}`} loading="lazy"/></button>)}{!assetDetails.gallery.length && <p className="mod-empty">Автор не додав скриншоти.</p>}</div>}
                </div>
                <div className="modal-actions"><button className="ghost" onClick={()=>setModal(null)}>Закрити</button><button className="play small" disabled={isBusy || assetLoading || !assetSelectedVersion} onClick={()=>void installSelectedAssetVersion()}><Download size={15}/> Встановити вибрану версію</button></div>
                {assetGalleryIndex !== null && assetDetails?.gallery[assetGalleryIndex] && <div className="modpack-lightbox" onClick={()=>setAssetGalleryIndex(null)}><button className="icon lightbox-close" onClick={()=>setAssetGalleryIndex(null)}><X size={22}/></button><button className="lightbox-nav prev" onClick={e=>{e.stopPropagation();setAssetGalleryIndex((assetGalleryIndex-1+assetDetails.gallery.length)%assetDetails.gallery.length)}}>‹</button><div className="lightbox-image-viewport" onClick={e=>e.stopPropagation()}><img src={assetDetails.gallery[assetGalleryIndex]} alt="Скріншот"/></div><button className="lightbox-nav next" onClick={e=>{e.stopPropagation();setAssetGalleryIndex((assetGalleryIndex+1)%assetDetails.gallery.length)}}>›</button><span>{assetGalleryIndex+1} / {assetDetails.gallery.length}</span></div>}
              </div>
            )}
            {modal === "modpackdetails" && pendingModpackProject && (
              <div className="modpack-detail-modal">
                <div className="modal-head"><h2>Інформація про збірку</h2><button className="icon" onClick={()=>setModal(null)}><X size={18}/></button></div>
                <div className="modpack-detail-hero">
                  {pendingModpackProject.icon_url ? <img src={pendingModpackProject.icon_url} alt=""/> : <div className="modpack-placeholder"><Blocks size={30}/></div>}
                  <div><h2>{pendingModpackProject.title}</h2><p>Автор: {pendingModpack?.author || pendingModpackProject.author}</p><small>{pendingModpackProject.downloads.toLocaleString("uk-UA")} завантажень · {pendingModpackProject.follows.toLocaleString("uk-UA")} підписників</small></div>
                </div>
                <div className="modpack-detail-tabs">
                  <button className={modpackDetailTab==="description"?"on":""} onClick={()=>setModpackDetailTab("description")}>Опис</button>
                  <button className={modpackDetailTab==="mods"?"on":""} onClick={()=>setModpackDetailTab("mods")}>Моди ({pendingModpack?.mods.length ?? 0})</button>
                  <button className={modpackDetailTab==="versions"?"on":""} onClick={()=>setModpackDetailTab("versions")}>Версії ({modpackDetailVersions.length})</button>
                  <button className={modpackDetailTab==="gallery"?"on":""} onClick={()=>setModpackDetailTab("gallery")}>Скріншоти ({pendingModpack?.gallery.length ?? 0})</button>
                </div>
                <div className="modpack-detail-content">
                  {modpackDetailLoading && <p className="mod-empty">Завантаження інформації…</p>}
                  {!modpackDetailLoading && modpackDetailTab==="description" && <>
                    <div className="chips"><span className="chip">Minecraft {pendingModpack?.minecraft_version || pendingModpackProject.available_versions[0]?.minecraft_version}</span><span className="chip">{pendingModpack?.loader || pendingModpackProject.available_versions[0]?.loader}</span><span className="chip">{pendingModpack?.version_type || "release"}</span></div>
                    <div className="modpack-description-full"><ModpackMarkdown source={pendingModpack?.description || pendingModpackProject.description || "Автор не додав опис."}/></div>
                    {pendingModpack?.changelog && <details className="modpack-changelog"><summary>Зміни у вибраній версії</summary><p>{pendingModpack.changelog}</p></details>}
                  </>}
                  {!modpackDetailLoading && modpackDetailTab==="mods" && <>
                    <input value={modpackDetailModQuery} onChange={e=>setModpackDetailModQuery(e.target.value)} placeholder="Пошук модів у збірці…"/>
                    <div className="modpack-mod-list">{(pendingModpack?.mods || []).filter(name=>name.toLowerCase().includes(modpackDetailModQuery.toLowerCase())).map(name=><div key={name}><Blocks size={14}/><span>{name}</span></div>)}{!pendingModpack?.mods.length && <p className="mod-empty">Список модів не вдалося отримати з маніфесту цієї версії.</p>}</div>
                  </>}
                  {!modpackDetailLoading && modpackDetailTab==="versions" && <div className="modpack-version-list">{modpackDetailVersions.map(version=><div className={modpackDetailVersionId===version.version_id?"selected":""} key={`${version.version_id}-${version.minecraft_version}-${version.loader}`}><span><b>{version.name}</b><small>Minecraft {version.minecraft_version} · {version.loader} · {new Date(version.date_published).toLocaleDateString("uk-UA")}</small></span><button className="ghost" onClick={()=>void selectModpackDetailVersion(version)}>{modpackDetailVersionId===version.version_id?"Обрано":"Переглянути"}</button><button className="play small" disabled={isBusy} onClick={()=>void installModpack(pendingModpackProject.project_id,version.version_id)}><Download size={14}/> Встановити</button></div>)}</div>}
                  {!modpackDetailLoading && modpackDetailTab==="gallery" && <div className="modpack-gallery">{(pendingModpack?.gallery || []).map((url,i)=><button className="modpack-gallery-item" key={`${url}-${i}`} onClick={()=>setModpackLightboxIndex(i)} aria-label={`Збільшити скриншот ${i+1}`}><img src={url} alt={`Скріншот ${i+1}`} loading="lazy"/></button>)}{!pendingModpack?.gallery.length && <p className="mod-empty">Автор не додав скриншоти до цієї збірки.</p>}</div>}
                </div>
                <div className="modal-actions"><button className="ghost" onClick={()=>makeModpackLink(pendingModpackProject.project_id,modpackDetailVersionId || pendingModpackProject.available_versions[0]?.version_id)}>Поділитися</button><button className="play small" disabled={isBusy || !modpackDetailVersionId} onClick={()=>void installModpack(pendingModpackProject.project_id,modpackDetailVersionId)}><Download size={15}/> Встановити вибрану версію</button></div>
                {modpackLightboxIndex !== null && pendingModpack?.gallery?.[modpackLightboxIndex] && <div className="modpack-lightbox" onClick={()=>setModpackLightboxIndex(null)} onWheel={e=>{e.preventDefault();e.stopPropagation();setModpackLightboxZoom(z=>Math.min(4,Math.max(1,+(z+(e.deltaY<0?0.2:-0.2)).toFixed(2))))}} onMouseMove={e=>{if(!modpackLightboxDragging)return;setModpackLightboxPan({x:modpackLightboxDragStart.current.panX+e.clientX-modpackLightboxDragStart.current.x,y:modpackLightboxDragStart.current.panY+e.clientY-modpackLightboxDragStart.current.y})}} onMouseUp={()=>setModpackLightboxDragging(false)} onMouseLeave={()=>setModpackLightboxDragging(false)}>
                  <button className="icon lightbox-close" onClick={()=>setModpackLightboxIndex(null)}><X size={22}/></button>
                  <div className="lightbox-zoom-controls" onClick={e=>e.stopPropagation()}>
                    <button title="Зменшити" onClick={()=>setModpackLightboxZoom(z=>Math.max(1,+(z-0.25).toFixed(2)))}>−</button>
                    <span>{Math.round(modpackLightboxZoom*100)}%</span>
                    <button title="Збільшити" onClick={()=>setModpackLightboxZoom(z=>Math.min(4,+(z+0.25).toFixed(2)))}>+</button>
                    <button title="Скинути масштаб" onClick={()=>{setModpackLightboxZoom(1);setModpackLightboxPan({x:0,y:0})}}>Скинути</button>
                  </div>
                  <button className="lightbox-nav prev" onClick={e=>{e.stopPropagation();setModpackLightboxIndex((modpackLightboxIndex-1+pendingModpack.gallery.length)%pendingModpack.gallery.length)}}>‹</button>
                  <div className="lightbox-image-viewport" onClick={e=>e.stopPropagation()}>
                    <img src={pendingModpack.gallery[modpackLightboxIndex]} alt={`Скріншот ${modpackLightboxIndex+1}`} draggable={false}
                      style={{transform:`translate(${modpackLightboxPan.x}px, ${modpackLightboxPan.y}px) scale(${modpackLightboxZoom})`,cursor:modpackLightboxZoom>1?(modpackLightboxDragging?"grabbing":"grab"):"default"}}
                      onDoubleClick={()=>{setModpackLightboxZoom(z=>z>1?1:2);setModpackLightboxPan({x:0,y:0})}}
                      onMouseDown={e=>{if(modpackLightboxZoom<=1)return;e.preventDefault();setModpackLightboxDragging(true);modpackLightboxDragStart.current={x:e.clientX,y:e.clientY,panX:modpackLightboxPan.x,panY:modpackLightboxPan.y}}}/>
                  </div>
                  <button className="lightbox-nav next" onClick={e=>{e.stopPropagation();setModpackLightboxIndex((modpackLightboxIndex+1)%pendingModpack.gallery.length)}}>›</button>
                  <span>{modpackLightboxIndex+1} / {pendingModpack.gallery.length}</span>
                </div>}
              </div>
            )}
            {modal === "modpackpreview" && pendingModpack && (
              <>
                <div className="modal-head"><h2>Тобі надіслали збірку</h2><button className="icon" onClick={()=>setModal(null)}><X size={18}/></button></div>
                <h2>{pendingModpack.title}</h2>
                <p className="lead">{pendingModpack.version_name}</p>
                <div className="chips"><span className="chip">Minecraft {pendingModpack.minecraft_version}</span><span className="chip">{pendingModpack.loader}</span></div>
                {pendingModpack.changelog && <p className="lead">{pendingModpack.changelog.slice(0,700)}</p>}
                <div className="modal-actions"><button className="ghost" onClick={()=>setModal(null)}>Скасувати</button><button className="play small" disabled={isBusy} onClick={()=>void installModpack(pendingModpack.project_id,pendingModpack.version_id)}><Download size={15}/> Встановити збірку</button></div>
              </>
            )}
            {modal === "missingmods" && (
              <>
                <div className="modal-head"><h2>Потрібні додаткові моди</h2><button className="icon" onClick={() => setModal(null)}><X size={18}/></button></div>
                <p className="lead">Збірку «{missingModsInstanceName}» імпортовано. Автоматично встановлено модів: {importedModsCount}. Наступні моди не знайдено в базі даних Modrinth. Завантаж їх вручну або попроси друга надіслати файли .jar.</p>
                <div className="missing-mod-list">
                  {missingImportedMods.map((name, index) => <div className="missing-mod-item" key={`${name}-${index}`}><Blocks size={15}/><span>{name}</span><small>Потрібен вручну</small></div>)}
                </div>
                <p className="lead">Скопіюй отримані файли до папки <b>mods</b> цієї збірки. Після цього можна запускати гру.</p>
                <div className="modal-actions"><button className="ghost" onClick={() => setModal(null)}>Закрити</button><button className="play small" onClick={() => invoke("open_instance_folder", { id: missingModsInstanceId, kind: "mods" }).catch((e) => setNotice(String(e)))}><FolderOpen size={15}/> Відкрити папку модів</button></div>
              </>
            )}
            {(modal === "rename" || modal === "duplicate") && active && (
              <>
                <div className="modal-head">
                  <h2>{modal === "rename" ? "Перейменувати збірку" : "Створити копію збірки"}</h2>
                  <button className="icon" onClick={() => setModal(null)}><X size={18}/></button>
                </div>
                <p className="lead">{modal === "rename" ? "Вкажи нову назву. Файли та налаштування збірки не зміняться." : "Буде створено окрему копію файлів збірки, включно з модами, конфігураціями та світами. Оригінал залишиться без змін."}</p>
                <label className="field">Назва збірки
                  <input autoFocus maxLength={48} value={buildNameInput} onChange={(e) => setBuildNameInput(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") void submitBuildName(); }} />
                </label>
                <div className="modal-actions">
                  <button className="ghost" onClick={() => setModal(null)}>Скасувати</button>
                  <button className="play small" onClick={() => void submitBuildName()} disabled={!buildNameInput.trim() || busy !== null}>
                    {busy === "duplicate" ? "Копіюю…" : busy === "rename" ? "Зберігаю…" : modal === "rename" ? "Зберегти назву" : "Створити копію"}
                  </button>
                </div>
              </>
            )}
            {modal === "diagnostics" && (
              <div className="diagnostics-modal">
                <div className="diagnostics-header">
                  <div className="diagnostics-title">
                    <span className="eyebrow">OFFGRID SMART REPAIR V3</span>
                    <h2>Діагностика · {diagnosticsBuildName || active?.name || "Збірка Minecraft"}</h2>
                    <p>{diagnosticsBusy ? "Перевіряю останній запуск Minecraft…" : diagnostics ? `Знайдено звітів про аварійне завершення: ${diagnostics.crash_count}` : "Аналіз журналів Minecraft"}</p>
                  </div>
                  <button className="icon" onClick={() => setModal(null)} title="Закрити діагностику"><X size={18}/></button>
                </div>
                <div className="diagnostics-content">
                  {diagnosticsBusy ? <div className="diagnostics-loading"><Activity size={22}/><b>Збираю дані для діагностики…</b><span>Перевіряю crash-report, latest.log та встановлені моди.</span></div> : diagnostics && (
                    <>
                      <section className="smart-repair-panel">
                        <div className="smart-repair-heading"><Activity size={17}/><b>Smart Repair · Інтелектуальна діагностика</b><span>без автоматичних змін</span></div>
                        <p className="repair-summary"><b>Підсумок:</b> {diagnostics.summary}</p>
                        {diagnostics.findings.map((finding, index) => <article className={`repair-finding severity-${finding.severity}`} key={`${finding.title}-${index}`}>
                          <div className="repair-finding-title"><b>{finding.title}</b><small>{finding.severity === "critical" ? "Критично" : finding.severity === "high" ? "Високий пріоритет" : finding.severity === "medium" ? "Середній пріоритет" : "Інформація"}</small></div>
                          <p>{finding.detail}</p>
                          <small className="repair-evidence">Ознака: {finding.evidence}</small>
                          {finding.suspected_mods.length > 0 && <div className="repair-candidates"><b>Мод-власник знайденого класу:</b>{finding.suspected_mods.map(candidate => <div className="repair-candidate-item" key={`${candidate.filename}-${candidate.matched_class}`}><strong>{candidate.display_name}</strong><small>{candidate.filename}{candidate.mod_id ? ` · ID: ${candidate.mod_id}` : ""}{candidate.version ? ` · Версія: ${candidate.version}` : ""}</small><code>{candidate.matched_class}</code><small>Збіг: {candidate.confidence}</small><small>{candidate.reason}</small></div>)}</div>}
                          <small className="repair-confidence">Рівень впевненості евристики: {finding.confidence}</small>
                          <p className="repair-recommendation"><b>Що перевірити:</b> {finding.recommendation}</p>
                        </article>)}
                        <p className="repair-disclaimer">Це пошук відомих ознак у логах, а не гарантований діагноз. Файли збірки не змінюються.</p>
                      </section>
                      <div className="diagnostics-log-section">
                        <div className="view-tabs">
                          <button className={diagnosticsTab === "crash" ? "on" : ""} onClick={() => setDiagnosticsTab("crash")}>Останній звіт</button>
                          <button className={diagnosticsTab === "log" ? "on" : ""} onClick={() => setDiagnosticsTab("log")}>Останній лог</button>
                        </div>
                        {diagnosticsTab === "crash" && diagnostics.latest_crash_name && <small className="diagnostics-file-name">{diagnostics.latest_crash_name}</small>}
                        <pre className="diagnostics-output">{diagnosticsTab === "crash" ? (diagnostics.latest_crash || "Звіт про аварійне завершення не знайдено. Основні відомості доступні у latest.log.") : diagnostics.latest_log}</pre>
                      </div>
                    </>
                  )}
                </div>
                <div className="diagnostics-footer">
                  <span>{diagnosticsInstanceId ? "Діагностика лише читає файли збірки та нічого не змінює." : "Вибери збірку, щоб переглянути діагностику."}</span>
                  <div className="diagnostics-footer-actions">
                    <button className="ghost" onClick={() => void openDiagnosticsFor(diagnosticsInstanceId || active?.id || "", diagnosticsBuildName || active?.name || "")} disabled={diagnosticsBusy || !(diagnosticsInstanceId || active?.id)}>Оновити</button>
                    <button className="ghost" onClick={() => {
                      const text = diagnosticsTab === "crash" ? (diagnostics?.latest_crash || "") : (diagnostics?.latest_log || "");
                      void navigator.clipboard.writeText(text).then(() => setNotice("Текст діагностики скопійовано.")).catch(() => setNotice("Не вдалося скопіювати текст."));
                    }} disabled={!diagnostics}>Копіювати текст</button>
                    <button className="play small" onClick={() => diagnosticsInstanceId && invoke("open_instance_folder", { id: diagnosticsInstanceId, kind: "root" }).catch((e) => setNotice(String(e)))} disabled={!diagnosticsInstanceId}>Відкрити папку збірки</button>
                  </div>
                </div>
              </div>
            )}
            {modal === "importchoice" && (
              <>
                <div className="modal-head"><h2>Імпортувати збірку</h2><button className="icon" onClick={() => setModal(null)}><X size={18}/></button></div>
                <p className="lead">Вибери спосіб імпорту збірки в OffGrid.</p>
                <div className="import-choice-grid">
                  <button className="import-choice" onClick={() => { setModal(null); void pickImport(); }}><Upload size={22}/><b>Імпорт ZIP</b><small>Відкрити архів збірки з комп'ютера</small></button>
                  <button className="import-choice" onClick={() => { setModal("linkimport"); setShareImportUrl(""); }}><Share2 size={22}/><b>За посиланням</b><small>Імпортувати збірку через OffGrid-посилання</small></button>
                </div>
              </>
            )}
            {modal === "linkimport" && (
              <>
                <div className="modal-head"><h2>Імпорт за посиланням</h2><button className="icon" onClick={()=>setModal(null)}><X size={18}/></button></div>
                <p className="lead">Встав зашифроване посилання OffGrid. Маніфест міститься в самому посиланні; моди з Modrinth завантажаться автоматично.</p>
                <label className="field">Посилання<input value={shareImportUrl} onChange={(e)=>setShareImportUrl(e.target.value)} placeholder="offgrid://import/#…"/></label>
                <div className="modal-actions"><button className="ghost" onClick={()=>setModal(null)}>Скасувати</button><button className="play small" onClick={importShareLink}>Імпортувати</button></div>
              </>
            )}
            {modal === "share" && active && (
              <>
                <div className="modal-head">
                  <h2>Поділитися збіркою</h2>
                  <button className="icon" onClick={() => setModal(null)}>
                    <X size={18} />
                  </button>
                </div>
                <p className="lead">
                  Лаунчер запакує «{active.name}» (моди, конфіги, ресурспаки) в один ZIP. Друг імпортує його в себе через
                  «Імпорт збірки» або перетягне файл у вікно.
                </p>
                <label className="check">
                  <input type="checkbox" checked={includeSaves} onChange={(e) => setIncludeSaves(e.target.checked)} />
                  Додати світи (saves) — архів буде більшим
                </label>
                {shareUrl && <label className="field">Посилання для друга<input readOnly value={shareUrl} onFocus={(e) => e.currentTarget.select()} /></label>}
                <div className="modal-actions">
                  <button className="ghost" onClick={() => setModal(null)}>
                    Скасувати
                  </button>
                  <button className="ghost" onClick={() => void createShareLink()}>
                    Створити посилання
                  </button>
                  <button className="play small" onClick={share}>
                    Створити ZIP…
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
