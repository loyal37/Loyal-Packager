# Loyal Packager

A multi-game Unreal Engine IoStore mod packager built with **Tauri v2 (Rust + React + TypeScript + Tailwind CSS)**.  
It ships full **Neverness to Everness (NTE · UE 5.6)** packaging and morph-target repair support, along with a modular architecture prepared for **Silver Palace (SP · UE 5.4)**.

## Features

- **NTE (`UE5_6`) Full Production Pipeline**
  - Copies cooked assets into an isolated `%TEMP%\Loyal-Packager\<uuid>\staging` workspace so original files are never modified.
  - Runs `tools/nte/NteMorphTargetPatch.exe` (with GBK / CP936 output decoding) to repair MorphTarget serialization compatibility.
  - Converts Legacy `.uasset` / `.uexp` / `.ubulk` trees directly to Zen IoStore (`.pak` / `.utoc` / `.ucas`) using `tools/common/retoc.exe to-zen --version UE5_6` with co-located `oo2core_9_win64.dll`.
  - Verifies container integrity via `retoc verify` and `retoc list` before publishing.
  - Supports hot-reload-friendly `_P` auto-numbering (`Mod_P` → `Mod_1_P`, `Mod_2_P`, …) compatible with `HT Reload`.
  - Publishes atomically with `.tmp` staging, `.backup` swaps, automatic rollback on failure, and Windows Job Object process-tree cancellation.
- **Silver Palace (`UE5_4`) Extensible Profile**
  - Dedicated game profile (`src-tauri/src/games/silver_palace.rs`) configured for `UE5_4` and `SilverPalace/Content`.
  - Auto-detects local `SilverPalace\Content\Paks\MOD` output folders when present.
  - Place both uncompressed v3/v4 maps, `vanilla_ue54.usmap` and `SilverPalace.usmap`, in `tools/sp/`. The Rust pre-pack hook automatically remaps UE 5.4.4 Editor-cooked `-unversioned` Legacy `.uasset` / `.uexp` pairs to Silver Palace's UE 5.4.1 property slots in staging. Use original vanilla cooks as input on every build.
  - Tagged packages pass through unchanged. The hook reports removed properties and skips unknown generated class instances. A parse failure on a changed native schema stops packaging.
  - The remapper reads Slate UI fields such as `SlateBrush.ImageSize` as two 32-bit floats and preserves their bytes. If an earlier build failed with `无效的 UPS 片段` at this field, rebuild from the original cooked files using the bundled mappings.
  - For unversioned `SkeletalMesh` exports the SP hook checks the final inline LOD, inserts the empty render resource used by Silver Palace, and updates the legacy resource table and export offsets. This runs in staging even if the property layout is unchanged. Ambiguous LOD boundaries or inconsistent resource records stop the build before publication.
  - For cooked character meshes with `pelvis` directly under `root`, the hook checks for a uniform 100× root scale and unit scales on all descendants. It resets that root scale to 1 and multiplies every descendant's local reference translation by the original scale. This preserves joint positions, rotations and vertex data. The build log reports how many meshes were normalized. Source files and separate skeleton assets stay unchanged.
  - On character meshes with inline LODs, the SP hook checks the `Body` slot and slots with a `Skin` or `Skin01`-style token in the slot or material name. If the entire section has a constant, backward-facing outline normal, it rebuilds the vertex color B/A channels from the mesh normals and tangents. It preserves R/G, varying B/A values and valid outline normals. The build log reports the number of repaired vertices. Unsupported layouts keep their original colors.
  - After conversion the packager reads the affected packages back using `retoc get`. It compares the Zen bulk map, export ranges and serialized bytes against staging. This structural check also runs with `--no-strict-verify`. Use an output directory outside the game's Paks folder for an initial build. Runtime compatibility still needs an in-game test.
  - The optional `tools/sp/SpPrePackPatch.exe` runs after native remapping and before `retoc to-zen --version UE5_4`. If the maps are incomplete, only the external patch runs when available. A warning appears when neither fix is available.
- **Dual-Theme Studio Interface**
  - Full-bleed split-pane desktop UI with drag-and-drop source staging, live asset metrics, automatic parent-root fix suggestions, and built-in per-game workspaces (`workspace/NTE/HT/Content/Characters` and `workspace/SP/SilverPalace/Content`).
  - Distinct visual themes tailored to each preset (**NTE** urban cyber-blue vs. **SP** midnight Victorian gold) in both dark and light modes.
  - Per-game persistent settings saved to `%LOCALAPPDATA%\Loyal Packager\settings.json`.

## Prerequisites

- Windows x64 (WebView2 runtime, included on Windows 10/11)
- [Node.js](https://nodejs.org/) 20+
- [Rust](https://www.rust-lang.org/) 1.89+
- External tool binaries (not committed to this repository; place locally before running or packaging):
  - `tools/common/retoc.exe` ([trumank/retoc](https://github.com/trumank/retoc))
  - `tools/common/oo2core_9_win64.dll` (Oodle runtime, co-located with `retoc.exe`)
  - `tools/nte/NteMorphTargetPatch.exe` (required for NTE morph-target repair)
  - See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for license details.

## Development & Build

```powershell
# Install frontend dependencies
npm install

# Run in desktop dev mode (Vite + Tauri)
npm run tauri dev

# Type-check and build frontend
npm run build

# Run Rust core unit tests
cargo test --manifest-path src-tauri/Cargo.toml --no-default-features

# Build Release desktop executable (without installer)
npm run tauri -- build --no-bundle

# Build full Release NSIS installer
npm run tauri build
```

## Headless CLI

A headless CLI binary (`loyal_pack_cli`) shares the exact same Rust packaging pipeline for scripting and automated verification:

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --no-default-features --bin loyal_pack_cli -- `
  --game nte `
  --source "workspace\NTE" `
  --output "dist_mod" `
  --name Mod_P
```

Optional flags:
- `--auto-number`: Increment `_P` patch rank based on existing containers in `--output`.
- `--no-strict-verify`: Allow non-fatal `retoc verify` warnings for `silver_palace` (NTE always enforces strict verification).

## Project Layout

```text
src/                           # React + TypeScript + Tailwind frontend
src-tauri/
  src/
    games/                     # Per-game profiles & PrePackHook implementations (nte.rs, silver_palace.rs)
    pipeline/                  # Validation, auto-numbering, runner, atomic publish & build orchestration
    bin/loyal_pack_cli.rs      # Headless CLI entrypoint
    desktop.rs                 # Tauri v2 IPC commands & window lifecycle
    settings.rs                # Per-game JSON settings persistence
    tools.rs                   # Layered tool discovery & workspace initialization
tools/
  common/                      # retoc.exe (+ local oo2core_9_win64.dll, gitignored)
  nte/                         # NteMorphTargetPatch.exe
  sp/                          # vanilla_ue54.usmap, SilverPalace.usmap, optional SpPrePackPatch.exe
licenses/                      # Upstream third-party license texts
```

## Third-Party Components

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and the `licenses/` directory for upstream attributions and licenses.
