export type GameId = "nte" | "silver_palace";
export type Theme = "dark" | "light";
export interface GameSettings {
  source_dir: string;
  output_dir: string;
  mod_name: string;
  auto_number: boolean;
  verify_strict: boolean;
}
export interface Settings {
  active_game: GameId;
  theme: Theme;
  games: Record<GameId, GameSettings>;
}
export interface BuildOptions extends GameSettings { game: GameId }
export type Stage = "Preparing" | "Copying" | "PrePackFix" | "Packaging" | "Verifying" | "Publishing" | "Completed" | "Failed" | "Cancelled";
export type Level = "info" | "warning" | "error";
export interface BuildProgress { stage: Stage; percent: number; level: Level; line: string }
export interface BuildResult {
  output_dir: string; pak: string; utoc: string; ucas: string;
  total_bytes: number; indexed_chunk_count: number; verified: boolean;
}
export interface Profile {
  id: GameId; display_name: string; engine_version: string; expected_root: string;
  tool_layer: string; hook_name: string; hook_required: boolean; default_strict: boolean;
}
export interface GameInfo {
  profile: Profile;
  tools: { name: string; path: string | null; required: boolean }[];
  detected_output: string | null;
}
export interface ScanReport {
  file_count: number; uasset_count: number; uexp_count: number; ubulk_count: number;
  total_bytes: number; has_content: boolean; has_game_root: boolean;
  orphan_uasset_count: number; warnings: string[]; suggested_root: string | null;
}
export interface OutputPreview { name: string; existing: string[] }
export interface Lookup<T> { data?: T; error?: string; loading: boolean }
export const games = {
  nte: { label: "NTE", fullName: "NTE 异环", engine: "UE5.6", root: "HT/Content", dropSubpath: "HT/Content/Characters" },
  silver_palace: { label: "SP", fullName: "Silver Palace", engine: "UE5.4", root: "SilverPalace/Content", dropSubpath: "SilverPalace/Content" },
} as const;
const defaults = (): GameSettings => ({
  source_dir: "", output_dir: "", mod_name: "Mod_P", auto_number: false, verify_strict: true,
});
export const initialSettings: Settings = {
  active_game: "nte", theme: "dark", games: { nte: defaults(), silver_palace: defaults() },
};
