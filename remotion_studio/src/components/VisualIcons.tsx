import React from "react";
import { interpolate, useCurrentFrame } from "remotion";
import { VisualIconExtra } from "./VisualIconsExtra";

export const VisualIcon: React.FC<{ name: string; accent: string; size?: number }> = ({
  name,
  accent,
  size = 240,
}) => {
  const frame = useCurrentFrame();
  const floatY = Math.sin(frame / 14) * 6;
  const pulse = 1 + Math.sin(frame / 16) * 0.035;
  const drawOp = interpolate(frame, [0, 10], [0, 1], { extrapolateRight: "clamp" });
  const rotSlow = (frame * 1.5) % 360;
  const rotFast = (frame * 4.0) % 360;
  const waveShift = Math.sin(frame / 8) * 10;

  const style: React.CSSProperties = {
    width: size * 1.55,
    height: size,
    opacity: drawOp,
    transform: `translateY(${floatY}px) scale(${pulse})`,
  };

  const key = (name || "lightning").toLowerCase();

  switch (key) {
    // ── HISTORIA & ARQUITECTURA ──────────────────────────────────────────
    case "colosseum":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <ellipse cx="210" cy="222" rx="175" ry="16" fill={`${accent}24`} />
          <path d="M52 214 L52 88 Q210 62 368 88 L368 214 Z" fill={`${accent}14`} stroke={accent} strokeWidth="4" />
          <line x1="52" y1="132" x2="368" y2="132" stroke={accent} strokeWidth="3" />
          <line x1="52" y1="174" x2="368" y2="174" stroke={accent} strokeWidth="3" />
          <path d="M80 214 V186 A16 16 0 0 1 112 186 V214 M138 214 V186 A16 16 0 0 1 170 186 V214 M194 214 V186 A16 16 0 0 1 226 186 V214 M250 214 V186 A16 16 0 0 1 282 186 V214 M308 214 V186 A16 16 0 0 1 340 186 V214" fill="none" stroke="#FFFFFF" strokeWidth="3.5" />
        </svg>
      );
    case "temple":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="48,88 210,34 372,88" fill={`${accent}22`} stroke={accent} strokeWidth="4" />
          <rect x="60" y="88" width="300" height="16" fill={`${accent}33`} stroke={accent} strokeWidth="3" />
          {[86, 158, 232, 304].map((x) => (
            <rect key={x} x={x} y="104" width="26" height="104" rx="3" fill="rgba(255,255,255,0.08)" stroke="#FFFFFF" strokeWidth="3" />
          ))}
          <rect x="44" y="208" width="332" height="18" rx="4" fill={`${accent}33`} stroke={accent} strokeWidth="3" />
        </svg>
      );
    case "aqueduct":
    case "water":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="36" y="76" width="348" height="24" fill={`${accent}30`} stroke={accent} strokeWidth="3.5" />
          <path d="M46 214 V142 A38 38 0 0 1 122 142 V214 M172 214 V142 A38 38 0 0 1 248 142 V214 M298 214 V142 A38 38 0 0 1 374 142 V214" fill="none" stroke="#FFFFFF" strokeWidth="4" />
          <path d={`M36 ${88 + waveShift * 0.25} Q125 ${74 - waveShift * 0.25} 210 ${88 + waveShift * 0.25} T384 ${88 - waveShift * 0.25}`} fill="none" stroke="#74F2CE" strokeWidth="5" />
          <line x1="30" y1="214" x2="390" y2="214" stroke={accent} strokeWidth="4" />
        </svg>
      );
    case "mosaic":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          {[0, 1, 2].map((r) =>
            [0, 1, 2].map((c) => (
              <rect key={`${r}-${c}`} x={110 + c * 70} y={36 + r * 68} width="58" height="58" rx="8" fill={(r + c) % 2 === 0 ? `${accent}44` : "rgba(255,255,255,0.12)"} stroke={accent} strokeWidth="3" />
            ))
          )}
        </svg>
      );
    case "crown":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="80,192 64,86 144,136 210,56 276,136 356,86 340,192" fill={`${accent}26`} stroke={accent} strokeWidth="5" strokeLinejoin="round" />
          <circle cx="210" cy="48" r="10" fill="#FFFFFF" />
          <rect x="80" y="196" width="260" height="22" rx="8" fill={accent} />
        </svg>
      );
    case "pyramid":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="315" cy="64" r="24" fill={`${accent}44`} stroke={accent} strokeWidth="3" />
          <polygon points="210,44 352,216 68,216" fill={`${accent}1E`} stroke={accent} strokeWidth="4.5" strokeLinejoin="round" />
          <line x1="210" y1="44" x2="255" y2="216" stroke="#FFFFFF" strokeWidth="2.5" opacity="0.7" />
          <line x1="138" y1="130" x2="282" y2="130" stroke={accent} strokeWidth="2.5" opacity="0.6" />
          <line x1="102" y1="174" x2="318" y2="174" stroke={accent} strokeWidth="2.5" opacity="0.6" />
        </svg>
      );
    case "sword":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`rotate(${Math.sin(frame / 12) * 6} 210 130)`}>
            <polygon points="210,26 226,158 194,158" fill={`${accent}33`} stroke="#FFFFFF" strokeWidth="4" />
            <line x1="210" y1="36" x2="210" y2="154" stroke={accent} strokeWidth="3" />
            <rect x="156" y="158" width="108" height="16" rx="8" fill={accent} />
            <rect x="198" y="174" width="24" height="44" rx="6" fill="rgba(255,255,255,0.2)" stroke="#FFFFFF" strokeWidth="3" />
            <circle cx="210" cy="226" r="12" fill={accent} />
          </g>
        </svg>
      );
    case "castle":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M88 214 V72 H120 V96 H152 V72 H184 V108 H236 V72 H268 V96 H300 V72 H332 V214 Z" fill={`${accent}1E`} stroke={accent} strokeWidth="4" />
          <path d="M180 214 V156 A30 30 0 0 1 240 156 V214 Z" fill="rgba(255,255,255,0.12)" stroke="#FFFFFF" strokeWidth="3.5" />
        </svg>
      );
    case "scroll":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="108" y="50" width="204" height="164" rx="14" fill={`${accent}18`} stroke={accent} strokeWidth="4" />
          <rect x="92" y="42" width="236" height="24" rx="12" fill={accent} />
          <rect x="92" y="198" width="236" height="24" rx="12" fill={accent} />
          {[96, 128, 160].map((y, i) => (
            <line key={y} x1="138" y1={y} x2={282 - i * 24} y2={y} stroke="#FFFFFF" strokeWidth="5" strokeLinecap="round" />
          ))}
        </svg>
      );

    // ── TECH, PROGRAMACIÓN & IA ──────────────────────────────────────────
    case "server":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          {[44, 110, 176].map((y, idx) => (
            <g key={y}>
              <rect x="70" y={y} width="280" height="52" rx="12" fill="rgba(255,255,255,0.06)" stroke={idx === 0 ? accent : "#94A3B8"} strokeWidth="3.5" />
              <circle cx="104" cy={y + 26} r="7" fill={(frame + idx * 10) % 24 < 12 ? accent : "#EF4444"} />
              <rect x="132" y={y + 20} width="120" height="12" rx="6" fill="rgba(255,255,255,0.22)" />
              <rect x="290" y={y + 18} width="36" height="16" rx="4" fill={`${accent}44`} />
            </g>
          ))}
        </svg>
      );
    case "chip":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="130" y="54" width="160" height="152" rx="20" fill={`${accent}22`} stroke={accent} strokeWidth="5" />
          <rect x="164" y="88" width="92" height="84" rx="10" fill="rgba(255,255,255,0.12)" stroke="#FFFFFF" strokeWidth="3" />
          {[80, 114, 148, 182].map((y) => (
            <g key={y}>
              <line x1="94" y1={y} x2="130" y2={y} stroke={accent} strokeWidth="5" strokeLinecap="round" />
              <line x1="290" y1={y} x2="326" y2={y} stroke={accent} strokeWidth="5" strokeLinecap="round" />
            </g>
          ))}
        </svg>
      );
    case "code":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polyline points="148,76 86,130 148,184" fill="none" stroke={accent} strokeWidth="10" strokeLinecap="round" strokeLinejoin="round" />
          <polyline points="272,76 334,130 272,184" fill="none" stroke={accent} strokeWidth="10" strokeLinecap="round" strokeLinejoin="round" />
          <line x1="234" y1="58" x2="186" y2="202" stroke="#FFFFFF" strokeWidth="8" strokeLinecap="round" />
        </svg>
      );
    case "database":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <ellipse cx="210" cy="64" rx="104" ry="26" fill={`${accent}33`} stroke={accent} strokeWidth="4" />
          <path d="M106 64 V196 A104 26 0 0 0 314 196 V64" fill={`${accent}16`} stroke={accent} strokeWidth="4" />
          <path d="M106 110 A104 26 0 0 0 314 110 M106 154 A104 26 0 0 0 314 154" fill="none" stroke="#FFFFFF" strokeWidth="3" opacity="0.8" />
        </svg>
      );
    case "lock":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M156 114 V82 A54 54 0 0 1 264 82 V114" fill="none" stroke="#FFFFFF" strokeWidth="10" strokeLinecap="round" />
          <rect x="126" y="114" width="168" height="110" rx="22" fill={`${accent}28`} stroke={accent} strokeWidth="5" />
          <circle cx="210" cy="162" r="14" fill="#FFFFFF" />
          <rect x="204" y="170" width="12" height="26" rx="6" fill="#FFFFFF" />
        </svg>
      );
    case "wifi":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M92 108 A164 164 0 0 1 328 108" fill="none" stroke={accent} strokeWidth="9" strokeLinecap="round" opacity={0.45 + 0.55 * Math.abs(Math.sin(frame / 10))} />
          <path d="M132 146 A110 110 0 0 1 288 146" fill="none" stroke={accent} strokeWidth="9" strokeLinecap="round" opacity={0.6 + 0.4 * Math.abs(Math.sin((frame + 6) / 10))} />
          <path d="M172 182 A54 54 0 0 1 248 182" fill="none" stroke="#FFFFFF" strokeWidth="9" strokeLinecap="round" />
          <circle cx="210" cy="212" r="12" fill={accent} />
        </svg>
      );
    case "robot":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <line x1="210" y1="32" x2="210" y2="66" stroke={accent} strokeWidth="6" />
          <circle cx="210" cy="28" r="10" fill={accent} />
          <rect x="116" y="66" width="188" height="136" rx="28" fill={`${accent}22`} stroke={accent} strokeWidth="5" />
          <circle cx="170" cy="126" r="18" fill="#FFFFFF" />
          <circle cx="250" cy="126" r="18" fill="#FFFFFF" />
          <rect x="164" y="166" width="92" height="12" rx="6" fill={accent} />
        </svg>
      );
    case "shield":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M210 34 L312 72 V136 C312 190 268 220 210 238 C152 220 108 190 108 136 V72 Z" fill={`${accent}22`} stroke={accent} strokeWidth="5" />
          <path d="M174 134 L200 160 L252 104" fill="none" stroke="#FFFFFF" strokeWidth="8" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case "gear":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`rotate(${rotSlow} 210 130)`}>
            <circle cx="210" cy="130" r="68" fill={`${accent}22`} stroke={accent} strokeWidth="12" strokeDasharray="24 14" />
            <circle cx="210" cy="130" r="28" fill="#0B0E11" stroke="#FFFFFF" strokeWidth="5" />
          </g>
        </svg>
      );

    // ── CIENCIA, ESPACIO & NATURALEZA ────────────────────────────────────
    case "rocket":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M210 34 C250 76 260 132 252 178 L168 178 C160 132 170 76 210 34 Z" fill={`${accent}26`} stroke={accent} strokeWidth="4.5" />
          <circle cx="210" cy="112" r="20" fill="#FFFFFF" opacity="0.9" />
          <path d="M168 150 L132 186 L168 182 Z M252 150 L288 186 L252 182 Z" fill={accent} />
          <path d={`M192 186 L210 ${228 + (frame % 6) * 2} L228 186 Z`} fill="#F59E0B" />
        </svg>
      );
    case "planet":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="210" cy="130" r="64" fill={`${accent}30`} stroke={accent} strokeWidth="5" />
          <ellipse cx="210" cy="130" rx="134" ry="30" transform="rotate(-18 210 130)" fill="none" stroke="#FFFFFF" strokeWidth="5" />
          <circle cx={210 + Math.cos(frame / 12) * 124} cy={130 + Math.sin(frame / 12) * 26} r="9" fill={accent} />
        </svg>
      );
    case "atom":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`rotate(${rotSlow} 210 130)`}>
            <ellipse cx="210" cy="130" rx="112" ry="42" fill="none" stroke={accent} strokeWidth="4" />
            <ellipse cx="210" cy="130" rx="112" ry="42" transform="rotate(60 210 130)" fill="none" stroke="#FFFFFF" strokeWidth="3.5" opacity="0.85" />
            <ellipse cx="210" cy="130" rx="112" ry="42" transform="rotate(120 210 130)" fill="none" stroke={accent} strokeWidth="4" />
          </g>
          <circle cx="210" cy="130" r="18" fill={accent} />
        </svg>
      );
    case "dna":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          {[0, 1, 2, 3, 4, 5, 6].map((i) => {
            const x = 90 + i * 40;
            const dy = Math.sin(i * 0.9 + frame / 10) * 58;
            return (
              <g key={i}>
                <line x1={x} y1={130 - dy} x2={x} y2={130 + dy} stroke="rgba(255,255,255,0.45)" strokeWidth="4" />
                <circle cx={x} cy={130 - dy} r="9" fill={accent} />
                <circle cx={x} cy={130 + dy} r="9" fill="#FFFFFF" />
              </g>
            );
          })}
        </svg>
      );
    case "brain":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="170" cy="128" r="64" fill={`${accent}22`} stroke={accent} strokeWidth="4.5" />
          <circle cx="250" cy="128" r="64" fill={`${accent}22`} stroke={accent} strokeWidth="4.5" />
          <path d="M150 108 Q180 86 210 108 T270 108 M150 148 Q180 170 210 148 T270 148" fill="none" stroke="#FFFFFF" strokeWidth="4" />
        </svg>
      );
    case "globe":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="210" cy="130" r="88" fill={`${accent}1C`} stroke={accent} strokeWidth="4.5" />
          <ellipse cx="210" cy="130" rx={28 + Math.abs(Math.sin(frame / 20)) * 32} ry="88" fill="none" stroke="#FFFFFF" strokeWidth="3" />
          <line x1="122" y1="130" x2="298" y2="130" stroke="#FFFFFF" strokeWidth="3" />
          <line x1="138" y1="86" x2="282" y2="86" stroke={accent} strokeWidth="2.5" />
          <line x1="138" y1="174" x2="282" y2="174" stroke={accent} strokeWidth="2.5" />
        </svg>
      );
    case "fire":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M210 34 C256 90 278 134 268 182 C260 216 236 232 210 232 C184 232 160 216 152 182 C142 134 164 90 210 34 Z" fill="rgba(249,115,22,0.32)" stroke="#F97316" strokeWidth="5" />
          <path d="M210 108 C232 138 240 162 234 190 C230 208 220 218 210 218 C200 218 190 208 186 190 C180 162 188 138 210 108 Z" fill="#FACC15" />
        </svg>
      );
    case "microscope":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="192" y="42" width="32" height="94" rx="8" transform="rotate(-20 208 89)" fill={`${accent}33`} stroke={accent} strokeWidth="4" />
          <path d="M232 104 A64 64 0 0 1 246 206" fill="none" stroke="#FFFFFF" strokeWidth="10" strokeLinecap="round" />
          <line x1="136" y1="172" x2="226" y2="172" stroke={accent} strokeWidth="7" strokeLinecap="round" />
          <rect x="122" y="206" width="176" height="18" rx="9" fill={accent} />
        </svg>
      );

    // ── FINANZAS, NEGOCIOS & PRODUCTIVIDAD ───────────────────────────────
    case "chart":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          {[
            { x: 82, h: 68, op: "44" },
            { x: 150, h: 104, op: "66" },
            { x: 218, h: 138, op: "99" },
            { x: 286, h: 174, op: "FF" },
          ].map((b, i) => {
            const grow = interpolate(frame, [i * 4, i * 4 + 14], [0.2, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
            const bh = b.h * grow;
            return <rect key={b.x} x={b.x} y={218 - bh} width="46" height={bh} rx="8" fill={i === 3 ? accent : `${accent}${b.op}`} stroke="#FFFFFF" strokeWidth="2.5" />;
          })}
        </svg>
      );
    case "money":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="210" cy="130" r="84" fill={`${accent}24`} stroke={accent} strokeWidth="6" />
          <circle cx="210" cy="130" r="66" fill="none" stroke="#FFFFFF" strokeWidth="2.5" strokeDasharray="8 6" />
          <text x="210" y="158" textAnchor="middle" fill="#FFFFFF" fontSize="92" fontWeight="900">$</text>
        </svg>
      );
    case "clock":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="210" cy="130" r="84" fill={`${accent}1C`} stroke={accent} strokeWidth="6" />
          <line x1="210" y1="130" x2="210" y2="76" stroke="#FFFFFF" strokeWidth="7" strokeLinecap="round" transform={`rotate(${rotSlow} 210 130)`} />
          <line x1="210" y1="130" x2="256" y2="130" stroke={accent} strokeWidth="5" strokeLinecap="round" transform={`rotate(${rotFast} 210 130)`} />
          <circle cx="210" cy="130" r="8" fill="#FFFFFF" />
        </svg>
      );
    case "trophy":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M146 52 H274 V114 C274 152 246 176 210 176 C174 176 146 152 146 114 Z" fill={`${accent}30`} stroke={accent} strokeWidth="5" />
          <path d="M146 72 H112 C112 114 128 128 146 128 M274 72 H308 C308 114 292 128 274 128" fill="none" stroke="#FFFFFF" strokeWidth="5" />
          <rect x="196" y="176" width="28" height="32" fill={accent} />
          <rect x="158" y="206" width="104" height="18" rx="6" fill="#FFFFFF" />
        </svg>
      );
    case "target":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="210" cy="130" r="86" fill={`${accent}16`} stroke={accent} strokeWidth="5" />
          <circle cx="210" cy="130" r="56" fill="none" stroke="#FFFFFF" strokeWidth="5" />
          <circle cx="210" cy="130" r="24" fill={accent} />
        </svg>
      );
    case "magnet":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M138 66 V142 A72 72 0 0 0 282 142 V66" fill="none" stroke={accent} strokeWidth="26" strokeLinecap="butt" />
          <rect x="125" y="46" width="26" height="24" rx="4" fill="#FFFFFF" />
          <rect x="269" y="46" width="26" height="24" rx="4" fill="#FFFFFF" />
        </svg>
      );

    // ── GAMING, MISTERIO & GENERAL ───────────────────────────────────────
    case "gamepad":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="86" y="82" width="248" height="114" rx="54" fill={`${accent}24`} stroke={accent} strokeWidth="5" />
          <line x1="146" y1="120" x2="146" y2="158" stroke="#FFFFFF" strokeWidth="8" strokeLinecap="round" />
          <line x1="127" y1="139" x2="165" y2="139" stroke="#FFFFFF" strokeWidth="8" strokeLinecap="round" />
          <circle cx="268" cy="126" r="10" fill={accent} />
          <circle cx="290" cy="148" r="10" fill="#FFFFFF" />
        </svg>
      );
    case "skull":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M134 128 A76 76 0 1 1 286 128 C286 164 264 176 254 188 V212 H166 V188 C156 176 134 164 134 128 Z" fill={`${accent}20`} stroke="#FFFFFF" strokeWidth="5" />
          <circle cx="180" cy="130" r="18" fill={accent} />
          <circle cx="240" cy="130" r="18" fill={accent} />
          <line x1="194" y1="188" x2="194" y2="212" stroke="#FFFFFF" strokeWidth="4" />
          <line x1="226" y1="188" x2="226" y2="212" stroke="#FFFFFF" strokeWidth="4" />
        </svg>
      );
    case "eye":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M56 130 Q210 34 364 130 Q210 226 56 130 Z" fill={`${accent}1E`} stroke={accent} strokeWidth="5" />
          <circle cx={210 + Math.sin(frame / 14) * 14} cy="130" r="36" fill={accent} />
          <circle cx={210 + Math.sin(frame / 14) * 14} cy="130" r="16" fill="#0B0E11" />
        </svg>
      );
    case "alert":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="210,36 336,216 84,216" fill="rgba(239,68,68,0.2)" stroke="#EF4444" strokeWidth="6" strokeLinejoin="round" />
          <line x1="210" y1="98" x2="210" y2="162" stroke="#FFFFFF" strokeWidth="10" strokeLinecap="round" />
          <circle cx="210" cy="188" r="8" fill="#FFFFFF" />
        </svg>
      );
    default: {
      const extra = <VisualIconExtra name={key} accent={accent} style={style} />;
      if (
        [
          "heart", "lungs", "pill", "virus", "dumbbell", "sleep",
          "airplane", "submarine", "car", "ship", "bridge", "radar", "satellite",
          "volcano", "tree", "storm", "shark", "paw", "leaf",
          "camera", "music", "mic", "book", "compass", "diamond", "megaphone",
          "scale", "key", "hourglass", "ghost", "ufo", "fingerprint",
        ].includes(key)
      ) {
        return extra;
      }
      // lightning
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="234,26 122,146 202,146 184,236 300,112 220,112" fill={`${accent}33`} stroke={accent} strokeWidth="5" strokeLinejoin="round" />
        </svg>
      );
    }
  }
};
