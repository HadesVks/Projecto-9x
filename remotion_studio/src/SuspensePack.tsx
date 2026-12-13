import React from "react";
import { AbsoluteFill, interpolate, spring, useCurrentFrame, useVideoConfig } from "remotion";

/**
 * Clean, human-edit style overlays (CapCut / Premiere look).
 * suspenseScore / prevRecap / seriesTitle are accepted for contract compatibility
 * but are NEVER rendered on screen.
 */

export type SuspenseMode = "story_arc" | "epic_moments";
export type SuspenseLevel = "normal" | "high" | "extreme";

export interface SuspensePackProps {
  mode?: SuspenseMode;
  suspenseLevel?: SuspenseLevel;
  seriesTitle?: string;
  part?: number;
  totalParts?: number;
  suspenseScore?: number;
  hookText?: string;
  prevRecap?: string;
  cliffhangerQuestion?: string;
  nextLabel?: string;
  introSec?: number;
  outroSec?: number;
  fps?: number;
  [key: string]: unknown;
}

export const DEFAULT_SUSPENSE_PROPS: Required<
  Pick<
    SuspensePackProps,
    | "mode"
    | "suspenseLevel"
    | "seriesTitle"
    | "part"
    | "totalParts"
    | "suspenseScore"
    | "hookText"
    | "prevRecap"
    | "cliffhangerQuestion"
    | "nextLabel"
    | "introSec"
    | "outroSec"
    | "fps"
  >
> = {
  mode: "story_arc",
  suspenseLevel: "high",
  seriesTitle: "",
  part: 1,
  totalParts: 10,
  suspenseScore: 88,
  hookText: "NADIE ESPERABA LO QUE OCURRIÓ DESPUÉS",
  prevRecap: "",
  cliffhangerQuestion: "¿Qué hará ahora?",
  nextLabel: "",
  introSec: 2.8,
  outroSec: 2.0,
  fps: 30,
};

const GOLD = "#FBBF24";
const FONT = "Montserrat, DejaVu Sans, sans-serif";

function normalizeText(value: unknown, fallback: string, maxLen: number): string {
  const s = typeof value === "string" ? value.replace(/\s+/g, " ").trim() : "";
  if (!s) return fallback;
  return s.length > maxLen ? `${s.slice(0, maxLen - 1).trimEnd()}…` : s;
}

function levelOf(props: SuspensePackProps): SuspenseLevel {
  return props.suspenseLevel === "normal" || props.suspenseLevel === "extreme" ? props.suspenseLevel : "high";
}

// Vignette strength only (no colored tints, no HUD)
function vignetteStrength(level: SuspenseLevel): number {
  return level === "extreme" ? 1.0 : level === "high" ? 0.85 : 0.7;
}

// Crisp outline + soft film shadow (clean "editor" caption look)
const outlinedText = (strokePx: number): React.CSSProperties => ({
  WebkitTextStroke: `${strokePx}px #000000`,
  paintOrder: "stroke fill",
  textShadow: "0 4px 14px rgba(0,0,0,0.75), 0 1px 3px rgba(0,0,0,0.9)",
});

export const SuspenseHookIntro: React.FC<SuspensePackProps> = (rawProps) => {
  const frame = useCurrentFrame();
  const { fps, durationInFrames } = useVideoConfig();

  const mode: SuspenseMode = rawProps.mode === "epic_moments" ? "epic_moments" : "story_arc";
  const level = levelOf(rawProps);
  const part = Math.max(1, Math.round(Number(rawProps.part) || 1));
  const hookText = normalizeText(rawProps.hookText, DEFAULT_SUSPENSE_PROPS.hookText, 88).toUpperCase();

  const fadeInFrames = Math.max(4, Math.round(fps * 0.25));
  const fadeOutFrames = Math.max(5, Math.round(fps * 0.3));
  const fadeIn = interpolate(frame, [0, fadeInFrames], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const fadeOut = interpolate(frame, [Math.max(fadeInFrames + 2, durationInFrames - fadeOutFrames), durationInFrames], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const master = fadeIn * fadeOut;

  const vig = vignetteStrength(level);

  const words = hookText.split(" ").filter(Boolean);
  const wordStep = Math.max(1, Math.round(fps * (words.length > 8 ? 0.06 : 0.08)));
  const wordFadeFrames = Math.max(3, Math.round(fps * 0.16));
  const emphasisStart = Math.max(1, words.length - (words.length >= 6 ? 2 : 1));
  const fontSize = hookText.length > 64 ? 56 : hookText.length > 48 ? 64 : hookText.length > 34 ? 72 : 80;

  const labelStart = Math.max(2, Math.round(fps * 0.12));
  const labelEnd = Math.max(labelStart + 4, Math.round(fps * 0.38));
  const labelOpacity = interpolate(frame, [labelStart, labelEnd], [0, 0.92], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });

  return (
    <AbsoluteFill style={{ backgroundColor: "transparent", fontFamily: FONT, opacity: master, overflow: "hidden" }}>
      {/* Soft edge-only vignette; center stays fully transparent */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          backgroundImage: `radial-gradient(ellipse 72% 58% at 50% 54%, rgba(0,0,0,0) 48%, rgba(0,0,0,${(0.38 * vig).toFixed(
            3
          )}) 80%, rgba(0,0,0,${(0.78 * vig).toFixed(3)}) 100%)`,
        }}
      />
      {/* Soft top scrim for readability */}
      <div
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          height: 620,
          backgroundImage: "linear-gradient(180deg, rgba(0,0,0,0.62) 0%, rgba(0,0,0,0.30) 55%, rgba(0,0,0,0) 100%)",
        }}
      />

      {/* Floating headline in top safe zone */}
      <div
        style={{
          position: "absolute",
          top: 220,
          left: 64,
          right: 64,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: 20,
        }}
      >
        {mode === "story_arc" && (
          <div
            style={{
              fontSize: 36,
              fontWeight: 700,
              color: "rgba(255,255,255,0.92)",
              opacity: labelOpacity,
              ...outlinedText(5),
            }}
          >
            {`Parte ${part}`}
          </div>
        )}

        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            justifyContent: "center",
            columnGap: 16,
            rowGap: 4,
            lineHeight: 1.08,
            textAlign: "center",
          }}
        >
          {words.map((word, idx) => {
            const delay = 1 + idx * wordStep;
            const sp = spring({
              frame: Math.max(0, frame - delay),
              fps,
              config: { damping: 18, stiffness: 170, mass: 0.7 },
            });
            const wOpacity = interpolate(frame - delay, [0, wordFadeFrames], [0, 1], {
              extrapolateLeft: "clamp",
              extrapolateRight: "clamp",
            });
            const isEmphasis = idx >= emphasisStart;
            return (
              <span
                key={`${word}-${idx}`}
                style={{
                  display: "inline-block",
                  fontSize,
                  fontWeight: 900,
                  letterSpacing: -0.5,
                  color: isEmphasis ? GOLD : "#FFFFFF",
                  opacity: wOpacity,
                  transform: `translateY(${interpolate(sp, [0, 1], [10, 0])}px) scale(${interpolate(sp, [0, 1], [1.08, 1])})`,
                  ...outlinedText(8),
                }}
              >
                {word}
              </span>
            );
          })}
        </div>
      </div>
    </AbsoluteFill>
  );
};

export const SuspenseCliffhangerCard: React.FC<SuspensePackProps> = (rawProps) => {
  const frame = useCurrentFrame();
  const { fps, durationInFrames } = useVideoConfig();

  const mode: SuspenseMode = rawProps.mode === "epic_moments" ? "epic_moments" : "story_arc";
  const level = levelOf(rawProps);
  const part = Math.max(1, Math.round(Number(rawProps.part) || 1));
  const totalParts = Math.max(0, Math.round(Number(rawProps.totalParts) || 0));
  const question = normalizeText(rawProps.cliffhangerQuestion, "Continuará...", 78);

  // Next label is derived from mode/part only (clean "Parte N"), never from free text.
  const isFinal = totalParts > 0 && part >= totalParts;
  const nextLabel = mode === "story_arc" && !isFinal ? `Parte ${part + 1}` : "";

  const vig = vignetteStrength(level);

  // Smooth cinematic darkening, no flash (fps-relative so 20fps and 30fps match)
  const darkenEnd = Math.max(8, Math.round(durationInFrames * 0.45));
  const darken = interpolate(frame, [0, darkenEnd], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const endFadeStart = Math.max(10, durationInFrames - Math.max(3, Math.round(fps * 0.2)));
  const endFade = interpolate(frame, [endFadeStart, durationInFrames], [1, 0.92], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const textStart = Math.max(3, Math.round(fps * 0.18));
  const textEnd = Math.max(textStart + 5, Math.round(fps * 0.5));
  const labelStart = Math.max(textEnd - 1, Math.round(fps * 0.52));
  const labelEnd = Math.max(labelStart + 5, Math.round(fps * 0.85));

  const textSp = spring({
    frame: Math.max(0, frame - textStart),
    fps,
    config: { damping: 20, stiffness: 120, mass: 0.8 },
  });
  const textOpacity = interpolate(frame, [textStart, textEnd], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const labelOpacity = interpolate(frame, [labelStart, labelEnd], [0, 0.88], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const drift = interpolate(frame, [0, durationInFrames], [1, 1.02], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const fontSize = question.length > 58 ? 56 : question.length > 40 ? 64 : question.length > 26 ? 74 : 84;

  return (
    <AbsoluteFill style={{ backgroundColor: "transparent", fontFamily: FONT, overflow: "hidden", opacity: endFade }}>
      {/* Smooth darkening vignette over the frozen frame */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          opacity: darken,
          backgroundImage: `radial-gradient(ellipse 70% 56% at 50% 48%, rgba(0,0,0,${(0.18 * vig).toFixed(
            3
          )}) 20%, rgba(0,0,0,${(0.5 * vig).toFixed(3)}) 68%, rgba(0,0,0,${(0.86 * vig).toFixed(3)}) 100%)`,
        }}
      />

      {/* Floating cinema text centered in upper-middle TikTok safe zone */}
      <div
        style={{
          position: "absolute",
          top: 480,
          height: 620,
          left: 72,
          right: 72,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 26,
          opacity: textOpacity,
          transform: `translateY(${interpolate(textSp, [0, 1], [14, 0])}px) scale(${drift})`,
        }}
      >
        <div
          style={{
            fontSize,
            fontWeight: 900,
            lineHeight: 1.1,
            letterSpacing: -0.5,
            color: "#FFFFFF",
            textAlign: "center",
            maxWidth: 880,
            overflowWrap: "break-word",
            ...outlinedText(8),
          }}
        >
          {question}
        </div>

        {nextLabel && (
          <div
            style={{
              fontSize: 34,
              fontWeight: 600,
              color: "rgba(255,255,255,0.88)",
              opacity: labelOpacity,
              ...outlinedText(4),
            }}
          >
            {nextLabel}
          </div>
        )}
      </div>
    </AbsoluteFill>
  );
};
