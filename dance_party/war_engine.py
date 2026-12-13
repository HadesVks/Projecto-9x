#!/usr/bin/env python3
"""
war_engine.py — v3 Tactical Realism Interactive Live War Engine, GPU Batch Builder,
SFX Event Dispatcher, and Clean Military Broadcast 9:16 HUD for Projecto 9x.

Flagship Mode:
  - faction_war : Real-Time Tactical Valley Siege with:
      * 4 Destructible Forward Outpost Bunkers (protecting HQ armor shield + AA flak)
      * Central Strategic Relay Sector (Infantry 2x capture -> Supersonic Jet Airstrikes)
      * True Rock-Paper-Scissors Counter Matrix (AT Fireteams, MBTs, Apache Gunships,
        HIMARS MLRS Artillery, Super-Heavy Coloso Walkers)
      * 3-Phase Match Escalation (Contact -> Assault -> Final Push)
      * Fearless, 100% Guaranteed Live Gifting UX (deploy shields, unblockable strikes,
        instant commander confirmation banners, zero-friction chat/like support)

Also provides upgraded PBR military visuals & clean tactical HUD for:
  - arena_royale, king_duel, spinner_clash
"""
import collections
import math
import random
from PIL import Image, ImageDraw

import war_renderer_3d as wr

W, H = 720, 1280
WAR_STYLES = ("faction_war", "arena_royale", "king_duel", "spinner_clash")
VALID_GIFT_HUD_MODES = ("floating", "hidden")
VALID_GIFT_HUD_POSITIONS = ("top_left", "top_right", "bottom_left", "bottom_right")
GIFT_KEYS = ("rose", "finger_heart", "headphones", "doughnut", "hand_hearts")

# Grounded Tactical Broadcast Palette (vividly readable on mobile, zero cartoon neon!)
RED_255 = (225, 42, 54)
BLUE_255 = (37, 118, 246)
GOLD_255 = (242, 186, 36)
CYAN_255 = (56, 189, 248)
GREEN_255 = (34, 197, 94)
ORANGE_255 = (249, 115, 22)

RED_GL = (0.88, 0.06, 0.10)
BLUE_GL = (0.06, 0.38, 0.96)
GOLD_GL = (0.96, 0.70, 0.10)
CYAN_GL = (0.20, 0.74, 0.96)
ORANGE_GL = (0.98, 0.46, 0.08)
SMOKE_GL = (0.14, 0.15, 0.18)
EMERALD_GL = (0.16, 0.82, 0.44)
VIOLET_GL = (0.68, 0.28, 0.98)

# 12 High-Contrast Anime Beyblade Elemental Colors & 4 Base Archetypes
BEYBLADE_ARCHETYPES = ("bey_attack", "bey_stamina", "bey_defense", "bey_balance")
BEYBLADE_TYPE_LABELS = {
    "bey_attack": ("ATK", "ATAQUE"),
    "bey_stamina": ("STA", "RESISTENCIA"),
    "bey_defense": ("DEF", "DEFENSA"),
    "bey_balance": ("BAL", "EQUILIBRIO"),
    "bey_legend": ("LEG", "LEGENDARIO"),
}
BEYBLADE_PALETTE_255 = (
    (244, 42, 65),    # Crimson Blaze (Dran/Shark)
    (14, 212, 255),   # Cyber Cyan (Pegasus/Aero)
    (250, 196, 24),   # Volt Gold (Wizard/Thunder)
    (168, 72, 255),   # Hyper Violet (Dragoon/Void)
    (22, 219, 114),   # Emerald Fang (Draciel/Shield)
    (255, 108, 22),   # Magma Orange (Phoenix/Fire)
    (246, 55, 178),   # Neon Magenta (Valkyrie)
    (46, 125, 255),   # Cobalt Storm (Sword)
    (154, 238, 34),   # Laser Lime (Viper)
    (255, 68, 112),   # Solar Ruby
    (56, 232, 212),   # Glacier Mint
    (196, 118, 255),  # Astral Orchid
)

LANE_XS = (-2.65, 2.65)
BASE_Z_BLUE = -7.8
BASE_Z_RED = 7.8

# 4 Destructible Forward Outpost Bunkers guarding the river bridgeheads
OUTPOST_DEFS = (
    ("red_left", "red", 0, -4.05, +2.55),
    ("red_right", "red", 1, +4.05, +2.55),
    ("blue_left", "blue", 0, -4.05, -2.55),
    ("blue_right", "blue", 1, +4.05, -2.55),
)
OUTPOST_RADIUS = 0.92
OUTPOST_MAX_HP = 820.0

# Shared 3D world geometry constants (Single Source of Truth with war_renderer_3d.py!)
WORLD_HALF_R = 6.2
ARENA_MAX_STORM_R = 6.55
KING_MOAT_R = 3.68
KING_OUTER_R = 6.25
SPINNER_BOWL_WALL_R = 6.20
ARENA_ROYALE_BUNKERS = (
    (-2.9, -2.9, 0.72, 0.50),
    (2.9, -2.9, 0.72, 0.50),
    (-2.9, 2.9, 0.72, 0.50),
    (2.9, 2.9, 0.72, 0.50),
)
FACTION_CRATES = (
    (-4.7, -4.2, 0.42),
    (4.7, -4.2, 0.42),
    (-4.7, 4.2, 0.42),
    (4.7, 4.2, 0.42),
    (0.0, -4.0, 0.42),
    (0.0, 4.0, 0.42),
)

# Real Rock-Paper-Scissors Tactical Counter Matrix
COUNTER_MATRIX = {
    "trooper":   {"trooper": 1.00, "tank": 1.40, "heli": 0.40, "artillery": 1.15, "titan": 0.72, "outpost": 0.82, "base": 0.85},
    "tank":      {"trooper": 1.15, "tank": 1.00, "heli": 0.55, "artillery": 1.30, "titan": 0.90, "outpost": 1.45, "base": 1.35},
    "heli":      {"trooper": 1.25, "tank": 1.50, "heli": 1.00, "artillery": 1.40, "titan": 1.05, "outpost": 1.05, "base": 0.95},
    "artillery": {"trooper": 1.30, "tank": 0.95, "heli": 0.45, "artillery": 1.00, "titan": 0.95, "outpost": 1.55, "base": 1.45},
    "titan":     {"trooper": 1.30, "tank": 1.30, "heli": 1.35, "artillery": 1.35, "titan": 1.00, "outpost": 1.40, "base": 1.30},
}

# Capture weight at the Central Strategic Relay (Infantry Fireteams capture 2x faster!)
CAPTURE_POWER = {
    "trooper": 2.2,
    "tank": 1.35,
    "heli": 0.65,
    "artillery": 0.75,
    "titan": 2.4,
}

WAR_LANG = {
    "es": {
        "team_a_def": "MEXICO",
        "team_b_def": "COLOMBIA",
        "vs": "VS",
        "widget_title": "APOYO TACTICO",
        "widget_trust": "100% Instantaneo • Con tu @Nombre",
        "hook_faction": 'COMENTA "{a}" o "{b}" = ENTRA TU TANQUE! • DOBLE TAP = REFUERZOS',
        "hook_royale": "COMENTA O DA LIKE = ENTRA TU TANQUE CON TU @NOMBRE!",
        "hook_king": "DOBLE TAP O COMENTA = ATACA AL REY CON TU @NOMBRE!",
        "hook_spinner": "COMENTA O DA LIKE = LANZA TU BEYBLADE AHORA!",
        "open_loops": [
            ("MISIL TACTICO", "ATAQUE JET X3"),
            ("OLEADA BLINDADA", "+2 TANQUES + APACHE"),
            ("BOMBARDEO MLRS", "+MLRS + CURA HQ"),
        ],
        "open_loops_spinner": [
            ("TURBO X-RAIL", "DASH SUPERSONICO +RPM"),
            ("ZONA CALIENTE", "CHOQUES X2 CRITICOS"),
            ("CAJA DORADA", "ESCUDO + EVOLUCION"),
        ],
        "open_loops_royale": [
            ("TORMENTA DE FUEGO", "ARENA SE CIERRA"),
            ("DROP COLOSO", "REFUERZO TITAN EN ARENA"),
            ("MUERTE SUBITA", "DANO X2 EN COMBATE"),
        ],
        "open_loops_king": [
            ("ESCUDO ROTO", "EL REY ES VULNERABLE"),
            ("OLEADA RETADORES", "ASEDIO TOTAL AL REY"),
            ("GOLPE CRITICO X3", "ATAQUE DEFINITIVO"),
        ],
        "comeback_banner": "ALERTA ROJA: {team} REFUERZOS X2!",
        "tts_lines": {
            "open_loop_5s": [
                "Cinco segundos para {event}! Dale doble tap por tu equipo ahora!",
                "Atencion! {event} en cinco segundos! Comenta para decidir quien lo gana!",
            ],
            "open_loop_fire": [
                "{event} activado para {winner}!",
                "Boom! {winner} se lleva {event}!",
            ],
            "comeback": [
                "Alerta roja! {team} recibe refuerzos dobles para la remontada!",
                "No se rinden! {team} lanza oleada blindada de emergencia!",
            ],
            "crit_spawn": [
                "Critico dorado! {user} saca un tanque elite!",
                "Que suerte {user}! Unidad dorada activada en el campo!",
            ],
            "outpost_down": [
                "Cayo un bunker de {team}! Su base queda expuesta!",
                "Bunker de {team} destruido! La batalla se pone intensa!",
            ],
            "victory": [
                "Victoria para {winner}! La revancha empieza en cinco segundos!",
                "{winner} domina la ronda! Preparate, revancha en cinco segundos!",
            ],
            "new_king": [
                "Nuevo Rey en la fortaleza! {user} toma la corona!",
                "Cayo el Rey! {user} ahora manda en la arena!",
            ],
            "burst_ko": [
                "Burst Finish brutal de {user}!",
                "Fuera de la arena! {user} destruye a su rival!",
            ],
            "king_rage": [
                "Furia del Rey! Escudo de emergencia activado!",
                "El Rey no se rinde! Modo furia activado en la fortaleza!",
            ],
            "arena_victory": [
                "{winner} gana la ronda! Nueva batalla ahora mismo!",
                "Campeon de la arena: {winner}! Comenta para entrar en la revancha!",
            ],
            "anti_silence_faction": [
                "{a} contra {b} en vivo! Comenta tu equipo y saca tu tanque gratis!",
                "Quien gana esta ronda, {a} o {b}? Dale doble tap para mandar refuerzos!",
                "Se viene el {event} en {sec} segundos! Comenta {a} o {b} ahora!",
            ],
            "anti_silence_arena": [
                "Comenta cualquier palabra o dale doble tap para entrar gratis con tu nombre!",
                "Se activa {event} en {sec} segundos! Quien sobrevive en la arena?",
                "Doble tap para potenciar tu unidad! Quien se lleva esta ronda?",
            ],
        },
        "open_loop_in": "EN {sec}s",
        "how_faction": 'CHAT: "{a}" o "{b}" (o IZQ/DER/CURA) • LIKE = Refuerzos • REGALO = Apoyo Garantizado',
        "how_royale": 'CHAT / LIKE = Cura + Turbo • CAJA = Laser • REGALO = Coloso/Nuke',
        "how_king": 'CHAT / LIKE = Asedio al Rey • REGALO 20+ = Toma la Fortaleza',
        "how_spinner": 'CHAT / LIKE = ¡LANZA TU BEYBLADE! • +LIKES/REGALOS = EVOLUCION + BURST!',
        "phase_1": "F1 CONTACTO",
        "phase_2": "F2 OFENSIVA",
        "phase_3": "F3 FINAL",
        "sector_lbl": "CENTRO",
        "victory_team": "VICTORIA {team}!",
        "victory_champ": "CAMPEON: {user}",
        "next_round": "Siguiente operacion en {sec}s...",
        "mvp_lbl": "COMANDANTE MVP",
        "nuke_banner": "ATAQUE NUCLEAR: {user}",
        "titan_banner": "COLOSO 2X: {user}",
        "heli_banner": "APACHE + CURA: {user}",
        "artillery_banner": "ATAQUE AEREO + MLRS: {user}",
        "tanks_banner": "TANQUES MBT x2: {user}",
        "follow_banner": "COMANDANTE ALIADO: {user}",
        "shield_banner": "REPARACION HQ ({team})",
        "outpost_down": "BUNKER {team} DESTRUIDO!",
        "sector_strike": "DOMINIO CENTRAL {team} -> ATAQUE JET!",
        "toast_nuke": "Nuke Garantizado + Escolta Jet + Coloso para {team}!",
        "toast_titan": "Coloso Blindado 2X + Cura Base para {team}!",
        "toast_artillery": "Jet F-35 + 6 Misiles Crucero + MLRS para {team}!",
        "toast_heli": "Apache Antitanque + Reparacion HQ para {team}!",
        "toast_tanks": "+2 Tanques MBT con Escudo para {team}!",
        "tip_switch": ' (Escribe "{other}" para cambiar)',
        "whales_empty": "TOP COMANDANTES: Envia un regalo para liderar!",
        "goal_lbl": "META",
        "war_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "2x TANQUES", "sub": "asalto blindado", "short": "2x Tanques MBT", "file": "gift_rose.png", "top": (153, 27, 45), "bot": (30, 14, 24), "border": (239, 68, 68), "glow": (225, 42, 54)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "APACHE+CURA", "sub": "aereo + escudo", "short": "Apache + Cura", "file": "gift_finger_heart.png", "top": (161, 98, 7), "bot": (34, 22, 12), "border": (234, 179, 8), "glow": (242, 186, 36)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "JET+MISILES", "sub": "f-35 + 6x mlrs", "short": "Jet + 6 Misiles", "file": "gift_headphones.png", "top": (30, 64, 175), "bot": (15, 23, 48), "border": (96, 165, 250), "glow": (56, 189, 248)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "COLOSO 2X", "sub": "juggernaut + aura", "short": "Coloso 2X", "file": "gift_doughnut.png", "top": (15, 118, 110), "bot": (12, 26, 38), "border": (45, 212, 191), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "NUKE TOTAL", "sub": "nuke + jets + coloso", "short": "Nuke Total", "file": "gift_hand_hearts.png", "top": (185, 28, 28), "bot": (44, 12, 18), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "royale_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "ARMA LASER", "sub": "revive + atk", "short": "Laser + Rev", "file": "gift_rose.png", "top": (153, 27, 45), "bot": (30, 14, 24), "border": (239, 68, 68), "glow": (225, 42, 54)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "ESCUDO ORO", "sub": "cura + 1.4x", "short": "Escudo Oro", "file": "gift_finger_heart.png", "top": (161, 98, 7), "bot": (34, 22, 12), "border": (234, 179, 8), "glow": (242, 186, 36)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "TORMENTA", "sub": "rayos AoE", "short": "Tormenta", "file": "gift_headphones.png", "top": (30, 64, 175), "bot": (15, 23, 48), "border": (96, 165, 250), "glow": (56, 189, 248)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "COLOSO 2X", "sub": "gigante 600hp", "short": "Coloso 2X", "file": "gift_doughnut.png", "top": (15, 118, 110), "bot": (12, 26, 38), "border": (45, 212, 191), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "METEORO", "sub": "modo dios", "short": "Meteoro Dios", "file": "gift_hand_hearts.png", "top": (185, 28, 28), "bot": (44, 12, 18), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "spinner_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "X-DASH +RPM", "sub": "+700 rpm + turbo", "short": "X-Dash +RPM", "file": "gift_rose.png", "top": (153, 27, 45), "bot": (30, 14, 24), "border": (239, 68, 68), "glow": (225, 42, 54)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "EVOLUCION 2", "sub": "escudo + nv.2", "short": "Evo Nv.2+Cura", "file": "gift_finger_heart.png", "top": (161, 98, 7), "bot": (34, 22, 12), "border": (234, 179, 8), "glow": (242, 186, 36)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "RAYO XTREME", "sub": "impacto multiple", "short": "Rayo Xtreme", "file": "gift_headphones.png", "top": (30, 64, 175), "bot": (15, 23, 48), "border": (96, 165, 250), "glow": (56, 189, 248)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "BEY LEGEND", "sub": "dragon 2x oro", "short": "Bey Legend 2X", "file": "gift_doughnut.png", "top": (15, 118, 110), "bot": (12, 26, 38), "border": (45, 212, 191), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "SUPERNOVA", "sub": "multi burst k.o.", "short": "Supernova Burst", "file": "gift_hand_hearts.png", "top": (185, 28, 28), "bot": (44, 12, 18), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
    },
    "en": {
        "team_a_def": "USA",
        "team_b_def": "BRAZIL",
        "vs": "VS",
        "widget_title": "TACTICAL SUPPORT",
        "widget_trust": "100% Instant • With Your @Name",
        "hook_faction": 'COMMENT "{a}" or "{b}" = SPAWN YOUR TANK! • DOUBLE TAP = BOOST',
        "hook_royale": "COMMENT OR TAP LIKE = JOIN WITH YOUR @NAME!",
        "hook_king": "DOUBLE TAP OR COMMENT = SIEGE THE KING NOW!",
        "hook_spinner": "COMMENT OR TAP LIKE = LAUNCH YOUR BEYBLADE NOW!",
        "open_loops": [
            ("TACTICAL MISSILE", "3X JET AIRSTRIKE"),
            ("ARMORED SURGE", "+2 TANKS + APACHE"),
            ("MLRS BARRAGE", "+MLRS + HQ REPAIR"),
        ],
        "open_loops_spinner": [
            ("X-RAIL TURBO", "SUPERSONIC RPM SURGE"),
            ("HOT ZONE 2X", "DOUBLE CLASH DAMAGE"),
            ("GOLDEN DROP", "SHIELD + POWER BOOST"),
        ],
        "open_loops_royale": [
            ("FIRE STORM", "SAFE ZONE SHRINKING"),
            ("COLOSO DROP", "HEAVY TITAN INCOMING"),
            ("SUDDEN DEATH", "2X DAMAGE OVERDRIVE"),
        ],
        "open_loops_king": [
            ("SHIELD BREAK", "THE KING IS EXPOSED"),
            ("CHALLENGER RUSH", "ALL-OUT CITADEL SIEGE"),
            ("CRIT STRIKE 3X", "FINAL BLOW WINDOW"),
        ],
        "comeback_banner": "RED ALERT: {team} X2 REINFORCEMENTS!",
        "tts_lines": {
            "open_loop_5s": [
                "Five seconds to {event}! Double tap for your side right now!",
                "Incoming {event} in five seconds! Spam likes to claim it!",
                "Watch out! {event} drops in five seconds! Who takes it?",
            ],
            "open_loop_fire": [
                "{event} unleashed for {winner}!",
                "Boom! {winner} just triggered {event}!",
            ],
            "comeback": [
                "Red alert! {team} deploys emergency double reinforcements!",
                "Huge comeback push! {team} just dropped armored tanks!",
            ],
            "crit_spawn": [
                "Golden crit! {user} just dropped an elite unit!",
                "Lucky spawn for {user}! Golden armor on the field!",
            ],
            "outpost_down": [
                "{team} bunker just went down! Their base is wide open!",
                "Direct hit! {team} lost a forward outpost!",
            ],
            "victory": [
                "{winner} takes the round! Rematch starts in five seconds!",
                "Victory for {winner}! Stay locked in, next battle in five seconds!",
            ],
            "new_king": [
                "New Citadel King! {user} just claimed the throne!",
                "The King is down! {user} rules the arena now!",
            ],
            "burst_ko": [
                "Massive Burst Finish by {user}!",
                "Ring out knockout! {user} sends them flying!",
            ],
            "king_rage": [
                "King Rage Mode! Emergency shield activated!",
                "The King refuses to fall! Citadel overdrive engaged!",
            ],
            "arena_victory": [
                "{winner} wins the round! Next clash starts right now!",
                "Arena champion: {winner}! Comment now to jump into the rematch!",
            ],
            "anti_silence_faction": [
                "{a} versus {b} live! Comment your side right now to drop your tank for free!",
                "Who wins this round, {a} or {b}? Double tap to send reinforcements!",
                "{event} hits in {sec} seconds! Type {a} or {b} to join the war!",
                "Bases are taking heavy fire! Drop a like to boost your team now!",
            ],
            "anti_silence_arena": [
                "Comment anything or double tap to spawn into the arena with your name!",
                "{event} triggers in {sec} seconds! Who is surviving this round?",
                "Tap the screen to power up your fighter! Every like counts!",
                "Arena is heating up! Comment now to enter the battle for free!",
            ],
        },
        "open_loop_in": "IN {sec}s",
        "how_faction": 'CHAT: "{a}" or "{b}" (LEFT/RIGHT/HEAL) • LIKE = Reinforce • GIFT = Guaranteed Strike',
        "how_royale": 'CHAT / LIKE = Heal + Turbo • CRATE = Laser • GIFT = Coloso/Nuke',
        "how_king": 'CHAT / LIKE = Siege King • 20+ GIFT = Claim Citadel',
        "how_spinner": 'CHAT / LIKE = LAUNCH YOUR BEYBLADE! • LIKES/GIFTS = EVOLVE + BURST!',
        "phase_1": "P1 CONTACT",
        "phase_2": "P2 ASSAULT",
        "phase_3": "P3 FINAL",
        "sector_lbl": "CENTER",
        "victory_team": "{team} VICTORY!",
        "victory_champ": "CHAMPION: {user}",
        "next_round": "Next operation in {sec}s...",
        "mvp_lbl": "MVP COMMANDER",
        "nuke_banner": "NUKE STRIKE: {user}",
        "titan_banner": "2X COLOSO: {user}",
        "heli_banner": "APACHE + REPAIR: {user}",
        "artillery_banner": "AIRSTRIKE + MLRS: {user}",
        "tanks_banner": "2x MBT TANKS: {user}",
        "follow_banner": "ALLIED COMMANDER: {user}",
        "shield_banner": "HQ REPAIR ({team})",
        "outpost_down": "{team} OUTPOST DESTROYED!",
        "sector_strike": "{team} CENTER DOMINANCE -> JET STRIKE!",
        "toast_nuke": "Guaranteed Nuke + Jet Escort + Coloso for {team}!",
        "toast_titan": "2X Armored Coloso + HQ Repair for {team}!",
        "toast_artillery": "F-35 Airstrike + 6 Cruise Missiles + MLRS for {team}!",
        "toast_heli": "Anti-Tank Apache + HQ Shield Repair for {team}!",
        "toast_tanks": "+2 Shielded MBT Tanks deployed for {team}!",
        "tip_switch": ' (Type "{other}" to switch)',
        "whales_empty": "TOP COMMANDERS: Send a gift to take command!",
        "goal_lbl": "GOAL",
        "war_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "2x TANKS", "sub": "armor push", "short": "2x MBT Tanks", "file": "gift_rose.png", "top": (153, 27, 45), "bot": (30, 14, 24), "border": (239, 68, 68), "glow": (225, 42, 54)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "APACHE+HEAL", "sub": "gunship + fix", "short": "Apache + Heal", "file": "gift_finger_heart.png", "top": (161, 98, 7), "bot": (34, 22, 12), "border": (234, 179, 8), "glow": (242, 186, 36)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "JET+MISSILES", "sub": "f-35 + 6x mlrs", "short": "Jet + 6 Rockets", "file": "gift_headphones.png", "top": (30, 64, 175), "bot": (15, 23, 48), "border": (96, 165, 250), "glow": (56, 189, 248)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "2X COLOSO", "sub": "heavy walker", "short": "2X Coloso", "file": "gift_doughnut.png", "top": (15, 118, 110), "bot": (12, 26, 38), "border": (45, 212, 191), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "NUKE DROP", "sub": "nuke + jets + elite", "short": "Nuke Strike", "file": "gift_hand_hearts.png", "top": (185, 28, 28), "bot": (44, 12, 18), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "royale_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "LASER +REV", "sub": "blaster boost", "short": "Laser + Rev", "file": "gift_rose.png", "top": (153, 27, 45), "bot": (30, 14, 24), "border": (239, 68, 68), "glow": (225, 42, 54)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "GOLD SHIELD", "sub": "heal + 1.4x", "short": "Gold Shield", "file": "gift_finger_heart.png", "top": (161, 98, 7), "bot": (34, 22, 12), "border": (234, 179, 8), "glow": (242, 186, 36)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "SHOCKWAVE", "sub": "aoe lightning", "short": "Shockwave", "file": "gift_headphones.png", "top": (30, 64, 175), "bot": (15, 23, 48), "border": (96, 165, 250), "glow": (56, 189, 248)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "2X COLOSO", "sub": "giant 600hp", "short": "2X Coloso", "file": "gift_doughnut.png", "top": (15, 118, 110), "bot": (12, 26, 38), "border": (45, 212, 191), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "METEOR GOD", "sub": "wipe + 2.2x", "short": "Meteor God", "file": "gift_hand_hearts.png", "top": (185, 28, 28), "bot": (44, 12, 18), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "spinner_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "X-DASH +RPM", "sub": "+700 rpm + rush", "short": "X-Dash +RPM", "file": "gift_rose.png", "top": (153, 27, 45), "bot": (30, 14, 24), "border": (239, 68, 68), "glow": (225, 42, 54)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "EVOLVE LV.2", "sub": "shield + aura", "short": "Evo Lv.2+Heal", "file": "gift_finger_heart.png", "top": (161, 98, 7), "bot": (34, 22, 12), "border": (234, 179, 8), "glow": (242, 186, 36)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "THUNDER X", "sub": "multi lightning", "short": "Thunder X", "file": "gift_headphones.png", "top": (30, 64, 175), "bot": (15, 23, 48), "border": (96, 165, 250), "glow": (56, 189, 248)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "BEY LEGEND", "sub": "2x dragon gold", "short": "Bey Legend 2X", "file": "gift_doughnut.png", "top": (15, 118, 110), "bot": (12, 26, 38), "border": (45, 212, 191), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "SUPERNOVA", "sub": "multi burst k.o.", "short": "Supernova Burst", "file": "gift_hand_hearts.png", "top": (185, 28, 28), "bot": (44, 12, 18), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
    },
}

UNIT_SPECS = {
    "trooper":   {"hp": 145.0, "atk": 22.0, "range": 3.2, "speed": 3.10, "cd": 0.44, "scale": 1.0,  "y": 0.05, "h_lbl": 1.18, "radius": 0.48, "priority": 1},
    "tank":      {"hp": 360.0, "atk": 44.0, "range": 4.3, "speed": 2.45, "cd": 0.62, "scale": 1.0,  "y": 0.05, "h_lbl": 1.24, "radius": 0.80, "priority": 2},
    "heli":      {"hp": 340.0, "atk": 50.0, "range": 5.2, "speed": 3.45, "cd": 0.50, "scale": 1.0,  "y": 2.55, "h_lbl": 0.82, "radius": 0.90, "priority": 3},
    "artillery": {"hp": 320.0, "atk": 62.0, "range": 7.6, "speed": 1.75, "cd": 0.96, "scale": 1.02, "y": 0.05, "h_lbl": 1.40, "radius": 0.82, "priority": 3},
    "titan":     {"hp": 1050.0, "atk": 92.0, "range": 5.4, "speed": 2.05, "cd": 0.52, "scale": 1.22, "y": 0.05, "h_lbl": 2.52, "radius": 1.04, "priority": 5},
}


def spinner_visual_scale(scale_mult):
    return _clamp(0.64 + (float(scale_mult) - 1.0) * 0.50, 0.62, 1.06)


def spinner_collision_radius(scale_mult):
    return spinner_visual_scale(scale_mult) * 1.24


def arena_vehicle_scale(scale_mult, is_titan=False):
    mult = 0.82 if is_titan else 0.86
    return _clamp(float(scale_mult) * mult, 0.82, 1.38)


def arena_collision_radius(scale_mult, is_titan=False):
    sc = arena_vehicle_scale(scale_mult, is_titan=is_titan)
    return sc * (0.94 if is_titan else 0.78)


def resolve_circle_aabb(wx, wz, rad, bx, bz, hx, hz):
    """Pushes a circle (wx, wz, rad) cleanly outside an axis-aligned box [bx±hx, bz±hz]."""
    qx = _clamp(wx, bx - hx, bx + hx)
    qz = _clamp(wz, bz - hz, bz + hz)
    dx = wx - qx
    dz = wz - qz
    d2 = dx * dx + dz * dz
    if d2 >= rad * rad:
        return wx, wz, False, 0.0, 0.0
    if d2 > 1e-8:
        d = math.sqrt(d2)
        nx, nz = dx / d, dz / d
        return qx + nx * rad, qz + nz * rad, True, nx, nz
    ox = (hx + rad) - abs(wx - bx)
    oz = (hz + rad) - abs(wz - bz)
    if ox <= oz:
        nx = 1.0 if wx >= bx else -1.0
        return bx + nx * (hx + rad), wz, True, nx, 0.0
    nz = 1.0 if wz >= bz else -1.0
    return wx, bz + nz * (hz + rad), True, 0.0, nz


def normalize_gift_hud_mode(raw):
    s = str(raw or "").strip().lower()
    if s == "hidden":
        return "hidden"
    return "floating"


def normalize_gift_hud_pos(raw):
    s = str(raw or "").strip().lower()
    return s if s in VALID_GIFT_HUD_POSITIONS else "bottom_right"


def sanitize_gift_labels(raw):
    if not isinstance(raw, dict):
        return {}
    out = {}
    for k in GIFT_KEYS:
        val = str(raw.get(k) or "").strip()
        if val:
            out[k] = val[:20]
    return out


def apply_custom_gifts(gifts_list, gift_labels=None):
    labels = sanitize_gift_labels(gift_labels)
    if not labels:
        return gifts_list
    out = []
    for g in gifts_list:
        item = dict(g)
        custom = labels.get(item.get("key"))
        if custom:
            item["short"] = custom
            item["title"] = custom.upper()
        out.append(item)
    return out


def _rgb255_to_gl(rgb):
    return (rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0)


def _angle_diff(a, b):
    return (b - a + math.pi) % math.tau - math.pi


def _clamp(v, lo, hi):
    return lo if v < lo else (hi if v > hi else v)


def _clean_team_label(raw, fallback):
    txt = str(raw or "").strip().upper()
    cleaned = "".join(ch for ch in txt if ch.isalnum() or ch in (" ", "-", "_", ".", "!"))
    return cleaned.strip()[:12] or fallback


def _fit_text(draw, text, font, max_w):
    """Safely trims text to fit inside max_w px with clean ellipsis — NEVER clips mid-box."""
    s = str(text or "").strip()
    if draw.textlength(s, font=font) <= max_w:
        return s
    while len(s) > 3 and draw.textlength(s + "…", font=font) > max_w:
        s = s[:-1]
    return s.rstrip() + "…"


# ---------------------------------------------------------------------------
# 3D Tactical War Simulation State (Faction War v3 + Shared VFX/SFX)
# ---------------------------------------------------------------------------

class WarBattlefield3D:
    """Manages Tactical Valley Siege (Outposts, Central Sector, Counter Matrix, Jets, Bases, SFX)."""

    def __init__(self, lang="es", team_a="", team_b="", ambient_bots=True, now=0.0, on_sfx=None, on_tts=None, on_music_intensity=None):
        self.lang = lang if lang in WAR_LANG else "es"
        cfg = WAR_LANG[self.lang]
        self.team_a_name = _clean_team_label(team_a, cfg["team_a_def"])
        self.team_b_name = _clean_team_label(team_b, cfg["team_b_def"])
        self.ambient_bots = bool(ambient_bots)
        self.on_sfx = on_sfx
        self.on_tts = on_tts
        self.on_music_intensity = on_music_intensity
        self._sfx_cd = {}
        self._tts_cd = {}
        self._last_any_tts_t = now - 10.0
        self._tts_rot_idx = 0
        self._last_music_intensity = -1.0

        self.team_a_wins = 0
        self.team_b_wins = 0
        self.round_num = 1
        self.round_duration = 105.0
        self.round_start = now

        self.base_max_hp = 3600.0
        self.base_a_hp = self.base_max_hp
        self.base_b_hp = self.base_max_hp
        self.base_a_yaw = math.pi
        self.base_b_yaw = 0.0
        self.base_a_cd = 0.0
        self.base_b_cd = 0.0
        self.base_a_hit_until = -999.0
        self.base_b_hit_until = -999.0

        # New Tactical State: 4 Destructible Forward Outposts + Central Sector Control + Team Supply Gauges
        self.outposts = self._build_initial_outposts()
        self.sector_control = 0.0  # -100.0 (Blue full dominance) .. +100.0 (Red full dominance)
        self.supply_red = 20.0     # 0..100% charged by Likes & Outposts -> triggers Armored Surge!
        self.supply_blue = 20.0
        self.airstrikes = []       # Active supersonic fighter jet flybys!
        self.supreme_commander = None  # {"user", "team", "coins"}

        self.units = []
        self.projectiles = []
        self.vfx3d = []
        self.craters = []
        self.popups3d = []
        self.ring_outs = []
        self.burst_parts = []
        self.spinner_trails = collections.defaultdict(lambda: collections.deque(maxlen=7))
        self.kill_feed = collections.deque(maxlen=4)
        self.user_teams = collections.OrderedDict()
        self.explicit_team_users = set()
        self.user_chat_cd = {}
        self.mvp_damage = collections.Counter()
        self.mvp_damage_by_team = {"red": collections.Counter(), "blue": collections.Counter()}

        self.supply_drop = None
        self.next_supply_t = now + 3.5
        self.arena_victory = None
        self.welcome_banner = None
        self.last_welcome_t = -999.0
        self.next_hint_t = now + 9.0
        self.next_ambient_barrage_t = now + 7.5
        self.open_loop_interval = 26.0
        self.next_open_loop_t = now + 22.0
        self.open_loop_idx = 0
        self.open_loop_likes = {"red": 0, "blue": 0}
        self._ol_last_tick_sec = 99
        self._ol_warned_idx = -1
        self.last_comeback_t = -999.0

        self.arena_open_loop_interval = 24.0
        self.next_arena_open_loop_t = now + 20.0
        self.arena_open_loop_idx = 0
        self._arena_last_tick_sec = 99
        self._arena_warned_idx = -1
        self.pending_arena_event = None

        self.next_uid = 1
        self.last_wave_t = now - 0.8
        self.shake_until = -999.0
        self.shake_power = 0.0
        self.nuke_flash_until = -999.0
        self.banner = None
        self.victory = None
        self.frontline_z = 0.0

        if self.ambient_bots:
            self._seed_initial_skirmish(now)

    @staticmethod
    def _build_initial_outposts():
        out = {}
        for oid, team, lane, ox, oz in OUTPOST_DEFS:
            out[oid] = {
                "id": oid,
                "team": team,
                "lane": lane,
                "x": float(ox),
                "z": float(oz),
                "hp": OUTPOST_MAX_HP,
                "max_hp": OUTPOST_MAX_HP,
                "alive": True,
                "yaw": math.pi if team == "red" else 0.0,
                "cd": random.uniform(0.2, 0.7),
                "hit_until": -999.0,
            }
        return out

    def get_match_phase(self, now):
        """Returns (phase_num, label, dmg_mult, wave_mult) for 3-phase tactical escalation."""
        elapsed = max(0.0, now - self.round_start)
        cfg = WAR_LANG[self.lang]
        if elapsed < 35.0:
            return 1, cfg["phase_1"], 1.00, 1.00
        if elapsed < 75.0:
            return 2, cfg["phase_2"], 1.18, 0.86
        return 3, cfg["phase_3"], 1.38, 0.72

    def alive_outpost_count(self, team):
        return sum(1 for op in self.outposts.values() if op["alive"] and op["team"] == team)

    def get_base_shield_mult(self, team):
        """Each surviving Forward Outpost provides 12.5% HQ armor mitigation (up to 25% total)."""
        cnt = self.alive_outpost_count(team)
        return max(0.75, 1.0 - cnt * 0.125)

    def emit_sfx(self, name, now, gain=0.85, min_gap=0.18):
        if self.on_sfx is None:
            return
        last = self._sfx_cd.get(name, -999.0)
        if (now - last) < min_gap:
            return
        self._sfx_cd[name] = now
        try:
            self.on_sfx(name, float(gain))
        except Exception:
            pass

    def emit_tts(self, key, now, priority=1, min_gap=8.5, **fmt):
        if self.on_tts is None:
            return
        global_gap = 4.5 if priority >= 2 else 7.5
        if (now - self._last_any_tts_t) < global_gap:
            return
        last_k = self._tts_cd.get(key, -999.0)
        if (now - last_k) < min_gap:
            return
        lines = WAR_LANG[self.lang].get("tts_lines", {}).get(key)
        if not lines:
            return
        tpl = lines[self._tts_rot_idx % len(lines)]
        self._tts_rot_idx += 1
        try:
            msg = tpl.format(**fmt)
        except Exception:
            msg = tpl
        self._tts_cd[key] = now
        self._last_any_tts_t = now
        try:
            self.on_tts(int(priority), msg)
        except Exception:
            pass

    def emit_music_intensity(self, level, now):
        if self.on_music_intensity is None:
            return
        lvl = round(_clamp(float(level), 0.35, 1.0), 2)
        if abs(lvl - self._last_music_intensity) < 0.08:
            return
        self._last_music_intensity = lvl
        try:
            self.on_music_intensity(lvl)
        except Exception:
            pass

    def get_arena_open_loop_state(self, style, now):
        cfg = WAR_LANG[self.lang]
        key_map = {
            "spinner_clash": "open_loops_spinner",
            "arena_royale": "open_loops_royale",
            "king_duel": "open_loops_king",
        }
        loops = cfg.get(key_map.get(style, "open_loops_royale")) or cfg["open_loops"]
        ev_title, ev_sub = loops[self.arena_open_loop_idx % len(loops)]
        rem = max(0, int(math.ceil(self.next_arena_open_loop_t - now)))
        return rem, ev_title, ev_sub

    def _trigger_arena_open_loop_event(self, style, now):
        _rem, ev_title, ev_sub = self.get_arena_open_loop_state(style, now)
        ev_idx = self.arena_open_loop_idx % 3
        self.pending_arena_event = (style, ev_idx, ev_title)
        self._push_banner(f"{ev_title}!", ev_sub, GOLD_255, now, dur=2.5)
        self._push_kill_feed(f"EVENT: {ev_title}!", GOLD_255, now)
        self._trigger_shake(0.55, now, dur=0.45)
        self.nuke_flash_until = max(self.nuke_flash_until, now + 0.20)
        self._push_vfx("ring", 0.0, 0.20, 0.0, GOLD_GL, now, dur=0.75, max_r=5.2)
        self.emit_sfx("nova_blast" if style == "arena_royale" else "x_dash" if style == "spinner_clash" else "alarm_comeback", now, gain=0.82, min_gap=0.35)
        self.emit_tts("open_loop_fire", now, priority=1, min_gap=14.0, event=ev_title.title(), winner="THE ARENA")
        self.arena_open_loop_idx += 1
        self._arena_last_tick_sec = 99
        self.next_arena_open_loop_t = now + self.arena_open_loop_interval

    def set_teams(self, team_a=None, team_b=None):
        cfg = WAR_LANG[self.lang]
        if team_a is not None:
            self.team_a_name = _clean_team_label(team_a, cfg["team_a_def"])
        if team_b is not None:
            self.team_b_name = _clean_team_label(team_b, cfg["team_b_def"])

    def _seed_initial_skirmish(self, now):
        # Balanced combined-arms opening clash around the two bridges
        self.spawn_unit("red", "tank", f"@{self.team_a_name.lower()}_mbt", lane=0, now=now, is_bot=True, z_override=2.9)
        self.spawn_unit("red", "trooper", f"@{self.team_a_name.lower()}_sqd", lane=1, now=now, is_bot=True, z_override=1.8)
        self.spawn_unit("red", "artillery", f"@{self.team_a_name.lower()}_mlrs", lane=0, now=now, is_bot=True, z_override=5.0)
        self.spawn_unit("blue", "tank", f"@{self.team_b_name.lower()}_mbt", lane=1, now=now, is_bot=True, z_override=-2.9)
        self.spawn_unit("blue", "trooper", f"@{self.team_b_name.lower()}_sqd", lane=0, now=now, is_bot=True, z_override=-1.8)
        self.spawn_unit("blue", "artillery", f"@{self.team_b_name.lower()}_mlrs", lane=1, now=now, is_bot=True, z_override=-5.0)

    def _push_kill_feed(self, text, color_255, now):
        self.kill_feed.appendleft({"text": str(text)[:36], "color": color_255, "t1": now + 4.4})

    def _push_banner(self, title, sub, color_255, now, dur=2.6):
        self.banner = {"t0": now, "t1": now + dur, "title": str(title), "sub": str(sub), "color": color_255}

    def push_welcome_banner(self, uname, style, now, is_hint=False):
        """Shows a crisp, clear tactical callout when a viewer joins (or periodic how-to-play hint)."""
        if not is_hint and (now - self.last_welcome_t) < 2.4:
            return
        self.last_welcome_t = now
        self.next_hint_t = now + 20.0
        is_en = (self.lang == "en")
        u_clean = str(uname or "@viewer")[:15]
        if is_hint:
            title = "JOIN THE BATTLE!" if is_en else "¿COMO PARTICIPAR EN VIVO?"
            col = GOLD_255
        else:
            title = f"COMMANDER {u_clean}" if is_en else f"COMANDANTE {u_clean}"
            col = CYAN_255

        if style == "faction_war":
            sub = (
                f'Type "{self.team_a_name}" or "{self.team_b_name}" • LIKE = Reinforce • GIFT = Instant Strike'
                if is_en
                else f'Escribe "{self.team_a_name}" o "{self.team_b_name}" • LIKE = Refuerzos • REGALO = Al Instante'
            )
        elif style == "spinner_clash":
            if not is_hint:
                title = f"¡LET IT RIP! {u_clean}" if not is_en else f"LET IT RIP! {u_clean}"
                col = GOLD_255
            sub = (
                "Your Beyblade launched! TAP LIKE to evolve & boost RPM!"
                if is_en
                else "¡Tu Beyblade está en pista! Da LIKE para evolucionar!"
            )
        elif style == "king_duel":
            sub = (
                "TAP LIKE to siege the Citadel • 20+ Gift = Claim Throne!"
                if is_en
                else "Toca LIKE para asediar • Regalo 20+ = Toma la Fortaleza!"
            )
        else:
            sub = (
                "Your Tank is IN! TAP LIKE = Turbo+Heal • Gift = Coloso!"
                if is_en
                else "¡Tu tanque entro! Toca LIKE = Turbo • Regalo = Coloso!"
            )
        self.welcome_banner = {"t0": now, "t1": now + 4.2, "title": title, "sub": sub, "color": col}

    def _push_crater(self, x, z, scale, now, dur=10.5, skip_bridge=False):
        if skip_bridge and abs(z) < 1.55:
            return
        if len(self.craters) >= 10:
            self.craters.pop(0)
        self.craters.append({"x": float(x), "z": float(z), "scale": _clamp(float(scale), 0.55, 1.35), "t1": now + dur})

    def _push_vfx(self, vtype, x, y, z, color_gl, now, dur=0.55, max_r=1.8, **kw):
        if len(self.vfx3d) >= 150:
            self.vfx3d.pop(0)
        item = {"type": vtype, "x": float(x), "y": float(y), "z": float(z), "color": color_gl, "t0": now, "t1": now + dur, "max_r": float(max_r)}
        item.update(kw)
        self.vfx3d.append(item)

    def _push_popup(self, x, y, z, text, color_255, now, dur=0.80):
        if len(self.popups3d) >= 28:
            self.popups3d.pop(0)
        self.popups3d.append({"x": float(x), "y": float(y), "z": float(z), "text": str(text)[:18], "color": color_255, "t0": now, "t1": now + dur})

    def _trigger_shake(self, power, now, dur=0.45):
        if power >= self.shake_power or now > self.shake_until:
            self.shake_power = float(power)
            self.shake_until = now + dur

    def launch_jet_airstrike(self, team, user, now, lane=None, bombs=3, dmg_per_bomb=145.0):
        """Launches a dramatic Supersonic Strike Fighter flyby dropping precision bombs on enemy side."""
        if lane is None:
            # Target whichever lane has an alive enemy Outpost or most enemy units!
            enemy = "blue" if team == "red" else "red"
            ops_alive = [op for op in self.outposts.values() if op["alive"] and op["team"] == enemy]
            if ops_alive:
                lane = ops_alive[0]["lane"]
            else:
                lane = random.choice((0, 1))
        lx = LANE_XS[lane % 2]
        # Red jets sweep South -> North; Blue jets sweep North -> South
        z0 = 13.5 if team == "red" else -13.5
        z1 = -13.5 if team == "red" else 13.5
        dur = 1.65
        strike = {
            "team": team,
            "user": user,
            "x": float(lx + random.uniform(-0.4, 0.4)),
            "y": 4.65,
            "z0": z0,
            "z1": z1,
            "t0": now,
            "t1": now + dur,
            "drop_fracs": [0.34 + k * (0.34 / max(1, bombs)) for k in range(bombs)],
            "dropped": set(),
            "dmg": float(dmg_per_bomb),
        }
        self.airstrikes.append(strike)
        self.emit_sfx("missile", now, gain=0.85, min_gap=0.25)

    def push_arena_victory(self, winner_user, stat_txt, now, dur=2.8):
        cfg = WAR_LANG[self.lang]
        self.arena_victory = {
            "t0": now, "t1": now + dur,
            "title": cfg["victory_champ"].format(user=winner_user[:14]),
            "sub": stat_txt,
            "color": GOLD_255,
        }
        self.emit_sfx("victory", now, gain=0.9, min_gap=1.0)

    def push_ring_out(self, wx, wy, wz, color_gl, scale, now, dir_x=None, dir_z=None, label="RING-OUT!", bey_mesh="bey_attack"):
        if dir_x is not None and dir_z is not None and math.hypot(dir_x, dir_z) > 1e-4:
            dlen = math.hypot(dir_x, dir_z)
            ux, uz = dir_x / dlen, dir_z / dlen
        elif abs(wx) + abs(wz) > 0.1:
            dlen = math.hypot(wx, wz)
            ux, uz = wx / dlen, wz / dlen
        else:
            ang = random.uniform(0, math.tau)
            ux, uz = math.cos(ang), math.sin(ang)
        self.ring_outs.append({
            "x": float(wx), "y": float(wy) + 0.18, "z": float(wz),
            "vx": ux * 9.2, "vy": 8.4, "vz": uz * 9.2,
            "color": color_gl, "scale": float(scale), "mesh": str(bey_mesh or "bey_attack"),
            "t0": now, "t1": now + 1.18,
        })
        self._push_popup(wx, wy + 1.15, wz, label, GOLD_255, now, dur=0.98)
        self.emit_sfx("ring_out", now, gain=0.88, min_gap=0.20)

    def push_burst_finish(self, wx, wy, wz, color_gl, scale, now):
        """Explodes a defeated Beyblade into 3 spinning 3D mechanical layers (Blade + Ratchet + Bit)!"""
        base_ang = random.uniform(0.0, math.tau)
        parts = (
            ("bey_part_blade", 0.0, 5.8, 8.6, 1.05),
            ("bey_part_ratchet", 2.09, 5.0, 7.2, 0.96),
            ("bey_part_bit", 4.18, 4.4, 6.4, 0.92),
        )
        for p_mesh, a_off, h_spd, v_up, sc_m in parts:
            ang = base_ang + a_off + random.uniform(-0.22, 0.22)
            self.burst_parts.append({
                "mesh": p_mesh,
                "x": float(wx), "y": float(wy) + 0.28, "z": float(wz),
                "vx": math.cos(ang) * h_spd, "vy": v_up, "vz": math.sin(ang) * h_spd,
                "spin": random.uniform(18.0, 32.0),
                "tilt": random.uniform(0.5, 1.2),
                "color": color_gl,
                "scale": float(scale) * sc_m,
                "t0": now, "t1": now + 1.25,
            })
        if len(self.burst_parts) > 36:
            self.burst_parts = self.burst_parts[-36:]
        self._push_popup(wx, wy + 1.28, wz, "BURST FINISH!", (255, 92, 118), now, dur=1.05)
        self.emit_sfx("burst_finish", now, gain=0.92, min_gap=0.18)

    def pick_team_for_user(self, uname, explicit=None):
        low = uname.lower()
        if explicit in ("red", "blue"):
            self.user_teams[low] = explicit
            self.user_teams.move_to_end(low)
            self.explicit_team_users.add(low)
        elif low in self.user_teams:
            self.user_teams.move_to_end(low)
        else:
            red_cnt = sum(1 for u in self.units if u["alive"] and u["team"] == "red")
            blue_cnt = sum(1 for u in self.units if u["alive"] and u["team"] == "blue")
            if red_cnt < blue_cnt:
                chosen = "red"
            elif blue_cnt < red_cnt:
                chosen = "blue"
            else:
                chosen = "red" if (sum(ord(c) for c in low) % 2 == 0) else "blue"
            self.user_teams[low] = chosen
        while len(self.user_teams) > 2000:
            old_k, _ = self.user_teams.popitem(last=False)
            self.explicit_team_users.discard(old_k)
        return self.user_teams[low]

    def parse_chat_team_command(self, text):
        """Parses simple natural chat input into (team, action). Optional flank/heal words work seamlessly."""
        low = str(text or "").strip().lower()
        if not low:
            return None, None
        ta = self.team_a_name.lower()
        tb = self.team_b_name.lower()
        words = set(low.replace("!", " ").replace("/", " ").replace(".", " ").split())
        action = None
        if words & {"escudo", "shield", "cura", "heal", "reparar", "repair", "fix"}:
            action = "shield"
        elif words & {"izq", "izquierda", "left"}:
            action = "lane_0"
        elif words & {"der", "derecha", "right"}:
            action = "lane_1"
        elif words & {"ataque", "push", "asaltar", "attack"}:
            action = "push"

        if low in ("1", "r", "rojo", "red", ta) or (words & {"rojo", "red", "1", ta, "fuego", "fire"}):
            return "red", action
        if low in ("2", "b", "a", "azul", "blue", tb) or (words & {"azul", "blue", "2", tb, "hielo", "ice"}):
            return "blue", action
        if ta and len(ta) >= 2 and ta in low:
            return "red", action
        if tb and len(tb) >= 2 and tb in low:
            return "blue", action
        return None, action

    def spawn_unit(self, team, unit_type, uname, lane=None, now=0.0, is_bot=False, vip=False, shield_sec=0.0, scale_bonus=1.0, hp_bonus=1.0, z_override=None):
        spec = UNIT_SPECS.get(unit_type, UNIT_SPECS["trooper"])
        alive_team = [u for u in self.units if u["alive"] and u["team"] == team]
        if len(alive_team) >= 16:
            bots = [u for u in alive_team if u["is_bot"] and u["unit_type"] == "trooper"]
            if bots:
                bots[0]["alive"] = False
            elif is_bot:
                return None

        if lane is None:
            l0 = sum(1 for u in alive_team if u["lane"] == 0)
            l1 = sum(1 for u in alive_team if u["lane"] == 1)
            lane = 0 if l0 <= l1 else 1
        base_lane_x = LANE_XS[lane % 2]
        lx = base_lane_x + random.uniform(-0.38, 0.38)
        if z_override is not None:
            lz = float(z_override)
        else:
            lz = (BASE_Z_RED - 1.65) if team == "red" else (BASE_Z_BLUE + 1.65)
            lz += random.uniform(-0.28, 0.28)

        sc_val = spec["scale"] * scale_bonus
        rad_new = spec["radius"] * sc_val
        if z_override is None:
            for _attempt in range(8):
                blocked = False
                for ex in alive_team:
                    if (ex["unit_type"] == "heli") != (unit_type == "heli"):
                        continue
                    min_sep = rad_new + ex.get("radius", 0.72) + 0.14
                    if math.hypot(lx - ex["x"], lz - ex["z"]) < min_sep:
                        blocked = True
                        break
                if not blocked:
                    break
                lx = _clamp(base_lane_x + random.uniform(-1.05, 1.05), -4.4, 4.4)
                lz += (-0.55 if team == "red" else 0.55)
                lz = _clamp(lz, -6.2, 6.2)

        yaw = math.pi if team == "red" else 0.0
        max_hp = spec["hp"] * hp_bonus
        unit = {
            "id": self.next_uid,
            "team": team,
            "unit_type": unit_type,
            "user": uname,
            "lane": lane % 2,
            "x": float(lx),
            "y": float(spec["y"]),
            "z": float(lz),
            "yaw": yaw,
            "turret_yaw": yaw,
            "rotor_ang": random.uniform(0.0, math.tau),
            "hp": max_hp,
            "max_hp": max_hp,
            "atk": spec["atk"],
            "range": spec["range"],
            "speed": spec["speed"],
            "cd_max": spec["cd"],
            "cd": random.uniform(0.08, 0.30),
            "scale": sc_val,
            "radius": rad_new,
            "h_lbl": spec["h_lbl"] * (scale_bonus if unit_type != "heli" else 1.0),
            "priority": spec["priority"] + (4 if vip else (1 if not is_bot else 0)),
            "is_bot": is_bot,
            "vip": vip,
            "gold": (unit_type == "titan") or (vip and scale_bonus > 1.08),
            "alive": True,
            "hit_until": -999.0,
            "shield_until": (now + shield_sec) if shield_sec > 0 else -999.0,
            "spawn_t": now,
            "moving": True,
        }
        self.next_uid += 1
        self.units.append(unit)
        col_gl = GOLD_GL if unit["gold"] else (RED_GL if team == "red" else BLUE_GL)
        if not is_bot:
            self._push_vfx("ring", lx, 0.14, lz, col_gl, now, dur=0.55, max_r=1.35)
        return unit

    def _repair_team_structures(self, team, hq_heal, outpost_heal, now):
        if team == "red":
            self.base_a_hp = min(self.base_max_hp, self.base_a_hp + hq_heal)
            self._push_vfx("ring", 0.0, 0.30, BASE_Z_RED, EMERALD_GL, now, dur=0.75, max_r=2.8)
        else:
            self.base_b_hp = min(self.base_max_hp, self.base_b_hp + hq_heal)
            self._push_vfx("ring", 0.0, 0.30, BASE_Z_BLUE, EMERALD_GL, now, dur=0.75, max_r=2.8)
        for op in self.outposts.values():
            if op["alive"] and op["team"] == team:
                op["hp"] = min(op["max_hp"], op["hp"] + outpost_heal)
                self._push_vfx("ring", op["x"], 0.25, op["z"], EMERALD_GL, now, dur=0.60, max_r=1.45)

    def handle_chat(self, uname, text, now):
        explicit_team, action = self.parse_chat_team_command(text)
        team = self.pick_team_for_user(uname, explicit=explicit_team)
        cfg = WAR_LANG[self.lang]
        t_name = self.team_a_name if team == "red" else self.team_b_name
        t_col = RED_255 if team == "red" else BLUE_255

        low = uname.lower()
        last_t = self.user_chat_cd.get(low, -999.0)
        if action == "shield" and (now - last_t) >= 7.0:
            self.user_chat_cd[low] = now
            self._repair_team_structures(team, 180.0, 140.0, now)
            self._push_kill_feed(f"[OK] {uname[:11]} {cfg['shield_banner'].format(team=t_name)}", GREEN_255, now)
            self.emit_sfx("shield_up", now, gain=0.72, min_gap=0.45)
            return team

        lane_req = 0 if action == "lane_0" else (1 if action == "lane_1" else None)
        if (now - last_t) >= 2.0 or explicit_team is not None or lane_req is not None:
            self.user_chat_cd[low] = now
            self.open_loop_likes[team] = self.open_loop_likes.get(team, 0) + 3
            is_crit = (random.random() < 0.18)
            u = self.spawn_unit(
                team, "tank" if is_crit else "trooper", uname, lane=lane_req, now=now,
                is_bot=False, vip=is_crit, shield_sec=4.0 if is_crit else 0.0,
                scale_bonus=1.12 if is_crit else 1.0, hp_bonus=1.50 if is_crit else 1.0,
            )
            flank_s = " IZQ" if lane_req == 0 else (" DER" if lane_req == 1 else "")
            if is_crit and u is not None:
                self._push_popup(u["x"], u["y"] + 1.65, u["z"], "GOLD CRIT!", GOLD_255, now, dur=1.05)
                self._push_kill_feed(f"CRIT! {uname[:10]} -> [{t_name}] GOLD MBT", GOLD_255, now)
                self.emit_sfx("combo_chime", now, gain=0.80, min_gap=0.35)
                self.emit_tts("crit_spawn", now, priority=1, min_gap=12.0, user=uname.lstrip("@")[:16])
            elif explicit_team is not None:
                self._push_kill_feed(f"[OK] {uname[:10]} -> [{t_name}]{flank_s} +AT", t_col, now)
                if u is not None:
                    self._push_popup(u["x"], u["y"] + 1.35, u["z"], f"[{t_name}]!", t_col, now, dur=0.85)
            else:
                self._push_kill_feed(f"{uname[:11]} -> [{t_name}]{flank_s} +AT", t_col, now)
        return team

    def _add_team_supply(self, team, amount, uname, now):
        if team == "red":
            self.supply_red += amount
            if self.supply_red >= 100.0:
                self.supply_red -= 100.0
                self.spawn_unit("red", "tank", uname, lane=0, now=now, is_bot=False, shield_sec=3.0)
                self._push_kill_feed(f"SUMINISTRO 100% [{self.team_a_name}] -> +MBT!", GOLD_255, now)
                self.emit_sfx("cannon", now, gain=0.70, min_gap=0.25)
        else:
            self.supply_blue += amount
            if self.supply_blue >= 100.0:
                self.supply_blue -= 100.0
                self.spawn_unit("blue", "tank", uname, lane=1, now=now, is_bot=False, shield_sec=3.0)
                self._push_kill_feed(f"SUMINISTRO 100% [{self.team_b_name}] -> +MBT!", GOLD_255, now)
                self.emit_sfx("cannon", now, gain=0.70, min_gap=0.25)

    def handle_like(self, uname, count, tot_likes, now):
        team = self.pick_team_for_user(uname)
        t_name = self.team_a_name if team == "red" else self.team_b_name
        t_col = RED_255 if team == "red" else BLUE_255
        self._add_team_supply(team, min(35.0, 5.5 + count * 2.5), uname, now)
        self.open_loop_likes[team] = self.open_loop_likes.get(team, 0) + max(1, int(count))
        if tot_likes % 5 == 0 or count >= 5:
            u = self.spawn_unit(team, "tank", uname, now=now, is_bot=False, shield_sec=2.5)
            if u is not None:
                self._push_popup(u["x"], u["y"] + 1.5, u["z"], "+TANQUE MBT!", GOLD_255, now, dur=0.90)
            self.emit_sfx("like_boost", now, gain=0.66, min_gap=0.20)
            self.emit_sfx("cannon", now, gain=0.58, min_gap=0.25)
            self._push_kill_feed(f"LIKE {uname[:10]} -> +MBT [{t_name}]", t_col, now)
        else:
            u = self.spawn_unit(team, "trooper", uname, now=now, is_bot=False)
            if u is not None:
                self._push_popup(u["x"], u["y"] + 1.3, u["z"], "+ESCUADRA!", CYAN_255, now, dur=0.75)
            self.emit_sfx("like_boost", now, gain=0.56, min_gap=0.22)
            self._push_kill_feed(f"LIKE {uname[:10]} -> +AT [{t_name}]", t_col, now)
        return team

    def handle_follow(self, uname, now):
        team = self.pick_team_for_user(uname)
        cfg = WAR_LANG[self.lang]
        t_name = self.team_a_name if team == "red" else self.team_b_name
        t_col = RED_255 if team == "red" else BLUE_255
        self.spawn_unit(team, "tank", uname, now=now, is_bot=False, vip=True, shield_sec=7.0)
        self.emit_sfx("shield_up", now, gain=0.76, min_gap=0.45)
        self._push_kill_feed(f"FOLLOW {uname[:11]} -> MBT [{t_name}]", GOLD_255, now)
        self._push_banner(cfg["follow_banner"].format(user=uname), f"+Tanque Blindado ({t_name})", t_col, now, dur=2.2)
        return team

    def handle_gift(self, uname, total_coins, gift_name, now):
        """
        FEARLESS GUARANTEED EXECUTION:
        Every gift immediately fulfills its exact visible promise with deploy shield,
        unblockable payload delivery, donor name badge, and unmistakable confirmation.
        """
        team = self.pick_team_for_user(uname)
        cfg = WAR_LANG[self.lang]
        t_name = self.team_a_name if team == "red" else self.team_b_name
        other_name = self.team_b_name if team == "red" else self.team_a_name
        t_col = RED_255 if team == "red" else BLUE_255
        col_gl = RED_GL if team == "red" else BLUE_GL
        tip = "" if uname.lower() in self.explicit_team_users else cfg["tip_switch"].format(other=other_name)

        if total_coins >= 100:
            # 100+ COINS: Guaranteed Orbital/Tactical Nuke (bypasses shields!) + Twin F-35 Escort + Elite Coloso!
            self.supreme_commander = {"user": uname, "team": team, "coins": int(total_coins)}
            self.spawn_unit(team, "titan", uname, lane=0, now=now, is_bot=False, vip=True, shield_sec=16.0, scale_bonus=1.18, hp_bonus=1.60)
            self.launch_jet_airstrike(team, uname, now, lane=0, bombs=3, dmg_per_bomb=130.0)
            self.launch_jet_airstrike(team, uname, now + 0.25, lane=1, bombs=3, dmg_per_bomb=130.0)
            tz = BASE_Z_BLUE + 1.2 if team == "red" else BASE_Z_RED - 1.2
            self.projectiles.append({
                "kind": "nuke", "team": team, "user": uname,
                "sx": 0.0, "sy": 15.0, "sz": tz,
                "tx": 0.0, "ty": 0.2, "tz": tz,
                "t0": now, "dur": 0.85, "dmg": 700.0, "color": ORANGE_GL,
            })
            self._push_vfx("ring", 0.0, 0.16, tz, (1.0, 0.15, 0.12), now, dur=0.85, max_r=4.6)
            self._push_vfx("beam", 0.0, 0.12, tz, (1.0, 0.18, 0.14), now, dur=0.85, max_r=0.22)
            self.emit_sfx("nuke_siren", now, gain=0.92, min_gap=0.8)
            self._push_kill_feed(f">> NUKE! {uname[:10]} [{t_name}] ({total_coins})", GOLD_255, now)
            msg = cfg["toast_nuke"].format(team=t_name) + tip
            self._push_banner(cfg["nuke_banner"].format(user=uname), msg, GOLD_255, now, dur=3.2)
            return team, "hand_hearts", msg

        elif total_coins >= 30:
            # 30+ COINS: Super-Heavy Coloso 2X Walker + HQ Repair + Commander Aura!
            self.spawn_unit(team, "titan", uname, now=now, is_bot=False, vip=True, shield_sec=12.0, scale_bonus=1.10, hp_bonus=1.20)
            self._repair_team_structures(team, 300.0, 200.0, now)
            self._trigger_shake(0.55, now, dur=0.45)
            self.emit_sfx("titan", now, gain=0.88, min_gap=0.4)
            self._push_kill_feed(f">> COLOSO 2X {uname[:10]} [{t_name}]", GOLD_255, now)
            msg = cfg["toast_titan"].format(team=t_name) + tip
            self._push_banner(cfg["titan_banner"].format(user=uname), msg, t_col, now, dur=2.6)
            return team, "doughnut", msg

        elif total_coins >= 20:
            # 20+ COINS: Supersonic F-35 Airstrike + 6 Precision Cruise Missiles + MLRS Artillery!
            self.spawn_unit(team, "artillery", uname, now=now, is_bot=False, vip=True, shield_sec=8.0)
            self.launch_jet_airstrike(team, uname, now, bombs=3, dmg_per_bomb=135.0)
            src_z = BASE_Z_RED - 1.2 if team == "red" else BASE_Z_BLUE + 1.2
            enemy_team = "blue" if team == "red" else "red"
            enemy_bz = BASE_Z_BLUE if team == "red" else BASE_Z_RED
            enemy_ops = [op for op in self.outposts.values() if op["alive"] and op["team"] == enemy_team]
            enemy_units = [u for u in self.units if u["alive"] and u["team"] == enemy_team]
            for k in range(6):
                if k < 2:
                    tx = random.uniform(-1.0, 1.0)
                    tz = enemy_bz + random.uniform(-0.4, 0.4)
                elif k < 4 and enemy_ops:
                    op_t = enemy_ops[k % len(enemy_ops)]
                    tx, tz = op_t["x"], op_t["z"]
                elif enemy_units:
                    tgt = enemy_units[k % len(enemy_units)]
                    tx, tz = tgt["x"], tgt["z"]
                else:
                    tx = LANE_XS[k % 2] + random.uniform(-0.6, 0.6)
                    tz = enemy_bz + (1.2 if team == "red" else -1.2)
                self.projectiles.append({
                    "kind": "missile", "team": team, "user": uname,
                    "sx": LANE_XS[k % 2], "sy": 1.15, "sz": src_z,
                    "tx": tx, "ty": 0.35, "tz": tz,
                    "t0": now + k * 0.08, "dur": 0.62, "dmg": 135.0, "color": col_gl,
                })
            self.emit_sfx("missile", now, gain=0.84, min_gap=0.28)
            self._push_kill_feed(f">> JET+MLRS {uname[:10]} [{t_name}]", t_col, now)
            msg = cfg["toast_artillery"].format(team=t_name) + tip
            self._push_banner(cfg["artillery_banner"].format(user=uname), msg, t_col, now, dur=2.5)
            return team, "headphones", msg

        elif total_coins >= 5:
            # 5+ COINS: Anti-Tank Apache Attack Gunship + HQ/Outpost Repair!
            self.spawn_unit(team, "heli", uname, now=now, is_bot=False, vip=True, shield_sec=8.0)
            self._repair_team_structures(team, 220.0, 160.0, now)
            self.emit_sfx("heli_deploy", now, gain=0.84, min_gap=0.35)
            self._push_kill_feed(f">> APACHE {uname[:10]} [{t_name}]", t_col, now)
            msg = cfg["toast_heli"].format(team=t_name) + tip
            self._push_banner(cfg["heli_banner"].format(user=uname), msg, t_col, now, dur=2.3)
            return team, "finger_heart", msg

        else:
            # 1+ COIN (Rose): 2x Shielded Main Battle Tanks (Left + Right Flanks!)
            self.spawn_unit(team, "tank", uname, lane=0, now=now, is_bot=False, vip=True, shield_sec=4.0)
            self.spawn_unit(team, "tank", uname, lane=1, now=now, is_bot=False, vip=True, shield_sec=4.0)
            self.emit_sfx("cannon", now, gain=0.74, min_gap=0.24)
            self._push_kill_feed(f">> +2 MBT {uname[:10]} [{t_name}]", t_col, now)
            msg = cfg["toast_tanks"].format(team=t_name) + tip
            self._push_banner(cfg["tanks_banner"].format(user=uname), msg, t_col, now, dur=1.9)
            return team, "rose", msg

    def _record_mvp(self, team, user, dmg):
        val = int(round(max(0.0, dmg)))
        if val <= 0:
            return
        self.mvp_damage[user] += val
        if team in self.mvp_damage_by_team:
            self.mvp_damage_by_team[team][user] += val

    def _damage_outpost(self, op, raw_dmg, attacker_team, attacker_user, now):
        if not op["alive"] or self.victory is not None:
            return
        op["hp"] = max(0.0, op["hp"] - raw_dmg)
        op["hit_until"] = now + 0.14
        self._record_mvp(attacker_team, attacker_user, raw_dmg)
        if op["hp"] <= 0.0:
            op["alive"] = False
            cfg = WAR_LANG[self.lang]
            def_name = self.team_a_name if op["team"] == "red" else self.team_b_name
            atk_col = RED_255 if attacker_team == "red" else BLUE_255
            self._trigger_shake(0.75, now, dur=0.55)
            self.emit_sfx("explosion", now, gain=0.92, min_gap=0.18)
            self._push_crater(op["x"], op["z"], 1.15, now, dur=18.0)
            self._push_vfx("explosion", op["x"], 0.85, op["z"], ORANGE_GL, now, dur=0.85, max_r=2.5)
            self._push_vfx("smoke", op["x"], 0.95, op["z"], SMOKE_GL, now, dur=1.45, max_r=1.45)
            self._push_vfx("ring", op["x"], 0.18, op["z"], GOLD_GL, now, dur=0.70, max_r=3.2)
            self._push_popup(op["x"], 1.85, op["z"], "BUNKER K.O.!", GOLD_255, now, dur=1.15)
            self._push_kill_feed(cfg["outpost_down"].format(team=def_name), atk_col, now)
            self.emit_sfx("alarm_comeback", now, gain=0.72, min_gap=1.0)
            self.emit_tts("outpost_down", now, priority=2, min_gap=10.0, team=def_name)
            # Destroying a Forward Outpost surges Central Sector momentum!
            self.sector_control = _clamp(self.sector_control + (28.0 if attacker_team == "red" else -28.0), -100.0, 100.0)

    def _damage_base(self, target_team, dmg, attacker_user, now, bypass_shield=False):
        if self.victory is not None:
            return
        atk_team = "red" if target_team == "blue" else "blue"
        eff_dmg = dmg if bypass_shield else (dmg * self.get_base_shield_mult(target_team))
        self._record_mvp(atk_team, attacker_user, eff_dmg)
        if target_team == "blue":
            self.base_b_hp = max(0.0, self.base_b_hp - eff_dmg)
            self.base_b_hit_until = now + 0.14
            self._push_popup(0.0, 3.55, BASE_Z_BLUE, f"-{int(round(eff_dmg))}", GOLD_255, now, dur=0.72)
            if self.base_b_hp <= 0.0:
                self._declare_victory("red", now)
        else:
            self.base_a_hp = max(0.0, self.base_a_hp - eff_dmg)
            self.base_a_hit_until = now + 0.14
            self._push_popup(0.0, 3.55, BASE_Z_RED, f"-{int(round(eff_dmg))}", GOLD_255, now, dur=0.72)
            if self.base_a_hp <= 0.0:
                self._declare_victory("blue", now)

    def _declare_victory(self, winner_team, now):
        cfg = WAR_LANG[self.lang]
        if winner_team == "red":
            self.team_a_wins += 1
            win_name = self.team_a_name
            col = RED_255
            ez = BASE_Z_BLUE
        else:
            self.team_b_wins += 1
            win_name = self.team_b_name
            col = BLUE_255
            ez = BASE_Z_RED

        team_counter = self.mvp_damage_by_team.get(winner_team)
        top_mvp = team_counter.most_common(1) if team_counter else self.mvp_damage.most_common(1)
        mvp_user, mvp_val = top_mvp[0] if top_mvp else ("@commander", 0)
        self.victory = {
            "t0": now, "t1": now + 4.2, "winner": winner_team,
            "title": cfg["victory_team"].format(team=win_name),
            "mvp": mvp_user, "mvp_dmg": mvp_val, "color": col,
        }
        self._trigger_shake(1.15, now, dur=0.95)
        self.nuke_flash_until = now + 0.35
        self.emit_sfx("nuke_boom", now, gain=0.95, min_gap=0.4)
        self.emit_sfx("victory", now, gain=0.92, min_gap=1.0)
        self.emit_music_intensity(0.55, now)
        self.emit_tts("victory", now, priority=2, min_gap=6.0, winner=win_name)
        for k in range(5):
            ox = random.uniform(-1.6, 1.6)
            oz = ez + random.uniform(-0.9, 0.9)
            self._push_vfx("explosion", ox, 0.9, oz, ORANGE_GL, now + k * 0.12, dur=0.95, max_r=2.5)
            self._push_vfx("smoke", ox, 1.1, oz, SMOKE_GL, now + k * 0.12, dur=1.40, max_r=1.5)
            self._push_vfx("ring", ox, 0.18, oz, GOLD_GL, now + k * 0.12, dur=0.95, max_r=3.8)

    def _reset_round(self, now):
        self.round_num += 1
        self.round_start = now
        self.base_a_hp = self.base_max_hp
        self.base_b_hp = self.base_max_hp
        self.outposts = self._build_initial_outposts()
        self.sector_control = 0.0
        self.supply_red = 20.0
        self.supply_blue = 20.0
        self.airstrikes = []
        self.supreme_commander = None
        self.units = []
        self.projectiles = []
        self.vfx3d = []
        self.craters = []
        self.popups3d = []
        self.mvp_damage.clear()
        self.mvp_damage_by_team["red"].clear()
        self.mvp_damage_by_team["blue"].clear()
        self.victory = None
        self.last_wave_t = now - 1.2
        self.next_open_loop_t = now + 22.0
        self.open_loop_likes = {"red": 0, "blue": 0}
        if self.ambient_bots:
            self._seed_initial_skirmish(now)

    def get_open_loop_state(self, now):
        """Returns (rem_sec, event_title, event_sub, red_pct) for the 26s Zeigarnik retention countdown."""
        cfg = WAR_LANG[self.lang]
        loops = cfg.get("open_loops") or (("MISIL TACTICO", "ATAQUE JET X3"),)
        ev_title, ev_sub = loops[self.open_loop_idx % len(loops)]
        rem = max(0, int(math.ceil(self.next_open_loop_t - now)))
        rl = float(self.open_loop_likes.get("red", 0))
        bl = float(self.open_loop_likes.get("blue", 0))
        if rl + bl > 0.0:
            like_share = rl / (rl + bl)
        else:
            like_share = 0.5 + _clamp(self.sector_control / 260.0, -0.18, 0.18)
        red_pct = int(round(_clamp(like_share * 100.0, 12.0, 88.0)))
        return rem, ev_title, ev_sub, red_pct

    def _trigger_open_loop_event(self, now):
        cfg = WAR_LANG[self.lang]
        loops = cfg.get("open_loops") or (("MISIL TACTICO", "ATAQUE JET X3"),)
        ev_idx = self.open_loop_idx % len(loops)
        ev_title, ev_sub = loops[ev_idx]
        rl = self.open_loop_likes.get("red", 0)
        bl = self.open_loop_likes.get("blue", 0)
        if rl != bl:
            win_team = "red" if rl > bl else "blue"
        else:
            win_team = "red" if self.sector_control >= 0.0 else "blue"
        win_name = self.team_a_name if win_team == "red" else self.team_b_name
        win_col = RED_255 if win_team == "red" else BLUE_255
        if ev_idx == 0:
            self.launch_jet_airstrike(win_team, f"EVENTO_{win_name}", now, bombs=3, dmg_per_bomb=140.0)
        elif ev_idx == 1:
            self.spawn_unit(win_team, "tank", f"@{win_name.lower()}_surge1", lane=0, now=now, is_bot=True, shield_sec=4.0)
            self.spawn_unit(win_team, "tank", f"@{win_name.lower()}_surge2", lane=1, now=now, is_bot=True, shield_sec=4.0)
            self.spawn_unit(win_team, "heli", f"@{win_name.lower()}_air", now=now, is_bot=True, shield_sec=4.0)
            self.emit_sfx("heli_deploy", now, gain=0.78, min_gap=0.35)
        else:
            self.spawn_unit(win_team, "artillery", f"@{win_name.lower()}_mlrs", lane=0, now=now, is_bot=True, shield_sec=4.5)
            self._repair_team_structures(win_team, 260.0, 160.0, now)
            self.emit_sfx("shield_up", now, gain=0.80, min_gap=0.35)
        self._push_banner(f"{ev_title}: {win_name}!", ev_sub, win_col, now, dur=2.6)
        self._push_kill_feed(f"EVENTO {ev_title} -> {win_name}!", GOLD_255, now)
        self._trigger_shake(0.55, now, dur=0.45)
        self.emit_tts("open_loop_fire", now, priority=1, min_gap=12.0, event=ev_title.title(), winner=win_name)
        self.open_loop_idx += 1
        self._ol_last_tick_sec = 99
        self.open_loop_likes = {"red": 0, "blue": 0}
        self.next_open_loop_t = now + self.open_loop_interval

    def step_shared_effects(self, dt, now, style="faction_war"):
        """Updates shared 3D visual elements (VFX, craters, ring-outs, popups, welcome/hint banners)."""
        self.vfx3d = [v for v in self.vfx3d if now < v["t1"]]
        self.craters = [c for c in self.craters if now < c["t1"]]
        self.popups3d = [p for p in self.popups3d if now < p["t1"]]
        if self.arena_victory is not None and now >= self.arena_victory["t1"]:
            self.arena_victory = None
        if self.welcome_banner is not None and now >= self.welcome_banner["t1"]:
            self.welcome_banner = None
        if self.welcome_banner is None and self.victory is None and self.arena_victory is None and now >= self.next_hint_t:
            self.push_welcome_banner("", style, now, is_hint=True)
        next_ro = []
        for ro in self.ring_outs:
            if now >= ro["t1"]:
                continue
            ro["x"] += ro["vx"] * dt
            ro["z"] += ro["vz"] * dt
            ro["vy"] -= 15.0 * dt
            ro["y"] += ro["vy"] * dt
            next_ro.append(ro)
        self.ring_outs = next_ro
        next_bp = []
        for bp in self.burst_parts:
            if now >= bp["t1"]:
                continue
            bp["x"] += bp["vx"] * dt
            bp["z"] += bp["vz"] * dt
            bp["vy"] -= 17.5 * dt
            bp["y"] += bp["vy"] * dt
            if math.hypot(bp["x"], bp["z"]) < 6.4:
                floor_y = wr.spinner_bowl_height(bp["x"], bp["z"]) + 0.14
                if bp["y"] < floor_y and bp["vy"] < 0.0:
                    bp["y"] = floor_y
                    bp["vy"] = abs(bp["vy"]) * 0.46
                    bp["vx"] *= 0.80
                    bp["vz"] *= 0.80
            next_bp.append(bp)
        self.burst_parts = next_bp

        # Arena Open-Loop countdown + 5..1 ticks + vocal callouts (spinner_clash, arena_royale, king_duel)
        if style != "faction_war" and self.arena_victory is None:
            a_rem, a_title, _a_sub = self.get_arena_open_loop_state(style, now)
            if 1 <= a_rem <= 5 and a_rem < self._arena_last_tick_sec:
                self._arena_last_tick_sec = a_rem
                self.emit_sfx("countdown_tick", now, gain=0.62, min_gap=0.45)
                if a_rem == 5 and self._arena_warned_idx != self.arena_open_loop_idx:
                    self._arena_warned_idx = self.arena_open_loop_idx
                    self.emit_tts("open_loop_5s", now, priority=1, min_gap=14.0, event=a_title.title())
            if now >= self.next_arena_open_loop_t:
                self._trigger_arena_open_loop_event(style, now)

        # Anti-silence vocal Pattern Interrupt (every 28s if no TTS played recently)
        if self.victory is None and self.arena_victory is None and (now - self._last_any_tts_t) >= 28.0:
            if style == "faction_war":
                ol_rem, ol_title, _, _ = self.get_open_loop_state(now)
                self.emit_tts(
                    "anti_silence_faction", now, priority=0, min_gap=26.0,
                    a=self.team_a_name, b=self.team_b_name, event=ol_title.title(), sec=max(1, ol_rem),
                )
            else:
                a_rem, a_title, _ = self.get_arena_open_loop_state(style, now)
                self.emit_tts(
                    "anti_silence_arena", now, priority=0, min_gap=26.0,
                    event=a_title.title(), sec=max(1, a_rem),
                )

    def step(self, dt, now, is_fever=False):
        if dt <= 0.0:
            return
        self.step_shared_effects(dt, now, style="faction_war")
        while self.kill_feed and now >= self.kill_feed[-1]["t1"]:
            self.kill_feed.pop()

        if self.victory is not None:
            ez = BASE_Z_BLUE if self.victory["winner"] == "red" else BASE_Z_RED
            if random.random() < dt * 8.0:
                self._push_vfx("smoke", random.uniform(-1.3, 1.3), 0.75, ez + random.uniform(-0.7, 0.7), SMOKE_GL, now, dur=1.25, max_r=1.25)
            if now >= self.victory["t1"]:
                self._reset_round(now)
            return

        if (now - self.round_start) >= self.round_duration:
            # Tiebreaker: HQ HP first, then surviving Outposts, then Sector Control!
            score_a = self.base_a_hp + self.alive_outpost_count("red") * 200.0 + max(0.0, self.sector_control)
            score_b = self.base_b_hp + self.alive_outpost_count("blue") * 200.0 + max(0.0, -self.sector_control)
            winner = "red" if score_a >= score_b else "blue"
            self._declare_victory(winner, now)
            return

        phase_num, _phase_lbl, phase_dmg_mult, phase_wave_mult = self.get_match_phase(now)

        # Adaptive music intensity by match phase / fever
        target_intensity = 1.0 if (is_fever or phase_num == 3) else (0.88 if phase_num == 2 else 0.72)
        self.emit_music_intensity(target_intensity, now)

        # Faction War Open-Loop 5..1 countdown ticks + 5s vocal warning
        ol_rem, ol_title, _, _ = self.get_open_loop_state(now)
        if 1 <= ol_rem <= 5 and ol_rem < self._ol_last_tick_sec:
            self._ol_last_tick_sec = ol_rem
            self.emit_sfx("countdown_tick", now, gain=0.65, min_gap=0.45)
            if ol_rem == 5 and self._ol_warned_idx != self.open_loop_idx:
                self._ol_warned_idx = self.open_loop_idx
                self.emit_tts("open_loop_5s", now, priority=1, min_gap=14.0, event=ol_title.title())

        # Dynamic Comeback Mechanic (Flow State): if one HQ trails by >=35%, deploy Red Alert x2 reinforcements!
        if (now - self.last_comeback_t) >= 28.0:
            a_ratio = self.base_a_hp / max(1.0, self.base_max_hp)
            b_ratio = self.base_b_hp / max(1.0, self.base_max_hp)
            underdog = None
            if (b_ratio - a_ratio) >= 0.35 and a_ratio > 0.08:
                underdog = "red"
            elif (a_ratio - b_ratio) >= 0.35 and b_ratio > 0.08:
                underdog = "blue"
            if underdog is not None:
                self.last_comeback_t = now
                u_name = self.team_a_name if underdog == "red" else self.team_b_name
                u_col = RED_255 if underdog == "red" else BLUE_255
                self.spawn_unit(underdog, "tank", f"@{u_name.lower()}_surge", lane=0, now=now, is_bot=True, vip=True, shield_sec=5.0)
                self.spawn_unit(underdog, "tank", f"@{u_name.lower()}_guard", lane=1, now=now, is_bot=True, vip=True, shield_sec=5.0)
                self._push_banner(WAR_LANG[self.lang]["comeback_banner"].format(team=u_name), "+2 SHIELDED TANKS", u_col, now, dur=2.6)
                self._push_kill_feed(f"RED ALERT: {u_name} +2 TANKS!", GOLD_255, now)
                self.emit_sfx("alarm_comeback", now, gain=0.82, min_gap=1.0)
                self.emit_tts("comeback", now, priority=2, min_gap=20.0, team=u_name)

        # Damaged HQ & destroyed Outpost wrecks emit realistic dark billowing smoke plumes
        for hp_val, bz in ((self.base_a_hp, BASE_Z_RED), (self.base_b_hp, BASE_Z_BLUE)):
            if hp_val < self.base_max_hp * 0.78 and random.random() < dt * 4.2:
                self._push_vfx("smoke", random.uniform(-1.0, 1.0), 1.45, bz + random.uniform(-0.5, 0.5), SMOKE_GL, now, dur=1.30, max_r=1.15)
        for op in self.outposts.values():
            if not op["alive"] and random.random() < dt * 2.2:
                self._push_vfx("smoke", op["x"] + random.uniform(-0.25, 0.25), 0.55, op["z"] + random.uniform(-0.25, 0.25), SMOKE_GL, now, dur=1.15, max_r=0.90)

        # Update active Supersonic Fighter Jet Airstrikes & drop precision bombs along enemy lane
        next_strikes = []
        for st in self.airstrikes:
            if now >= st["t1"]:
                continue
            prog = _clamp((now - st["t0"]) / max(0.1, st["t1"] - st["t0"]), 0.0, 1.0)
            jz = st["z0"] + (st["z1"] - st["z0"]) * prog
            for bi, frac in enumerate(st["drop_fracs"]):
                if prog >= frac and bi not in st["dropped"]:
                    st["dropped"].add(bi)
                    # Drop precision bomb slightly ahead onto enemy side of the lane!
                    bz_tgt = _clamp(jz + (-1.6 if st["team"] == "red" else 1.6), -7.6, 7.6)
                    bx_tgt = _clamp(st["x"] + random.uniform(-0.75, 0.75), -4.5, 4.5)
                    self.projectiles.append({
                        "kind": "bomb", "team": st["team"], "user": st["user"],
                        "sx": st["x"], "sy": st["y"] - 0.3, "sz": jz,
                        "tx": bx_tgt, "ty": 0.15, "tz": bz_tgt,
                        "t0": now, "dur": 0.36, "dmg": st["dmg"],
                        "color": RED_GL if st["team"] == "red" else BLUE_GL,
                    })
            next_strikes.append(st)
        self.airstrikes = next_strikes

        # Tactical Ambient Combined-Arms Waves (scaled smoothly by Phase so match never stalls)
        wave_interval = (1.15 if is_fever else 1.55) * phase_wave_mult
        if self.ambient_bots and (now - self.last_wave_t) >= wave_interval:
            self.last_wave_t = now
            lane = (self.next_uid // 2) % 2
            cycle = self.next_uid % 5
            if cycle == 0:
                utype = "tank"
            elif cycle == 3 and phase_num >= 2:
                utype = "artillery"
            else:
                utype = "trooper"
            self.spawn_unit("red", utype, f"@{self.team_a_name.lower()}_{self.next_uid % 99}", lane=lane, now=now, is_bot=True)
            self.spawn_unit("blue", utype, f"@{self.team_b_name.lower()}_{(self.next_uid + 1) % 99}", lane=lane, now=now, is_bot=True)

        # Passive Supply Generation from surviving Outposts (tactical reward for defending bunkers!)
        self.supply_red = min(99.0, self.supply_red + dt * (1.2 + self.alive_outpost_count("red") * 0.9))
        self.supply_blue = min(99.0, self.supply_blue + dt * (1.2 + self.alive_outpost_count("blue") * 0.9))

        # Resolve active 3D projectiles (Shells, Cruise Missiles, Air-Dropped Bombs, Tactical Nukes)
        next_projs = []
        for p in self.projectiles:
            if now < p["t0"]:
                next_projs.append(p)
                continue
            prog = (now - p["t0"]) / max(0.05, p["dur"])
            if prog >= 1.0:
                tx, tz = p["tx"], p["tz"]
                kind = p["kind"]
                enemy_team = "blue" if p["team"] == "red" else "red"
                if kind == "nuke":
                    self._trigger_shake(1.45, now, dur=0.95)
                    self.nuke_flash_until = now + 0.45
                    self.emit_sfx("nuke_boom", now, gain=0.98, min_gap=0.4)
                    self._push_crater(tx, tz, 1.35, now, dur=16.0, skip_bridge=True)
                    self._push_vfx("mushroom", tx, 0.25, tz, ORANGE_GL, now, dur=1.65, max_r=4.2)
                    self._push_vfx("ring", tx, 0.22, tz, GOLD_GL, now, dur=1.20, max_r=6.4)
                    for u in self.units:
                        if u["alive"] and u["team"] == enemy_team and math.hypot(u["x"] - tx, u["z"] - tz) <= 7.0:
                            u["hp"] -= 480.0
                            u["hit_until"] = now + 0.16
                            self._record_mvp(p["team"], p["user"], 480.0)
                            if u["hp"] <= 0:
                                u["alive"] = False
                                self._push_vfx("explosion", u["x"], u["y"] + 0.5, u["z"], ORANGE_GL, now, dur=0.65, max_r=1.6)
                    for op in self.outposts.values():
                        if op["alive"] and op["team"] == enemy_team and math.hypot(op["x"] - tx, op["z"] - tz) <= 6.8:
                            self._damage_outpost(op, 420.0, p["team"], p["user"], now)
                    # Nuke ALWAYS bypasses HQ shields (100% guaranteed impact!)
                    self._damage_base(enemy_team, p["dmg"], p["user"], now, bypass_shield=True)
                elif kind in ("missile", "bomb"):
                    self._trigger_shake(0.36 if kind == "bomb" else 0.30, now, dur=0.22)
                    self.emit_sfx("explosion", now, gain=0.74, min_gap=0.20)
                    self._push_crater(tx, tz, 0.85, now, dur=9.5, skip_bridge=True)
                    self._push_vfx("explosion", tx, 0.55, tz, ORANGE_GL, now, dur=0.58, max_r=1.85)
                    self._push_vfx("smoke", tx, 0.70, tz, SMOKE_GL, now, dur=1.05, max_r=1.10)
                    self._push_vfx("ring", tx, 0.14, tz, p["color"], now, dur=0.45, max_r=2.2)
                    splash_r = 2.6 if kind == "bomb" else 2.35
                    for u in self.units:
                        if u["alive"] and u["team"] == enemy_team and math.hypot(u["x"] - tx, u["z"] - tz) <= splash_r:
                            c_mult = COUNTER_MATRIX["artillery"].get(u["unit_type"], 1.0)
                            dmg = p["dmg"] * c_mult * (0.35 if now < u["shield_until"] else 1.0)
                            u["hp"] -= dmg
                            u["hit_until"] = now + 0.14
                            self._record_mvp(p["team"], p["user"], dmg)
                            if u["hp"] <= 0:
                                u["alive"] = False
                                self._push_vfx("explosion", u["x"], u["y"] + 0.45, u["z"], ORANGE_GL, now, dur=0.55, max_r=1.45)
                    for op in self.outposts.values():
                        if op["alive"] and op["team"] == enemy_team and math.hypot(op["x"] - tx, op["z"] - tz) <= 2.3:
                            self._damage_outpost(op, p["dmg"] * 1.25, p["team"], p["user"], now)
                    bz = BASE_Z_BLUE if enemy_team == "blue" else BASE_Z_RED
                    if abs(tz - bz) <= 3.1:
                        self._damage_base(enemy_team, p["dmg"] * 0.90, p["user"], now)
                else:
                    self._push_vfx("explosion", tx, p["ty"], tz, ORANGE_GL, now, dur=0.34, max_r=1.0)
                    tid = p.get("target_id")
                    if tid == "base_blue":
                        self._damage_base("blue", p["dmg"], p["user"], now)
                    elif tid == "base_red":
                        self._damage_base("red", p["dmg"], p["user"], now)
                    elif isinstance(tid, str) and tid.startswith("op:"):
                        op_tgt = self.outposts.get(tid[3:])
                        if op_tgt is not None and op_tgt["alive"]:
                            self._damage_outpost(op_tgt, p["dmg"], p["team"], p["user"], now)
                    else:
                        tgt = next((u for u in self.units if u["alive"] and u["id"] == tid), None)
                        if tgt is not None:
                            dmg = p["dmg"] * (0.35 if now < tgt["shield_until"] else 1.0)
                            tgt["hp"] -= dmg
                            tgt["hit_until"] = now + 0.12
                            self._record_mvp(p["team"], p["user"], dmg)
                            if tgt["hp"] <= 0:
                                tgt["alive"] = False
                                self.emit_sfx("explosion", now, gain=0.68, min_gap=0.20)
                                if tgt["unit_type"] != "trooper":
                                    self._trigger_shake(0.36, now, dur=0.22)
                                    self._push_crater(tgt["x"], tgt["z"], 0.74, now, dur=8.5, skip_bridge=True)
                                    self._push_vfx("smoke", tgt["x"], tgt["y"] + 0.65, tgt["z"], SMOKE_GL, now, dur=1.10, max_r=1.15)
                                self._push_vfx("explosion", tgt["x"], tgt["y"] + 0.5, tgt["z"], ORANGE_GL, now, dur=0.62, max_r=1.75 if tgt["unit_type"] != "trooper" else 1.15)
                                self._push_vfx("ring", tgt["x"], 0.12, tgt["z"], GOLD_GL if tgt["vip"] else p["color"], now, dur=0.48, max_r=1.95)
                                if not tgt["is_bot"] or tgt["unit_type"] in ("titan", "heli", "artillery"):
                                    col_k = RED_255 if p["team"] == "red" else BLUE_255
                                    self._push_kill_feed(f"{p['user'][:11]} destruyo {tgt['unit_type'].upper()}", col_k, now)
            else:
                next_projs.append(p)
        self.projectiles = next_projs

        # Defensive Forward Outpost Turrets (CIWS Anti-Air + Bridgehead Anti-Tank Defense!)
        for op in self.outposts.values():
            if not op["alive"]:
                continue
            op["cd"] = max(0.0, op["cd"] - dt)
            best_t = None
            best_score = -1.0
            for u in self.units:
                if not u["alive"] or u["team"] == op["team"]:
                    continue
                d = math.hypot(u["x"] - op["x"], u["z"] - op["z"])
                if d <= 5.4:
                    # Prioritize Helicopters (Anti-Air defense!) and close bridge pushers
                    sc = (2.2 if u["unit_type"] == "heli" else 1.0) / max(0.8, d)
                    if sc > best_score:
                        best_score = sc
                        best_t = u
            if best_t is not None:
                des_yaw = math.atan2(best_t["x"] - op["x"], best_t["z"] - op["z"])
                op["yaw"] = op["yaw"] + _angle_diff(op["yaw"], des_yaw) * min(1.0, dt * 8.5)
                if op["cd"] <= 0.0:
                    op["cd"] = 0.68
                    col_o = RED_GL if op["team"] == "red" else BLUE_GL
                    mx = op["x"] + math.sin(op["yaw"]) * 0.72
                    mz = op["z"] + math.cos(op["yaw"]) * 0.72
                    aa_mult = 1.45 if best_t["unit_type"] == "heli" else 1.0
                    self.emit_sfx("cannon", now, gain=0.40, min_gap=0.26)
                    self._push_vfx("muzzle", mx, 0.96, mz, (1.0, 0.88, 0.42), now, dur=0.09, max_r=0.32)
                    self.projectiles.append({
                        "kind": "shell", "team": op["team"], "user": f"BUNKER_{op['team'].upper()}",
                        "target_id": best_t["id"],
                        "sx": mx, "sy": 0.96, "sz": mz,
                        "tx": best_t["x"], "ty": best_t["y"] + 0.50, "tz": best_t["z"],
                        "t0": now, "dur": 0.20, "dmg": 26.0 * aa_mult, "color": col_o,
                    })

        # Defensive Main HQ Turrets
        self.base_a_cd = max(0.0, self.base_a_cd - dt)
        self.base_b_cd = max(0.0, self.base_b_cd - dt)
        for b_team, bz, attr_yaw, attr_cd in (("red", BASE_Z_RED, "base_a_yaw", "base_a_cd"), ("blue", BASE_Z_BLUE, "base_b_yaw", "base_b_cd")):
            near_e = None
            best_d = 6.5
            for u in self.units:
                if not u["alive"] or u["team"] == b_team:
                    continue
                d = math.hypot(u["x"], u["z"] - bz)
                if d < best_d:
                    best_d = d
                    near_e = u
            if near_e is not None:
                des_yaw = math.atan2(near_e["x"], near_e["z"] - bz)
                cur_yaw = getattr(self, attr_yaw)
                new_yaw = cur_yaw + _angle_diff(cur_yaw, des_yaw) * min(1.0, dt * 7.5)
                setattr(self, attr_yaw, new_yaw)
                if getattr(self, attr_cd) <= 0.0:
                    setattr(self, attr_cd, 0.76)
                    col_b = RED_GL if b_team == "red" else BLUE_GL
                    mx = math.sin(new_yaw) * 1.18
                    mz = bz + math.cos(new_yaw) * 1.18
                    aa_mult = 1.40 if near_e["unit_type"] == "heli" else 1.0
                    self.emit_sfx("cannon", now, gain=0.48, min_gap=0.25)
                    self._push_vfx("muzzle", mx, 2.02, mz, (1.0, 0.90, 0.42), now, dur=0.10, max_r=0.38)
                    self.projectiles.append({
                        "kind": "shell", "team": b_team, "user": f"HQ_{b_team.upper()}", "target_id": near_e["id"],
                        "sx": mx, "sy": 2.02, "sz": mz,
                        "tx": near_e["x"], "ty": near_e["y"] + 0.55, "tz": near_e["z"],
                        "t0": now, "dur": 0.22, "dmg": 36.0 * aa_mult, "color": col_b,
                    })

        # Update every active 3D unit with Rock-Paper-Scissors Tactical AI + Commander Aura + Sector Capture!
        alive_units = [u for u in self.units if u["alive"]]
        titans_by_team = {
            "red": [u for u in alive_units if u["team"] == "red" and u["unit_type"] == "titan"],
            "blue": [u for u in alive_units if u["team"] == "blue" and u["unit_type"] == "titan"],
        }
        red_zs, blue_zs = [], []
        red_cap, blue_cap = 0.0, 0.0

        for u in alive_units:
            if u["team"] == "red":
                red_zs.append(u["z"])
            else:
                blue_zs.append(u["z"])

            # Central Sector Capture Contribution (Infantry Fireteams shine here!)
            if abs(u["z"]) <= 2.35:
                cp = CAPTURE_POWER.get(u["unit_type"], 1.0)
                if u["team"] == "red":
                    red_cap += cp
                else:
                    blue_cap += cp

            if u["unit_type"] == "heli":
                u["rotor_ang"] = (u["rotor_ang"] + dt * 26.0) % math.tau
            u["cd"] = max(0.0, u["cd"] - dt)

            ut = u["unit_type"]
            c_row = COUNTER_MATRIX.get(ut, COUNTER_MATRIX["trooper"])
            enemy_team = "blue" if u["team"] == "red" else "red"
            enemy_bz = BASE_Z_BLUE if u["team"] == "red" else BASE_Z_RED

            # Smart Tactical Targeting: weight distance AND counter advantage!
            best_target = None
            best_target_kind = None
            best_score = -1.0
            for o in alive_units:
                if o["team"] == u["team"]:
                    continue
                if ut == "trooper" and o["unit_type"] == "heli":
                    continue
                d = math.hypot(o["x"] - u["x"], o["z"] - u["z"])
                if d <= u["range"] + 2.4:
                    in_rng_bonus = 2.0 if d <= u["range"] else 0.7
                    sc = in_rng_bonus * c_row.get(o["unit_type"], 1.0) / max(0.9, d)
                    if sc > best_score:
                        best_score = sc
                        best_target = o
                        best_target_kind = "unit"

            # Check Enemy Forward Outposts in range (tanks & artillery prioritize cracking bunkers!)
            for op in self.outposts.values():
                if not op["alive"] or op["team"] != enemy_team:
                    continue
                d_op = math.hypot(op["x"] - u["x"], op["z"] - u["z"])
                if d_op <= u["range"] + 0.9:
                    sc_op = 2.15 * c_row.get("outpost", 1.0) / max(1.0, d_op)
                    if sc_op > best_score:
                        best_score = sc_op
                        best_target = op
                        best_target_kind = "outpost"

            dist_base = math.hypot(0.0 - u["x"], enemy_bz - u["z"])
            in_range_base = (dist_base <= u["range"] + 1.8)
            in_range_tgt = False
            if best_target_kind == "unit":
                in_range_tgt = (math.hypot(best_target["x"] - u["x"], best_target["z"] - u["z"]) <= u["range"])
            elif best_target_kind == "outpost":
                in_range_tgt = (math.hypot(best_target["x"] - u["x"], best_target["z"] - u["z"]) <= u["range"] + 0.8)

            if in_range_tgt or in_range_base:
                u["moving"] = False
                if in_range_tgt and best_target_kind == "unit":
                    tx, tz, ty = best_target["x"], best_target["z"], best_target["y"] + 0.50
                    tid = best_target["id"]
                    c_mult = c_row.get(best_target["unit_type"], 1.0)
                elif in_range_tgt and best_target_kind == "outpost":
                    tx, tz, ty = best_target["x"], best_target["z"], 0.72
                    tid = f"op:{best_target['id']}"
                    c_mult = c_row.get("outpost", 1.0)
                else:
                    tx, tz, ty = 0.0, enemy_bz, 1.25
                    tid = "base_blue" if u["team"] == "red" else "base_red"
                    c_mult = c_row.get("base", 1.0)

                aim_yaw = math.atan2(tx - u["x"], tz - u["z"])
                u["turret_yaw"] = u["turret_yaw"] + _angle_diff(u["turret_yaw"], aim_yaw) * min(1.0, dt * 8.5)
                if ut != "tank":
                    u["yaw"] = u["turret_yaw"]

                if u["cd"] <= 0.0:
                    # Allied Coloso Commander Aura boosts nearby fire rate by 20%!
                    has_aura = any(
                        t_u is not u and math.hypot(t_u["x"] - u["x"], t_u["z"] - u["z"]) <= 3.6
                        for t_u in titans_by_team[u["team"]]
                    )
                    aura_cd = 0.80 if has_aura else 1.0
                    u["cd"] = u["cd_max"] * (0.78 if is_fever else 1.0) * aura_cd
                    col_u = GOLD_GL if u["gold"] else (RED_GL if u["team"] == "red" else BLUE_GL)
                    sc = u["scale"]
                    pkind = "missile" if ut in ("artillery", "heli") else "shell"
                    self.emit_sfx("missile" if pkind == "missile" else "cannon", now, gain=0.44, min_gap=0.22)
                    if ut == "tank":
                        muzzle_fwd, muzzle_y = 1.38 * sc, u["y"] + 0.62 * sc
                    elif ut == "titan":
                        muzzle_fwd, muzzle_y = 1.15 * sc, u["y"] + 1.14 * sc
                    elif ut == "artillery":
                        muzzle_fwd, muzzle_y = 0.20 * sc, u["y"] + 1.05 * sc
                    elif ut == "heli":
                        muzzle_fwd, muzzle_y = 0.55 * sc, u["y"] - 0.12
                    else:
                        muzzle_fwd, muzzle_y = 0.52 * sc, u["y"] + 0.52 * sc
                    mx = u["x"] + math.sin(u["turret_yaw"]) * muzzle_fwd
                    mz = u["z"] + math.cos(u["turret_yaw"]) * muzzle_fwd
                    self._push_vfx("muzzle", mx, muzzle_y, mz, (1.0, 0.88, 0.38), now, dur=0.10, max_r=0.38)
                    self.projectiles.append({
                        "kind": pkind, "team": u["team"], "user": u["user"],
                        "target_id": tid,
                        "sx": mx, "sy": muzzle_y, "sz": mz,
                        "tx": tx, "ty": ty, "tz": tz,
                        "t0": now, "dur": 0.44 if pkind == "missile" else 0.21,
                        "dmg": u["atk"] * c_mult * phase_dmg_mult, "color": col_u,
                    })
            else:
                u["moving"] = True
                lane_x = LANE_XS[u["lane"]]
                if ut != "heli" and abs(u["z"]) < 3.6:
                    want_x = lane_x
                elif (u["team"] == "red" and u["z"] < -4.2) or (u["team"] == "blue" and u["z"] > 4.2):
                    want_x = 0.0
                else:
                    want_x = lane_x
                want_z = enemy_bz
                dx = want_x - u["x"]
                dz = want_z - u["z"]
                dlen = max(1e-4, math.hypot(dx, dz))
                spd = u["speed"] * (1.20 if is_fever else 1.0)
                vx, vz = (dx / dlen) * spd, (dz / dlen) * spd
                u["x"] += vx * dt
                u["z"] += vz * dt
                move_yaw = math.atan2(vx, vz)
                u["yaw"] = u["yaw"] + _angle_diff(u["yaw"], move_yaw) * min(1.0, dt * 7.5)
                u["turret_yaw"] = u["turret_yaw"] + _angle_diff(u["turret_yaw"], u["yaw"]) * min(1.0, dt * 6.5)

        # Resolve Central Sector Capture -> triggers automatic Supersonic Jet Airstrike at ±100!
        cap_delta = (red_cap - blue_cap) * 5.2 * dt
        if abs(cap_delta) > 1e-4:
            self.sector_control = _clamp(self.sector_control + cap_delta, -100.0, 100.0)
            cfg = WAR_LANG[self.lang]
            if self.sector_control >= 100.0:
                self.sector_control = 32.0
                self.launch_jet_airstrike("red", f"SECTOR_{self.team_a_name}", now, bombs=3, dmg_per_bomb=120.0)
                self._push_kill_feed(cfg["sector_strike"].format(team=self.team_a_name), RED_255, now)
                self._push_popup(0.0, 1.4, 0.0, f"JET {self.team_a_name}!", RED_255, now, dur=1.1)
            elif self.sector_control <= -100.0:
                self.sector_control = -32.0
                self.launch_jet_airstrike("blue", f"SECTOR_{self.team_b_name}", now, bombs=3, dmg_per_bomb=120.0)
                self._push_kill_feed(cfg["sector_strike"].format(team=self.team_b_name), BLUE_255, now)
                self._push_popup(0.0, 1.4, 0.0, f"JET {self.team_b_name}!", BLUE_255, now, dur=1.1)

        if self.victory is None and now >= self.next_open_loop_t:
            self._trigger_open_loop_event(now)

        def _clamp_faction_unit(u):
            rad = u.get("radius", 0.72)
            if u["unit_type"] == "heli":
                u["x"] = _clamp(u["x"], -4.9, 4.9)
                u["z"] = _clamp(u["z"], -6.9, 6.9)
                return
            u["x"] = _clamp(u["x"], -4.85 + rad * 0.4, 4.85 - rad * 0.4)
            u["z"] = _clamp(u["z"], -6.35, 6.35)
            # Hard steel-bridge guardrails over central river canyon
            if abs(u["z"]) < 1.38:
                if u["x"] < 0.0:
                    u["x"] = _clamp(u["x"], -3.45 + rad * 0.25, -1.85 - rad * 0.25)
                else:
                    u["x"] = _clamp(u["x"], 1.85 + rad * 0.25, 3.45 - rad * 0.25)
            # Keep outside tactical sandbag crates
            for cx, cz, ch in FACTION_CRATES:
                u["x"], u["z"], _, _, _ = resolve_circle_aabb(u["x"], u["z"], rad, cx, cz, ch, ch)
            # Keep outside Forward Outpost bunkers
            for op in self.outposts.values():
                dx_o, dz_o = u["x"] - op["x"], u["z"] - op["z"]
                min_o = rad + OUTPOST_RADIUS
                d2_o = dx_o * dx_o + dz_o * dz_o
                if d2_o < min_o * min_o:
                    if d2_o < 1e-6:
                        dx_o, dz_o, dl_o = 0.05, 0.05, 0.0707
                    else:
                        dl_o = math.sqrt(d2_o)
                    u["x"] = op["x"] + (dx_o / dl_o) * min_o
                    u["z"] = op["z"] + (dz_o / dl_o) * min_o
            # Keep outside North & South Command HQs
            for bz in (BASE_Z_BLUE, BASE_Z_RED):
                u["x"], u["z"], _, _, _ = resolve_circle_aabb(u["x"], u["z"], rad, 0.0, bz, 2.10, 1.35)

        # 2-pass rigid footprint separation so units NEVER stack or clip into each other
        for _iter in range(2):
            for idx, u in enumerate(alive_units):
                ru = u.get("radius", 0.72)
                for o in alive_units[idx + 1:]:
                    if (o["unit_type"] == "heli") != (u["unit_type"] == "heli"):
                        continue
                    ro = o.get("radius", 0.72)
                    min_d = ru + ro + 0.06
                    sx, sz = u["x"] - o["x"], u["z"] - o["z"]
                    d2 = sx * sx + sz * sz
                    if d2 < min_d * min_d:
                        if d2 < 1e-6:
                            sx, sz, dl = 0.05, 0.05, 0.0707
                        else:
                            dl = math.sqrt(d2)
                        overlap = (min_d - dl) * 0.52
                        nx, nz = sx / dl, sz / dl
                        u["x"] += nx * overlap
                        u["z"] += nz * overlap
                        o["x"] -= nx * overlap
                        o["z"] -= nz * overlap
            for u in alive_units:
                _clamp_faction_unit(u)

        self.units = [u for u in self.units if u["alive"]]
        if red_zs and blue_zs:
            mid = (min(red_zs) + max(blue_zs)) * 0.5
            self.frontline_z += (_clamp(mid, -5.5, 5.5) - self.frontline_z) * min(1.0, dt * 2.2)


def _legacy_xy_to_xz(x, y, arena_cx=540.0, arena_cy=1200.0):
    wx = _clamp((float(x) - arena_cx) / 415.0 * WORLD_HALF_R, -6.8, 6.8)
    wz = _clamp((float(y) - arena_cy) / 305.0 * WORLD_HALF_R, -6.8, 6.8)
    return wx, wz


def xz_to_legacy_xy(wx, wz, arena_cx=540.0, arena_cy=1200.0):
    lx = arena_cx + (float(wx) / WORLD_HALF_R) * 415.0
    ly = arena_cy + (float(wz) / WORLD_HALF_R) * 305.0
    return lx, ly


# ---------------------------------------------------------------------------
# GPU 3D Batch Builder for ALL 4 War Modes (Zero Balloon Explosions, Real Smoke/Shrapnel!)
# ---------------------------------------------------------------------------

def build_war_3d_batches(snap, war3d, now):
    style = snap["style"]
    solid = collections.defaultdict(list)
    vfx = collections.defaultdict(list)
    labels = []

    shake = 0.0
    nuke_flash = 0.0
    victory_prog = 0.0

    # Charred blast craters on terrain
    for ci, cr in enumerate(war3d.craters):
        solid["crater"].append(wr.make_instance_row(cr["x"], 0.022 + (ci % 6) * 0.004, cr["z"], sx=cr["scale"], sy=1.0, sz=cr["scale"], team_rgb=SMOKE_GL))

    if style == "faction_war":
        solid["env_faction_war"].append(wr.make_instance_row(0.0, 0.0, 0.0))

        # Central Sector Rotating Command Radar + Dynamic Capture Ring!
        sc_val = war3d.sector_control
        if sc_val > 12.0:
            sec_col = RED_GL
        elif sc_val < -12.0:
            sec_col = BLUE_GL
        else:
            sec_col = GOLD_GL
        solid["radar_dish"].append(wr.make_instance_row(0.0, 0.12, 0.0, yaw=now * 1.45, team_rgb=sec_col))
        ring_pulse = 1.18 + 0.06 * math.sin(now * 4.0)
        vfx["thin_ring"].append(wr.make_instance_row(0.0, 0.14, 0.0, sx=ring_pulse, sy=1.0, sz=ring_pulse, team_rgb=sec_col, flash=0.72))

        # 4 Destructible Forward Outpost Bunkers + Rotating AA/AT Turrets (or smoking ruins!)
        for op in war3d.outposts.values():
            ocol = RED_GL if op["team"] == "red" else BLUE_GL
            o255 = RED_255 if op["team"] == "red" else BLUE_255
            if op["alive"]:
                ofl = 0.38 if now < op["hit_until"] else 0.0
                solid["outpost_bunker"].append(wr.make_instance_row(op["x"], 0.02, op["z"], team_rgb=ocol, flash=ofl))
                solid["outpost_turret"].append(wr.make_instance_row(op["x"], 0.02, op["z"], yaw=op["yaw"], team_rgb=ocol, flash=ofl))
                if op["hp"] < op["max_hp"] * 0.96:
                    labels.append((55, op["x"], 1.55, op["z"], "", op["hp"] / op["max_hp"], o255, False, False))
            else:
                solid["outpost_ruins"].append(wr.make_instance_row(op["x"], 0.02, op["z"], team_rgb=ocol))

        # Command HQs + Defensive Rotating Artillery + Battle Flags (or smoking ruins!)
        flash_b = 0.40 if now < war3d.base_b_hit_until else 0.0
        flash_a = 0.40 if now < war3d.base_a_hit_until else 0.0
        if war3d.base_b_hp > 0.0:
            solid["base_citadel"].append(wr.make_instance_row(0.0, 0.0, BASE_Z_BLUE, yaw=0.0, team_rgb=BLUE_GL, flash=flash_b))
            solid["base_turret"].append(wr.make_instance_row(0.0, 0.0, BASE_Z_BLUE, yaw=war3d.base_b_yaw, team_rgb=BLUE_GL, flash=flash_b))
            solid["flag"].append(wr.make_instance_row(-1.52, 1.68, BASE_Z_BLUE - 0.78, yaw=math.sin(now * 4.2) * 0.28, team_rgb=BLUE_GL))
            solid["flag"].append(wr.make_instance_row(1.52, 1.68, BASE_Z_BLUE - 0.78, yaw=math.sin(now * 4.2 + 1.0) * 0.28, team_rgb=BLUE_GL))
        else:
            solid["base_ruins"].append(wr.make_instance_row(0.0, 0.0, BASE_Z_BLUE, yaw=0.0, team_rgb=BLUE_GL))

        if war3d.base_a_hp > 0.0:
            solid["base_citadel"].append(wr.make_instance_row(0.0, 0.0, BASE_Z_RED, yaw=math.pi, team_rgb=RED_GL, flash=flash_a))
            solid["base_turret"].append(wr.make_instance_row(0.0, 0.0, BASE_Z_RED, yaw=war3d.base_a_yaw, team_rgb=RED_GL, flash=flash_a))
            solid["flag"].append(wr.make_instance_row(-1.52, 1.68, BASE_Z_RED + 0.78, yaw=math.sin(now * 4.2 + 0.4) * 0.28, team_rgb=RED_GL))
            solid["flag"].append(wr.make_instance_row(1.52, 1.68, BASE_Z_RED + 0.78, yaw=math.sin(now * 4.2 + 1.4) * 0.28, team_rgb=RED_GL))
        else:
            solid["base_ruins"].append(wr.make_instance_row(0.0, 0.0, BASE_Z_RED, yaw=math.pi, team_rgb=RED_GL))

        # Active Supersonic Fighter Jet Airstrikes swooping across the valley!
        for st in war3d.airstrikes:
            prog = _clamp((now - st["t0"]) / max(0.1, st["t1"] - st["t0"]), 0.0, 1.0)
            jz = st["z0"] + (st["z1"] - st["z0"]) * prog
            jyaw = math.pi if st["team"] == "red" else 0.0
            jroll = math.sin(prog * math.pi) * (0.34 if st["x"] > 0 else -0.34)
            jcol = RED_GL if st["team"] == "red" else BLUE_GL
            solid["fighter_jet"].append(wr.make_instance_row(st["x"], st["y"], jz, yaw=jyaw, roll=jroll, sx=0.86, sy=0.86, sz=0.86, team_rgb=jcol))
            # Wingtip contrails & afterburner glow behind jet
            tail_dir = 1.0 if st["team"] == "red" else -1.0
            for k in (1, 2, 3):
                vfx["smoke_alpha"].append(wr.make_instance_row(st["x"] - 0.95, st["y"] - 0.04, jz + tail_dir * (1.0 + k * 0.75), sx=0.11 + k * 0.04, sy=0.11, sz=0.52, team_rgb=(0.75, 0.78, 0.82), flash=0.28 - k * 0.07))
                vfx["smoke_alpha"].append(wr.make_instance_row(st["x"] + 0.95, st["y"] - 0.04, jz + tail_dir * (1.0 + k * 0.75), sx=0.11 + k * 0.04, sy=0.11, sz=0.52, team_rgb=(0.75, 0.78, 0.82), flash=0.28 - k * 0.07))

        labels.append((100, 0.0, 2.95, BASE_Z_BLUE, war3d.team_b_name, war3d.base_b_hp / war3d.base_max_hp, BLUE_255, False, True))
        labels.append((100, 0.0, 2.95, BASE_Z_RED, war3d.team_a_name, war3d.base_a_hp / war3d.base_max_hp, RED_255, False, True))

        # Deduplicate floating name tags per user: show commander tag on their highest-priority unit!
        best_uid_by_user = {}
        for u in war3d.units:
            if not u["alive"]:
                continue
            ut = u["unit_type"]
            if (not u["is_bot"]) or (ut in ("titan", "heli", "artillery")):
                uk = u["user"].lower()
                score = (u["priority"], u["hp"])
                prev = best_uid_by_user.get(uk)
                if prev is None or score > prev[0]:
                    best_uid_by_user[uk] = (score, u["id"])
        tagged_uids = {v[1] for v in best_uid_by_user.values()}

        for u in war3d.units:
            if not u["alive"]:
                continue
            ut = u["unit_type"]
            sc = u["scale"]
            fl = 0.36 if now < u["hit_until"] else 0.0
            # Keep every unit wearing its authentic faction crimson/cobalt (Coloso shows VIP status via gold visor + aura!)
            col_gl = RED_GL if u["team"] == "red" else BLUE_GL
            col_255 = GOLD_255 if u["gold"] else (RED_255 if u["team"] == "red" else BLUE_255)
            if ut == "heli":
                bob = math.sin(now * 6.5 + u["id"]) * 0.10
                roll_a = 0.0
            elif ut == "titan" and u.get("moving"):
                bob = abs(math.sin(now * 6.2 + u["id"])) * 0.12
                roll_a = math.sin(now * 6.2 + u["id"]) * 0.04
            elif ut == "trooper" and u.get("moving"):
                bob = abs(math.sin(now * 10.5 + u["id"])) * 0.06
                roll_a = 0.0
            else:
                bob, roll_a = 0.0, 0.0
            uy = u["y"] + bob

            if ut == "tank":
                solid["tank_hull"].append(wr.make_instance_row(u["x"], uy, u["z"], yaw=u["yaw"], sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
                solid["tank_turret"].append(wr.make_instance_row(u["x"], uy, u["z"], yaw=u["turret_yaw"], sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
            elif ut == "heli":
                solid["heli_body"].append(wr.make_instance_row(u["x"], uy, u["z"], yaw=u["yaw"], sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
                solid["heli_rotor"].append(wr.make_instance_row(u["x"], uy, u["z"], yaw=u["rotor_ang"], sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
            elif ut == "artillery":
                solid["artillery"].append(wr.make_instance_row(u["x"], uy, u["z"], yaw=u["yaw"], sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
            elif ut == "titan":
                solid["titan"].append(wr.make_instance_row(u["x"], uy, u["z"], yaw=u["turret_yaw"], roll=roll_a, sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
                # Subtle golden commander aura ring under Coloso!
                vfx["thin_ring"].append(wr.make_instance_row(u["x"], 0.12, u["z"], sx=1.55, sy=1.0, sz=1.55, team_rgb=GOLD_GL, flash=0.52))
            else:
                solid["trooper"].append(wr.make_instance_row(u["x"], uy, u["z"], yaw=u["yaw"], sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))

            # Clean tactical deploy shield shimmer for gifted/protected units
            if now < u["shield_until"]:
                sr = 1.38 if ut == "titan" else 1.00
                vfx["thin_ring"].append(wr.make_instance_row(u["x"], 0.14, u["z"], sx=sr * 1.06, sy=1.0, sz=sr * 1.06, team_rgb=GOLD_GL, flash=0.72))
                vfx["sphere"].append(wr.make_instance_row(u["x"], uy + 0.55 * sc, u["z"], sx=sr, sy=sr * 0.80, sz=sr, team_rgb=CYAN_GL, flash=0.14))

            show_name = u["id"] in tagged_uids
            if show_name or u["hp"] < u["max_hp"] * 0.96:
                labels.append((u["priority"], u["x"], uy + u["h_lbl"], u["z"], u["user"] if show_name else "", u["hp"] / max(1.0, u["max_hp"]), col_255, u["gold"], False))

        # Projectiles: Realistic supersonic tracers, arched MLRS rockets with smoke contrails, air-dropped bombs & Nukes!
        for p in war3d.projectiles:
            if now < p["t0"]:
                continue
            prog = _clamp((now - p["t0"]) / max(0.05, p["dur"]), 0.0, 1.0)
            px = p["sx"] + (p["tx"] - p["sx"]) * prog
            pz = p["sz"] + (p["tz"] - p["sz"]) * prog
            arc_h = 3.4 if p["kind"] == "missile" else (0.0 if p["kind"] in ("nuke", "bomb") else 0.18)
            py = p["sy"] + (p["ty"] - p["sy"]) * prog + math.sin(prog * math.pi) * arc_h
            yaw = math.atan2(p["tx"] - p["sx"], p["tz"] - p["sz"])
            if p["kind"] == "nuke":
                solid["missile"].append(wr.make_instance_row(px, py, pz, yaw=now * 4.5, pitch=math.pi * 0.5, sx=2.1, sy=2.1, sz=2.1, team_rgb=ORANGE_GL, flash=0.32))
                vfx["smoke_puff"].append(wr.make_instance_row(px, py + 1.5, pz, sx=0.72, sy=1.6, sz=0.72, team_rgb=GOLD_GL, flash=0.72))
                vfx["smoke_alpha"].append(wr.make_instance_row(px, py + 2.8, pz, sx=0.68, sy=1.3, sz=0.68, team_rgb=SMOKE_GL, flash=0.50))
            elif p["kind"] == "bomb":
                solid["bomb"].append(wr.make_instance_row(px, py, pz, sx=1.15, sy=1.15, sz=1.15, team_rgb=GOLD_GL))
                vfx["smoke_alpha"].append(wr.make_instance_row(px, py + 0.5, pz, sx=0.26, sy=0.35, sz=0.26, team_rgb=(0.35, 0.37, 0.40), flash=0.40))
            elif p["kind"] == "missile":
                pitch = -math.cos(prog * math.pi) * 0.68
                solid["missile"].append(wr.make_instance_row(px, py, pz, yaw=yaw, pitch=pitch, sx=0.82, sy=0.82, sz=0.82, team_rgb=p["color"]))
                for k in (1, 2, 3):
                    tp = max(0.0, prog - k * 0.08)
                    tx2 = p["sx"] + (p["tx"] - p["sx"]) * tp
                    tz2 = p["sz"] + (p["tz"] - p["sz"]) * tp
                    ty2 = p["sy"] + (p["ty"] - p["sy"]) * tp + math.sin(tp * math.pi) * arc_h
                    if k == 1:
                        vfx["smoke_puff"].append(wr.make_instance_row(tx2, ty2, tz2, sx=0.20, sy=0.20, sz=0.20, team_rgb=ORANGE_GL, flash=0.58))
                    else:
                        vfx["smoke_alpha"].append(wr.make_instance_row(tx2, ty2, tz2, sx=0.22 + k * 0.08, sy=0.22 + k * 0.08, sz=0.22 + k * 0.08, team_rgb=(0.34, 0.36, 0.40), flash=0.38 - k * 0.08))
            else:
                # Sleek supersonic diamond tracer bolt!
                vfx["spark_shard"].append(wr.make_instance_row(px, py, pz, yaw=yaw, sx=0.22, sy=0.22, sz=1.15, team_rgb=(1.0, 0.90, 0.46), flash=0.95))
                vfx["spark_shard"].append(wr.make_instance_row(px, py, pz, yaw=yaw, sx=0.30, sy=0.30, sz=0.58, team_rgb=p["color"], flash=0.68))

        if war3d.victory is not None:
            victory_prog = _clamp((now - war3d.victory["t0"]) / max(0.1, war3d.victory["t1"] - war3d.victory["t0"]), 0.0, 1.0)

    else:
        stadium_idx = int(snap.get("stadium_idx", 0)) % len(wr.SPINNER_STADIUMS)
        env_key = f"env_spinner_{stadium_idx}" if style == "spinner_clash" else f"env_{style}"
        solid[env_key].append(wr.make_instance_row(0.0, 0.0, 0.0))

        if style == "arena_royale":
            rad_storm = float(snap.get("storm_radius") or (ARENA_MAX_STORM_R * max(0.48, 1.0 - 0.52 * ((22.0 - snap["round_rem"]) / 22.0))))
            vfx["thin_ring"].append(wr.make_instance_row(0.0, 0.16, 0.0, sx=rad_storm, sy=1.0, sz=rad_storm, team_rgb=RED_GL, flash=0.90))
            vfx["cylinder"].append(wr.make_instance_row(0.0, 0.10, 0.0, sx=rad_storm * 2.0, sy=1.35, sz=rad_storm * 2.0, team_rgb=RED_GL, flash=0.12))
            if war3d.supply_drop is not None and now < war3d.supply_drop["t1"]:
                sd = war3d.supply_drop
                solid["supply_crate"].append(wr.make_instance_row(sd["x"], 0.12 + math.sin(now * 5.0) * 0.08, sd["z"], yaw=now * 1.2, team_rgb=GOLD_GL))
                vfx["cylinder"].append(wr.make_instance_row(sd["x"], 0.20, sd["z"], sx=0.22, sy=10.5, sz=0.22, team_rgb=GOLD_GL, flash=0.22))
                vfx["thin_ring"].append(wr.make_instance_row(sd["x"], 0.18, sd["z"], sx=1.12 + math.sin(now * 5.5) * 0.12, sy=1.0, sz=1.12 + math.sin(now * 5.5) * 0.12, team_rgb=GOLD_GL, flash=0.68))

        fighters = snap["fighters"]
        king_low = snap["arena_king_user"].lower()
        top_k_low = snap["top_killer"].lower()
        human_spinners_alive = sum(1 for item in fighters if item["alive"] and not item.get("is_bot")) if style == "spinner_clash" else 0

        if style == "spinner_clash":
            st_meta = wr.SPINNER_STADIUMS[stadium_idx]
            rail_gl = st_meta["rail_gl"]
            # Animated outer Xtreme Gear Rail energy pulse + Stadium-specific center/hazard VFX!
            pulse_r = 0.52 + 0.30 * math.sin(now * 6.5)
            vfx["thin_ring"].append(wr.make_instance_row(0.0, 0.68, 0.0, sx=5.82, sy=1.0, sz=5.82, team_rgb=rail_gl, flash=pulse_r))
            if stadium_idx == 1:
                # Magma Crater: glowing center caldera & rising volcanic sparks
                vfx["ring"].append(wr.make_instance_row(0.0, -0.50, 0.0, sx=1.45 + 0.15 * math.sin(now * 4.5), sy=1.0, sz=1.45 + 0.15 * math.sin(now * 4.5), team_rgb=ORANGE_GL, flash=0.68))
            elif stadium_idx == 2:
                # Cryo Glacier: crystalline frost shimmer ring
                vfx["thin_ring"].append(wr.make_instance_row(0.0, -0.30, 0.0, sx=2.45, sy=1.0, sz=2.45, team_rgb=(0.65, 0.96, 1.0), flash=0.58))
            elif stadium_idx == 3:
                # Storm Reactor: spinning electromagnetic vortex rings in the center
                vfx["ring"].append(wr.make_instance_row(0.0, -0.48, 0.0, yaw=now * 4.2, sx=1.85, sy=1.0, sz=1.85, team_rgb=VIOLET_GL, flash=0.72))
                vfx["thin_ring"].append(wr.make_instance_row(0.0, -0.44, 0.0, sx=1.10 + 0.22 * math.sin(now * 8.0), sy=1.0, sz=1.10 + 0.22 * math.sin(now * 8.0), team_rgb=GOLD_GL, flash=0.80))
            elif stadium_idx == 4:
                # Champion Coliseum: golden imperial ring
                vfx["thin_ring"].append(wr.make_instance_row(0.0, -0.30, 0.0, sx=2.42, sy=1.0, sz=2.42, team_rgb=GOLD_GL, flash=0.75))

            for ro in war3d.ring_outs:
                rmesh = ro.get("mesh", "bey_attack")
                solid[rmesh].append(wr.make_instance_row(ro["x"], ro["y"], ro["z"], yaw=now * 28.0, pitch=0.75, roll=0.45, sx=ro["scale"], sy=ro["scale"], sz=ro["scale"], team_rgb=ro["color"], flash=0.35))
            for bp in war3d.burst_parts:
                age = now - bp["t0"]
                solid[bp["mesh"]].append(wr.make_instance_row(
                    bp["x"], bp["y"], bp["z"],
                    yaw=age * bp["spin"], pitch=age * 9.5 + bp["tilt"], roll=age * 7.2,
                    sx=bp["scale"], sy=bp["scale"], sz=bp["scale"],
                    team_rgb=bp["color"], flash=0.42,
                ))
                if age < 0.55:
                    vfx["spark_shard"].append(wr.make_instance_row(
                        bp["x"], bp["y"] + 0.08, bp["z"], yaw=age * 16.0,
                        sx=0.14, sy=0.14, sz=0.52, team_rgb=GOLD_GL, flash=max(0.0, 1.0 - age / 0.55),
                    ))

        for idx, f in enumerate(fighters):
            if not f["alive"]:
                continue
            if "wx" in f and "wz" in f:
                wx, wz = float(f["wx"]), float(f["wz"])
            else:
                wx, wz = _legacy_xy_to_xz(f["x"], f["y"])
            is_king = (style == "king_duel" and f["user"].lower() == king_low)
            is_titan = (now < f["titan_until"]) or (f["scale_mult"] >= 1.50 and not is_king)
            is_gold_body = (bool(f.get("gold")) or is_king or is_titan) and (style != "spinner_clash")
            col_gl = GOLD_GL if is_gold_body else _rgb255_to_gl(f["color"])
            col_255 = GOLD_255 if is_gold_body else f["color"]
            fl = 0.34 if (now < f.get("hit_until", -999.0) and (f.get("hit_until", -999.0) - now) > 0.10) else 0.0
            hull_yaw = float(f.get("hull_yaw", math.atan2(f.get("wvx", f.get("vx", 0.0)), f.get("wvz", f.get("vy", 1.0)))))
            aim_yaw = float(f.get("aim_yaw", hull_yaw))

            if style == "spinner_clash":
                is_human = not f.get("is_bot", False)
                s_tier = int(f.get("spinner_tier", 1))
                in_xdash = now < f.get("x_dash_until", -999.0)
                wy_bowl = wr.spinner_bowl_height(wx, wz)
                wy = wy_bowl

                # Dramatic 3D Ripcord Launcher Drop-In ("3-2-1 LET IT RIP!") from nearest corner ramp!
                launch_until = float(f.get("launch_until", -999.0))
                if now < launch_until:
                    l_rem = _clamp((launch_until - now) / 0.85, 0.0, 1.0)
                    l_ang = float(f.get("launch_ang", math.pi * 0.25))
                    chute_x, chute_z = math.cos(l_ang) * 6.15, math.sin(l_ang) * 6.15
                    wx = wx + (chute_x - wx) * (l_rem * l_rem)
                    wz = wz + (chute_z - wz) * (l_rem * l_rem)
                    wy = wy_bowl + (2.05 - wy_bowl) * (l_rem * l_rem)
                    vfx["cylinder"].append(wr.make_instance_row(wx, wy_bowl + 0.1, wz, sx=0.46 * l_rem + 0.12, sy=4.2, sz=0.46 * l_rem + 0.12, team_rgb=col_gl, flash=0.72 * l_rem))
                    vfx["thin_ring"].append(wr.make_instance_row(wx, wy_bowl + 0.12, wz, sx=0.75 + (1.0 - l_rem) * 1.65, sy=1.0, sz=0.75 + (1.0 - l_rem) * 1.65, team_rgb=GOLD_GL, flash=0.90 * l_rem))

                sc = spinner_visual_scale(f["scale_mult"])
                if not is_human:
                    sc *= 0.88
                rot_rad = math.radians(f.get("spinner_angle", 0.0) * 4.8)
                hp_frac = _clamp(f["hp"] / max(1.0, f["max_hp"]), 0.0, 1.0)
                wob = (1.0 - hp_frac) * 0.22
                tilt_x = _clamp(f.get("wvz", 0.0) * 0.028 + math.sin(now * 14.0 + idx) * wob, -0.28, 0.28)
                tilt_z = _clamp(-f.get("wvx", 0.0) * 0.028 + math.cos(now * 14.0 + idx) * wob, -0.28, 0.28)

                bey_mesh = "bey_legend" if (s_tier >= 3 or is_titan) else str(f.get("bey_type") or "bey_attack")
                if bey_mesh not in ("bey_attack", "bey_stamina", "bey_defense", "bey_balance", "bey_legend"):
                    bey_mesh = "bey_attack"
                render_col_gl = col_gl if is_human else (col_gl[0] * 0.42, col_gl[1] * 0.45, col_gl[2] * 0.52)
                bey_flash = max(fl, 0.16 if in_xdash else 0.0)
                solid[bey_mesh].append(wr.make_instance_row(wx, wy, wz, yaw=rot_rad, pitch=tilt_x, roll=tilt_z, sx=sc, sy=sc, sz=sc, team_rgb=render_col_gl, flash=bey_flash))

                # Unmistakable Glowing Floor Target Ring under EVERY real Human Player!
                if is_human:
                    aura_pulse = 1.0 + 0.07 * math.sin(now * 7.5 + idx)
                    vfx["ring"].append(wr.make_instance_row(wx, wy + 0.08, wz, sx=sc * 1.48 * aura_pulse, sy=1.0, sz=sc * 1.48 * aura_pulse, team_rgb=col_gl, flash=0.78))
                    if s_tier >= 2 or is_titan or f.get("vip"):
                        vfx["thin_ring"].append(wr.make_instance_row(wx, wy + 0.14, wz, sx=sc * 1.82 * aura_pulse, sy=1.0, sz=sc * 1.82 * aura_pulse, team_rgb=GOLD_GL if s_tier >= 3 else col_gl, flash=0.88))

                # Elemental Spiral Ribbon Trails + X-Dash Supersonic Sparks!
                tr = war3d.spinner_trails[f["user"]]
                if not tr or math.hypot(tr[-1][0] - wx, tr[-1][2] - wz) > 0.24:
                    tr.append((wx, wy + 0.32, wz))
                tr_pts = list(tr) if (is_human or in_xdash) else list(tr)[-3:]
                for ti_idx, (tx_p, ty_p, tz_p) in enumerate(tr_pts):
                    ta = (ti_idx + 1) / (len(tr_pts) + 1) * (0.68 if in_xdash else (0.48 if is_human else 0.22))
                    ts = sc * (0.15 + ti_idx * (0.075 if in_xdash else 0.052))
                    t_col = GOLD_GL if (in_xdash and ti_idx % 2 == 1) else render_col_gl
                    vfx["smoke_puff"].append(wr.make_instance_row(tx_p, ty_p, tz_p, sx=ts, sy=ts * 0.48, sz=ts, team_rgb=t_col, flash=ta))
                if in_xdash:
                    vfx["thin_ring"].append(wr.make_instance_row(wx, wy + 0.42, wz, sx=sc * 1.55, sy=1.0, sz=sc * 1.55, team_rgb=GOLD_GL, flash=0.92))
                    vfx["spark_shard"].append(wr.make_instance_row(wx, wy + 0.45, wz, yaw=hull_yaw, sx=0.22, sy=0.22, sz=1.25 * sc, team_rgb=(1.0, 0.94, 0.55), flash=0.95))
                elif is_titan or now < f.get("shield_until", -999.0):
                    vfx["thin_ring"].append(wr.make_instance_row(wx, wy + 0.44, wz, sx=sc * 1.38, sy=1.0, sz=sc * 1.38, team_rgb=GOLD_GL, flash=0.78))
                h_lbl = 1.06 * sc + (0.28 if is_human else 0.14)
            else:
                wy = 0.50 if is_king else 0.05
                sc = arena_vehicle_scale(f["scale_mult"], is_titan=(is_titan or is_king))
                veh = f.get("veh_type") or ("artillery" if (idx % 4 == 2) else "tank")
                if is_king:
                    wx, wz = 0.0, 0.0
                    ksc = _clamp(sc * 1.04, 1.18, 1.36)
                    bob = math.sin(now * 4.2) * 0.05
                    solid["titan"].append(wr.make_instance_row(0.0, wy + bob, 0.0, yaw=aim_yaw, sx=ksc, sy=ksc, sz=ksc, team_rgb=GOLD_GL, flash=fl))
                    vfx["thin_ring"].append(wr.make_instance_row(0.0, 0.54, 0.0, sx=2.10, sy=1.0, sz=2.10, team_rgb=GOLD_GL, flash=0.68))
                    h_lbl = 2.45 * ksc
                elif is_titan:
                    bob = abs(math.sin(now * 6.0 + idx)) * 0.10
                    solid["titan"].append(wr.make_instance_row(wx, wy + bob, wz, yaw=aim_yaw, sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
                    h_lbl = 2.15 * sc
                elif veh == "artillery":
                    solid["artillery"].append(wr.make_instance_row(wx, wy, wz, yaw=aim_yaw, sx=sc * 0.96, sy=sc * 0.96, sz=sc * 0.96, team_rgb=col_gl, flash=fl))
                    h_lbl = 1.38 * sc
                else:
                    solid["tank_hull"].append(wr.make_instance_row(wx, wy, wz, yaw=hull_yaw, sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
                    solid["tank_turret"].append(wr.make_instance_row(wx, wy, wz, yaw=aim_yaw, sx=sc, sy=sc, sz=sc, team_rgb=col_gl, flash=fl))
                    h_lbl = 1.26 * sc

                if now < f.get("shield_until", -999.0):
                    sr = 1.22 * sc
                    vfx["thin_ring"].append(wr.make_instance_row(wx, wy + 0.12, wz, sx=sr, sy=1.0, sz=sr, team_rgb=GOLD_GL, flash=0.68))

            if style == "spinner_clash":
                is_human_lbl = not f.get("is_bot", False)
                s_tier_lbl = int(f.get("spinner_tier", 1))
                rpm_q = int(round(f.get("spinner_rpm", 1600.0) / 50.0) * 50)
                if is_human_lbl:
                    prio = 30 + s_tier_lbl * 5 + (6 if is_titan else 0) + (4 if f["user"].lower() == top_k_low else 0)
                    lbl_txt = f"BEY|{f['user'][:12]}|{rpm_q}|{s_tier_lbl}"
                    labels.append((prio, wx, wy + h_lbl, wz, lbl_txt, f["hp"] / max(1.0, f["max_hp"]), col_255, s_tier_lbl >= 3 or is_titan, False))
                else:
                    # When real viewers are playing, bots stay cleanly unlabeled (mini HP bar only) so humans shine 100%!
                    bot_lbl = f["user"] if (human_spinners_alive == 0 and f["user"].lower() == top_k_low) else ""
                    labels.append((1, wx, wy + h_lbl, wz, bot_lbl, f["hp"] / max(1.0, f["max_hp"]), (120, 134, 156), False, False))
            else:
                prio = (12 if is_king else 0) + (6 if is_titan else 0) + (4 if f["user"].lower() == top_k_low else 0) + (3 if not f.get("is_bot") else 0) + (2 if f.get("vip") else 0)
                labels.append((prio, wx, wy + h_lbl, wz, f["user"], f["hp"] / max(1.0, f["max_hp"]), col_255, is_gold_body or is_king, is_king))

        for fx in snap["combat_fx"]:
            dur = max(0.05, fx["t1"] - fx["t0"])
            prog = _clamp((now - fx["t0"]) / dur, 0.0, 1.0)
            alpha = 1.0 - prog
            col_gl = _rgb255_to_gl(fx.get("color", CYAN_255))
            ftype = fx["type"]
            if ftype == "shell":
                if "wx1" in fx:
                    x1, y1, z1 = float(fx["wx1"]), float(fx.get("wy1", 0.72)), float(fx["wz1"])
                    x2, y2, z2 = float(fx["wx2"]), float(fx.get("wy2", 0.72)), float(fx["wz2"])
                else:
                    x1, z1 = _legacy_xy_to_xz(fx["x1"], fx["y1"])
                    x2, z2 = _legacy_xy_to_xz(fx["x2"], fx["y2"])
                    y1, y2 = 0.72, (1.85 if fx.get("to_king") else 0.72)
                arc_h = 0.55 if fx.get("to_king") else 0.30
                px = x1 + (x2 - x1) * prog
                pz = z1 + (z2 - z1) * prog
                py = y1 + (y2 - y1) * prog + math.sin(prog * math.pi) * arc_h
                dx, dz = x2 - x1, z2 - z1
                horiz = max(1e-4, math.hypot(dx, dz))
                dy_tan = (y2 - y1) + math.cos(prog * math.pi) * math.pi * arc_h
                lyaw = math.atan2(dx, dz)
                lpitch = -math.atan2(dy_tan, horiz)
                vfx["spark_shard"].append(wr.make_instance_row(px, py, pz, yaw=lyaw, pitch=lpitch, sx=0.22, sy=0.22, sz=1.05, team_rgb=(1.0, 0.90, 0.44), flash=0.95))
            elif ftype == "laser":
                if "wx1" in fx:
                    x1, y1, z1 = float(fx["wx1"]), float(fx.get("wy1", 0.90)), float(fx["wz1"])
                    x2, y2, z2 = float(fx["wx2"]), float(fx.get("wy2", 0.72)), float(fx["wz2"])
                else:
                    x1, z1 = _legacy_xy_to_xz(fx["x1"], fx["y1"])
                    x2, z2 = _legacy_xy_to_xz(fx["x2"], fx["y2"])
                    y1, y2 = 0.90, 0.75
                mx, my, mz = (x1 + x2) * 0.5, (y1 + y2) * 0.5, (z1 + z2) * 0.5
                dx, dy, dz = x2 - x1, y2 - y1, z2 - z1
                horiz = max(1e-4, math.hypot(dx, dz))
                dist3 = max(0.2, math.hypot(horiz, dy))
                lyaw = math.atan2(dx, dz)
                lpitch = -math.atan2(dy, horiz)
                vfx["box"].append(wr.make_instance_row(mx, my, mz, yaw=lyaw, pitch=lpitch, sx=0.14, sy=0.14, sz=dist3, team_rgb=col_gl, flash=alpha * 0.92))
                vfx["smoke_puff"].append(wr.make_instance_row(x2, y2, z2, sx=0.48 * alpha, sy=0.48 * alpha, sz=0.48 * alpha, team_rgb=(1.0, 0.94, 0.72), flash=alpha))
            elif ftype == "sparks":
                wx, wz = (float(fx["wx"]), float(fx["wz"])) if "wx" in fx else _legacy_xy_to_xz(fx["x"], fx["y"])
                wy_s = wr.spinner_bowl_height(wx, wz) + 0.45 if style == "spinner_clash" else 0.68
                if prog < 0.45:
                    fr = (0.32 + prog * 1.4) * (1.0 - prog)
                    vfx["smoke_puff"].append(wr.make_instance_row(wx, wy_s, wz, sx=fr, sy=fr, sz=fr, team_rgb=(1.0, 0.94, 0.70), flash=alpha * 0.90))
                for si in range(8):
                    sa = si * (math.tau / 8.0) + fx["t0"] * 9.0
                    dist_s = 0.22 + prog * 2.15
                    vfx["spark_shard"].append(wr.make_instance_row(wx + math.cos(sa) * dist_s, wy_s + math.sin(prog * math.pi) * 0.95, wz + math.sin(sa) * dist_s, yaw=sa, sx=0.14, sy=0.14, sz=0.62, team_rgb=(1.0, 0.80, 0.24), flash=alpha))
            elif ftype in ("beam", "lightning"):
                wx, wz = (float(fx["wx"]), float(fx["wz"])) if "wx" in fx else _legacy_xy_to_xz(fx["x"], fx["y"])
                bw = 0.36 if ftype == "beam" else 0.28
                vfx["cylinder"].append(wr.make_instance_row(wx, 0.1, wz, sx=bw * (1.0 - prog * 0.5), sy=13.5, sz=bw * (1.0 - prog * 0.5), team_rgb=col_gl, flash=alpha * 0.65))
                vfx["thin_ring"].append(wr.make_instance_row(wx, 0.15, wz, sx=0.4 + prog * 2.0, sy=1.0, sz=0.4 + prog * 2.0, team_rgb=col_gl, flash=alpha * 0.78))
            elif ftype == "meteor":
                wx, wz = (float(fx["wx"]), float(fx["wz"])) if "wx" in fx else _legacy_xy_to_xz(fx["x"], fx["y"])
                my = max(0.2, (1.0 - prog) * 11.0)
                solid["missile"].append(wr.make_instance_row(wx, my, wz, pitch=math.pi * 0.5, sx=1.45, sy=1.45, sz=1.45, team_rgb=ORANGE_GL, flash=0.35))
                if prog > 0.65:
                    er = 0.55 + ((prog - 0.65) / 0.35) * 2.6
                    vfx["smoke_puff"].append(wr.make_instance_row(wx, 0.8, wz, sx=er, sy=er * 0.8, sz=er, team_rgb=ORANGE_GL, flash=alpha * 0.82))
                    shake = max(shake, 0.72)
            elif ftype == "shockwave":
                wx, wz = (float(fx["wx"]), float(fx["wz"])) if "wx" in fx else _legacy_xy_to_xz(fx["x"], fx["y"])
                r = 0.32 + (fx.get("max_r", 100.0) / 72.0) * prog
                wy_r = wr.spinner_bowl_height(wx, wz) + 0.18 if style == "spinner_clash" else 0.16
                vfx["thin_ring"].append(wr.make_instance_row(wx, wy_r, wz, sx=r, sy=1.0, sz=r, team_rgb=col_gl, flash=alpha * 0.80))

        if war3d.arena_victory is not None:
            victory_prog = _clamp((now - war3d.arena_victory["t0"]) / max(0.1, war3d.arena_victory["t1"] - war3d.arena_victory["t0"]), 0.0, 1.0)

    # Volumetric Multi-Puff Explosions, Billowing Alpha Smoke & Shrapnel Sparks across ALL 4 Modes!
    for v in war3d.vfx3d:
        if now < v["t0"]:
            continue
        prog = _clamp((now - v["t0"]) / max(0.05, v["t1"] - v["t0"]), 0.0, 1.0)
        alpha = 1.0 - prog
        vt = v["type"]
        if vt == "mushroom":
            stem_h = 0.8 + prog * 5.2
            cap_r = 0.85 + v["max_r"] * math.sin(min(1.0, prog * 1.25) * math.pi * 0.5)
            vfx["smoke_alpha"].append(wr.make_instance_row(v["x"], stem_h * 0.52, v["z"], sx=0.95 + prog * 0.55, sy=stem_h * 0.65, sz=0.95 + prog * 0.55, team_rgb=(0.14, 0.13, 0.14), flash=alpha * 0.82))
            vfx["smoke_alpha"].append(wr.make_instance_row(v["x"], stem_h + 0.15, v["z"], sx=cap_r * 1.08, sy=cap_r * 0.58, sz=cap_r * 1.08, team_rgb=(0.18, 0.16, 0.16), flash=alpha * 0.84))
            vfx["smoke_puff"].append(wr.make_instance_row(v["x"], stem_h, v["z"], sx=cap_r * 0.85, sy=cap_r * 0.48, sz=cap_r * 0.85, team_rgb=ORANGE_GL, flash=alpha * 0.86))
            vfx["smoke_puff"].append(wr.make_instance_row(v["x"], stem_h + 0.25, v["z"], sx=cap_r * 0.52, sy=cap_r * 0.34, sz=cap_r * 0.52, team_rgb=(1.0, 0.94, 0.66), flash=alpha * 0.94))
        elif vt == "explosion":
            r = 0.22 + v["max_r"] * math.sin(prog * math.pi * 0.68)
            # Dark rolling smoke outer cloud + bright layered fire core + flying metallic shrapnel sparks!
            vfx["smoke_alpha"].append(wr.make_instance_row(v["x"], v["y"] + prog * 0.85, v["z"], yaw=v["t0"] * 3.0, sx=r * 1.05, sy=r * 0.82, sz=r * 1.05, team_rgb=(0.14, 0.14, 0.16), flash=alpha * 0.72))
            if prog < 0.75:
                fa = (1.0 - prog / 0.75)
                vfx["smoke_puff"].append(wr.make_instance_row(v["x"], v["y"] + 0.12, v["z"], yaw=v["t0"] * 5.0, sx=r * 0.72, sy=r * 0.66, sz=r * 0.72, team_rgb=v["color"], flash=fa * 0.86))
                vfx["smoke_puff"].append(wr.make_instance_row(v["x"], v["y"] + 0.18, v["z"], sx=r * 0.40, sy=r * 0.40, sz=r * 0.40, team_rgb=(1.0, 0.95, 0.74), flash=fa * 0.94))
            if prog < 0.65 and v["max_r"] >= 1.25:
                sa_alpha = 1.0 - prog / 0.65
                for si in range(5):
                    ang = si * (math.tau / 5.0) + v["t0"] * 7.1
                    d_s = 0.25 + prog * v["max_r"] * 1.45
                    sy_s = v["y"] + math.sin(prog * math.pi) * 1.15
                    vfx["spark_shard"].append(wr.make_instance_row(v["x"] + math.cos(ang) * d_s, sy_s, v["z"] + math.sin(ang) * d_s, yaw=ang, sx=0.11, sy=0.11, sz=0.48, team_rgb=(1.0, 0.78, 0.26), flash=sa_alpha * 0.92))
        elif vt == "smoke":
            r = 0.26 + v["max_r"] * prog
            vfx["smoke_alpha"].append(wr.make_instance_row(v["x"] + math.sin(prog * 3.0 + v["t0"]) * 0.18, v["y"] + prog * 2.1, v["z"], yaw=prog * 1.2 + v["t0"], sx=r, sy=r * 0.88, sz=r, team_rgb=v["color"], flash=alpha * 0.62))
        elif vt == "muzzle":
            r = v["max_r"] * (1.0 - prog * 0.45)
            vfx["smoke_puff"].append(wr.make_instance_row(v["x"], v["y"], v["z"], sx=r, sy=r, sz=r, team_rgb=v["color"], flash=alpha * 0.95))
        elif vt == "ring":
            r = 0.35 + v["max_r"] * prog
            vfx["thin_ring"].append(wr.make_instance_row(v["x"], v["y"], v["z"], sx=r, sy=1.0, sz=r, team_rgb=v["color"], flash=alpha * 0.82))
        elif vt == "beam":
            r = max(0.08, v["max_r"] * (1.0 - prog * 0.55))
            vfx["cylinder"].append(wr.make_instance_row(v["x"], v["y"], v["z"], sx=r, sy=14.0, sz=r, team_rgb=v["color"], flash=alpha * 0.60))

    if now < war3d.shake_until:
        shake = max(shake, war3d.shake_power * _clamp((war3d.shake_until - now) / 0.5, 0.0, 1.0))
    if now < war3d.nuke_flash_until:
        nuke_flash = max(nuke_flash, _clamp((war3d.nuke_flash_until - now) / 0.25, 0.0, 1.0) * 0.42)

    return solid, vfx, labels, shake, nuke_flash, victory_prog


# ---------------------------------------------------------------------------
# Clean Military Broadcast 9:16 HUD + Fearless Tactical Support Widget
# ---------------------------------------------------------------------------

def _draw_outlined_text(draw, xy, text, font, fill, outline=(8, 11, 18, 240)):
    x, y = int(round(xy[0])), int(round(xy[1]))
    for ox, oy in ((-1, 0), (1, 0), (0, -1), (0, 1)):
        draw.text((x + ox, y + oy), text, font=font, fill=outline)
    draw.text((x, y), text, font=font, fill=fill)


def build_compact_war_top_hud(gifts_list, gift_icons, coin_icon, load_font_fn, make_grad_fn, font_paths):
    """Builds a sleek 720x116 Top 5 Gift Arsenal Strip (legacy optional helper)."""
    ss = 2
    hud_w, hud_h = W * ss, 116 * ss
    hud = Image.new("RGBA", (hud_w, hud_h), (0, 0, 0, 0))
    f_num = load_font_fn(font_paths["black"], 11 * ss)
    f_coin = load_font_fn(font_paths["black"], 12 * ss)
    f_title = load_font_fn(font_paths["black"], 11 * ss)
    f_sub = load_font_fn(font_paths["semibold"], 9 * ss)

    margin_x = 8 * ss
    gap = 6 * ss
    card_w = (hud_w - margin_x * 2 - gap * 4) // 5
    card_h = 106 * ss
    top_y = 5 * ss

    for idx, g in enumerate(gifts_list):
        x0 = margin_x + idx * (card_w + gap)
        y0 = top_y
        x1 = x0 + card_w
        y1 = y0 + card_h
        card_bg = make_grad_fn(card_w, card_h, g["top"], g["bot"], 11 * ss)
        hud.alpha_composite(card_bg, (x0, y0))
        d = ImageDraw.Draw(hud, "RGBA")
        d.rounded_rectangle([x0, y0, x1, y1], radius=11 * ss, outline=(*g["border"], 215), width=ss)
        d.ellipse([x0 + 5 * ss, y0 + 5 * ss, x0 + 20 * ss, y0 + 20 * ss], fill=(241, 245, 249, 235))
        nw = d.textlength(g["num"], font=f_num)
        d.text((x0 + 12.5 * ss - nw / 2, y0 + 5.5 * ss), g["num"], font=f_num, fill=(15, 23, 42, 255))

        price_w = d.textlength(g["coins"], font=f_coin)
        pill_w = int(price_w + 20 * ss)
        px0 = x1 - pill_w - 5 * ss
        d.rounded_rectangle([px0, y0 + 4 * ss, x1 - 5 * ss, y0 + 22 * ss], radius=7 * ss, fill=(10, 14, 22, 225), outline=(234, 179, 8, 200), width=ss)
        csz = 12 * ss
        hud.alpha_composite(coin_icon.resize((csz, csz), Image.Resampling.LANCZOS), (int(px0 + 4 * ss), int(y0 + 7 * ss)))
        d.text((px0 + 18 * ss, y0 + 5 * ss), g["coins"], font=f_coin, fill=(254, 240, 138, 255))

        g_img = gift_icons[g["key"]].copy()
        g_img.thumbnail((44 * ss, 44 * ss), Image.Resampling.LANCZOS)
        gx = x0 + (card_w - g_img.width) // 2
        gy = y0 + 22 * ss + (44 * ss - g_img.height) // 2
        hud.alpha_composite(g_img, (gx, gy))

        d = ImageDraw.Draw(hud, "RGBA")
        d.rounded_rectangle([x0 + 4 * ss, y1 - 36 * ss, x1 - 4 * ss, y1 - 4 * ss], radius=8 * ss, fill=(8, 11, 18, 210))
        tt = _fit_text(d, g["title"], f_title, card_w - 14 * ss)
        tw = d.textlength(tt, font=f_title)
        d.text((x0 + (card_w - tw) / 2, y1 - 34 * ss), tt, font=f_title, fill=(255, 255, 255, 255))
        st = _fit_text(d, g["sub"], f_sub, card_w - 14 * ss)
        sw = d.textlength(st, font=f_sub)
        d.text((x0 + (card_w - sw) / 2, y1 - 18 * ss), st, font=f_sub, fill=(203, 213, 225, 255))

    return hud.resize((W, 116), Image.Resampling.LANCZOS)


def build_floating_gift_window(gifts_list, title_txt, gift_icons, coin_icon, load_font_fn, font_paths):
    """Builds a sleek, trustworthy military-glass Floating Tactical Support widget (212x186)."""
    ss = 2
    ww, wh = 212 * ss, 186 * ss
    im = Image.new("RGBA", (ww, wh), (0, 0, 0, 0))
    d = ImageDraw.Draw(im, "RGBA")
    f_hdr = load_font_fn(font_paths["black"], 10 * ss)
    f_act = load_font_fn(font_paths["black"], 10 * ss)
    f_coin = load_font_fn(font_paths["semibold"], 9 * ss)
    f_trust = load_font_fn(font_paths["semibold"], 8 * ss)

    # Dark smoked military glass with subtle steel border & amber accent stripe
    d.rounded_rectangle([2 * ss, 2 * ss, ww - 2 * ss, wh - 2 * ss], radius=11 * ss, fill=(10, 14, 22, 218), outline=(100, 116, 139, 210), width=ss)
    d.rounded_rectangle([6 * ss, 6 * ss, ww - 6 * ss, 25 * ss], radius=6 * ss, fill=(24, 32, 48, 240))
    d.rectangle([6 * ss, 24 * ss, ww - 6 * ss, 26 * ss], fill=(234, 179, 8, 220))
    fit_hdr = _fit_text(d, str(title_txt or "APOYO TACTICO").strip().upper(), f_hdr, ww - 20 * ss)
    tw = d.textlength(fit_hdr, font=f_hdr)
    d.text(((ww - tw) * 0.5, 9 * ss), fit_hdr, font=f_hdr, fill=(248, 250, 252, 255))

    csz = 10 * ss
    coin_sm = coin_icon.resize((csz, csz), Image.Resampling.LANCZOS)
    ry = 30 * ss
    row_h = 27 * ss
    for g in gifts_list[:5]:
        d = ImageDraw.Draw(im, "RGBA")
        d.rounded_rectangle([6 * ss, ry, ww - 6 * ss, ry + row_h - 3 * ss], radius=6 * ss, fill=(17, 23, 36, 215), outline=(71, 85, 105, 175), width=ss)
        # Left tier color bar
        d.rounded_rectangle([7 * ss, ry + 3 * ss, 10 * ss, ry + row_h - 6 * ss], radius=2 * ss, fill=(*g["border"], 235))
        g_im = gift_icons[g["key"]].copy()
        g_im.thumbnail((19 * ss, 19 * ss), Image.Resampling.LANCZOS)
        im.alpha_composite(g_im, (13 * ss + (19 * ss - g_im.width) // 2, ry + 2 * ss + (19 * ss - g_im.height) // 2))
        d = ImageDraw.Draw(im, "RGBA")
        act = _fit_text(d, g.get("short", g["title"]), f_act, 114 * ss)
        d.text((36 * ss, ry + 6 * ss), act, font=f_act, fill=(241, 245, 249, 255))
        c_txt = g["coins"]
        cw = d.textlength(c_txt, font=f_coin)
        pw = int(cw + 17 * ss)
        px0 = ww - 10 * ss - pw
        d.rounded_rectangle([px0, ry + 4 * ss, ww - 10 * ss, ry + 20 * ss], radius=5 * ss, fill=(9, 12, 20, 235), outline=(234, 179, 8, 185), width=ss)
        im.alpha_composite(coin_sm, (int(px0 + 3 * ss), int(ry + 7 * ss)))
        d = ImageDraw.Draw(im, "RGBA")
        d.text((px0 + 14 * ss, ry + 6 * ss), c_txt, font=f_coin, fill=(254, 240, 138, 255))
        ry += row_h

    # Reassuring instant-fulfillment trust line with vector emerald dot (zero tofu glyphs!)
    _is_en_hdr = any(k in str(title_txt or "").upper() for k in ("TACTICAL", "SUPPORT", "POWERS", "WAR", "BATTLE"))
    trust_s = "100% Instant • With Your @Name" if _is_en_hdr else "100% Instantaneo • Con tu @Nombre"
    tt = _fit_text(d, trust_s, f_trust, ww - 28 * ss)
    ttw = d.textlength(tt, font=f_trust)
    tx0 = (ww - ttw) * 0.5 + 4 * ss
    d.ellipse([tx0 - 11 * ss, wh - 15 * ss, tx0 - 4 * ss, wh - 8 * ss], fill=(34, 197, 94, 245))
    d.text((tx0, wh - 17 * ss), tt, font=f_trust, fill=(134, 239, 172, 245))

    return im.resize((212, 186), Image.Resampling.LANCZOS)


class _WarHUDCache:
    def __init__(self):
        self.scoreboard = collections.OrderedDict()
        self.footer = collections.OrderedDict()
        self.bottom = collections.OrderedDict()
        self.tags = collections.OrderedDict()
        self.base_badges = collections.OrderedDict()
        self.killfeed = collections.OrderedDict()
        self.banners = collections.OrderedDict()

    @staticmethod
    def _lru(cache, key, limit, fn):
        hit = cache.get(key)
        if hit is not None:
            cache.move_to_end(key)
            return hit
        val = fn()
        cache[key] = val
        while len(cache) > limit:
            cache.popitem(last=False)
        return val


_WAR_HUD_CACHE = _WarHUDCache()


def _floating_hud_rect(hud_pos, field_top_y):
    pos = normalize_gift_hud_pos(hud_pos)
    fw, fh = 212, 186
    x = 10 if pos in ("top_left", "bottom_left") else (W - fw - 10)
    # Bottom positions sit in TikTok 9:16 Safe Zone (above chat & gift buttons at y>=880)
    y = field_top_y if pos in ("top_left", "top_right") else 648
    return x, y, x + fw, y + fh


def draw_war_hud_overlay(canvas, snap, war3d, vp_mat, label_specs, war_top_hud, war_float_hud, gift_hud_mode, gift_icons, fonts, now, gift_hud_pos="bottom_right"):
    """Draws the sleek, mature Military Broadcast 9:16 HUD with territory bar, outpost pips & donor feedback (<3ms/frame)."""
    style = snap["style"]
    lang = war3d.lang
    wcfg = WAR_LANG[lang]
    hc = _WAR_HUD_CACHE
    hud_mode = normalize_gift_hud_mode(gift_hud_mode)
    hud_pos = normalize_gift_hud_pos(gift_hud_pos)

    f_badge = fonts["badge"]
    f_hype = fonts["hype"]
    f_head = fonts["toast_head"]
    f_sub = fonts["toast_sub"]
    f_tick = fonts["ticker"]
    f_big = fonts.get("big", f_head)
    rgb_draw = ImageDraw.Draw(canvas)

    # TikTok 9:16 Safe Zone Top: clears host pill (0..72px), puts 1.3s Hook + Open-Loop strip in prime eye-line
    sb_y = 74
    sb_h = 88 if style == "faction_war" else 70
    hook_y = sb_y + sb_h + 6
    hook_h = 32
    loop_y = hook_y + hook_h + 4
    loop_h = 26
    field_top_y = loop_y + loop_h + 6
    fx0, fy0, fx1, fy1 = _floating_hud_rect(hud_pos, field_top_y)

    # 1. World-Space Floating Commander Tags & Precision HP Bars (anti-overlapped)
    if vp_mat is not None and label_specs:
        sorted_lbls = sorted(label_specs, key=lambda it: -it[0])
        placed_boxes = []
        if hud_mode == "floating":
            placed_boxes.append((fx0 - 4, fy0 - 4, fx1 + 4, fy1 + 4))
        drawn_count = 0
        for prio, wx, wy, wz, text, hp_frac, rgb255, is_gold, is_base in sorted_lbls:
            proj = wr.project_world_to_screen(vp_mat, wx, wy, wz, W, H)
            if proj is None:
                continue
            sx, sy, _depth = proj
            if sx < 24 or sx > W - 24 or sy < field_top_y - 8 or sy > 1122:
                continue

            hp_pct_i = int(round(_clamp(hp_frac, 0.0, 1.0) * 100))
            hp_q = int(round(_clamp(hp_frac, 0.0, 1.0) * 20))
            if is_base:
                clean_lbl = text[:13]
                bkey = (clean_lbl, hp_pct_i, rgb255)
                def _build_base():
                    tmp = ImageDraw.Draw(Image.new("RGBA", (1, 1)))
                    pct_txt = f"HQ {clean_lbl} {hp_pct_i}%"
                    tw = tmp.textlength(pct_txt, font=f_badge)
                    bw = max(118, int(tw + 22))
                    bh = 22
                    im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
                    d = ImageDraw.Draw(im, "RGBA")
                    d.rounded_rectangle([0, 0, bw - 1, bh - 1], radius=6, fill=(10, 14, 22, 228), outline=(*rgb255, 225), width=1)
                    if hp_pct_i > 0:
                        fw = max(4, int((bw - 6) * (hp_pct_i / 100.0)))
                        d.rounded_rectangle([3, 3, 3 + fw, bh - 3], radius=4, fill=(*rgb255, 220))
                    _draw_outlined_text(d, ((bw - tw) * 0.5, 4), pct_txt, f_badge, (255, 255, 255, 255))
                    return im
                bim = hc._lru(hc.base_badges, bkey, 128, _build_base)
                bx0 = int(_clamp(sx - bim.width * 0.5, 14, W - bim.width - 14))
                by0 = int(_clamp(sy - bim.height * 0.5, field_top_y, 1082))
                canvas.paste(bim, (bx0, by0), bim)
                placed_boxes.append((bx0 - 4, by0 - 4, bx0 + bim.width + 4, by0 + bim.height + 4))
                continue

            def _draw_mini_hp():
                bw = 36
                mx0 = int(_clamp(sx - bw * 0.5, 10, W - bw - 10))
                my0 = int(_clamp(sy, field_top_y + 4, 1090))
                if hud_mode == "floating" and not (mx0 + bw < fx0 - 2 or mx0 > fx1 + 2 or my0 + 6 < fy0 - 2 or my0 > fy1 + 2):
                    return
                rgb_draw.rectangle([mx0 - 1, my0 - 1, mx0 + bw + 1, my0 + 5], fill=(9, 13, 22))
                fill_c = GOLD_255 if is_gold else rgb255
                rgb_draw.rectangle([mx0, my0, mx0 + max(2, int(bw * (hp_q / 20.0))), my0 + 4], fill=fill_c)

            has_tag = bool(text) and drawn_count < 8
            if not has_tag:
                _draw_mini_hp()
                continue

            is_bey_human = text.startswith("BEY|")
            if is_bey_human:
                parts_b = text.split("|")
                u_bey = parts_b[1] if len(parts_b) > 1 else "@blader"
                rpm_bey = parts_b[2] if len(parts_b) > 2 else "1800"
                tier_bey = parts_b[3] if len(parts_b) > 3 else "1"
                tkey = ("bey_h", u_bey, rpm_bey, tier_bey, rgb255, bool(is_gold), hp_q)
                def _build_tag():
                    tmp = ImageDraw.Draw(Image.new("RGBA", (1, 1)))
                    top_s = f"{u_bey}"
                    sub_s = f"{rpm_bey} RPM • {'LV.' if lang == 'en' else 'NV.'}{tier_bey}"
                    tw1 = tmp.textlength(top_s, font=f_hype) + 14
                    tw2 = tmp.textlength(sub_s, font=f_badge)
                    pw = max(112, int(max(tw1, tw2) + 22))
                    ph = 38
                    im = Image.new("RGBA", (pw, ph), (0, 0, 0, 0))
                    d = ImageDraw.Draw(im, "RGBA")
                    bg = (36, 24, 8, 238) if is_gold else (8, 13, 24, 235)
                    bdr = (250, 204, 21, 255) if is_gold else (*rgb255, 250)
                    d.rounded_rectangle([0, 0, pw - 1, 30], radius=7, fill=bg, outline=bdr, width=2)
                    d.rounded_rectangle([3, 4, 8, 26], radius=2, fill=(*rgb255, 255))
                    # Vector Beyblade diamond emblem (zero missing-glyph tofu boxes!)
                    em_c = (250, 204, 21, 255) if is_gold else (*rgb255, 255)
                    d.polygon([(17, 4), (22, 9), (17, 14), (12, 9)], fill=em_c, outline=(255, 255, 255, 220))
                    d.text((26, 2), top_s, font=f_hype, fill=(254, 240, 138, 255) if is_gold else (255, 255, 255, 255))
                    d.text((13, 16), sub_s, font=f_badge, fill=(186, 230, 253, 255) if not is_gold else (253, 224, 71, 255))
                    d.rounded_rectangle([4, 32, pw - 4, 37], radius=2, fill=(9, 13, 22, 235))
                    fw = max(4, int((pw - 8) * (hp_q / 20.0)))
                    hp_col = (250, 204, 21, 255) if is_gold else (*rgb255, 255)
                    d.rounded_rectangle([4, 32, 4 + fw, 37], radius=2, fill=hp_col)
                    return im
            else:
                tag_str = text[:12]
                tkey = (tag_str, rgb255, bool(is_gold), hp_q)
                def _build_tag():
                    tmp = ImageDraw.Draw(Image.new("RGBA", (1, 1)))
                    tw = tmp.textlength(tag_str, font=f_badge)
                    pw = max(60, int(tw + 16))
                    ph = 24
                    im = Image.new("RGBA", (pw, ph), (0, 0, 0, 0))
                    d = ImageDraw.Draw(im, "RGBA")
                    bg = (34, 24, 10, 222) if is_gold else (10, 14, 22, 212)
                    bdr = (234, 179, 8, 240) if is_gold else (*rgb255, 215)
                    d.rounded_rectangle([0, 0, pw - 1, 16], radius=5, fill=bg, outline=bdr, width=1)
                    d.text(((pw - tw) * 0.5, 2), tag_str, font=f_badge, fill=(254, 240, 138, 255) if is_gold else (241, 245, 249, 255))
                    d.rectangle([4, 18, pw - 4, 23], fill=(9, 13, 22, 220))
                    hp_col = (242, 186, 36, 255) if is_gold else ((34, 197, 94, 255) if hp_q > 9 else (239, 68, 68, 255))
                    fw = max(3, int((pw - 8) * (hp_q / 20.0)))
                    d.rectangle([4, 18, 4 + fw, 23], fill=hp_col)
                    return im

            tim = hc._lru(hc.tags, tkey, 240, _build_tag)
            pw, ph = tim.size
            bx0 = int(_clamp(sx - pw * 0.5, 10, W - pw - 10))
            orig_by0 = int(_clamp(sy - ph, field_top_y + 2, 1072))
            by0 = orig_by0
            if hud_mode == "floating" and not (bx0 + pw < fx0 - 4 or bx0 > fx1 + 4 or by0 + ph < fy0 - 4 or by0 > fy1 + 4):
                _draw_mini_hp()
                continue
            collided = False
            for _attempt in range(3):
                hit = False
                for px0, py0, px1, py1 in placed_boxes:
                    if not (bx0 + pw < px0 or bx0 > px1 or by0 + ph < py0 or by0 > py1):
                        cand_y = py0 - ph - 3
                        if cand_y >= max(field_top_y + 2, orig_by0 - 28):
                            by0 = cand_y
                        else:
                            collided = True
                        hit = True
                        break
                if collided or not hit:
                    break
            if collided or (hud_mode == "floating" and not (bx0 + pw < fx0 - 4 or bx0 > fx1 + 4 or by0 + ph < fy0 - 4 or by0 > fy1 + 4)):
                _draw_mini_hp()
                continue
            canvas.paste(tim, (bx0, by0), tim)
            placed_boxes.append((bx0 - 2, by0 - 2, bx0 + pw + 2, by0 + ph + 2))
            drawn_count += 1

    # 2. Floating 3D Combat Popups
    if vp_mat is not None and war3d.popups3d:
        for p in war3d.popups3d:
            prog = _clamp((now - p["t0"]) / max(0.05, p["t1"] - p["t0"]), 0.0, 1.0)
            proj = wr.project_world_to_screen(vp_mat, p["x"], p["y"] + prog * 1.1, p["z"], W, H)
            if proj:
                sx, sy, _ = proj
                if field_top_y <= sy <= 1085:
                    ix, iy = int(sx - 20), int(sy)
                    rgb_draw.text((ix + 1, iy + 1), p["text"], font=f_hype, fill=(8, 11, 18))
                    rgb_draw.text((ix, iy), p["text"], font=f_hype, fill=p["color"])

    # 3. Sleek Floating Tactical Support Widget
    if hud_mode == "floating" and war_float_hud is not None:
        canvas.paste(war_float_hud, (fx0, fy0), war_float_hud)

    # 4. Top Tactical Broadcast Scoreboard Header
    if style == "faction_war":
        rem = max(0, int(round(war3d.round_duration - (now - war3d.round_start))))
        phase_num, phase_lbl, _, _ = war3d.get_match_phase(now)
        ops_a = (int(war3d.outposts["red_left"]["alive"]), int(war3d.outposts["red_right"]["alive"]))
        ops_b = (int(war3d.outposts["blue_left"]["alive"]), int(war3d.outposts["blue_right"]["alive"]))
        sec_q = int(round((war3d.sector_control + 100.0) * 0.5))  # 0..100 (% Red control)
        sup_a_q = int(round(war3d.supply_red // 5))
        sup_b_q = int(round(war3d.supply_blue // 5))
        sb_key = ("fw3", war3d.team_a_name, war3d.team_b_name, war3d.team_a_wins, war3d.team_b_wins, int(war3d.base_a_hp // 10), int(war3d.base_b_hp // 10), ops_a, ops_b, sec_q // 2, sup_a_q, sup_b_q, war3d.round_num, phase_num, rem, int(snap["viewers"]))
        def _build_fw_sb():
            im = Image.new("RGBA", (W, 88), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            # Main dark military broadcast chassis
            d.rounded_rectangle([8, 0, W - 8, 86], radius=10, fill=(10, 14, 22, 232), outline=(71, 85, 105, 200), width=1)

            # LEFT: TEAM A (Crimson)
            a_pct = _clamp(war3d.base_a_hp / war3d.base_max_hp, 0.0, 1.0)
            d.rounded_rectangle([16, 6, 276, 29], radius=6, fill=(168, 26, 38, 235))
            d.text((24, 10), _fit_text(d, f"{war3d.team_a_name}  [{war3d.team_a_wins}]", f_head, 196), font=f_head, fill=(255, 255, 255, 255))
            # 2 Outpost Shield Pips on Team A header
            for pi, alive_p in enumerate(ops_a):
                px = 242 + pi * 14
                d.ellipse([px, 12, px + 10, 22], fill=(250, 204, 21, 250) if alive_p else (30, 41, 59, 230), outline=(255, 255, 255, 190) if alive_p else (100, 116, 139, 140), width=1)
            # HQ HP Bar A
            d.rounded_rectangle([16, 33, 276, 54], radius=5, fill=(18, 23, 36, 245), outline=(185, 28, 28, 200), width=1)
            d.rounded_rectangle([18, 35, 18 + max(6, int(256 * a_pct)), 52], radius=4, fill=(220, 38, 38, 240))
            d.text((24, 37), f"HQ {int(round(war3d.base_a_hp)):,} / {int(war3d.base_max_hp):,}", font=f_badge, fill=(255, 255, 255, 255))
            # Supply Bar A (thin emerald reinforcement bar)
            d.rectangle([16, 58, 276, 63], fill=(20, 27, 40, 240))
            d.rectangle([16, 58, 16 + max(4, int(260 * _clamp(war3d.supply_red / 100.0, 0.0, 1.0))), 63], fill=(34, 197, 94, 235))

            # CENTER: Match Phase + Clock + Live Viewers
            mm, ss = divmod(rem, 60)
            ph_col = (220, 38, 38, 245) if phase_num == 3 else ((217, 119, 6, 235) if phase_num == 2 else (30, 41, 59, 245))
            d.rounded_rectangle([286, 5, 434, 63], radius=7, fill=(16, 22, 34, 245), outline=(148, 163, 184, 185), width=1)
            d.rounded_rectangle([292, 9, 428, 26], radius=4, fill=ph_col)
            d.text((360 - d.textlength(phase_lbl, font=f_badge) * 0.5, 11), phase_lbl, font=f_badge, fill=(255, 255, 255, 255))
            rnd_txt = f"R{war3d.round_num} • {mm:02d}:{ss:02d}"
            d.text((360 - d.textlength(rnd_txt, font=f_hype) * 0.5, 29), rnd_txt, font=f_hype, fill=(254, 240, 138, 255))
            vs_txt = f"LIVE {snap['viewers']:,}"
            d.text((360 - d.textlength(vs_txt, font=f_badge) * 0.5, 46), vs_txt, font=f_badge, fill=(148, 163, 184, 255))

            # RIGHT: TEAM B (Tactical Cobalt)
            b_pct = _clamp(war3d.base_b_hp / war3d.base_max_hp, 0.0, 1.0)
            d.rounded_rectangle([444, 6, W - 16, 29], radius=6, fill=(29, 78, 216, 235))
            for pi, alive_p in enumerate(ops_b):
                px = 454 + pi * 14
                d.ellipse([px, 12, px + 10, 22], fill=(250, 204, 21, 250) if alive_p else (30, 41, 59, 230), outline=(255, 255, 255, 190) if alive_p else (100, 116, 139, 140), width=1)
            b_lbl = _fit_text(d, f"[{war3d.team_b_wins}]  {war3d.team_b_name}", f_head, 196)
            d.text((W - 24 - d.textlength(b_lbl, font=f_head), 10), b_lbl, font=f_head, fill=(255, 255, 255, 255))
            # HQ HP Bar B
            d.rounded_rectangle([444, 33, W - 16, 54], radius=5, fill=(18, 23, 36, 245), outline=(37, 99, 235, 200), width=1)
            fw_b = max(6, int(256 * b_pct))
            d.rounded_rectangle([W - 18 - fw_b, 35, W - 18, 52], radius=4, fill=(37, 118, 246, 240))
            hp_b_txt = f"HQ {int(round(war3d.base_b_hp)):,} / {int(war3d.base_max_hp):,}"
            d.text((W - 24 - d.textlength(hp_b_txt, font=f_badge), 37), hp_b_txt, font=f_badge, fill=(255, 255, 255, 255))
            # Supply Bar B
            d.rectangle([444, 58, W - 16, 63], fill=(20, 27, 40, 240))
            sb_w = max(4, int(260 * _clamp(war3d.supply_blue / 100.0, 0.0, 1.0)))
            d.rectangle([W - 16 - sb_w, 58, W - 16, 63], fill=(34, 197, 94, 235))

            # BOTTOM STRIP: Central Territory Control Tug-of-War Bar!
            bar_x0, bar_x1, bar_y0, bar_y1 = 16, W - 16, 69, 81
            bar_w = bar_x1 - bar_x0
            split_x = bar_x0 + int(bar_w * (sec_q / 100.0))
            d.rounded_rectangle([bar_x0, bar_y0, bar_x1, bar_y1], radius=4, fill=(37, 99, 235, 215))
            if split_x > bar_x0 + 4:
                d.rounded_rectangle([bar_x0, bar_y0, min(bar_x1, split_x), bar_y1], radius=4, fill=(220, 38, 38, 225))
            d.rectangle([split_x - 2, bar_y0 - 1, split_x + 2, bar_y1 + 1], fill=(254, 240, 138, 255))
            sec_txt = f"{wcfg['sector_lbl']}: {war3d.team_a_name} {sec_q}%  |  {100 - sec_q}% {war3d.team_b_name}"
            stw = d.textlength(sec_txt, font=f_badge)
            _draw_outlined_text(d, (W * 0.5 - stw * 0.5, 68), sec_txt, f_badge, (248, 250, 252, 255))
            return im
        sb_im = hc._lru(hc.scoreboard, sb_key, 48, _build_fw_sb)
    else:
        sec_i = max(0, int(round(snap["round_rem"])))
        hpct = int(round(snap["hype_pct"]))
        lead_u = snap["arena_king_user"] if style == "king_duel" else snap["top_killer"]
        lead_v = snap["king_streak"] if style == "king_duel" else (snap["top_rpm"] if style == "spinner_clash" else snap["top_kills"])
        king_hp_pct = 100
        if style == "king_duel":
            kf = next((f for f in snap["fighters"] if f["alive"] and f["user"].lower() == snap["arena_king_user"].lower()), None)
            if kf:
                king_hp_pct = int(round(_clamp(kf["hp"] / max(1.0, kf["max_hp"]), 0.0, 1.0) * 100))
        stadium_idx = int(snap.get("stadium_idx", 0)) % len(wr.SPINNER_STADIUMS)
        sb_key = (style, stadium_idx, snap["round_num"], sec_i, snap["alive_cnt"], snap["total_fighters"], lead_u[:13], lead_v, snap.get("top_kills", 0), king_hp_pct, int(snap["viewers"]), hpct, bool(snap["is_fever"]))
        def _build_ot_sb():
            im = Image.new("RGBA", (W, 68), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            st_meta = wr.SPINNER_STADIUMS[stadium_idx]
            bdr_sb = (*st_meta["badge_rgb"], 225) if style == "spinner_clash" else (100, 116, 139, 200)
            d.rounded_rectangle([8, 0, 554, 66], radius=10, fill=(10, 14, 22, 235), outline=bdr_sb, width=1)
            if style == "arena_royale":
                badge, bcol = (f"BATTLE ROYALE R{snap['round_num']}" if lang == "en" else f"OPERACION R{snap['round_num']}"), (220, 38, 38)
                stat = f"{'ALIVE' if lang == 'en' else 'VIVOS'} {snap['alive_cnt']}/{snap['total_fighters']}  •  {sec_i}s"
                lead = f"{'LEADER' if lang == 'en' else 'LIDER'}: {lead_u[:13]} ({lead_v} K.O.)"
            elif style == "king_duel":
                badge, bcol = ("KING CITADEL" if lang == "en" else "FORTALEZA REY"), (234, 179, 8)
                stat = f"{'SIEGE' if lang == 'en' else 'ASEDIO'} {max(0, snap['alive_cnt'] - 1)} {'TANKS' if lang == 'en' else 'TANQUES'}  •  HP {king_hp_pct}%"
                lead = f"{'KING' if lang == 'en' else 'REY'}: {lead_u[:13]} ({'STREAK' if lang == 'en' else 'RACHA'} {lead_v} K.O.)"
            else:
                st_lbl = st_meta["name_en"] if lang == "en" else st_meta["name_es"]
                badge, bcol = f"{st_lbl} • R{snap['round_num']}", st_meta["badge_rgb"]
                stat = f"ARENA {snap['alive_cnt']}  •  {sec_i}s"
                lead = f"#1 {lead_u[:13]}  •  {lead_v} RPM ({snap.get('top_kills', 0)} K.O.)"
            bw_b = int(max(92, d.textlength(badge, font=f_badge) + 18))
            d.rounded_rectangle([16, 7, 16 + bw_b, 28], radius=5, fill=(*bcol, 240))
            d.text((25, 11), badge, font=f_badge, fill=(15, 23, 42, 255) if style == "king_duel" else (255, 255, 255, 255))
            d.text((26 + bw_b, 10), _fit_text(d, stat, f_hype, 520 - bw_b), font=f_hype, fill=(226, 232, 240, 255))
            if style == "king_duel":
                d.text((18, 37), _fit_text(d, lead, f_hype, 270), font=f_hype, fill=(254, 240, 138, 255))
                d.rounded_rectangle([300, 37, 540, 56], radius=5, fill=(20, 26, 40, 245), outline=(234, 179, 8, 200), width=1)
                d.rounded_rectangle([302, 39, 302 + max(8, int(236 * king_hp_pct / 100.0)), 54], radius=4, fill=(234, 179, 8, 235))
            else:
                d.text((18, 37), _fit_text(d, lead, f_head, 520), font=f_head, fill=(254, 240, 138, 255))

            d.rounded_rectangle([562, 0, W - 8, 66], radius=10, fill=(10, 14, 22, 232), outline=(100, 116, 139, 200), width=1)
            d.ellipse([574, 11, 584, 21], fill=(220, 38, 38, 255))
            d.text((590, 8), f"{snap['viewers']:,} LIVE", font=f_hype, fill=(255, 255, 255, 255))
            d.rounded_rectangle([572, 34, W - 18, 56], radius=5, fill=(20, 26, 40, 245))
            hfw = max(10, int((W - 18 - 572) * (hpct / 100.0)))
            d.rounded_rectangle([572, 34, 572 + hfw, 56], radius=5, fill=(220, 38, 38, 235) if snap["is_fever"] else (37, 118, 246, 230))
            en_lbl = ("2X ASSAULT!" if snap["is_fever"] else f"ENERGY {hpct}%") if lang == "en" else ("ASALTO 2X!" if snap["is_fever"] else f"ENERGIA {hpct}%")
            d.text((582, 38), en_lbl, font=f_badge, fill=(255, 255, 255, 255))
            return im
        sb_im = hc._lru(hc.scoreboard, sb_key, 48, _build_ot_sb)
    canvas.paste(sb_im, (0, sb_y), sb_im)

    # 4b. High-Contrast 1.3s Scroll-Stop Hook CTA (Upper Safe Zone — never covered by TikTok chat!)
    if style == "faction_war":
        hook_txt = wcfg["hook_faction"].format(a=war3d.team_a_name, b=war3d.team_b_name)
    elif style == "king_duel":
        hook_txt = wcfg["hook_king"]
    elif style == "spinner_clash":
        hook_txt = wcfg["hook_spinner"]
    else:
        hook_txt = wcfg["hook_royale"]
    hkey = ("hook3", style, hook_txt)
    def _build_hook():
        im = Image.new("RGBA", (W - 16, hook_h), (0, 0, 0, 0))
        d = ImageDraw.Draw(im, "RGBA")
        d.rounded_rectangle([0, 0, W - 17, hook_h - 1], radius=8, fill=(14, 20, 34, 238), outline=(250, 204, 21, 240), width=2)
        d.rounded_rectangle([4, 4, 9, hook_h - 5], radius=2, fill=(250, 204, 21, 255))
        d.rounded_rectangle([W - 25, 4, W - 20, hook_h - 5], radius=2, fill=(250, 204, 21, 255))
        f_hk = f_tick if d.textlength(hook_txt, font=f_tick) <= (W - 44) else f_badge
        ft = _fit_text(d, hook_txt, f_hk, W - 44)
        tw = d.textlength(ft, font=f_hk)
        _draw_outlined_text(d, ((W - 16) * 0.5 - tw * 0.5, 8), ft, f_hk, (254, 240, 138, 255))
        return im
    him = hc._lru(hc.footer, hkey, 24, _build_hook)
    canvas.paste(him, (8, hook_y), him)

    # 4c. Zeigarnik Open-Loop Countdown Bar across ALL 4 WAR MODES!
    if (style == "faction_war" and war3d.victory is None) or (style != "faction_war" and war3d.arena_victory is None):
        if style == "faction_war":
            ol_rem, ol_title, _ol_sub, ol_red = war3d.get_open_loop_state(now)
            ol_urgent = ol_rem <= 6
            in_txt = wcfg["open_loop_in"].format(sec=ol_rem)
            ol_txt = f"{ol_title} {in_txt}  •  {war3d.team_a_name} {ol_red}%  |  {100 - ol_red}% {war3d.team_b_name}"
            ol_key = ("ol4_fw", ol_title, ol_rem, ol_red // 2, war3d.team_a_name, war3d.team_b_name, ol_urgent)
        else:
            ol_rem, ol_title, ol_sub = war3d.get_arena_open_loop_state(style, now)
            ol_urgent = ol_rem <= 6
            in_txt = wcfg["open_loop_in"].format(sec=ol_rem)
            ol_txt = f"NEXT EVENT: {ol_title} {in_txt}  •  {ol_sub}" if lang == "en" else f"EVENTO: {ol_title} {in_txt}  •  {ol_sub}"
            ol_key = ("ol4_ar", style, ol_title, ol_rem, ol_urgent)
        def _build_ol():
            im = Image.new("RGBA", (W - 16, loop_h), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            bdr_ol = (239, 68, 68, 250) if ol_urgent else (56, 189, 248, 210)
            bg_ol = (48, 12, 18, 238) if ol_urgent else (10, 18, 32, 228)
            d.rounded_rectangle([0, 0, W - 17, loop_h - 1], radius=7, fill=bg_ol, outline=bdr_ol, width=2 if ol_urgent else 1)
            ft = _fit_text(d, ol_txt, f_badge, W - 36)
            tw = d.textlength(ft, font=f_badge)
            _draw_outlined_text(d, ((W - 16) * 0.5 - tw * 0.5, 6), ft, f_badge, (254, 240, 138, 255) if ol_urgent else (224, 242, 254, 255))
            return im
        olim = hc._lru(hc.footer, ol_key, 32, _build_ol)
        canvas.paste(olim, (8, loop_y), olim)

    # 5. Live Tactical Action Feed (clean compact military feed)
    if war3d.kill_feed:
        kf_left = (hud_mode == "floating" and hud_pos == "top_right")
        kf_items = (kf_left, tuple((it["text"], it["color"]) for it in list(war3d.kill_feed)[:3]))
        def _build_kf():
            im = Image.new("RGBA", (286, 82), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            ky = 0
            for kt, kc in kf_items[1]:
                fit_k = _fit_text(d, kt, f_badge, 264)
                kw = int(min(284, d.textlength(fit_k, font=f_badge) + 20))
                kx0 = 0 if kf_left else (286 - kw)
                kx1 = kw - 1 if kf_left else 285
                d.rounded_rectangle([kx0, ky, kx1, ky + 22], radius=5, fill=(10, 14, 22, 206), outline=(*kc, 205), width=1)
                d.text((kx0 + 10, ky + 4), fit_k, font=f_badge, fill=(241, 245, 249, 255))
                ky += 26
            return im
        kf_im = hc._lru(hc.killfeed, kf_items, 32, _build_kf)
        canvas.paste(kf_im, (10 if kf_left else (W - 296), field_top_y), kf_im)

    # 6. Victory Podium OR Instant Order/Welcome Confirmation Pill
    if style == "faction_war" and war3d.victory is not None:
        v = war3d.victory
        rem_v = max(1, int(math.ceil(v["t1"] - now)))
        vkey = ("vic3", v["title"], war3d.team_a_wins, war3d.team_b_wins, v["mvp"], v["mvp_dmg"], rem_v)
        def _build_vic():
            bw, bh = W - 112, 206
            im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, bw - 1, bh - 1], radius=16, fill=(10, 14, 22, 242), outline=(*v["color"], 245), width=3)
            d.rounded_rectangle([10, 10, bw - 10, 68], radius=10, fill=(*v["color"], 235))
            vt = _fit_text(d, v["title"], f_big, bw - 36)
            d.text((bw * 0.5 - d.textlength(vt, font=f_big) * 0.5, 23), vt, font=f_big, fill=(255, 255, 255, 255))
            sc_txt = f"{war3d.team_a_name}  {war3d.team_a_wins}  -  {war3d.team_b_wins}  {war3d.team_b_name}"
            d.text((bw * 0.5 - d.textlength(sc_txt, font=f_head) * 0.5, 86), sc_txt, font=f_head, fill=(254, 240, 138, 255))
            mvp_txt = _fit_text(d, f"{wcfg['mvp_lbl']}: {v['mvp']} ({v['mvp_dmg']:,} DMG)", f_sub, bw - 36)
            d.text((bw * 0.5 - d.textlength(mvp_txt, font=f_sub) * 0.5, 122), mvp_txt, font=f_sub, fill=(186, 230, 253, 255))
            nx_txt = wcfg["next_round"].format(sec=rem_v)
            d.text((bw * 0.5 - d.textlength(nx_txt, font=f_hype) * 0.5, 162), nx_txt, font=f_hype, fill=(203, 213, 225, 255))
            return im
        vim = hc._lru(hc.banners, vkey, 16, _build_vic)
        canvas.paste(vim, (56, 470), vim)
    elif style != "faction_war" and war3d.arena_victory is not None:
        av = war3d.arena_victory
        akey = ("avic3", av["title"], av["sub"])
        def _build_avic():
            bw, bh = W - 140, 124
            im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, bw - 1, bh - 1], radius=14, fill=(10, 14, 22, 242), outline=(234, 179, 8, 245), width=3)
            d.rounded_rectangle([10, 10, bw - 10, 60], radius=10, fill=(180, 104, 10, 238))
            vt = _fit_text(d, av["title"], f_big, bw - 32)
            d.text((bw * 0.5 - d.textlength(vt, font=f_big) * 0.5, 21), vt, font=f_big, fill=(255, 255, 255, 255))
            st = _fit_text(d, av["sub"], f_head, bw - 32)
            d.text((bw * 0.5 - d.textlength(st, font=f_head) * 0.5, 78), st, font=f_head, fill=(254, 240, 138, 255))
            return im
        aim = hc._lru(hc.banners, akey, 16, _build_avic)
        canvas.paste(aim, (70, 355 if style == "king_duel" else 480), aim)
    elif war3d.banner is not None and now < war3d.banner["t1"]:
        b = war3d.banner
        bkey = ("evt3", b["title"], b["sub"], b["color"])
        def _build_evt():
            bw, bh = 304, 52
            im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, bw - 1, bh - 1], radius=8, fill=(10, 14, 22, 236), outline=(*b["color"], 245), width=2)
            d.rounded_rectangle([5, 6, 10, bh - 6], radius=2, fill=(*b["color"], 255))
            d.text((17, 6), _fit_text(d, b["title"], f_hype, bw - 24), font=f_hype, fill=(254, 240, 138, 255))
            d.text((17, 26), _fit_text(d, b["sub"], f_badge, bw - 24), font=f_badge, fill=(241, 245, 249, 255))
            return im
        bim = hc._lru(hc.banners, bkey, 24, _build_evt)
        wx_b = 10
        wy_b = (field_top_y + 194) if (hud_mode == "floating" and hud_pos == "top_left") else field_top_y
        canvas.paste(bim, (wx_b, wy_b), bim)
    elif war3d.welcome_banner is not None and now < war3d.welcome_banner["t1"]:
        wb = war3d.welcome_banner
        wkey = ("wlc3", wb["title"], wb["sub"], wb["color"])
        def _build_wlc():
            bw, bh = 304, 52
            im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, bw - 1, bh - 1], radius=8, fill=(10, 14, 22, 232), outline=(*wb["color"], 235), width=2)
            d.rounded_rectangle([5, 6, 10, bh - 6], radius=2, fill=(*wb["color"], 255))
            d.text((17, 6), _fit_text(d, wb["title"], f_hype, bw - 24), font=f_hype, fill=(254, 240, 138, 255))
            d.text((17, 26), _fit_text(d, wb["sub"], f_badge, bw - 24), font=f_badge, fill=(226, 232, 240, 255))
            return im
        wim_b = hc._lru(hc.banners, wkey, 32, _build_wlc)
        wx_b = 10
        wy_b = (field_top_y + 194) if (hud_mode == "floating" and hud_pos == "top_left") else field_top_y
        canvas.paste(wim_b, (wx_b, wy_b), wim_b)

    # 6b. Live "JUGADORES EN PISTA" Beyblade Blader Roster (makes human players 100% unmistakable!)
    if style == "spinner_clash":
        human_f = [
            f for f in snap["fighters"]
            if f["alive"] and not f.get("is_bot", False)
        ]
        human_f.sort(key=lambda x: (-int(x.get("spinner_tier", 1)), -float(x.get("spinner_rpm", 0.0)), -int(x.get("kills", 0))))
        roster_sig = tuple(
            (hf["user"][:11], tuple(hf["color"]), int(round(hf.get("spinner_rpm", 1600) / 50.0) * 50), int(hf.get("spinner_tier", 1)), int(hf.get("kills", 0)))
            for hf in human_f[:5]
        )
        rkey = ("bey_roster", lang, roster_sig)
        def _build_roster():
            if not roster_sig:
                rw, rh = 248, 44
                im = Image.new("RGBA", (rw, rh), (0, 0, 0, 0))
                d = ImageDraw.Draw(im, "RGBA")
                d.rounded_rectangle([0, 0, rw - 1, rh - 1], radius=9, fill=(10, 15, 26, 224), outline=(56, 189, 248, 225), width=2)
                t1 = "YOUR BEYBLADE AWAITS!" if lang == "en" else "¡FALTA TU BEYBLADE EN PISTA!"
                t2 = "Comment or Tap LIKE to Launch!" if lang == "en" else "Comenta o da LIKE para lanzar"
                d.text((10, 5), t1, font=f_badge, fill=(254, 240, 138, 255))
                d.text((10, 22), t2, font=f_badge, fill=(186, 230, 253, 255))
                return im
            row_h = 23
            rw = 232
            rh = 26 + len(roster_sig) * row_h
            im = Image.new("RGBA", (rw, rh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, rw - 1, rh - 1], radius=9, fill=(8, 13, 24, 224), outline=(56, 189, 248, 215), width=1)
            hdr = f"EN ARENA ({len(human_f)})" if lang != "en" else f"LIVE BLADERS ({len(human_f)})"
            d.rounded_rectangle([4, 4, rw - 5, 22], radius=5, fill=(20, 32, 54, 240))
            d.text((10, 6), hdr, font=f_badge, fill=(254, 240, 138, 255))
            ry = 25
            for u_s, c_rgb, rpm_s, tier_s, ko_s in roster_sig:
                d.ellipse([8, ry + 4, 18, ry + 14], fill=(*c_rgb, 255), outline=(255, 255, 255, 210), width=1)
                u_fit = _fit_text(d, u_s, f_badge, 102)
                d.text((23, ry + 3), u_fit, font=f_badge, fill=(255, 255, 255, 255))
                stat_r = f"{'LV.' if lang == 'en' else 'NV.'}{tier_s} • {rpm_s}" + (f" • {ko_s}K" if ko_s > 0 else "")
                sw_r = d.textlength(stat_r, font=f_badge)
                d.text((rw - 8 - sw_r, ry + 3), stat_r, font=f_badge, fill=(250, 204, 21, 255) if tier_s >= 2 else (148, 226, 255, 255))
                ry += row_h
            return im
        rim = hc._lru(hc.banners, rkey, 32, _build_roster)
        rx_pos = (W - rim.width - 10) if (hud_mode == "floating" and hud_pos == "bottom_left") else 10
        ry_pos = 838 - rim.height
        canvas.paste(rim, (rx_pos, ry_pos), rim)

    # 7. Safe-Zone Donor Confirmation Bar / Top Commanders (positioned above TikTok's bottom chat overlay!)
    cam = snap["cam"]
    if cam.get("is_gift"):
        gkey = cam.get("gift_key", "rose")
        bkey = ("toast3", gkey, cam.get("head", ""), cam.get("sub", ""))
        def _build_toast():
            im = Image.new("RGBA", (W - 24, 72), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, W - 25, 71], radius=10, fill=(10, 14, 22, 242), outline=(250, 204, 21, 245), width=2)
            tg = gift_icons.get(gkey)
            if tg is not None:
                im.paste(tg, (10, 6), tg)
                d = ImageDraw.Draw(im, "RGBA")
            d.text((80, 10), _fit_text(d, cam.get("head", ""), f_head, W - 122), font=f_head, fill=(254, 240, 138, 255))
            d.text((80, 38), _fit_text(d, cam.get("sub", ""), f_sub, W - 122), font=f_sub, fill=(241, 245, 249, 255))
            return im
        tim = hc._lru(hc.bottom, bkey, 24, _build_toast)
        canvas.paste(tim, (12, 844), tim)
    else:
        whales = snap.get("top_whales") or ()
        bkey = ("whales3", lang, int(snap["goal_coins"]), int(snap["goal_target"]), whales)
        def _build_whales():
            im = Image.new("RGBA", (W - 24, 36), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, W - 25, 35], radius=8, fill=(10, 14, 22, 230), outline=(71, 85, 105, 195), width=1)
            g_cur, g_tgt = snap["goal_coins"], max(1, snap["goal_target"])
            gpct = _clamp(g_cur / g_tgt, 0.0, 1.0)
            d.rounded_rectangle([7, 5, 200, 30], radius=5, fill=(20, 26, 40, 245), outline=(234, 179, 8, 185), width=1)
            d.rounded_rectangle([9, 7, 9 + max(10, int(188 * gpct)), 28], radius=4, fill=(202, 138, 4, 235))
            d.text((16, 11), f"{wcfg['goal_lbl']}: {g_cur:,}/{g_tgt:,}", font=f_badge, fill=(255, 255, 255, 255))
            wx = 212
            if not whales:
                d.text((wx, 11), _fit_text(d, wcfg["whales_empty"], f_badge, W - 250), font=f_badge, fill=(203, 213, 225, 255))
            else:
                cols = [(250, 204, 21, 255), (203, 213, 225, 255), (251, 146, 60, 255)]
                for i, (u, c) in enumerate(whales[:3]):
                    chunk = f"#{i + 1} {u[:10]} ({c})"
                    if wx + d.textlength(chunk, font=f_badge) > W - 32:
                        break
                    d.text((wx, 11), chunk, font=f_badge, fill=cols[i])
                    wx += int(d.textlength(chunk, font=f_badge)) + 14
            return im
        wim = hc._lru(hc.bottom, bkey, 32, _build_whales)
        canvas.paste(wim, (12, 854), wim)

    if snap.get("ticker"):
        how_txt = snap["ticker"][:68]
        def _build_footer():
            im = Image.new("RGBA", (W - 24, 34), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([0, 0, W - 25, 33], radius=8, fill=(10, 14, 22, 232), outline=(100, 116, 139, 190), width=1)
            f_bar = f_tick if d.textlength(how_txt, font=f_tick) <= (W - 48) else f_badge
            ft = _fit_text(d, how_txt, f_bar, W - 48)
            hw = d.textlength(ft, font=f_bar)
            d.text(((W - 24) * 0.5 - hw * 0.5, 9), ft, font=f_bar, fill=(226, 232, 240, 255))
            return im
        fim = hc._lru(hc.footer, how_txt, 24, _build_footer)
        canvas.paste(fim, (12, 894), fim)

    # Subtle top-edge alert bar on Final Phase / Fever (NO childish full-screen yellow frame!)
    if snap.get("is_fever") or (style == "faction_war" and war3d.get_match_phase(now)[0] == 3):
        rgb_draw.rectangle([16, sb_y - 4, W - 16, sb_y - 2], fill=(234, 179, 8))


def render_war_frame_3d(frame_idx, now, state, snap, war_top_hud, war_float_hud, gift_hud_mode, gift_icons, fonts, gift_hud_pos="bottom_right"):
    renderer = wr.get_war_renderer_3d(W, H)
    war3d = state.war3d
    solid, vfx, label_specs, shake, nuke_flash, victory_prog = build_war_3d_batches(snap, war3d, now)

    if renderer.available:
        style_cur = snap["style"]
        focus_z = war3d.frontline_z if style_cur == "faction_war" else 0.0
        if style_cur == "faction_war":
            ol_rem, _, _, _ = war3d.get_open_loop_state(now)
            in_final = (war3d.get_match_phase(now)[0] == 3)
        else:
            ol_rem, _, _ = war3d.get_arena_open_loop_state(style_cur, now)
            in_final = False
        tension = 0.88 if (ol_rem <= 6 and victory_prog <= 0.0) else (0.52 if (snap["is_fever"] or in_final) else 0.0)
        raw_rgb, vp_mat = renderer.render_scene(
            style_cur, now, solid, vfx,
            shake=shake, nuke_flash=nuke_flash,
            is_fever=snap["is_fever"], victory_prog=victory_prog,
            focus_z=focus_z, stadium_idx=int(snap.get("stadium_idx", 0)),
            tension=tension,
        )
        canvas = Image.frombytes("RGB", (W, H), raw_rgb)
    else:
        canvas = Image.new("RGB", (W, H), (12, 16, 24))
        vp_mat = None

    draw_war_hud_overlay(
        canvas, snap, war3d, vp_mat, label_specs, war_top_hud, war_float_hud,
        gift_hud_mode, gift_icons, fonts, now, gift_hud_pos=gift_hud_pos,
    )
    return canvas
