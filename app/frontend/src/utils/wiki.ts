import type { AssetCatalog, WikiCatalogData } from "../types";

export function slugify(str: string): string {
  return String(str || "")
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9]/g, "");
}

export interface WikiIndex {
  perk: Record<string, any>;
  addon: Record<string, any>;
  item: Record<string, any>;
  offering: Record<string, any>;
  character: Record<string, any>;
  any: Record<string, any>;
}

export function buildWikiIndex(data: WikiCatalogData | null): WikiIndex {
  const idx: WikiIndex = {
    perk: {},
    addon: {},
    item: {},
    offering: {},
    character: {},
    any: {},
  };
  if (!data) return idx;

  const groups: Array<[keyof Omit<WikiIndex, "any">, Record<string, any>]> = [
    ["perk", data.perks || {}],
    ["addon", data.addons || {}],
    ["item", data.items || {}],
    ["offering", data.offerings || {}],
    ["character", data.characters || {}],
  ];

  for (const [kind, dict] of groups) {
    for (const [id, entry] of Object.entries(dict)) {
      if (!entry) continue;
      const kId = id.toLowerCase();
      const kName = String(entry.name || "").toLowerCase();
      const sId = slugify(id);
      const sName = slugify(entry.name || "");
      idx[kind][kId] = entry;
      if (kName) idx[kind][kName] = entry;
      if (sId) idx[kind][sId] = entry;
      if (sName) idx[kind][sName] = entry;
      if (kind === "character" && kName.startsWith("the ")) {
        const shortName = kName.slice(4);
        idx.character[shortName] = entry;
        idx.character[slugify(shortName)] = entry;
      }
      idx.any[kId] = entry;
      if (kName) idx.any[kName] = entry;
      if (sId) idx.any[sId] = entry;
      if (sName) idx.any[sName] = entry;
    }
  }
  return idx;
}

export function lookupWiki(index: WikiIndex, kind: string, raw: string | null | undefined): any {
  if (!raw) return null;
  const trimmed = String(raw).trim();
  const lower = trimmed.toLowerCase();
  const s = slugify(trimmed);
  const bucket = (index as any)[kind] || index.any;
  return bucket[lower] || bucket[s] || index.any[lower] || index.any[s] || null;
}

export function cleanFallbackName(raw: string): string {
  return String(raw || "")
    .replace(/^(Addon_[A-Za-z0-9]+_|ADDON_[A-Za-z0-9]+_|Item_Camper_|Item_Slasher_|Camper_|Slasher_)/, "")
    .replace(/_/g, " ");
}

export function displayWikiName(index: WikiIndex, kind: string, raw: string | null | undefined): string {
  if (!raw) return "";
  const entry = lookupWiki(index, kind, raw);
  return entry?.name || cleanFallbackName(raw);
}

export function resolveAssetImage(
  index: WikiIndex,
  assets: AssetCatalog | null,
  kind: "perk" | "addon" | "item" | "offering" | "character" | "map",
  raw: string | null | undefined
): string | null {
  if (!raw) return null;
  const mapByKind =
    kind === "perk"
      ? assets?.perks
      : kind === "addon"
        ? assets?.addons
        : kind === "item"
          ? assets?.items
          : kind === "offering"
            ? assets?.offerings
            : kind === "map"
              ? assets?.maps
              : assets?.characters;

  if (mapByKind?.[raw]) return mapByKind[raw];

  if (kind === "character") {
    const stripped = raw.replace(/^The\s+/i, "").trim();
    if (mapByKind?.[stripped]) return mapByKind[stripped];
    if (mapByKind?.[`The ${stripped}`]) return mapByKind[`The ${stripped}`];
  }

  const entry = lookupWiki(index, kind, raw);
  if (entry) {
    if (entry.name && mapByKind?.[entry.name]) return mapByKind[entry.name];
    if (entry.id && mapByKind?.[entry.id]) return mapByKind[entry.id];
    if (entry.image) return entry.image;
  }
  return null;
}

export function fmtNum(n: number | null | undefined): string {
  return Number(n || 0).toLocaleString("pt-BR");
}

export function fmtDur(sec: number | null | undefined): string {
  if (!sec || sec <= 0) return "-";
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  if (h > 0) return `${h}h${String(m).padStart(2, "0")}m`;
  return `${m}m${String(s).padStart(2, "0")}s`;
}

const KIND_PT: Record<string, string> = {
  perk: "Perk",
  addon: "Complemento",
  item: "Item",
  offering: "Oferenda",
};

const RARITY_PT: Record<string, string> = {
  common: "Comum",
  uncommon: "Incomum",
  rare: "Raro",
  veryrare: "Muito Raro",
  ultrarare: "Ultra Raro",
  visceral: "Visceral",
  event: "Evento",
};

const ROLE_PT: Record<string, string> = {
  survivor: "Sobrevivente",
  killer: "Assassino",
  shared: "Compartilhado",
};

export function labelKind(kind: string, lang: string): string {
  if (lang === "pt-br") return KIND_PT[kind.toLowerCase()] || kind.toUpperCase();
  return kind.toUpperCase();
}

export function labelRarity(rarity: string | null | undefined, lang: string): string {
  if (!rarity) return "";
  if (lang === "pt-br") return RARITY_PT[rarity.toLowerCase()] || rarity;
  return rarity;
}

export function labelRole(role: string | null | undefined, lang: string): string {
  if (!role) return "";
  if (lang === "pt-br") return ROLE_PT[role.toLowerCase()] || role;
  return role;
}

const POWER_TO_KILLER: Record<string, string> = {
  Item_Slasher_Beartrap: "The Trapper",
  Item_Slasher_CloakBell: "The Wraith",
  Item_Slasher_Chainsaw: "The Hillbilly",
  Item_Slasher_Blinker: "The Nurse",
  Item_Slasher_Stalker: "The Shape",
  Item_Slasher_PhantomTrap: "The Hag",
  Item_Slasher_Killer07Item: "The Doctor",
  Item_Slasher_Hatchet: "The Huntress",
  Item_Slasher_LFChainsaw: "The Cannibal",
  Item_Slasher_DreamInducer: "The Nightmare",
  Item_Slasher_ReverseBearTrap: "The Pig",
  Item_Slasher_GasBomb: "The Clown",
  Item_Slasher_PhaseWalker: "The Spirit",
  Item_Slasher_Frenzy: "The Legion",
  Item_Slasher_PlaguePower: "The Plague",
  Item_Slasher_GhostPower: "The Ghost Face",
  Item_Slasher_QatarKillerPower: "The Demogorgon",
  Item_Slasher_Kanobo: "The Oni",
  Item_Slasher_HarpoonRifle: "The Deathslinger",
  Item_Slasher_TormentMode: "The Executioner",
  Item_Slasher_K21Power: "The Blight",
  Item_Slasher_K22Power: "The Twins",
  Item_Slasher_ThrowingKnives: "The Trickster",
  Item_Slasher_K24Power: "The Nemesis",
  Item_Slasher_K25Power: "The Cenobite",
  Item_Slasher_K26Power: "The Artist",
  Item_Slasher_K27Power: "The Onryō",
  Item_Slasher_K28Power: "The Dredge",
  Item_Slasher_K29Power: "The Mastermind",
  Item_Slasher_K30Power: "The Knight",
  Item_Slasher_K31Power: "The Skull Merchant",
  Item_Slasher_K32Power: "The Singularity",
  Item_Slasher_K33Power: "The Xenomorph",
  Item_Slasher_K34Power: "The Good Guy",
  Item_Slasher_K35Power: "The Unknown",
  Item_Slasher_K36Power: "The Lich",
  Item_Slasher_K37Power: "The Dark Lord",
  Item_Slasher_K38Power: "The Houndmaster",
  Item_Slasher_K39Power: "The Ghoul",
  Item_Slasher_K40Power: "The Animatronic",
  Item_Slasher_K41Power: "The Krasue",
  Item_Slasher_K42Power: "The First",
  Item_K43Power: "The Slasher",
  Item_Slasher_K43Power: "The Slasher",
  Item_K44Power: "The Judgment",
  Item_Slasher_K44Power: "The Judgment",
  Item_K45Power: "The Terrifier",
  Item_Slasher_K45Power: "The Terrifier",
};

export function resolveEntryOwner(index: WikiIndex, entry: any): string | null {
  if (!entry) return null;
  if (entry.owner) return entry.owner;
  if (Array.isArray(entry.parents)) {
    for (const p of entry.parents) {
      if (POWER_TO_KILLER[p]) return POWER_TO_KILLER[p];
      const m = /^Item_(?:Slasher_)?(K\d+)Power$/.exec(p);
      if (m) {
        const ch = lookupWiki(index, "character", m[1]);
        if (ch?.name) return ch.name;
      }
    }
  }
  return null;
}

export function rarityClass(rarity: string | null | undefined): string {
  if (!rarity || rarity === "none") return "";
  return `rarity-${String(rarity).toLowerCase()}`;
}
