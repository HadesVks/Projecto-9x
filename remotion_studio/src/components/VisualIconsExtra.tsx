import React from "react";
import { useCurrentFrame } from "remotion";

export const VisualIconExtra: React.FC<{ name: string; accent: string; style: React.CSSProperties }> = ({
  name,
  accent,
  style,
}) => {
  const frame = useCurrentFrame();
  const beat = 1 + Math.abs(Math.sin(frame / 7)) * 0.12;
  const breathe = 1 + Math.sin(frame / 14) * 0.08;
  const rotSlow = (frame * 1.8) % 360;
  const rotRadar = (frame * 5) % 360;
  const tilt = Math.sin(frame / 10) * 8;

  switch (name) {
    // ── SALUD, CUERPO & PSICOLOGÍA ───────────────────────────────────────
    case "heart":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`translate(210 130) scale(${beat}) translate(-210 -130)`}>
            <path d="M210 218 C130 166 96 128 96 88 A48 48 0 0 1 186 64 L210 92 L234 64 A48 48 0 0 1 324 88 C324 128 290 166 210 218 Z" fill="rgba(239,68,68,0.28)" stroke="#EF4444" strokeWidth="5" />
            <polyline points="122,126 168,126 184,96 206,154 226,112 242,126 298,126" fill="none" stroke="#FFFFFF" strokeWidth="5" strokeLinecap="round" strokeLinejoin="round" />
          </g>
        </svg>
      );
    case "lungs":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <line x1="210" y1="34" x2="210" y2="112" stroke="#FFFFFF" strokeWidth="8" strokeLinecap="round" />
          <g transform={`translate(210 140) scale(${breathe}) translate(-210 -140)`}>
            <path d="M196 86 C140 82 106 124 106 176 C106 206 130 220 156 214 L196 196 Z" fill={`${accent}2A`} stroke={accent} strokeWidth="5" />
            <path d="M224 86 C280 82 314 124 314 176 C314 206 290 220 264 214 L224 196 Z" fill={`${accent}2A`} stroke={accent} strokeWidth="5" />
          </g>
        </svg>
      );
    case "pill":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`rotate(${-32 + tilt * 0.4} 210 130)`}>
            <rect x="114" y="92" width="192" height="76" rx="38" fill={`${accent}24`} stroke="#FFFFFF" strokeWidth="5" />
            <path d="M210 92 H268 A38 38 0 0 1 268 168 H210 Z" fill={accent} />
          </g>
        </svg>
      );
    case "virus":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`rotate(${rotSlow} 210 130)`}>
            <circle cx="210" cy="130" r="56" fill="rgba(239,68,68,0.24)" stroke="#EF4444" strokeWidth="5" />
            {[0, 45, 90, 135, 180, 225, 270, 315].map((a) => (
              <g key={a} transform={`rotate(${a} 210 130)`}>
                <line x1="210" y1="74" x2="210" y2="44" stroke="#FFFFFF" strokeWidth="5" />
                <circle cx="210" cy="38" r="8" fill={accent} />
              </g>
            ))}
          </g>
        </svg>
      );
    case "dumbbell":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <line x1="112" y1="130" x2="308" y2="130" stroke="#FFFFFF" strokeWidth="12" strokeLinecap="round" />
          <rect x="84" y="76" width="26" height="108" rx="8" fill={accent} />
          <rect x="114" y="92" width="22" height="76" rx="6" fill={`${accent}88`} />
          <rect x="310" y="76" width="26" height="108" rx="8" fill={accent} />
          <rect x="284" y="92" width="22" height="76" rx="6" fill={`${accent}88`} />
        </svg>
      );
    case "sleep":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M228 52 A78 78 0 1 0 288 182 A62 62 0 1 1 228 52 Z" fill={`${accent}30`} stroke={accent} strokeWidth="5" />
          <text x="278" y={98 - (frame % 18)} fill="#FFFFFF" fontSize="34" fontWeight="900">Z</text>
          <text x="310" y={72 - (frame % 18)} fill={accent} fontSize="24" fontWeight="900">z</text>
        </svg>
      );

    // ── TRANSPORTE, GUERRA & INGENIERÍA ──────────────────────────────────
    case "airplane":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`translate(${Math.sin(frame / 12) * 10} 0)`}>
            <path d="M74 142 L338 118 L352 130 L338 142 L226 146 L168 214 L144 214 L176 146 L112 148 L92 174 L74 174 L86 146 Z" fill={`${accent}2E`} stroke="#FFFFFF" strokeWidth="4" strokeLinejoin="round" />
            <path d="M226 124 L168 56 L144 56 L180 124 Z" fill={accent} />
          </g>
        </svg>
      );
    case "submarine":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="184" y="74" width="46" height="44" rx="10" fill={accent} />
          <line x1="208" y1="74" x2="208" y2="48" stroke="#FFFFFF" strokeWidth="6" />
          <line x1="208" y1="48" x2="226" y2="48" stroke="#FFFFFF" strokeWidth="6" />
          <ellipse cx="210" cy="148" rx="128" ry="44" fill={`${accent}28`} stroke={accent} strokeWidth="5" />
          {[156, 210, 264].map((x) => <circle key={x} cx={x} cy="148" r="13" fill="#FFFFFF" opacity="0.9" />)}
        </svg>
      );
    case "car":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M76 168 L108 106 H274 L326 142 L346 168 Z" fill={`${accent}28`} stroke={accent} strokeWidth="5" strokeLinejoin="round" />
          <circle cx="138" cy="182" r="26" fill="#0B0E11" stroke="#FFFFFF" strokeWidth="6" />
          <circle cx="288" cy="182" r="26" fill="#0B0E11" stroke="#FFFFFF" strokeWidth="6" />
        </svg>
      );
    case "ship":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`rotate(${tilt * 0.45} 210 160)`}>
            <polygon points="82,158 338,158 308,208 112,208" fill={`${accent}2C`} stroke={accent} strokeWidth="5" />
            <line x1="210" y1="46" x2="210" y2="158" stroke="#FFFFFF" strokeWidth="6" />
            <polygon points="210,52 302,142 210,142" fill={`${accent}44`} stroke="#FFFFFF" strokeWidth="3.5" />
          </g>
          <path d="M56 220 Q135 208 210 220 T364 220" fill="none" stroke="#38BDF8" strokeWidth="5" />
        </svg>
      );
    case "bridge":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <line x1="42" y1="184" x2="378" y2="184" stroke="#FFFFFF" strokeWidth="7" />
          <line x1="128" y1="62" x2="128" y2="216" stroke={accent} strokeWidth="10" />
          <line x1="292" y1="62" x2="292" y2="216" stroke={accent} strokeWidth="10" />
          <path d="M42 184 Q128 62 210 156 Q292 62 378 184" fill="none" stroke={accent} strokeWidth="5" />
        </svg>
      );
    case "radar":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="210" cy="130" r="88" fill={`${accent}14`} stroke={accent} strokeWidth="4" />
          <circle cx="210" cy="130" r="56" fill="none" stroke={accent} strokeWidth="2.5" opacity="0.65" />
          <circle cx="210" cy="130" r="24" fill="none" stroke={accent} strokeWidth="2.5" opacity="0.65" />
          <line x1="210" y1="130" x2="210" y2="42" stroke="#FFFFFF" strokeWidth="5" strokeLinecap="round" transform={`rotate(${rotRadar} 210 130)`} />
          <circle cx="256" cy="96" r="7" fill="#EF4444" opacity={0.4 + 0.6 * Math.abs(Math.sin(frame / 6))} />
        </svg>
      );
    case "satellite":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <g transform={`rotate(${-18 + tilt * 0.5} 210 130)`}>
            <rect x="180" y="96" width="60" height="68" rx="10" fill={`${accent}33`} stroke="#FFFFFF" strokeWidth="4" />
            <rect x="76" y="108" width="94" height="44" rx="6" fill={`${accent}44`} stroke={accent} strokeWidth="3.5" />
            <rect x="250" y="108" width="94" height="44" rx="6" fill={`${accent}44`} stroke={accent} strokeWidth="3.5" />
          </g>
        </svg>
      );

    // ── NATURALEZA, CLIMA & ANIMALES ─────────────────────────────────────
    case "volcano":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="74,218 176,92 244,92 346,218" fill="rgba(255,255,255,0.08)" stroke="#94A3B8" strokeWidth="5" />
          <path d="M176 92 Q210 124 244 92 L228 140 L210 116 L192 146 Z" fill="#F97316" />
          <circle cx="210" cy={64 - (frame % 16)} r="10" fill="#EF4444" />
          <circle cx="186" cy={72 - ((frame + 6) % 16)} r="7" fill="#FACC15" />
          <circle cx="234" cy={70 - ((frame + 10) % 16)} r="7" fill="#FACC15" />
        </svg>
      );
    case "tree":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="196" y="156" width="28" height="64" rx="6" fill="#B45309" />
          <polygon points="210,36 286,124 134,124" fill={`${accent}44`} stroke={accent} strokeWidth="4" />
          <polygon points="210,82 306,174 114,174" fill={`${accent}2C`} stroke={accent} strokeWidth="4" />
        </svg>
      );
    case "storm":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M126 146 H298 A36 36 0 0 0 296 76 A52 52 0 0 0 198 58 A44 44 0 0 0 126 146 Z" fill="rgba(148,163,184,0.22)" stroke="#FFFFFF" strokeWidth="4.5" />
          <polygon points="222,148 186,192 212,192 198,236 244,180 218,180" fill="#FACC15" opacity={(frame % 12) < 8 ? 1 : 0.35} />
        </svg>
      );
    case "shark":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d={`M${146 + Math.sin(frame / 10) * 14} 178 C166 112 204 66 254 58 C236 106 246 146 276 178 Z`} fill={`${accent}30`} stroke="#FFFFFF" strokeWidth="5" />
          <path d="M52 184 Q130 168 210 184 T368 184" fill="none" stroke="#38BDF8" strokeWidth="6" />
          <path d="M72 206 Q142 194 210 206 T348 206" fill="none" stroke="#7DD3FC" strokeWidth="4" />
        </svg>
      );
    case "paw":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <ellipse cx="210" cy="166" rx="52" ry="40" fill={`${accent}33`} stroke={accent} strokeWidth="5" />
          <circle cx="144" cy="108" r="20" fill={accent} />
          <circle cx="188" cy="82" r="22" fill={accent} />
          <circle cx="236" cy="82" r="22" fill={accent} />
          <circle cx="278" cy="108" r="20" fill={accent} />
        </svg>
      );
    case "leaf":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M112 204 C112 96 186 48 312 56 C306 168 238 220 112 204 Z" fill={`${accent}2C`} stroke={accent} strokeWidth="5" />
          <path d="M112 204 Q202 146 290 74" fill="none" stroke="#FFFFFF" strokeWidth="4.5" strokeLinecap="round" />
        </svg>
      );

    // ── CULTURA, MÚSICA, CINE & REDES ────────────────────────────────────
    case "camera":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M96 92 H152 L172 64 H248 L268 92 H324 V206 H96 Z" fill={`${accent}22`} stroke={accent} strokeWidth="5" strokeLinejoin="round" />
          <circle cx="210" cy="148" r="40" fill="rgba(255,255,255,0.1)" stroke="#FFFFFF" strokeWidth="5" />
          <circle cx="210" cy="148" r="16" fill={accent} />
        </svg>
      );
    case "music":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          {[0, 1, 2, 3, 4, 5, 6].map((i) => {
            const h = 38 + Math.abs(Math.sin(frame / 6 + i * 0.9)) * 126;
            return <rect key={i} x={92 + i * 38} y={130 - h / 2} width="22" height={h} rx="11" fill={i % 2 === 0 ? accent : "#FFFFFF"} />;
          })}
        </svg>
      );
    case "mic":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="174" y="42" width="72" height="114" rx="36" fill={`${accent}30`} stroke={accent} strokeWidth="5" />
          <path d="M144 128 A66 66 0 0 0 276 128" fill="none" stroke="#FFFFFF" strokeWidth="6" strokeLinecap="round" />
          <line x1="210" y1="194" x2="210" y2="226" stroke="#FFFFFF" strokeWidth="6" />
          <line x1="168" y1="226" x2="252" y2="226" stroke={accent} strokeWidth="7" strokeLinecap="round" />
        </svg>
      );
    case "book":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M210 72 C170 52 112 52 78 72 V202 C112 184 170 184 210 204 Z" fill={`${accent}26`} stroke={accent} strokeWidth="4.5" />
          <path d="M210 72 C250 52 308 52 342 72 V202 C308 184 250 184 210 204 Z" fill="rgba(255,255,255,0.08)" stroke="#FFFFFF" strokeWidth="4.5" />
        </svg>
      );
    case "compass":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="210" cy="130" r="86" fill={`${accent}18`} stroke={accent} strokeWidth="5" />
          <g transform={`rotate(${tilt * 2.5} 210 130)`}>
            <polygon points="210,62 228,130 192,130" fill="#EF4444" />
            <polygon points="210,198 228,130 192,130" fill="#FFFFFF" />
          </g>
        </svg>
      );
    case "diamond":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="136,68 284,68 336,122 210,224 84,122" fill={`${accent}2C`} stroke={accent} strokeWidth="5" strokeLinejoin="round" />
          <polyline points="84,122 336,122" stroke="#FFFFFF" strokeWidth="3.5" />
          <polyline points="136,68 176,122 210,224 244,122 284,68" fill="none" stroke="#FFFFFF" strokeWidth="3" />
        </svg>
      );
    case "megaphone":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="104,116 286,56 286,196 104,152" fill={`${accent}2C`} stroke={accent} strokeWidth="5" strokeLinejoin="round" />
          <rect x="136" y="158" width="26" height="56" rx="6" fill="#FFFFFF" />
          <path d="M312 104 Q334 126 312 148 M332 86 Q364 126 332 166" fill="none" stroke={accent} strokeWidth="6" strokeLinecap="round" />
        </svg>
      );

    // ── DERECHO, SOCIEDAD & MISTERIO ─────────────────────────────────────
    case "scale":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <line x1="210" y1="54" x2="210" y2="212" stroke="#FFFFFF" strokeWidth="7" />
          <rect x="148" y="206" width="124" height="16" rx="8" fill={accent} />
          <g transform={`rotate(${tilt} 210 74)`}>
            <line x1="106" y1="74" x2="314" y2="74" stroke={accent} strokeWidth="6" strokeLinecap="round" />
            <path d="M84 140 A34 34 0 0 0 152 140 Z" fill={`${accent}44`} stroke="#FFFFFF" strokeWidth="3.5" />
            <path d="M268 140 A34 34 0 0 0 336 140 Z" fill={`${accent}44`} stroke="#FFFFFF" strokeWidth="3.5" />
            <line x1="118" y1="74" x2="118" y2="140" stroke="#FFFFFF" strokeWidth="3" />
            <line x1="302" y1="74" x2="302" y2="140" stroke="#FFFFFF" strokeWidth="3" />
          </g>
        </svg>
      );
    case "key":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <circle cx="138" cy="130" r="44" fill={`${accent}24`} stroke={accent} strokeWidth="8" />
          <line x1="182" y1="130" x2="334" y2="130" stroke="#FFFFFF" strokeWidth="10" strokeLinecap="round" />
          <line x1="280" y1="130" x2="280" y2="164" stroke={accent} strokeWidth="10" strokeLinecap="round" />
          <line x1="316" y1="130" x2="316" y2="156" stroke={accent} strokeWidth="10" strokeLinecap="round" />
        </svg>
      );
    case "hourglass":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <rect x="128" y="42" width="164" height="14" rx="7" fill={accent} />
          <rect x="128" y="204" width="164" height="14" rx="7" fill={accent} />
          <path d="M148 56 L272 56 L220 130 L272 204 L148 204 L200 130 Z" fill={`${accent}22`} stroke="#FFFFFF" strokeWidth="4.5" strokeLinejoin="round" />
          <line x1="210" y1="132" x2="210" y2="198" stroke={accent} strokeWidth="5" strokeDasharray="8 6" />
        </svg>
      );
    case "ghost":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <path d="M140 212 V118 A70 70 0 0 1 280 118 V212 L256 194 L232 212 L210 194 L188 212 L164 194 Z" fill="rgba(255,255,255,0.14)" stroke="#FFFFFF" strokeWidth="5" strokeLinejoin="round" />
          <circle cx="186" cy="122" r="12" fill={accent} />
          <circle cx="234" cy="122" r="12" fill={accent} />
        </svg>
      );
    case "ufo":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          <polygon points="164,132 256,132 308,228 112,228" fill={`${accent}28`} opacity={0.5 + 0.5 * Math.abs(Math.sin(frame / 8))} />
          <path d="M156 108 A54 44 0 0 1 264 108 Z" fill="rgba(255,255,255,0.22)" stroke="#FFFFFF" strokeWidth="4" />
          <ellipse cx="210" cy="116" rx="112" ry="26" fill={`${accent}38`} stroke={accent} strokeWidth="5" />
        </svg>
      );
    case "fingerprint":
      return (
        <svg viewBox="0 0 420 260" style={style}>
          {[22, 42, 62, 82].map((r, i) => (
            <path key={r} d={`M${210 - r} 140 A${r} ${r * 1.15} 0 1 1 ${210 + r} 140`} fill="none" stroke={i % 2 === 0 ? accent : "#FFFFFF"} strokeWidth="5" strokeLinecap="round" />
          ))}
        </svg>
      );
    default:
      return null;
  }
};
