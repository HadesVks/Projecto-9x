import React from "react";
import { AbsoluteFill, Audio, Sequence, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig } from "remotion";
import {
  ArchitectureGrid,
  BottomProgress,
  CodeTerminalCard,
  ComparisonSplit,
  GridBackdrop,
  ImpactStamp,
  KaraokeBar,
  PALETTES,
  StatAlertCard,
  TerminalTopBar,
  WordChunk,
} from "./components/RemocnKit";
import { VisualIcon } from "./components/VisualIcons";

export interface SceneSpec {
  id: number;
  kicker?: string;
  title: string;
  block: string;
  icon?: string;
  stamp?: string;
  stat?: string;
  stat_label?: string;
  left_title?: string;
  left_sub?: string;
  right_title?: string;
  right_sub?: string;
  badge?: string;
  items?: string[];
  startFrame: number;
  durationFrames: number;
}

export interface JobSpec {
  fps: number;
  totalFrames: number;
  stylePreset: string;
  brandSlug: string;
  audioFile: string;
  scenes: SceneSpec[];
  wordChunks: WordChunk[];
}

const SceneView: React.FC<{ scene: SceneSpec; index: number; total: number; paletteKey: string }> = ({
  scene,
  index,
  total,
  paletteKey,
}) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const palette = PALETTES[paletteKey] || PALETTES.tech_proxmox;
  const enter = spring({ frame, fps, config: { damping: 14, stiffness: 140 } });
  const exit = interpolate(
    frame,
    [Math.max(1, scene.durationFrames - 10), scene.durationFrames],
    [1, 0],
    { extrapolateLeft: "clamp", extrapolateRight: "clamp" }
  );

  const block = (scene.block || "visual_stat").toLowerCase();
  const showVisualCard = block === "visual_stat" || block === "stamp_stat" || block === "stat_alert";

  return (
    <AbsoluteFill
      style={{
        padding: "160px 64px 370px 64px",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        gap: 30,
        opacity: enter * exit,
        transform: `translateY(${interpolate(enter, [0, 1], [32, 0])}px)`,
      }}
    >
      <div
        style={{
          fontFamily: "DejaVu Sans Mono, monospace",
          fontSize: 28,
          fontWeight: 800,
          color: palette.secondary,
          letterSpacing: 4,
        }}
      >
        {scene.kicker || `${String(index + 1).padStart(2, "0")} / ${String(total).padStart(2, "0")}`}
      </div>

      <h1
        style={{
          margin: 0,
          fontSize: scene.title.length > 18 ? 58 : scene.title.length > 13 ? 66 : 74,
          fontWeight: 900,
          color: "#FFFFFF",
          textAlign: "center",
          lineHeight: 1.06,
          maxWidth: 920,
          overflowWrap: "break-word",
        }}
      >
        {scene.title}
      </h1>

      {scene.stamp && <ImpactStamp text={scene.stamp} />}

      {showVisualCard && (
        <div
          style={{
            width: 840,
            height: 360,
            borderRadius: 30,
            backgroundColor: "rgba(20, 24, 30, 0.92)",
            border: `2px solid ${palette.accent}55`,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            boxShadow: "0 24px 64px rgba(0,0,0,0.55)",
          }}
        >
          <VisualIcon name={scene.icon || "lightning"} accent={palette.accent} size={230} />
        </div>
      )}

      {(block === "stamp_stat" || block === "visual_stat" || block === "stat_alert") && (
        <StatAlertCard
          headline={scene.stat || "100%"}
          subline={scene.stat_label || scene.title}
          accent={block === "stat_alert" ? palette.danger : palette.accent}
          delay={10}
        />
      )}

      {block === "comparison_split" && (
        <ComparisonSplit
          leftTitle={scene.left_title || "OPCIÓN A"}
          leftSub={scene.left_sub || "Ventaja clave"}
          rightTitle={scene.right_title || "OPCIÓN B"}
          rightSub={scene.right_sub || "Riesgo común"}
          accent={palette.accent}
          secondary={palette.secondary}
        />
      )}

      {block === "architecture_grid" && (
        <>
          <div style={{ marginBottom: -8 }}>
            <VisualIcon name={scene.icon || "gear"} accent={palette.accent} size={175} />
          </div>
          <ArchitectureGrid
            badge={scene.badge || "~/claves"}
            items={scene.items || ["Clave 1", "Clave 2", "Clave 3"]}
            accent={palette.accent}
            secondary={palette.secondary}
          />
        </>
      )}

      {block === "code_terminal" && (
        <CodeTerminalCard
          badge={scene.badge || "terminal"}
          lines={scene.items || ["$ start --ai", "✓ ok", "→ render 1080x1920"]}
          accent={palette.accent}
        />
      )}
    </AbsoluteFill>
  );
};

export const DynamicShort: React.FC<{ job: JobSpec }> = ({ job }) => {
  const palette = PALETTES[job.stylePreset] || PALETTES.tech_proxmox;
  return (
    <AbsoluteFill style={{ fontFamily: "Montserrat, DejaVu Sans, sans-serif" }}>
      <GridBackdrop palette={palette} />
      <TerminalTopBar slug={job.brandSlug} accent={palette.accent} />
      {job.audioFile ? <Audio src={staticFile(job.audioFile)} /> : null}

      {job.scenes.map((sc, idx) => (
        <Sequence key={sc.id} from={sc.startFrame} durationInFrames={sc.durationFrames}>
          <SceneView scene={sc} index={idx} total={job.scenes.length} paletteKey={job.stylePreset} />
        </Sequence>
      ))}

      <KaraokeBar chunks={job.wordChunks} accent={palette.accent} />
      <BottomProgress accent={palette.accent} />
    </AbsoluteFill>
  );
};
