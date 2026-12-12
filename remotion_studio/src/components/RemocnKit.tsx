import React from "react";
import { interpolate, spring, useCurrentFrame, useVideoConfig } from "remotion";

export interface Palette {
  bg: string;
  glow: string;
  accent: string;
  secondary: string;
  danger: string;
}

export const PALETTES: Record<string, Palette> = {
  tech_proxmox: {
    bg: "#0B0E11",
    glow: "rgba(34,197,94,0.12)",
    accent: "#22C55E",
    secondary: "#F59E0B",
    danger: "#EF4444",
  },
  imperial_gold: {
    bg: "#0C0B0A",
    glow: "rgba(230,184,76,0.16)",
    accent: "#E6B84C",
    secondary: "#58B8FF",
    danger: "#EF4444",
  },
  cyber_neon: {
    bg: "#090915",
    glow: "rgba(168,85,247,0.16)",
    accent: "#A855F7",
    secondary: "#38BDF8",
    danger: "#F43F5E",
  },
  clean_science: {
    bg: "#0A1019",
    glow: "rgba(56,189,248,0.15)",
    accent: "#38BDF8",
    secondary: "#34D399",
    danger: "#FB7185",
  },
};

export const GridBackdrop: React.FC<{ palette: Palette }> = ({ palette }) => (
  <div
    style={{
      position: "absolute",
      inset: 0,
      backgroundColor: palette.bg,
      backgroundImage: `radial-gradient(circle at 50% 24%, ${palette.glow}, transparent 55%), linear-gradient(rgba(255,255,255,0.04) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.04) 1px, transparent 1px)`,
      backgroundSize: "100% 100%, 54px 54px, 54px 54px",
    }}
  />
);

export const TerminalTopBar: React.FC<{ slug: string; accent: string }> = ({ slug, accent }) => (
  <div
    style={{
      position: "absolute",
      top: 56,
      left: 64,
      right: 64,
      display: "flex",
      justifyContent: "space-between",
      alignItems: "center",
      fontFamily: "DejaVu Sans Mono, monospace",
      fontSize: 25,
      zIndex: 20,
    }}
  >
    <span style={{ color: accent, fontWeight: 700 }}>{slug || "~/projecto-9x"}</span>
    <span style={{ color: "rgba(255,255,255,0.52)" }}>remotion ai studio</span>
  </div>
);

export const ImpactStamp: React.FC<{ text: string; delay?: number }> = ({ text, delay = 6 }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const pop = spring({ frame: frame - delay, fps, config: { damping: 11, stiffness: 180 } });
  const scale = interpolate(pop, [0, 1], [1.85, 1]);
  const opacity = interpolate(frame - delay, [0, 6], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });

  return (
    <div
      style={{
        opacity,
        transform: `scale(${scale}) rotate(-4.5deg)`,
        border: "6px solid #EF4444",
        borderRadius: 16,
        padding: "12px 34px",
        backgroundColor: "rgba(239,68,68,0.13)",
        color: "#F87171",
        fontSize: 44,
        fontWeight: 900,
        letterSpacing: 3,
        boxShadow: "0 16px 40px rgba(239,68,68,0.22)",
      }}
    >
      {text}
    </div>
  );
};

export const StatAlertCard: React.FC<{
  headline: string;
  subline: string;
  accent: string;
  delay?: number;
}> = ({ headline, subline, accent, delay = 8 }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = spring({ frame: frame - delay, fps, config: { damping: 14, stiffness: 150 } });

  return (
    <div
      style={{
        opacity: enter,
        transform: `translateY(${interpolate(enter, [0, 1], [34, 0])}px)`,
        width: 840,
        padding: "30px 40px",
        borderRadius: 24,
        backgroundColor: "rgba(20, 24, 30, 0.94)",
        border: `3px solid ${accent}`,
        boxShadow: "0 20px 55px rgba(0,0,0,0.55)",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        gap: 10,
      }}
    >
      <div style={{ fontSize: 60, fontWeight: 900, color: "#FFFFFF", textAlign: "center" }}>{headline}</div>
      <div style={{ fontSize: 28, fontWeight: 700, color: accent, textAlign: "center" }}>{subline}</div>
    </div>
  );
};

export const ComparisonSplit: React.FC<{
  leftTitle: string;
  leftSub: string;
  rightTitle: string;
  rightSub: string;
  accent: string;
  secondary: string;
}> = ({ leftTitle, leftSub, rightTitle, rightSub, accent, secondary }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const lSp = spring({ frame: frame - 6, fps, config: { damping: 14 } });
  const rSp = spring({ frame: frame - 14, fps, config: { damping: 14 } });

  const card = (borderColor: string, anim: number): React.CSSProperties => ({
    flex: 1,
    opacity: anim,
    transform: `scale(${interpolate(anim, [0, 1], [0.88, 1])})`,
    backgroundColor: "rgba(20, 24, 30, 0.95)",
    border: `3px solid ${borderColor}`,
    borderRadius: 24,
    padding: "32px 24px",
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    gap: 14,
  });

  return (
    <div style={{ display: "flex", gap: 28, width: 860 }}>
      <div style={card(accent, lSp)}>
        <div style={{ width: 54, height: 54, borderRadius: 999, backgroundColor: accent, color: "#0B0E11", fontSize: 32, fontWeight: 900, display: "flex", alignItems: "center", justifyContent: "center" }}>✓</div>
        <div style={{ fontSize: 36, fontWeight: 900, color: "#FFFFFF", textAlign: "center" }}>{leftTitle}</div>
        <div style={{ fontSize: 24, color: "rgba(255,255,255,0.72)", textAlign: "center" }}>{leftSub}</div>
      </div>
      <div style={card(secondary, rSp)}>
        <div style={{ width: 54, height: 54, borderRadius: 999, backgroundColor: secondary, color: "#0B0E11", fontSize: 32, fontWeight: 900, display: "flex", alignItems: "center", justifyContent: "center" }}>!</div>
        <div style={{ fontSize: 36, fontWeight: 900, color: "#FFFFFF", textAlign: "center" }}>{rightTitle}</div>
        <div style={{ fontSize: 24, color: "rgba(255,255,255,0.72)", textAlign: "center" }}>{rightSub}</div>
      </div>
    </div>
  );
};

export const ArchitectureGrid: React.FC<{
  badge: string;
  items: string[];
  accent: string;
  secondary: string;
}> = ({ badge, items, accent, secondary }) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const colors = [accent, "#38BDF8", secondary];
  const safeItems = (items && items.length ? items : ["Clave 1", "Clave 2", "Clave 3"]).slice(0, 3);

  return (
    <div
      style={{
        width: 860,
        backgroundColor: "rgba(18, 22, 28, 0.96)",
        border: "2px solid rgba(255,255,255,0.14)",
        borderRadius: 26,
        padding: "32px 36px",
        display: "flex",
        flexDirection: "column",
        gap: 22,
      }}
    >
      <div style={{ fontFamily: "DejaVu Sans Mono, monospace", fontSize: 24, color: accent }}>{badge || "~/claves"}</div>
      <div style={{ display: "flex", gap: 20 }}>
        {safeItems.map((lbl, idx) => {
          const sp = spring({ frame: frame - (6 + idx * 6), fps, config: { damping: 14 } });
          const c = colors[idx % colors.length];
          return (
            <div
              key={`${lbl}-${idx}`}
              style={{
                flex: 1,
                opacity: sp,
                transform: `translateY(${interpolate(sp, [0, 1], [24, 0])}px)`,
                backgroundColor: `${c}20`,
                border: `2px solid ${c}`,
                borderRadius: 18,
                padding: "24px 14px",
                textAlign: "center",
                fontSize: 28,
                fontWeight: 800,
                color: "#FFFFFF",
              }}
            >
              {lbl}
            </div>
          );
        })}
      </div>
    </div>
  );
};

export const CodeTerminalCard: React.FC<{ badge: string; lines: string[]; accent: string }> = ({
  badge,
  lines,
  accent,
}) => {
  const frame = useCurrentFrame();
  const safeLines = (lines && lines.length ? lines : ["$ init --ready", "✓ pipeline OK", "→ export 1080x1920"]).slice(0, 3);
  return (
    <div
      style={{
        width: 860,
        backgroundColor: "#0D1117",
        border: `2px solid ${accent}88`,
        borderRadius: 22,
        padding: "26px 34px",
        fontFamily: "DejaVu Sans Mono, monospace",
        display: "flex",
        flexDirection: "column",
        gap: 16,
      }}
    >
      <div style={{ display: "flex", alignItems: "center", gap: 10, marginBottom: 4 }}>
        <span style={{ width: 14, height: 14, borderRadius: 99, backgroundColor: "#EF4444" }} />
        <span style={{ width: 14, height: 14, borderRadius: 99, backgroundColor: "#F59E0B" }} />
        <span style={{ width: 14, height: 14, borderRadius: 99, backgroundColor: "#22C55E" }} />
        <span style={{ marginLeft: 12, fontSize: 22, color: "rgba(255,255,255,0.55)" }}>{badge || "terminal"}</span>
      </div>
      {safeLines.map((ln, idx) => {
        const op = interpolate(frame, [idx * 8, idx * 8 + 8], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
        return (
          <div key={idx} style={{ opacity: op, fontSize: 28, color: idx === 0 ? accent : "#E5E7EB", fontWeight: 700 }}>
            {ln}
          </div>
        );
      })}
    </div>
  );
};

export interface WordChunk {
  startFrame: number;
  endFrame: number;
  words: { text: string; startFrame: number; endFrame: number }[];
}

export const KaraokeBar: React.FC<{ chunks: WordChunk[]; accent: string }> = ({ chunks, accent }) => {
  const frame = useCurrentFrame();
  const active = chunks.find((c) => frame >= c.startFrame && frame <= c.endFrame);
  if (!active) return null;

  return (
    <div
      style={{
        position: "absolute",
        left: 60,
        right: 60,
        bottom: 155,
        minHeight: 140,
        display: "flex",
        justifyContent: "center",
        alignItems: "center",
        flexWrap: "wrap",
        gap: 30,
        zIndex: 30,
      }}
    >
      {active.words.map((w, i) => {
        const isCurrent = frame >= w.startFrame && frame <= w.endFrame;
        return (
          <span
            key={`${w.text}-${i}`}
            style={{
              display: "inline-block",
              padding: "0 6px",
              fontSize: 58,
              fontWeight: 900,
              color: isCurrent ? accent : "#FFFFFF",
              transform: isCurrent ? "scale(1.06)" : "scale(1)",
              textShadow: "0 6px 20px rgba(0,0,0,0.92)",
            }}
          >
            {w.text}
          </span>
        );
      })}
    </div>
  );
};

export const BottomProgress: React.FC<{ accent: string }> = ({ accent }) => {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  const pct = Math.min(100, (frame / Math.max(1, durationInFrames)) * 100);
  return (
    <div style={{ position: "absolute", left: 0, right: 0, bottom: 0, height: 14, backgroundColor: "rgba(255,255,255,0.12)" }}>
      <div style={{ height: "100%", width: `${pct}%`, backgroundColor: accent }} />
    </div>
  );
};
